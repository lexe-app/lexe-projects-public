//! The fake's Calendar: in-memory calendars for each account, which a list
//! of calendars and of events, and an event's insert, get, patch and
//! delete reach as `lexebot` calls them, after the reference pages that
//! `connections::google::calendar` lists. A repeating event repeats by a
//! daily or weekly `RRULE` with a `COUNT`; its occurrences are read only.

use axum::extract::{Path, RawQuery};
use jiff::{Timestamp, ToSpan, civil::Date, tz::TimeZone};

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
        let items = fake.calendars.iter().map(|(id, name, role)| {
            json!({
                "kind": "calendar#calendarListEntry",
                "id": id,
                "summary": name,
                "primary": *id == fake.address,
                "accessRole": role,
            })
        });
        Ok(items.collect::<Vec<_>>())
    });
    match items {
        Ok(items) =>
            Json(json!({ "kind": "calendar#calendarList", "items": items }))
                .into_response(),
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
        Ok(items)
    });
    match items {
        Ok(items) => Json(json!({ "kind": "calendar#events", "items": items }))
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

/// `events.patch`: each field given replaces the event's, a list whole.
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
        let shared = ["summary", "start", "end", "location", "description"];
        if !organizer && shared.iter().any(|field| body.get(field).is_some()) {
            let why = "Shared properties can only be changed by the \
                       organizer of the event.";
            return Err(api_error(
                StatusCode::FORBIDDEN,
                "forbiddenForNonOrganizer",
                why,
            ));
        }
        if let (Some(event), Some(body)) =
            (event.as_object_mut(), body.as_object())
        {
            event.extend(body.clone());
        }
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

/// `event`'s occurrences, each with an id of its own, if it repeats; else
/// `event` itself.
fn occurrences(event: &Value) -> Vec<Value> {
    let rule = event["recurrence"].as_array().and_then(|rules| {
        rules
            .iter()
            .find_map(|rule| rule.as_str()?.strip_prefix("RRULE:"))
    });
    let Some(rule) = rule else {
        return vec![event.clone()];
    };
    let part = |name: &str| {
        rule.split(';')
            .find_map(|part| part.strip_prefix(&format!("{name}=")))
    };
    let every = match part("FREQ") {
        Some("DAILY") => 1,
        Some("WEEKLY") => 7,
        _ => panic!("The fake repeats daily or weekly: {rule}"),
    };
    let count = part("COUNT").and_then(|count| count.parse::<i64>().ok());
    let count = count.expect("The fake repeats a COUNT of times");
    let id = event["id"].as_str().unwrap_or_default();
    (0..count)
        .map(|n| {
            let shift = every * n;
            let mut occurrence = event.clone();
            let object = occurrence.as_object_mut().unwrap();
            object.remove("recurrence");
            let start = shifted(&event["start"], shift);
            let suffix = match start["date"].as_str() {
                Some(date) => date.replace('-', ""),
                None => {
                    let at = Moment::parse(start["dateTime"].as_str().unwrap())
                        .unwrap();
                    at.at.strftime("%Y%m%dT%H%M%SZ").to_string()
                }
            };
            object.insert("id".to_owned(), json!(format!("{id}_{suffix}")));
            object.insert("recurringEventId".to_owned(), json!(id));
            object.insert("end".to_owned(), shifted(&event["end"], shift));
            object.insert("start".to_owned(), start);
            occurrence
        })
        .collect()
}

/// `when`, a start or an end, `days` later.
fn shifted(when: &Value, days: i64) -> Value {
    if let Some(date) = when["date"].as_str() {
        let date = date.parse::<Date>().unwrap();
        let date = date.checked_add(days.days()).unwrap();
        return json!({ "date": date.to_string() });
    }
    let at = Moment::parse(when["dateTime"].as_str().unwrap()).unwrap();
    let moved = Moment {
        at: at.at.checked_add((days * 24).hours()).unwrap(),
        offset: at.offset,
    };
    json!({ "dateTime": moved.to_string() })
}
