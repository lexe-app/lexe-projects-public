//! The fake's Calendar: in-memory calendars for each account, which a list
//! of calendars and of events, and an event's insert, get, patch and
//! delete reach as `lexebot` calls them, after the reference pages that
//! `connections::google::calendar` lists. Each of an account's calendars is
//! in its zone, UTC unless set. A repeating event repeats by an `RRULE`
//! such as `lexebot` writes, less its `EXDATE`s, expanded at its start's
//! civil time in its start's `timeZone`, or else its offset, so that it
//! keeps its hour when the clocks change; its occurrences are read only. A
//! rule the fake can't read is kept, with no occurrences.

use axum::extract::{Path, RawQuery};
use jiff::{
    Span, Timestamp, ToSpan, Zoned,
    civil::{self, Date, Weekday},
    tz::TimeZone,
};

use super::*;
use crate::connections::Moment;

/// The scopes that let a call read events, and those that let it write.
const READ: &[&str] =
    &["calendar.events", "calendar.events.readonly", "calendar"];
const WRITE: &[&str] = &["calendar.events", "calendar"];
const LIST: &[&str] = &[
    "calendar.calendarlist.readonly",
    "calendar.calendarlist",
    "calendar",
];
/// The most periods (days, weeks, months or years) of a series expanded.
const PERIODS: i32 = 1000;

/// An RRULE, and its EXDATEs, as the fake reads them.
struct Rule {
    freq: Freq,
    interval: i32,
    /// BYDAY's days, each in its week of the month (1 for the first, -1 for
    /// the last) or in every week (0).
    by_day: Vec<(i8, Weekday)>,
    until: Option<Until>,
    count: Option<usize>,
    /// The starts of the occurrences it doesn't have.
    except: Vec<Until>,
}

#[derive(Copy, Clone)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// A day, of a series of days, or a moment, of one at a time: the last that
/// an occurrence may start on, or one that it doesn't.
#[derive(PartialEq)]
enum Until {
    Day(Date),
    At(Timestamp),
}

/// An account's calendars.
#[derive(Default)]
pub struct FakeCalendar {
    /// The account's address, its main calendar's id.
    address: String,
    /// Each calendar's id, name and the account's role in it, the main
    /// one first.
    calendars: Vec<(String, String, String)>,
    /// Each calendar's events, by its id, as Google has them.
    events: BTreeMap<String, Vec<Value>>,
    /// The calendars' zone, UTC if `None`.
    zone: Option<String>,
    /// Each write's event id and `sendUpdates`.
    notified: Vec<(String, String)>,
}

impl FakeGoogle {
    /// Gives `account` the calendar `id`, named `name`, in which it has
    /// `role` (`owner`, `writer` or `reader`).
    pub fn add_calendar(
        &self,
        account: &GoogleAccount,
        id: &str,
        name: &str,
        role: &str,
    ) {
        let mut inner = self.state.inner.lock().unwrap();
        let calendar = FakeCalendar::of(&mut inner, &account.subject);
        let entry = (id.to_owned(), name.to_owned(), role.to_owned());
        calendar.calendars.push(entry);
    }

    /// Puts `event`, as Google has one, in `account`'s `calendar`, the main
    /// one if `None`, returning its id.
    pub fn add_event(
        &self,
        account: &GoogleAccount,
        calendar: Option<&str>,
        event: Value,
    ) -> String {
        let mut inner = self.state.inner.lock().unwrap();
        let fake = FakeCalendar::of(&mut inner, &account.subject);
        let calendar = calendar.unwrap_or(account.address.as_str()).to_owned();
        let event = fake.inserted(event);
        let id = event["id"].as_str().unwrap().to_owned();
        fake.events.entry(calendar).or_default().push(event);
        id
    }

    /// `account`'s event `id` in `calendar`, the main one if `None`.
    pub fn event(
        &self,
        account: &GoogleAccount,
        calendar: Option<&str>,
        id: &str,
    ) -> Option<Value> {
        let inner = self.state.inner.lock().unwrap();
        let fake = inner.calendars.get(&account.subject)?;
        let calendar = calendar.unwrap_or(account.address.as_str());
        fake.events
            .get(calendar)?
            .iter()
            .find(|e| e["id"] == id)
            .cloned()
    }

    /// Changes `account`'s event `id` in `calendar`, the main one if
    /// `None`, as `edit` does, as someone else may at Google.
    pub fn edit_event(
        &self,
        account: &GoogleAccount,
        calendar: Option<&str>,
        id: &str,
        edit: impl FnOnce(&mut Value),
    ) {
        let mut inner = self.state.inner.lock().unwrap();
        let fake = FakeCalendar::of(&mut inner, &account.subject);
        let calendar = calendar.unwrap_or(account.address.as_str());
        let mut events = fake.events.get_mut(calendar).into_iter().flatten();
        let event = events.find(|e| e["id"] == id).expect("An event");
        edit(event);
        mark(&fake.address, event);
    }

    /// Puts `account`'s calendars in `zone`.
    pub fn set_zone(&self, account: &GoogleAccount, zone: &str) {
        let mut inner = self.state.inner.lock().unwrap();
        let fake = FakeCalendar::of(&mut inner, &account.subject);
        fake.zone = Some(zone.to_owned());
    }

    /// Each write's event id and `sendUpdates`, of `account`'s calendars.
    pub fn notified(&self, account: &GoogleAccount) -> Vec<(String, String)> {
        let inner = self.state.inner.lock().unwrap();
        let fake = inner.calendars.get(&account.subject);
        fake.map(|fake| fake.notified.clone()).unwrap_or_default()
    }
}

impl FakeCalendar {
    /// The calendars of the account `subject`, with its main one, whose id
    /// is its address.
    fn of<'a>(inner: &'a mut Inner, subject: &str) -> &'a mut Self {
        let address = inner.addresses.get(subject).cloned().unwrap_or_default();
        let fake = inner.calendars.entry(subject.to_owned()).or_default();
        if fake.calendars.is_empty() {
            let main = (address.clone(), address.clone(), "owner".to_owned());
            fake.calendars.push(main);
            fake.address = address;
        }
        fake
    }

    /// The id of `calendar`, a path's, which may be `primary`.
    fn id(&self, calendar: &str) -> Option<String> {
        let calendar = match calendar {
            "primary" => &self.address,
            calendar => calendar,
        };
        let found = self.calendars.iter().find(|(id, ..)| id == calendar);
        found.map(|(id, ..)| id.clone())
    }

    /// The calendars' zone.
    fn zone(&self) -> &str {
        self.zone.as_deref().unwrap_or("UTC")
    }

    /// Calendar `id`, as the list of calendars has it.
    fn entry(&self, id: &str) -> Option<Value> {
        let found = self.calendars.iter().find(|(found, ..)| found == id);
        found.map(|(id, name, role)| {
            json!({
                "kind": "calendar#calendarListEntry",
                "id": id,
                "summary": name,
                "primary": *id == self.address,
                "accessRole": role,
                "timeZone": self.zone(),
            })
        })
    }

    /// Whether the account may change `calendar`'s events.
    fn writable(&self, calendar: &str) -> bool {
        let found = self.calendars.iter().find(|(id, ..)| id == calendar);
        found.is_some_and(|(.., role)| role == "owner" || role == "writer")
    }

    /// `event`, as an insert keeps it: with an id, an organizer, the
    /// account unless it names another, and its attendees marked.
    fn inserted(&self, mut event: Value) -> Value {
        if event["id"].is_null() {
            event["id"] = json!(new_id());
        }
        event["status"] = json!("confirmed");
        if event["organizer"].is_null() {
            event["organizer"] = json!({ "email": self.address });
        }
        mark(&self.address, &mut event);
        event
    }
}

/// Marks who of `event`'s organizer and attendees is the account, at
/// `address`, and gives each attendee an answer.
fn mark(address: &str, event: &mut Value) {
    let is_own = |person: &Value| {
        let email = person["email"].as_str().unwrap_or_default();
        email.eq_ignore_ascii_case(address)
    };
    if is_own(&event["organizer"]) {
        event["organizer"]["self"] = json!(true);
    }
    let attendees = event.get_mut("attendees").and_then(Value::as_array_mut);
    let Some(attendees) = attendees else {
        return;
    };
    for attendee in attendees {
        if is_own(attendee) {
            attendee["self"] = json!(true);
        }
        if attendee["responseStatus"].is_null() {
            attendee["responseStatus"] = json!("needsAction");
        }
    }
}

pub(super) fn routes() -> Router<Arc<Fake>> {
    let events = "/google/calendar/v3/calendars/{calendar}/events";
    Router::new()
        .route(
            "/google/calendar/v3/users/{user}/calendarList",
            get(calendar_list),
        )
        .route(
            "/google/calendar/v3/users/{user}/calendarList/{calendar}",
            get(calendar_entry),
        )
        .route(events, get(list).post(insert))
        .route(
            &format!("{events}/{{id}}"),
            get(event).patch(patch).delete(delete),
        )
}

/// The calendars of the account that `headers` bear a token for, with one
/// of `scopes`, which `call` needs.
fn calendars<T>(
    fake: &Fake,
    headers: &HeaderMap,
    call: String,
    scopes: &[&str],
    f: impl FnOnce(&mut FakeCalendar) -> Result<T, Response>,
) -> Result<T, Response> {
    let subject = bearer(fake, headers, call, scopes)?;
    let mut inner = fake.inner.lock().unwrap();
    f(FakeCalendar::of(&mut inner, &subject))
}

fn not_found() -> Response {
    api_error(StatusCode::NOT_FOUND, "notFound", "Not Found")
}

/// `calendarList.list`.
async fn calendar_list(
    State(fake): State<Arc<Fake>>,
    Path(_user): Path<String>,
    headers: HeaderMap,
) -> Response {
    let call = "GET calendarList".to_owned();
    let items = calendars(&fake, &headers, call, LIST, |fake| {
        let items = fake.calendars.iter().map(|(id, ..)| fake.entry(id));
        Ok(items.flatten().collect::<Vec<_>>())
    });
    match items {
        Ok(items) =>
            Json(json!({ "kind": "calendar#calendarList", "items": items }))
                .into_response(),
        Err(response) => response,
    }
}

/// `calendarList.get`.
async fn calendar_entry(
    State(fake): State<Arc<Fake>>,
    Path((_user, calendar)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let call = format!("GET calendarList/{calendar}");
    let entry = calendars(&fake, &headers, call, LIST, |fake| {
        let id = fake.id(&calendar).ok_or_else(not_found)?;
        fake.entry(&id).ok_or_else(not_found)
    });
    match entry {
        Ok(entry) => Json(entry).into_response(),
        Err(response) => response,
    }
}

/// `events.list`: with `singleEvents`, each occurrence of a repeating event
/// as an event, and with `orderBy=startTime`, in start order.
async fn list(
    State(fake): State<Arc<Fake>>,
    Path(calendar): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let pairs = pairs(query.as_deref());
    let param = |name: &str| {
        pairs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    let time = |name: &str| param(name).map(|t| t.parse::<Timestamp>());
    let (from, to) = match (time("timeMin"), time("timeMax")) {
        (Some(Ok(from)), Some(Ok(to))) => (from, to),
        _ =>
            return api_error(
                StatusCode::BAD_REQUEST,
                "badRequest",
                "Bad Request",
            ),
    };
    let single = param("singleEvents").as_deref() == Some("true");
    if param("orderBy").as_deref() == Some("startTime") && !single {
        let why =
            "The requested ordering is not available for the particular query.";
        return api_error(StatusCode::BAD_REQUEST, "badRequest", why);
    }
    let q = param("q").map(|q| q.to_lowercase());
    let max = param("maxResults")
        .and_then(|max| max.parse().ok())
        .unwrap_or(250);
    let call = format!("GET calendars/{calendar}/events");
    let items = calendars(&fake, &headers, call, READ, |fake| {
        let id = fake.id(&calendar).ok_or_else(not_found)?;
        let stored = fake.events.get(&id).cloned().unwrap_or_default();
        let mut items = stored
            .into_iter()
            .flat_map(|event| match single {
                true => occurrences(&event),
                false => vec![event],
            })
            .filter(|event| {
                let (start, end) = span(event);
                end > from && start < to
            })
            .filter(|event| {
                let Some(q) = &q else { return true };
                let text = [
                    &event["summary"],
                    &event["description"],
                    &event["location"],
                ];
                text.iter().any(|t| {
                    t.as_str().is_some_and(|t| t.to_lowercase().contains(q))
                })
            })
            .collect::<Vec<_>>();
        items.sort_by_key(|event| span(event).0);
        items.truncate(max);
        Ok((items, fake.zone().to_owned()))
    });
    match items {
        Ok((items, zone)) => Json(json!({
            "kind": "calendar#events",
            "timeZone": zone,
            "items": items,
        }))
        .into_response(),
        Err(response) => response,
    }
}

/// `events.get`, of an event or one of its occurrences.
async fn event(
    State(fake): State<Arc<Fake>>,
    Path((calendar, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let call = format!("GET calendars/{calendar}/events/{id}");
    let found = calendars(&fake, &headers, call, READ, |fake| {
        let calendar = fake.id(&calendar).ok_or_else(not_found)?;
        let events = fake.events.get(&calendar).into_iter().flatten();
        let all = events.flat_map(|event| {
            std::iter::once(event.clone()).chain(occurrences(event))
        });
        let mut all = all;
        all.find(|event| event["id"] == id.as_str())
            .ok_or_else(not_found)
    });
    match found {
        Ok(event) => Json(event).into_response(),
        Err(response) => response,
    }
}

/// `events.insert`.
async fn insert(
    State(fake): State<Arc<Fake>>,
    Path(calendar): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let updates = send_updates(query.as_deref());
    let call = format!("POST calendars/{calendar}/events");
    let inserted = calendars(&fake, &headers, call, WRITE, |fake| {
        let calendar = writable(fake, &calendar)?;
        if body["start"].is_null() || body["end"].is_null() {
            let why = "Missing time.";
            return Err(api_error(StatusCode::BAD_REQUEST, "required", why));
        }
        check_series(&body)?;
        let event = fake.inserted(body);
        let id = event["id"].as_str().unwrap_or_default().to_owned();
        fake.notified.push((id, updates));
        fake.events.entry(calendar).or_default().push(event.clone());
        Ok(event)
    });
    match inserted {
        Ok(event) => Json(event).into_response(),
        Err(response) => response,
    }
}

/// `events.patch`: each field given replaces the event's, a list whole. A
/// guest's patch changes the account's own copy, as Google's did on live
/// accounts, but not the guests' permissions, which only the organizer may.
async fn patch(
    State(fake): State<Arc<Fake>>,
    Path((calendar, id)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let updates = send_updates(query.as_deref());
    let call = format!("PATCH calendars/{calendar}/events/{id}");
    let patched = calendars(&fake, &headers, call, WRITE, |fake| {
        let calendar = writable(fake, &calendar)?;
        let address = fake.address.clone();
        let events = fake.events.entry(calendar).or_default();
        let event = events
            .iter_mut()
            .find(|e| e["id"] == id.as_str())
            .ok_or_else(not_found)?;
        let organizer =
            event["organizer"]["email"].as_str() == Some(address.as_str());
        let permissions = [
            "guestsCanInviteOthers",
            "guestsCanModify",
            "guestsCanSeeOtherGuests",
        ];
        let permits = permissions.iter().any(|field| body.get(field).is_some());
        if !organizer && permits {
            let why = "Shared properties can only be changed by the \
                       organizer of the event.";
            return Err(api_error(
                StatusCode::FORBIDDEN,
                "forbiddenForNonOrganizer",
                why,
            ));
        }
        let mut patched = event.clone();
        if let (Some(patched), Some(body)) =
            (patched.as_object_mut(), body.as_object())
        {
            patched.extend(body.clone());
        }
        if body.get("recurrence").is_some() {
            check_series(&patched)?;
        }
        *event = patched;
        mark(&address, event);
        let event = event.clone();
        fake.notified.push((id.clone(), updates));
        Ok(event)
    });
    match patched {
        Ok(event) => Json(event).into_response(),
        Err(response) => response,
    }
}

/// `events.delete`.
async fn delete(
    State(fake): State<Arc<Fake>>,
    Path((calendar, id)): Path<(String, String)>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let updates = send_updates(query.as_deref());
    let call = format!("DELETE calendars/{calendar}/events/{id}");
    let deleted = calendars(&fake, &headers, call, WRITE, |fake| {
        let calendar = writable(fake, &calendar)?;
        let events = fake.events.entry(calendar).or_default();
        let at = events
            .iter()
            .position(|e| e["id"] == id.as_str())
            .ok_or_else(not_found)?;
        events.remove(at);
        fake.notified.push((id.clone(), updates));
        Ok(())
    });
    match deleted {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(response) => response,
    }
}

/// Refuses `event`, a write's, if it repeats by a rule the fake can't read,
/// or at a time with no zone.
fn check_series(event: &Value) -> Result<(), Response> {
    if event["recurrence"].is_null() {
        return Ok(());
    }
    let timed = event["start"]["date"].is_null();
    if timed && event["start"]["timeZone"].is_null() {
        let why = "Missing time zone definition for start time.";
        return Err(api_error(StatusCode::BAD_REQUEST, "required", why));
    }
    if Rule::of(event).is_none() {
        let why = "Invalid recurrence rule.";
        return Err(api_error(StatusCode::BAD_REQUEST, "invalid", why));
    }
    Ok(())
}

/// The id of `calendar`, a path's, if the account may change its events.
fn writable(fake: &FakeCalendar, calendar: &str) -> Result<String, Response> {
    let calendar = fake.id(calendar).ok_or_else(not_found)?;
    if !fake.writable(&calendar) {
        let why = "You need to have writer access to this calendar.";
        return Err(api_error(
            StatusCode::FORBIDDEN,
            "requiredAccessLevel",
            why,
        ));
    }
    Ok(calendar)
}

/// A write's `sendUpdates`, `""` if none.
fn send_updates(query: Option<&str>) -> String {
    let pairs = pairs(query);
    let updates = pairs.into_iter().find(|(k, _)| k == "sendUpdates");
    updates.map(|(_, v)| v).unwrap_or_default()
}

/// When `event` starts and ends, an all-day one's in UTC.
fn span(event: &Value) -> (Timestamp, Timestamp) {
    let at = |when: &Value| {
        if let Some(date) = when["date"].as_str() {
            let date = date.parse::<Date>().unwrap();
            return date.to_zoned(TimeZone::UTC).unwrap().timestamp();
        }
        let at = when["dateTime"].as_str().unwrap_or_default();
        Moment::parse(at).unwrap().at
    };
    (at(&event["start"]), at(&event["end"]))
}

/// `event`'s occurrences, each with an id of its own, if it repeats, none
/// if by a rule the fake can't read; else `event` itself.
fn occurrences(event: &Value) -> Vec<Value> {
    if event["recurrence"].is_null() {
        return vec![event.clone()];
    }
    let Some(rule) = Rule::of(event) else {
        return Vec::new();
    };
    let (start, end) = (&event["start"], &event["end"]);
    let series = event["id"].as_str().unwrap_or_default();
    let occurrence = |start: Value, end: Value, suffix: String| {
        let mut occurrence = event.clone();
        let object = occurrence.as_object_mut().unwrap();
        object.remove("recurrence");
        let id = format!("{series}_{suffix}");
        object.insert("id".to_owned(), json!(id));
        object.insert("recurringEventId".to_owned(), json!(series));
        object.insert("start".to_owned(), start);
        object.insert("end".to_owned(), end);
        occurrence
    };

    // Each day the rule falls on, at the first's time in its zone.
    let occurrences = match start["date"].as_str() {
        Some(first) => {
            let first = first.parse::<Date>().unwrap();
            let last = end["date"].as_str().unwrap().parse::<Date>().unwrap();
            let length = first.until(last).unwrap();
            let until = |day: &Date| match rule.until {
                Some(Until::Day(until)) => *day <= until,
                _ => true,
            };
            let days = rule.days(first).into_iter().take_while(until);
            let days = days.map(|day| {
                let end = day.checked_add(length).unwrap();
                let suffix = day.strftime("%Y%m%d").to_string();
                let (start, end) = (day.to_string(), end.to_string());
                let (start, end) =
                    (json!({ "date": start }), json!({ "date": end }));
                occurrence(start, end, suffix)
            });
            days.collect::<Vec<_>>()
        }
        None => {
            let first = zoned(start);
            let length = zoned(end).duration_since(&first);
            let zone = first.time_zone();
            let at = |day: Date| {
                let at = day.to_datetime(first.time());
                at.to_zoned(zone.clone()).unwrap()
            };
            let until = |at: &Zoned| match rule.until {
                Some(Until::At(until)) => at.timestamp() <= until,
                _ => true,
            };
            let starts = rule.days(first.date()).into_iter().map(at);
            let starts = starts.take_while(until);
            let starts = starts.map(|at| {
                let over = at.checked_add(length).unwrap();
                let suffix =
                    at.timestamp().strftime("%Y%m%dT%H%M%SZ").to_string();
                occurrence(when(start, &at), when(end, &over), suffix)
            });
            starts.collect::<Vec<_>>()
        }
    };
    // COUNT counts those an EXDATE takes out.
    let count = rule.count.unwrap_or(usize::MAX);
    let occurrences = occurrences.into_iter().take(count);
    let kept = |occurrence: &Value| {
        let start = &occurrence["start"];
        let start = match start["date"].as_str() {
            Some(day) => Until::Day(day.parse().unwrap()),
            None => Until::At(zoned(start).timestamp()),
        };
        !rule.except.contains(&start)
    };
    occurrences.filter(kept).collect()
}

/// `when`, a start or an end with a `dateTime`, in the zone it names, or
/// else at its offset.
fn zoned(when: &Value) -> Zoned {
    let at = Moment::parse(when["dateTime"].as_str().unwrap()).unwrap();
    let zone = match when["timeZone"].as_str() {
        Some(zone) => TimeZone::get(zone).unwrap(),
        None => at.offset.to_time_zone(),
    };
    at.at.to_zoned(zone)
}

/// `when`, a series' start or end, moved to `at`, in its own zone.
fn when(when: &Value, at: &Zoned) -> Value {
    let moment = Moment {
        at: at.timestamp(),
        offset: at.offset(),
    };
    let mut moved = when.clone();
    moved["dateTime"] = json!(moment.to_string());
    moved
}

impl Rule {
    /// The rule of `event`, if it has one the fake reads, whose UNTIL is a
    /// date for an all-day event and a time in UTC for any other, as RFC
    /// 5545 asks: one RRULE, and any EXDATEs.
    fn of(event: &Value) -> Option<Self> {
        let lines = event["recurrence"].as_array()?;
        let lines = lines
            .iter()
            .map(Value::as_str)
            .collect::<Option<Vec<_>>>()?;
        let (rules, exdates) = lines
            .into_iter()
            .partition::<Vec<_>, _>(|line| line.starts_with("RRULE:"));
        let [rule] = &rules[..] else { return None };
        let rule = rule.strip_prefix("RRULE:")?;
        let all_day = event["start"]["date"].is_string();
        let mut freq = None;
        let mut parsed = Self {
            freq: Freq::Daily,
            interval: 1,
            by_day: Vec::new(),
            until: None,
            count: None,
            except: Vec::new(),
        };
        for line in exdates {
            parsed.except.extend(exdate(line)?);
        }
        for part in rule.split(';') {
            let (name, value) = part.split_once('=')?;
            match name {
                "FREQ" =>
                    freq = Some(match value {
                        "DAILY" => Freq::Daily,
                        "WEEKLY" => Freq::Weekly,
                        "MONTHLY" => Freq::Monthly,
                        "YEARLY" => Freq::Yearly,
                        _ => return None,
                    }),
                "INTERVAL" => parsed.interval = value.parse().ok()?,
                "BYDAY" => {
                    let days = value.split(',').map(by_day);
                    parsed.by_day = days.collect::<Option<_>>()?;
                }
                "UNTIL" if all_day => {
                    let day = Date::strptime("%Y%m%d", value).ok()?;
                    parsed.until = Some(Until::Day(day));
                }
                "UNTIL" => {
                    let at = civil::DateTime::strptime("%Y%m%dT%H%M%SZ", value);
                    let at = at.ok()?.to_zoned(TimeZone::UTC).ok()?;
                    parsed.until = Some(Until::At(at.timestamp()));
                }
                "COUNT" => parsed.count = Some(value.parse().ok()?),
                // The default, which the fake's weeks start on.
                "WKST" if value == "MO" => {}
                _ => return None,
            }
        }
        parsed.freq = freq?;
        // BYDAY's days are a week's, or one a month's.
        let by_day = match (parsed.freq, &parsed.by_day[..]) {
            (_, []) => true,
            (Freq::Weekly, days) => days.iter().all(|(nth, _)| *nth == 0),
            (Freq::Monthly, [(nth, _)]) => *nth != 0,
            _ => false,
        };
        let bounded = parsed.until.is_some() && parsed.count.is_some();
        (parsed.interval > 0 && by_day && !bounded).then_some(parsed)
    }

    /// The days it falls on, from `first`, the series' first, in order,
    /// over the first [`PERIODS`] of its periods.
    fn days(&self, first: Date) -> Vec<Date> {
        let weekdays = self.by_day.iter().map(|(_, day)| *day);
        let mut weekdays = weekdays.collect::<Vec<_>>();
        if weekdays.is_empty() {
            weekdays.push(first.weekday());
        }
        weekdays.sort_by_key(|day| day.to_monday_zero_offset());
        let monday = first.weekday().since(Weekday::Monday);
        let monday = first.checked_sub(monday.days()).unwrap();
        let (first_of_month, first_of_year) =
            (first.first_of_month(), first.first_of_year());
        let mut days = Vec::new();
        for period in 0..PERIODS {
            // The period's first day, until one is past the last date.
            let Some(n) = period.checked_mul(self.interval) else {
                break;
            };
            let (from, span) = match self.freq {
                Freq::Daily => (first, Span::new().try_days(n)),
                Freq::Weekly => (monday, Span::new().try_weeks(n)),
                Freq::Monthly => (first_of_month, Span::new().try_months(n)),
                Freq::Yearly => (first_of_year, Span::new().try_years(n)),
            };
            let start = span.and_then(|span| from.checked_add(span));
            let Ok(start) = start else { break };

            let found = match (self.freq, &self.by_day[..]) {
                (Freq::Daily, _) => vec![Ok(start)],
                (Freq::Weekly, _) => {
                    let days =
                        weekdays.iter().map(|day| day.since(Weekday::Monday));
                    days.map(|day| start.checked_add(day.days())).collect()
                }
                (Freq::Monthly, []) =>
                    vec![start.with().day(first.day()).build()],
                (Freq::Monthly, by_day) => {
                    let nth =
                        |&(nth, day)| start.nth_weekday_of_month(nth, day);
                    by_day.iter().map(nth).collect()
                }
                (Freq::Yearly, _) => {
                    let day =
                        start.with().month(first.month()).day(first.day());
                    vec![day.build()]
                }
            };
            // A day a month or a year lacks is skipped.
            let found = found.into_iter().filter_map(Result::ok);
            days.extend(found.filter(|day| *day >= first));
        }
        days
    }
}

/// The days or moments of `line`, an EXDATE: in UTC, in a TZID's zone, or
/// days.
fn exdate(line: &str) -> Option<Vec<Until>> {
    let (name, values) = line.split_once(':')?;
    let values = values.split(',');
    let (zone, format) = match name {
        "EXDATE" => (TimeZone::UTC, "%Y%m%dT%H%M%SZ"),
        "EXDATE;VALUE=DATE" => {
            let days = values.map(|day| Date::strptime("%Y%m%d", day).ok());
            return days.map(|day| day.map(Until::Day)).collect();
        }
        name => {
            let zone = TimeZone::get(name.strip_prefix("EXDATE;TZID=")?);
            (zone.ok()?, "%Y%m%dT%H%M%S")
        }
    };
    let at = |value| {
        let at = civil::DateTime::strptime(format, value).ok()?;
        Some(Until::At(at.to_zoned(zone.clone()).ok()?.timestamp()))
    };
    values.map(at).collect()
}

/// One of BYDAY's days, such as `MO`, `1MO` or `-1FR`.
fn by_day(text: &str) -> Option<(i8, Weekday)> {
    let (nth, day) = text.split_at_checked(text.len().checked_sub(2)?)?;
    let nth = match nth {
        "" => 0,
        nth => nth.parse().ok()?,
    };
    let day = match day {
        "MO" => Weekday::Monday,
        "TU" => Weekday::Tuesday,
        "WE" => Weekday::Wednesday,
        "TH" => Weekday::Thursday,
        "FR" => Weekday::Friday,
        "SA" => Weekday::Saturday,
        "SU" => Weekday::Sunday,
        _ => return None,
    };
    Some((nth, day))
}
