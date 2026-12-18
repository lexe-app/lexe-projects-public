//! The fake's Outlook calendars, on Graph: each account's calendars and
//! their events, as Graph has them, which a list of calendars, a calendar
//! view, and an event's create, read, change, answer and delete reach as
//! `lexebot` calls them, after the reference pages that
//! `connections::microsoft::calendar` lists. A series repeats by the
//! patterns `lexebot` writes, expanded at its start's civil time in its
//! start's zone, so that it keeps its hour when the clocks change; a
//! calendar view gives each occurrence, which is read only. A write takes
//! civil times in UTC, in an IANA zone or in a Windows zone that CLDR maps,
//! and an all-day event's at midnight, as Graph does; every answer gives
//! them in UTC, as `lexebot` asks, and the zone a start was last written in
//! as `originalStartTimeZone`. A series' `recurrenceTimeZone`, if it has
//! one, must be its start's, the one the fake repeats it in. What Graph
//! mails others of a write is kept, as [`Told`].

use axum::{Extension, extract::Path};
use jiff::{
    Span, ToSpan, Zoned,
    civil::{self, Date, Weekday},
    tz::TimeZone,
};

use super::*;
use crate::connections::microsoft::zones;

/// What may be written of an event.
const WRITABLE: &[&str] = &[
    "subject",
    "body",
    "start",
    "end",
    "isAllDay",
    "location",
    "attendees",
    "recurrence",
];
/// Graph's form of a civil time.
const CIVIL: &str = "%Y-%m-%dT%H:%M:%S.0000000";
/// When Graph says an answer not yet given was given.
const NEVER: &str = "0001-01-01T00:00:00Z";
/// The most periods (days, weeks, months or years) of a series expanded.
const PERIODS: i32 = 1000;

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

    /// Changes `account`'s event `id`, a series or a single one, as `edit`
    /// does, as someone else may at Graph.
    pub fn edit_event(
        &self,
        account: &MicrosoftAccount,
        id: &str,
        edit: impl FnOnce(&mut Value),
    ) {
        self.calendars(account, |fake| {
            let mut events = fake.events.iter_mut().map(|(_, event)| event);
            let event = events.find(|event| event["id"] == id);
            let event = event.expect("An event");
            edit(event);
            helpers::unanswered(event);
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
    /// type, the account as its organizer unless it names another, the
    /// zones of its start and end, and each answer, returning its id.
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
            "seriesMasterId": null,
            "recurrence": null,
            "originalStartTimeZone": event["start"]["timeZone"],
            "originalEndTimeZone": event["end"]["timeZone"],
        });
        let object = event.as_object_mut().expect("An event");
        for (name, value) in defaults.as_object().unwrap() {
            if object.get(name).is_none_or(Value::is_null) || name == "id" {
                object.insert(name.clone(), value.clone());
            }
        }
        helpers::unanswered(&mut event);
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
    let found = found.into_iter().map(helpers::in_utc);
    let found = found.map(|event| select(call, event, "event"));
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
    let event = helpers::in_utc(event.ok_or_else(not_found)?);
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
    let event = helpers::in_utc(event);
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
    Ok(Json(helpers::in_utc(after)).into_response())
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
        for edge in ["Start", "End"] {
            let zone = &change.get(&edge.to_lowercase());
            let zone = zone.map(|when| when["timeZone"].clone());
            if let Some(zone) = zone {
                object.insert(format!("original{edge}TimeZone"), zone);
            }
        }

        // Each time is civil, in UTC or in a zone, written as Graph writes
        // it.
        let mut times = Vec::new();
        for edge in ["start", "end"] {
            let when = &mut event[edge];
            let (Some(at), Some(zoned)) = (civil(when), zoned(when)) else {
                return Err(bad_request(&format!("Invalid {edge}")));
            };
            when["dateTime"] = json!(at.strftime(CIVIL).to_string());
            times.push((at, zoned));
        }
        let [(start, first), (end, last)] = <[_; 2]>::try_from(times).unwrap();
        if last < first {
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

        if !event["recurrence"].is_null() {
            check_recurrence(&event["recurrence"], &first)?;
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

    /// Refuses `recurrence`, a series' whose first occurrence starts at
    /// `first`, unless it has what its pattern and its range need, of those
    /// the fake repeats by, in `first`'s zone.
    fn check_recurrence(
        recurrence: &Value,
        first: &Zoned,
    ) -> Result<(), Response> {
        let (pattern, range) = (&recurrence["pattern"], &recurrence["range"]);
        let has = |names: &[&str]| names.iter().all(|n| !pattern[n].is_null());
        let days = pattern["daysOfWeek"].as_array().map(Vec::len);
        let fits = pattern["interval"].as_i64().is_some_and(|n| n > 0)
            && match pattern["type"].as_str() {
                Some("daily") => true,
                Some("weekly") =>
                    has(&["firstDayOfWeek"]) && days.is_some_and(|n| n > 0),
                Some("absoluteMonthly") => has(&["dayOfMonth"]),
                Some("relativeMonthly") => has(&["index"]) && days == Some(1),
                Some("absoluteYearly") => has(&["dayOfMonth", "month"]),
                _ => false,
            };
        if !fits {
            return Err(bad_request("The fake doesn't repeat by this pattern"));
        }
        let zone = &range["recurrenceTimeZone"];
        if !zone.is_null()
            && zone.as_str().and_then(time_zone).as_ref()
                != Some(first.time_zone())
        {
            let why = "The fake repeats a series in its start's zone";
            return Err(bad_request(why));
        }
        let start = range["startDate"].as_str();
        if start.and_then(|day| day.parse::<Date>().ok()) != Some(first.date())
        {
            let why = "The start date of the recurrence range must match the \
                       start of the event.";
            return Err(bad_request(why));
        }
        let ends = match range["type"].as_str() {
            Some("noEnd") => true,
            Some("endDate") => range["endDate"].as_str().is_some(),
            Some("numbered") =>
                range["numberOfOccurrences"].as_i64().is_some_and(|n| n > 0),
            _ => false,
        };
        match ends {
            true => Ok(()),
            false => Err(bad_request("Invalid recurrence range")),
        }
    }

    /// `event`, or a series' occurrences: each a copy of it on a day its
    /// pattern falls on, at its start's civil time in its zone, whose id is
    /// the series', then a dot and its number.
    pub(super) fn occurrences(event: &Value) -> Vec<Value> {
        if event["type"] != "seriesMaster" {
            return vec![event.clone()];
        }
        let recurrence = &event["recurrence"];
        let range = &recurrence["range"];
        let first = zoned(&event["start"]).unwrap();
        let length = zoned(&event["end"]).unwrap().duration_since(&first);
        let date = |name: &str| range[name].as_str()?.parse::<Date>().ok();
        let days = days(&recurrence["pattern"], date("startDate").unwrap());
        let last = date("endDate").filter(|_| range["type"] == "endDate");
        let count = range["numberOfOccurrences"].as_u64();
        let count = count.filter(|_| range["type"] == "numbered");
        let days = days
            .into_iter()
            .take_while(|day| last.is_none_or(|last| *day <= last));
        let days = days.take(count.map_or(usize::MAX, |n| n as usize));

        let series = event["id"].as_str().unwrap();
        let occurrence = |(number, day): (usize, Date)| {
            let zone = first.time_zone().clone();
            let start = day.to_datetime(first.time()).to_zoned(zone).unwrap();
            let end = start.checked_add(length).unwrap();
            let mut occurrence = event.clone();
            occurrence["id"] = json!(format!("{series}.{number}"));
            occurrence["type"] = json!("occurrence");
            occurrence["seriesMasterId"] = json!(series);
            occurrence["recurrence"] = Value::Null;
            for (edge, at) in [("start", start), ("end", end)] {
                let at = at.datetime().strftime(CIVIL).to_string();
                occurrence[edge]["dateTime"] = json!(at);
            }
            occurrence
        };
        days.enumerate().map(occurrence).collect()
    }

    /// The days `pattern` falls on, from `first`, the series' first, in
    /// order, over the first [`PERIODS`] of its periods.
    fn days(pattern: &Value, first: Date) -> Vec<Date> {
        let interval = pattern["interval"].as_i64().unwrap();
        let interval = i32::try_from(interval).unwrap();
        let day = |name: &str| match name {
            "monday" => Weekday::Monday,
            "tuesday" => Weekday::Tuesday,
            "wednesday" => Weekday::Wednesday,
            "thursday" => Weekday::Thursday,
            "friday" => Weekday::Friday,
            "saturday" => Weekday::Saturday,
            "sunday" => Weekday::Sunday,
            other => panic!("No day {other}"),
        };
        let weekdays = pattern["daysOfWeek"].as_array().into_iter().flatten();
        let weekdays = weekdays.map(|name| day(name.as_str().unwrap()));
        let mut weekdays = weekdays.collect::<Vec<_>>();
        // Graph's weeks start on Sunday, unless the pattern says.
        let week_start = pattern["firstDayOfWeek"].as_str();
        let week_start = week_start.map_or(Weekday::Sunday, day);
        weekdays.sort_by_key(|day| day.since(week_start));
        let index = match pattern["index"].as_str() {
            Some("second") => 2,
            Some("third") => 3,
            Some("fourth") => 4,
            Some("last") => -1,
            _ => 1,
        };
        let month_day = pattern["dayOfMonth"].as_i64().unwrap_or_default();
        let month_day = i8::try_from(month_day).unwrap();
        let month = pattern["month"].as_i64().unwrap_or_default();
        let month = i8::try_from(month).unwrap();

        let week = first.checked_sub(first.weekday().since(week_start).days());
        let week = week.unwrap();
        let (first_of_month, first_of_year) =
            (first.first_of_month(), first.first_of_year());
        let kind = pattern["type"].as_str().unwrap();
        let mut days = Vec::new();
        for period in 0..PERIODS {
            // The period's first day, until one is past the last date.
            let Some(n) = period.checked_mul(interval) else {
                break;
            };
            let (from, span) = match kind {
                "daily" => (first, Span::new().try_days(n)),
                "weekly" => (week, Span::new().try_weeks(n)),
                "absoluteMonthly" | "relativeMonthly" =>
                    (first_of_month, Span::new().try_months(n)),
                "absoluteYearly" => (first_of_year, Span::new().try_years(n)),
                kind => panic!("The fake doesn't repeat {kind}"),
            };
            let start = span.and_then(|span| from.checked_add(span));
            let Ok(start) = start else { break };

            let found = match kind {
                "weekly" => {
                    let days = weekdays.iter().map(|day| day.since(week_start));
                    days.map(|day| start.checked_add(day.days())).collect()
                }
                "absoluteMonthly" => vec![start.with().day(month_day).build()],
                "relativeMonthly" =>
                    vec![start.nth_weekday_of_month(index, weekdays[0])],
                "absoluteYearly" => {
                    let day = start.with().month(month).day(month_day);
                    vec![day.build()]
                }
                _ => vec![Ok(start)],
            };
            // A day a month or a year lacks is skipped.
            let found = found.into_iter().filter_map(Result::ok);
            days.extend(found.filter(|day| *day >= first));
        }
        days
    }

    /// `when`, an event's start or end, as a civil time.
    fn civil(when: &Value) -> Option<civil::DateTime> {
        when["dateTime"].as_str()?.parse().ok()
    }

    /// The zone Graph names `name`: UTC, an IANA zone, or a Windows one.
    fn time_zone(name: &str) -> Option<TimeZone> {
        let name = zones::iana(name).unwrap_or(name);
        TimeZone::get(name).ok()
    }

    /// `when`, an event's start or end, in its zone.
    fn zoned(when: &Value) -> Option<Zoned> {
        let zone = time_zone(when["timeZone"].as_str()?)?;
        civil(when)?.to_zoned(zone).ok()
    }

    /// When `when`, an event's start or end, is.
    pub(super) fn at(when: &Value) -> Option<Timestamp> {
        zoned(when).map(|at| at.timestamp())
    }

    /// `event` as Graph answers it, asked for its times in UTC.
    pub(super) fn in_utc(mut event: Value) -> Value {
        for edge in ["start", "end"] {
            if let Some(at) = at(&event[edge]) {
                let at = at.strftime(CIVIL).to_string();
                event[edge] = json!({ "dateTime": at, "timeZone": "UTC" });
            }
        }
        event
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

    /// Gives each of `event`'s attendees that has no answer Graph's answer
    /// of one not yet asked.
    pub(super) fn unanswered(event: &mut Value) {
        let attendees = event["attendees"].as_array_mut().into_iter().flatten();
        for attendee in attendees {
            if attendee["status"].is_null() {
                let none = json!({ "response": "none", "time": NEVER });
                attendee["status"] = none;
            }
        }
    }
}
