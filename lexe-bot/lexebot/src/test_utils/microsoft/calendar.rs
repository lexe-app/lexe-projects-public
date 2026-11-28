//! The fake's Outlook calendars, on Graph: each account's calendars and
//! their events, as Graph has them, which a list of calendars, a calendar
//! view, and an event's create, read, change, answer and delete reach as
//! `lexebot` calls them, after the reference pages that
//! `connections::microsoft::calendar` lists. A series repeats daily or
//! weekly, a number of times, and a calendar view gives each occurrence,
//! which is read only. A write takes times in UTC alone, as `lexebot`
//! writes them, and an all-day event's at midnight, as Graph does. What
//! Graph mails others of a write is kept, as [`Told`].

use axum::{Extension, extract::Path};
use jiff::{ToSpan, civil, tz::TimeZone};

use super::*;

/// What may be written of an event.
const WRITABLE: &[&str] = &[
    "subject",
    "body",
    "start",
    "end",
    "isAllDay",
    "location",
    "attendees",
];
/// Graph's form of a civil time.
const CIVIL: &str = "%Y-%m-%dT%H:%M:%S.0000000";
/// When Graph says an answer not yet given was given.
const NEVER: &str = "0001-01-01T00:00:00Z";

/// An account's calendars.
pub(super) struct FakeCalendars {
    /// The account's address.
    address: String,
    /// Each calendar, as Graph lists it, the default one first.
    calendars: Vec<Value>,
    /// Each event, as Graph has it, with its calendar's id.
    events: Vec<(String, Value)>,
    told: Vec<Told>,
}

/// What Graph mailed others of an event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Told {
    /// `invitation`, `update` or `cancellation`; or an answer: `accept`,
    /// `tentativelyAccept` or `decline`.
    pub what: &'static str,
    pub event: String,
    /// Each one told, by address.
    pub to: Vec<String>,
}

impl FakeMicrosoft {
    /// Gives `account` calendar `name`, whose events it may change if
    /// `can_edit`, returning its id.
    pub fn add_calendar(
        &self,
        account: &MicrosoftAccount,
        name: &str,
        can_edit: bool,
    ) -> String {
        self.calendars(account, |fake| fake.add_calendar(name, can_edit, false))
    }

    /// Puts `event`, as Graph has one, in `account`'s `calendar`, the
    /// default one if `None`, returning its id. Its organizer is the
    /// account, unless it names another, and a `recurrence` makes it a
    /// series.
    pub fn add_event(
        &self,
        account: &MicrosoftAccount,
        calendar: Option<&str>,
        event: Value,
    ) -> String {
        self.calendars(account, |fake| {
            let calendar =
                fake.calendar(calendar).expect("Added")["id"].clone();
            fake.add_event(calendar.as_str().unwrap(), event)
        })
    }

    /// `account`'s event `id`, as Graph has it, in any of its calendars.
    pub fn event(&self, account: &MicrosoftAccount, id: &str) -> Option<Value> {
        self.calendars(account, |fake| {
            let mut events = fake.events.iter().map(|(_, event)| event);
            events.find(|event| event["id"] == id).cloned()
        })
    }

    /// What Graph mailed others of `account`'s events.
    pub fn told(&self, account: &MicrosoftAccount) -> Vec<Told> {
        self.calendars(account, |fake| fake.told.clone())
    }

    fn calendars<T>(
        &self,
        account: &MicrosoftAccount,
        f: impl FnOnce(&mut FakeCalendars) -> T,
    ) -> T {
        let mut inner = self.state.inner.lock().unwrap();
        let key = account.key();
        let accounts = inner.accounts.entry(key.clone());
        accounts.or_insert_with(|| account.clone());
        f(inner.calendars(&key))
    }
}

impl Inner {
    /// The calendars of the account `key`.
    fn calendars(&mut self, key: &str) -> &mut FakeCalendars {
        let address = self.accounts.get(key).map(|a| a.address.clone());
        let calendars = self.calendars.entry(key.to_owned());
        calendars.or_insert_with(|| FakeCalendars::new(address.unwrap()))
    }
}

impl FakeCalendars {
    /// The calendars of the account at `address`: its default one, with no
    /// events.
    fn new(address: String) -> Self {
        let mut fake = Self {
            address,
            calendars: Vec::new(),
            events: Vec::new(),
            told: Vec::new(),
        };
        fake.add_calendar("Calendar", true, true);
        fake
    }

    fn add_calendar(
        &mut self,
        name: &str,
        can_edit: bool,
        default: bool,
    ) -> String {
        let id = new_id("AAMkAGI2T");
        self.calendars.push(json!({
            "id": id,
            "name": name,
            "color": "auto",
            "hexColor": "",
            "isDefaultCalendar": default,
            "changeKey": "nfZyf7VcrEKLNoU37KWlkQAAA0x0+w==",
            "canShare": can_edit,
            "canViewPrivateItems": true,
            "canEdit": can_edit,
            "isRemovable": !default,
            "isTallyingResponses": true,
            "allowedOnlineMeetingProviders": ["teamsForBusiness"],
            "defaultOnlineMeetingProvider": "teamsForBusiness",
            "owner": { "name": self.address, "address": self.address },
        }));
        id
    }

    /// Calendar `id`, the default one if `None`.
    fn calendar(&self, id: Option<&str>) -> Option<&Value> {
        self.calendars.iter().find(|calendar| match id {
            Some(id) => calendar["id"] == id,
            None => calendar["isDefaultCalendar"] == true,
        })
    }

    /// Puts `event` in `calendar`, as Graph keeps one: with an id and a
    /// type, the account as its organizer unless it names another, and
    /// each answer, returning its id.
    fn add_event(&mut self, calendar: &str, mut event: Value) -> String {
        let id = new_id("AAMkAGEvT");
        let own = |who: &Value| {
            let address = who["emailAddress"]["address"].as_str();
            address.is_some_and(|a| a.eq_ignore_ascii_case(&self.address))
        };
        if event["organizer"].is_null() {
            let address = &self.address;
            let organizer = json!({ "name": address, "address": address });
            event["organizer"] = json!({ "emailAddress": organizer });
        }
        let organizer = own(&event["organizer"]);
        let kind = match event["recurrence"].is_null() {
            true => "singleInstance",
            false => "seriesMaster",
        };
        let response = if organizer {
            "organizer"
        } else {
            "notResponded"
        };
        let defaults = json!({
            "id": id,
            "type": kind,
            "isOrganizer": organizer,
            "subject": "",
            "body": { "contentType": "html", "content": "" },
            "isAllDay": false,
            "location": { "displayName": "" },
            "attendees": [],
            "responseStatus": { "response": response, "time": NEVER },
        });
        let object = event.as_object_mut().expect("An event");
        for (name, value) in defaults.as_object().unwrap() {
            if object.get(name).is_none_or(Value::is_null) || name == "id" {
                object.insert(name.clone(), value.clone());
            }
        }
        let attendees = event["attendees"].as_array_mut().unwrap();
        for attendee in attendees {
            if attendee["status"].is_null() {
                let none = json!({ "response": "none", "time": NEVER });
                attendee["status"] = none;
            }
        }
        self.events.push((calendar.to_owned(), event));
        id
    }

    /// The events of `calendar`, each series as its occurrences.
    fn instances<'a>(
        &'a self,
        calendar: &'a str,
    ) -> impl Iterator<Item = Value> + 'a {
        let events = self.events.iter().filter(move |(on, _)| on == calendar);
        events.flat_map(|(_, event)| helpers::occurrences(event))
    }

    /// Event `id` of `calendar`: a series, an occurrence or a single one.
    fn find(&self, calendar: &str, id: &str) -> Option<Value> {
        let events = self.events.iter().filter(|(on, _)| on == calendar);
        let mut events = events.map(|(_, event)| event);
        let found = events.find(|event| event["id"] == id).cloned();
        found.or_else(|| self.instances(calendar).find(|e| e["id"] == id))
    }

    /// Event `id` of `calendar`, to change, which an occurrence can't be
    /// here.
    fn event_mut(
        &mut self,
        calendar: &str,
        id: &str,
    ) -> Result<&mut Value, Response> {
        if self.find(calendar, id).is_none() {
            return Err(not_found());
        }
        let events = self.events.iter_mut().filter(|(on, _)| on == calendar);
        let mut events = events.map(|(_, event)| event);
        let found = events.find(|event| event["id"] == id);
        found.ok_or_else(|| bad_request("The fake's occurrences are read only"))
    }
}

pub(super) fn routes() -> Router<Arc<Fake>> {
    let me = "/microsoft/v1.0/me";
    let router = Router::new().route(&format!("{me}/calendars"), get(list));
    ["calendar", "calendars/{calendar}"].into_iter().fold(
        router,
        |router, calendar| {
            let calendar = format!("{me}/{calendar}");
            let event = format!("{calendar}/events/{{id}}");
            router
                .route(&format!("{calendar}/calendarView"), get(view))
                .route(&format!("{calendar}/events"), post(create))
                .route(&event, get(event_get).patch(patch).delete(delete))
                .route(&format!("{event}/{{action}}"), post(answer))
        },
    )
}

/// A call's path parameters: `calendar`, unless it is the default one, and
/// `id` and `action`, if it has them.
type Params = Path<BTreeMap<String, String>>;

/// `user-list-calendars`.
async fn list(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
) -> Answer {
    let mut inner = fake.inner.lock().unwrap();
    let calendars = inner.calendars(&caller.key).calendars.clone();
    drop(inner);
    let calendars = calendars.into_iter();
    let calendars = calendars.map(|c| select(&caller.call, c, "calendar"));
    let calendars = calendars.collect::<Result<Vec<_>, _>>()?;
    page(&fake, &caller.call, calendars)
}

/// `calendar-list-calendarview`: the events and occurrences that overlap
/// the window, in start order, a page of them.
async fn view(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(params): Params,
) -> Answer {
    let call = &caller.call;
    let time = |name: &str| call.param(name).and_then(helpers::instant);
    let (Some(from), Some(to)) = (time("startDateTime"), time("endDateTime"))
    else {
        let why = "This request requires a time window specified by the \
                   query string parameters StartDateTime and EndDateTime.";
        let status = StatusCode::BAD_REQUEST;
        return Err(graph_error(status, "ErrorInvalidParameter", why));
    };
    if call
        .param("$orderby")
        .is_some_and(|by| by != "start/dateTime")
    {
        return Err(bad_request("Unknown $orderby"));
    }

    let mut inner = fake.inner.lock().unwrap();
    let calendars = inner.calendars(&caller.key);
    let calendar = helpers::calendar(calendars, &params)?;
    let overlaps = |event: &Value| {
        let start = helpers::at(&event["start"]);
        let end = helpers::at(&event["end"]);
        start.is_some_and(|start| start < to)
            && end.is_some_and(|end| end > from)
    };
    let found = calendars.instances(&calendar).filter(overlaps);
    let mut found = found.collect::<Vec<_>>();
    drop(inner);
    found.sort_by_key(|event| helpers::at(&event["start"]));
    let found = found.into_iter().map(|event| select(call, event, "event"));
    let found = found.collect::<Result<Vec<_>, _>>()?;
    page(&fake, call, found)
}

/// `event-get`: a series, an occurrence or a single event.
async fn event_get(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(params): Params,
) -> Answer {
    let mut inner = fake.inner.lock().unwrap();
    let calendars = inner.calendars(&caller.key);
    let calendar = helpers::calendar(calendars, &params)?;
    let event = calendars.find(&calendar, &params["id"]);
    let event = event.ok_or_else(not_found)?;
    Ok(Json(select(&caller.call, event, "event")?).into_response())
}

/// `calendar-post-events`: the event the body holds, organized by the
/// account, which invites its attendees.
async fn create(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(params): Params,
    Json(body): Json<Value>,
) -> Answer {
    let event = helpers::changed(json!({}), &body)?;
    let mut inner = fake.inner.lock().unwrap();
    let calendars = inner.calendars(&caller.key);
    let calendar = helpers::writable(calendars, &params)?;
    let id = calendars.add_event(&calendar, event);
    let event = calendars.find(&calendar, &id).unwrap();
    let invited = helpers::addresses(&event["attendees"]);
    if !invited.is_empty() {
        let what = "invitation";
        let told = Told {
            what,
            event: id,
            to: invited,
        };
        calendars.told.push(told);
    }
    Ok((StatusCode::CREATED, Json(event)).into_response())
}

/// `event-update`: a change to the account's copy. Graph mails an
/// organizer's attendees of it, only those added or removed if only they
/// changed.
async fn patch(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(params): Params,
    Json(body): Json<Value>,
) -> Answer {
    let mut inner = fake.inner.lock().unwrap();
    let calendars = inner.calendars(&caller.key);
    let calendar = helpers::writable(calendars, &params)?;
    let id = &params["id"];
    let event = calendars.event_mut(&calendar, id)?;
    let before = event.clone();
    *event = helpers::changed(before.clone(), &body)?;
    let after = event.clone();

    if after["isOrganizer"] == true {
        let old = helpers::addresses(&before["attendees"]);
        let new = helpers::addresses(&after["attendees"]);
        let (old, new) = (BTreeSet::from_iter(old), BTreeSet::from_iter(new));
        let only_attendees = body.as_object().is_some_and(|body| {
            body.len() == 1 && body.contains_key("attendees")
        });
        let to = match only_attendees {
            true => old.symmetric_difference(&new).cloned().collect(),
            false => old.union(&new).cloned().collect::<Vec<_>>(),
        };
        if !to.is_empty() {
            let (what, event) = ("update", id.clone());
            calendars.told.push(Told { what, event, to });
        }
    }
    Ok(Json(after).into_response())
}

/// `event-delete`: an organizer's mails its attendees a cancellation.
async fn delete(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(params): Params,
) -> Answer {
    let mut inner = fake.inner.lock().unwrap();
    let calendars = inner.calendars(&caller.key);
    let calendar = helpers::writable(calendars, &params)?;
    let id = &params["id"];
    calendars.event_mut(&calendar, id)?;
    let events = &mut calendars.events;
    let at = events
        .iter()
        .position(|(on, event)| *on == calendar && event["id"] == id.as_str());
    let (_, event) = events.remove(at.unwrap());
    let to = helpers::addresses(&event["attendees"]);
    if event["isOrganizer"] == true && !to.is_empty() {
        let (what, event) = ("cancellation", id.clone());
        calendars.told.push(Told { what, event, to });
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `event-accept`, `event-tentativelyaccept` and `event-decline`: the
/// account's answer to an invitation, which its organizer is mailed unless
/// `sendResponse` is false.
async fn answer(
    State(fake): State<Arc<Fake>>,
    Extension(caller): Extension<Caller>,
    Path(params): Params,
    Json(body): Json<Value>,
) -> Answer {
    let (what, response) = match params["action"].as_str() {
        "accept" => ("accept", "accepted"),
        "tentativelyAccept" => ("tentativelyAccept", "tentativelyAccepted"),
        "decline" => ("decline", "declined"),
        _ => return Err(bad_request("Resource not found for the segment.")),
    };
    let mut inner = fake.inner.lock().unwrap();
    let calendars = inner.calendars(&caller.key);
    let calendar = helpers::calendar(calendars, &params)?;
    let id = &params["id"];
    let event = calendars.event_mut(&calendar, id)?;
    if event["isOrganizer"] == true {
        let why = "Your request can't be completed. You can't respond to a \
                   meeting you organized.";
        let status = StatusCode::BAD_REQUEST;
        return Err(graph_error(status, "ErrorInvalidRequest", why));
    }
    let time = Timestamp::now().to_string();
    event["responseStatus"] = json!({ "response": response, "time": time });
    let organizer = &event["organizer"]["emailAddress"]["address"];
    let organizer = organizer.as_str().unwrap_or_default().to_owned();
    if body["sendResponse"] != false {
        let (event, to) = (id.clone(), vec![organizer]);
        calendars.told.push(Told { what, event, to });
    }
    Ok(StatusCode::ACCEPTED.into_response())
}

mod helpers {
    use super::*;

    /// The id of the calendar that `params` name.
    pub(super) fn calendar(
        calendars: &FakeCalendars,
        params: &BTreeMap<String, String>,
    ) -> Result<String, Response> {
        let calendar =
            calendars.calendar(params.get("calendar").map(String::as_str));
        let calendar = calendar.ok_or_else(not_found)?;
        Ok(calendar["id"].as_str().unwrap().to_owned())
    }

    /// The id of the calendar that `params` name, if the account may
    /// change its events; else Graph's refusal.
    pub(super) fn writable(
        calendars: &FakeCalendars,
        params: &BTreeMap<String, String>,
    ) -> Result<String, Response> {
        let id = calendar(calendars, params)?;
        let calendar = calendars.calendar(Some(&id)).unwrap();
        if calendar["canEdit"] != true {
            let why = "Access is denied. Check credentials and try again.";
            let status = StatusCode::FORBIDDEN;
            return Err(graph_error(status, "ErrorAccessDenied", why));
        }
        Ok(id)
    }

    /// `event`, with what `change`, a write's body, sets; or Graph's
    /// refusal of it.
    pub(super) fn changed(
        mut event: Value,
        change: &Value,
    ) -> Result<Value, Response> {
        let change = change
            .as_object()
            .ok_or_else(|| bad_request("Not an event"))?;
        if let Some(name) =
            change.keys().find(|n| !WRITABLE.contains(&n.as_str()))
        {
            let why = format!("The fake doesn't write an event's '{name}'");
            return Err(bad_request(&why));
        }
        let object = event.as_object_mut().unwrap();
        object.extend(change.clone());

        // Each time is civil, in UTC, written as Graph writes it.
        let mut times = Vec::new();
        for edge in ["start", "end"] {
            let when = &mut event[edge];
            let at = when["dateTime"].as_str();
            let at = at.and_then(|at| at.parse::<civil::DateTime>().ok());
            let (Some(at), true) = (at, when["timeZone"] == "UTC") else {
                return Err(bad_request(&format!("Invalid {edge}")));
            };
            when["dateTime"] = json!(at.strftime(CIVIL).to_string());
            times.push(at);
        }
        let (start, end) = (times[0], times[1]);
        if end < start {
            let why = "Your request can't be completed. The end time can't be \
                       before the start time.";
            let status = StatusCode::BAD_REQUEST;
            return Err(graph_error(status, "ErrorInvalidRequest", why));
        }
        let midnight =
            |at: civil::DateTime| at.time() == civil::Time::midnight();
        if event["isAllDay"] == true && !(midnight(start) && midnight(end)) {
            let why = "Your request can't be completed. If an event is all \
                       day, its start and end must be at midnight.";
            let status = StatusCode::BAD_REQUEST;
            return Err(graph_error(status, "ErrorInvalidRequest", why));
        }

        let attendees = event["attendees"].as_array();
        let attendees = attendees.into_iter().flatten();
        let mut attendees = attendees.map(|a| &a["emailAddress"]["address"]);
        if attendees.any(|address| !address.is_string()) {
            let status = StatusCode::BAD_REQUEST;
            let why = "At least one recipient isn't valid.";
            return Err(graph_error(status, "ErrorInvalidRecipients", why));
        }
        Ok(event)
    }

    /// `event`, or a series' occurrences: each a copy of it, moved on by
    /// its pattern, whose id is the series', then a dot and its number.
    pub(super) fn occurrences(event: &Value) -> Vec<Value> {
        if event["type"] != "seriesMaster" {
            return vec![event.clone()];
        }
        let pattern = &event["recurrence"]["pattern"];
        let interval = pattern["interval"].as_i64().unwrap_or(1);
        let step = match pattern["type"].as_str() {
            Some("daily") => interval,
            Some("weekly") => 7 * interval,
            _ => panic!("The fake repeats daily or weekly"),
        };
        let range = &event["recurrence"]["range"];
        let count = range["numberOfOccurrences"].as_i64().expect("Numbered");
        let series = event["id"].as_str().unwrap();
        let occurrence = |number: i64| {
            let mut occurrence = event.clone();
            occurrence["id"] = json!(format!("{series}.{number}"));
            occurrence["type"] = json!("occurrence");
            occurrence["seriesMasterId"] = json!(series);
            occurrence["recurrence"] = Value::Null;
            for edge in ["start", "end"] {
                let at = event[edge]["dateTime"].as_str().unwrap();
                let at = at.parse::<civil::DateTime>().unwrap();
                let at = at.checked_add((number * step).days()).unwrap();
                occurrence[edge]["dateTime"] =
                    json!(at.strftime(CIVIL).to_string());
            }
            occurrence
        };
        (0..count).map(occurrence).collect()
    }

    /// `when`, an event's start or end, which the fake has in UTC.
    pub(super) fn at(when: &Value) -> Option<Timestamp> {
        let at = when["dateTime"].as_str()?.parse::<civil::DateTime>().ok()?;
        let utc = when["timeZone"] == "UTC";
        utc.then(|| at.to_zoned(TimeZone::UTC).ok())
            .flatten()
            .map(|at| at.timestamp())
    }

    /// `text`, a query's time: with an offset, or else in UTC.
    pub(super) fn instant(text: &str) -> Option<Timestamp> {
        let civil = || {
            text.parse::<civil::DateTime>()
                .ok()?
                .to_zoned(TimeZone::UTC)
                .ok()
        };
        let at = text.parse::<Timestamp>().ok();
        at.or_else(|| civil().map(|at| at.timestamp()))
    }

    /// The address of each of `attendees`.
    pub(super) fn addresses(attendees: &Value) -> Vec<String> {
        let attendees = attendees.as_array().into_iter().flatten();
        let addresses =
            attendees.map(|a| a["emailAddress"]["address"].as_str());
        addresses.flatten().map(str::to_owned).collect()
    }
}
