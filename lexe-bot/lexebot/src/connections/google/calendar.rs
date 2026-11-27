//! Google Calendar as a [`Calendar`], over Calendar v3. The endpoints it
//! calls, with their reference pages:
//!
//! - `GET /calendar/v3/users/me/calendarList`: <https://developers.google.com/workspace/calendar/api/v3/reference/calendarList/list>
//!   <https://developers.google.com/workspace/calendar/api/v3/reference/calendarList>
//! - `GET /calendar/v3/calendars/{calendar}/events`, with `singleEvents` and
//!   `orderBy=startTime`, which expand a repeating event into its
//!   occurrences, in start order:
//!   <https://developers.google.com/workspace/calendar/api/v3/reference/events/list>
//! - `GET /calendar/v3/calendars/{calendar}/events/{id}`: <https://developers.google.com/workspace/calendar/api/v3/reference/events/get>
//! - `POST /calendar/v3/calendars/{calendar}/events`: <https://developers.google.com/workspace/calendar/api/v3/reference/events/insert>
//! - `PATCH /calendar/v3/calendars/{calendar}/events/{id}`, which replaces
//!   a list it is given whole:
//!   <https://developers.google.com/workspace/calendar/api/v3/reference/events/patch>
//! - `DELETE /calendar/v3/calendars/{calendar}/events/{id}`: <https://developers.google.com/workspace/calendar/api/v3/reference/events/delete>
//!
//! Each answers or takes an Event:
//! <https://developers.google.com/workspace/calendar/api/v3/reference/events>
//! A write's `sendUpdates` is `all` when it tells the attendees, else
//! `none`.

use std::sync::Arc;

use async_trait::async_trait;
use jiff::{ToSpan, civil::Date};
use lexe_bot_core::log::{Connection, Grant};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::api::GoogleApis;
use crate::connections::{
    ApiError, ConnectionSource, Moment, Wrote,
    api::Api,
    calendar::{
        Attendee, Calendar, CalendarInfo, Event, EventChange, EventQuery,
        EventTime, NewEvent, Organizer, Response,
    },
    mail::Address,
};

/// A connection's Google Calendar.
pub struct GoogleCalendar {
    api: Api<GoogleApis>,
}

/// A page of a list.
#[derive(Deserialize)]
struct Page<T> {
    #[serde(default = "Vec::new")]
    items: Vec<T>,
}

/// A calendar in the account's list.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListEntry {
    id: String,
    #[serde(default)]
    summary: String,
    /// The name the account gave it.
    summary_override: Option<String>,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    access_role: String,
}

/// An event, as Google has it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleEvent {
    id: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    start: When,
    #[serde(default)]
    end: When,
    location: Option<String>,
    description: Option<String>,
    organizer: Option<Person>,
    #[serde(default)]
    attendees: Vec<GoogleAttendee>,
    /// The repeating event's, for one of its occurrences.
    recurring_event_id: Option<String>,
}

/// A start or an end: a date, for an all-day event, whose end is the day
/// after its last; else a date and time.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct When {
    date: Option<String>,
    date_time: Option<String>,
}

#[derive(Deserialize)]
struct Person {
    email: Option<String>,
    #[serde(default, rename = "self")]
    own: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleAttendee {
    #[serde(default)]
    email: String,
    display_name: Option<String>,
    #[serde(default, rename = "self")]
    own: bool,
    response_status: Option<String>,
}

impl GoogleCalendar {
    /// The most calendars it lists.
    const MAX_CALENDARS: &str = "250";

    /// `connection`'s Google Calendar.
    pub fn new(
        source: Arc<dyn ConnectionSource>,
        connection: Connection,
        http: reqwest::Client,
    ) -> Result<Self, ApiError> {
        let api = Api::new(source, connection, Grant::Calendar, http)?;
        Ok(Self { api })
    }

    /// Event `id`, as Google has it, all of it: for a change of its lists,
    /// which keeps what this doesn't know of them.
    async fn raw(
        &self,
        calendar: Option<&str>,
        id: &str,
    ) -> Result<Value, ApiError> {
        self.api.get(&helpers::path(calendar, &[id]), &[]).await
    }

    /// The attendees `change` leaves the event with, which has `current`,
    /// if it changes them.
    fn attendees(
        &self,
        current: &[Value],
        change: &EventChange,
    ) -> Result<Option<Vec<Value>>, ApiError> {
        let account = self.api.address();
        let email = |attendee: &Value| {
            attendee["email"].as_str().unwrap_or_default().to_owned()
        };
        let is_own = |attendee: &Value| {
            attendee["self"].as_bool() == Some(true)
                || email(attendee).eq_ignore_ascii_case(account)
        };
        let mut attendees = match &change.attendees {
            None if change.response.is_none() => return Ok(None),
            None => current.to_vec(),
            // The account, if invited, then everyone named, each as Google
            // knows them if it does.
            Some(named) => {
                let own = current.iter().filter(|a| is_own(a)).cloned();
                let named = named
                    .iter()
                    .filter(|a| !a.address().eq_ignore_ascii_case(account))
                    .map(|address| {
                        let known = current.iter().find(|attendee| {
                            email(attendee)
                                .eq_ignore_ascii_case(address.address())
                        });
                        known
                            .cloned()
                            .unwrap_or_else(|| helpers::attendee(address))
                    });
                own.chain(named).collect()
            }
        };
        if let Some(response) = change.response {
            let not_invited = "The account isn't invited to this event, so \
                               it has no answer to give";
            let own = attendees.iter_mut().find(|a| is_own(a));
            let own = own.ok_or(ApiError::Refused(not_invited.to_owned()))?;
            own["responseStatus"] = json!(helpers::response_status(response));
        }
        Ok(Some(attendees))
    }
}

#[async_trait]
impl Calendar for GoogleCalendar {
    async fn calendars(&self) -> Result<Vec<CalendarInfo>, ApiError> {
        let path = ["calendar", "v3", "users", "me", "calendarList"];
        let query = [("maxResults", Self::MAX_CALENDARS)];
        let page = self.api.get::<Page<ListEntry>>(&path, &query).await?;
        let calendars = page.items.into_iter().map(|entry| CalendarInfo {
            id: entry.id,
            name: entry.summary_override.unwrap_or(entry.summary),
            primary: entry.primary,
            writable: matches!(entry.access_role.as_str(), "writer" | "owner"),
        });
        Ok(calendars.collect())
    }

    async fn events(&self, query: &EventQuery) -> Result<Vec<Event>, ApiError> {
        let (from, to) = (query.from.to_string(), query.to.to_string());
        let max = query.limit.to_string();
        let mut params = vec![
            ("timeMin", from.as_str()),
            ("timeMax", to.as_str()),
            ("singleEvents", "true"),
            ("orderBy", "startTime"),
            ("maxResults", max.as_str()),
        ];
        if let Some(text) = &query.text {
            params.push(("q", text.as_str()));
        }
        let path = helpers::path(query.calendar.as_deref(), &[]);
        let page = self.api.get::<Page<GoogleEvent>>(&path, &params).await?;
        page.items.into_iter().map(helpers::event).collect()
    }

    async fn event(
        &self,
        calendar: Option<&str>,
        id: &str,
    ) -> Result<Event, ApiError> {
        let path = helpers::path(calendar, &[id]);
        helpers::event(self.api.get(&path, &[]).await?)
    }

    async fn create(
        &self,
        calendar: Option<&str>,
        event: &NewEvent,
        notify: bool,
    ) -> Result<Wrote<Event>, ApiError> {
        let mut body = json!({
            "summary": event.title,
            "start": helpers::when(&event.start, false),
            "end": helpers::when(&event.end, true),
        });
        if let Some(location) = &event.location {
            body["location"] = json!(location);
        }
        if let Some(description) = &event.description {
            body["description"] = json!(description);
        }
        if !event.attendees.is_empty() {
            let attendees = event.attendees.iter().map(helpers::attendee);
            body["attendees"] = Value::Array(attendees.collect());
        }
        let path = helpers::path(calendar, &[]);
        let query = [helpers::send_updates(notify)];
        let created = self.api.write(Method::POST, &path, &query, &body);
        Ok(helpers::written(created.await?))
    }

    async fn update(
        &self,
        calendar: Option<&str>,
        id: &str,
        change: &EventChange,
        notify: bool,
    ) -> Result<Wrote<Event>, ApiError> {
        let mut body = Map::new();
        if let Some(title) = &change.title {
            body.insert("summary".to_owned(), json!(title));
        }
        if let Some(start) = &change.start {
            body.insert("start".to_owned(), helpers::when(start, false));
        }
        if let Some(end) = &change.end {
            body.insert("end".to_owned(), helpers::when(end, true));
        }
        if let Some(location) = &change.location {
            body.insert("location".to_owned(), json!(location));
        }
        if let Some(description) = &change.description {
            body.insert("description".to_owned(), json!(description));
        }
        if change.attendees.is_some() || change.response.is_some() {
            let current = self.raw(calendar, id).await?;
            let current = current["attendees"].as_array().cloned();
            let attendees =
                self.attendees(&current.unwrap_or_default(), change)?;
            if let Some(attendees) = attendees {
                body.insert("attendees".to_owned(), Value::Array(attendees));
            }
        }
        let path = helpers::path(calendar, &[id]);
        let query = [helpers::send_updates(notify)];
        let body = Value::Object(body);
        let changed = self.api.write(Method::PATCH, &path, &query, &body);
        Ok(helpers::written(changed.await?))
    }

    async fn delete(
        &self,
        calendar: Option<&str>,
        id: &str,
        notify: bool,
    ) -> Result<Wrote<()>, ApiError> {
        let path = helpers::path(calendar, &[id]);
        let query = [helpers::send_updates(notify)];
        self.api.act(Method::DELETE, &path, &query, None).await
    }
}

mod helpers {
    use super::*;

    /// The events of `calendar`, the account's main one if `None`, then
    /// `rest`.
    pub(super) fn path<'a>(
        calendar: Option<&'a str>,
        rest: &[&'a str],
    ) -> Vec<&'a str> {
        let calendar = calendar.unwrap_or("primary");
        let events = ["calendar", "v3", "calendars", calendar, "events"];
        events.into_iter().chain(rest.iter().copied()).collect()
    }

    /// Whom a write tells.
    pub(super) fn send_updates(notify: bool) -> (&'static str, &'static str) {
        ("sendUpdates", if notify { "all" } else { "none" })
    }

    /// `event`, in the tools' terms.
    pub(super) fn event(event: GoogleEvent) -> Result<Event, ApiError> {
        let attendees = event.attendees.into_iter().map(|attendee| Attendee {
            address: attendee.email,
            name: attendee.display_name,
            response: response(attendee.response_status.as_deref()),
            own: attendee.own,
        });
        Ok(Event {
            id: event.id,
            title: event.summary,
            start: time(&event.start, false)?,
            end: time(&event.end, true)?,
            location: event.location,
            description: event.description,
            organizer: event.organizer.and_then(|person| {
                let address = person.email?;
                Some(Organizer {
                    address,
                    own: person.own,
                })
            }),
            attendees: attendees.collect(),
            recurring: event.recurring_event_id.is_some(),
        })
    }

    /// `wrote`, with the event Google answered read as the tools' own; an
    /// event this can't read is unread.
    pub(super) fn written(wrote: Wrote<GoogleEvent>) -> Wrote<Event> {
        match wrote.map(event) {
            Wrote::Done(Ok(event)) => Wrote::Done(event),
            // It happened, in an answer this can't read.
            Wrote::Done(Err(_)) | Wrote::Unread => Wrote::Unread,
            Wrote::Unanswered => Wrote::Unanswered,
        }
    }

    /// `when`, an event's start, or its end if `end`.
    fn time(when: &When, end: bool) -> Result<EventTime, ApiError> {
        let malformed = || {
            ApiError::Refused("Google's event has a malformed time".to_owned())
        };
        if let Some(date) = &when.date {
            let date = date.parse::<Date>().map_err(|_| malformed())?;
            // Google's all-day end is the day after the last.
            let date = match end {
                true => date.checked_sub(1.day()).map_err(|_| malformed())?,
                false => date,
            };
            return Ok(EventTime::Day(date));
        }
        let at = when.date_time.as_deref().ok_or_else(malformed)?;
        Ok(EventTime::At(Moment::parse(at).map_err(|_| malformed())?))
    }

    /// `time`, an event's start, or its end if `end`, as Google takes it.
    pub(super) fn when(time: &EventTime, end: bool) -> Value {
        match time {
            EventTime::Day(date) => {
                let date = match end {
                    true => date.checked_add(1.day()).unwrap_or(*date),
                    false => *date,
                };
                json!({ "date": date.to_string() })
            }
            EventTime::At(at) => json!({ "dateTime": at.to_string() }),
        }
    }

    /// `address`, as an attendee to add.
    pub(super) fn attendee(address: &Address) -> Value {
        let mut attendee = json!({ "email": address.address() });
        if let Some(name) = address.name() {
            attendee["displayName"] = json!(name);
        }
        attendee
    }

    fn response(status: Option<&str>) -> Response {
        match status {
            Some("accepted") => Response::Accepted,
            Some("declined") => Response::Declined,
            Some("tentative") => Response::Tentative,
            _ => Response::NeedsAction,
        }
    }

    pub(super) fn response_status(response: Response) -> &'static str {
        match response {
            Response::Accepted => "accepted",
            Response::Declined => "declined",
            Response::Tentative => "tentative",
            Response::NeedsAction => "needsAction",
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// An all-day event's end is its last day here, and the day after at
    /// Google.
    #[test]
    fn an_all_day_end_is_its_last_day() {
        let day = EventTime::Day(jiff::civil::date(2026, 11, 20));
        assert_eq!(helpers::when(&day, false), json!({ "date": "2026-11-20" }));
        assert_eq!(helpers::when(&day, true), json!({ "date": "2026-11-21" }));
        let event = serde_json::from_value::<GoogleEvent>(json!({
            "id": "e1",
            "start": { "date": "2026-11-20" },
            "end": { "date": "2026-11-21" },
        }))
        .unwrap();
        let event = helpers::event(event).unwrap();
        assert_eq!((event.start, event.end), (day, day));
        let at = Moment::parse("2026-11-20T09:00:00+01:00").unwrap();
        let timed = helpers::when(&EventTime::At(at), true);
        assert_eq!(timed, json!({ "dateTime": "2026-11-20T09:00:00+01:00" }));
    }
}
