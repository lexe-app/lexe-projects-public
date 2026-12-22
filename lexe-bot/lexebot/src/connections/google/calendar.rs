//! Google Calendar as a [`Calendar`], over Calendar v3. The endpoints it
//! calls, with their reference pages:
//!
//! - `GET /calendar/v3/users/me/calendarList`: <https://developers.google.com/workspace/calendar/api/v3/reference/calendarList/list>
//!   <https://developers.google.com/workspace/calendar/api/v3/reference/calendarList>
//! - `GET /calendar/v3/users/me/calendarList/{calendar}`, for a calendar's
//!   zone, which a list of events has, but not an event:
//!   <https://developers.google.com/workspace/calendar/api/v3/reference/calendarList/get>
//! - `GET /calendar/v3/calendars/{calendar}/events`, with `singleEvents` and
//!   `orderBy=startTime`, which expand a repeating event into its
//!   occurrences, in start order:
//!   <https://developers.google.com/workspace/calendar/api/v3/reference/events/list>
//! - `GET /calendar/v3/calendars/{calendar}/events/{id}`: <https://developers.google.com/workspace/calendar/api/v3/reference/events/get>
//! - `POST /calendar/v3/calendars/{calendar}/events`: <https://developers.google.com/workspace/calendar/api/v3/reference/events/insert>
//!   An event at a time is written with its zone, which a repeating one
//!   is expanded in; a repeating one is its first occurrence and its RRULE,
//!   with no DTSTART:
//!   <https://developers.google.com/workspace/calendar/api/guides/recurringevents>
//! - `PATCH /calendar/v3/calendars/{calendar}/events/{id}`, which replaces
//!   a list it is given whole:
//!   <https://developers.google.com/workspace/calendar/api/v3/reference/events/patch>
//! - `DELETE /calendar/v3/calendars/{calendar}/events/{id}`: <https://developers.google.com/workspace/calendar/api/v3/reference/events/delete>
//!
//! Each answers or takes an Event:
//! <https://developers.google.com/workspace/calendar/api/v3/reference/events>
//! An event's zone is its start's `timeZone`, else its calendar's. A
//! write's `sendUpdates` is `all` when it tells the attendees, else `none`.
//! But of what a guest does to an event that someone else organizes, only
//! their answer reaches anyone: any other change, or a delete, is of the
//! account's own copy and tells nobody, whatever its `sendUpdates`. A move
//! on live accounts showed it, of an event that let its guests modify it
//! (`guestsCanModify`), and Google's guide says it of every guest's change:
//! <https://developers.google.com/workspace/calendar/api/concepts/inviting-attendees-to-events>
//! So a guest's write that is to tell others is refused, unless it only
//! answers.
//!
//! A series moved keeps the days its rule falls on: its rule's lines name
//! times, which move with it (see `helpers::moved`).

use std::sync::Arc;

use async_trait::async_trait;
use jiff::{
    Timestamp, ToSpan, Zoned,
    civil::{self, Date, Weekday},
    tz::TimeZone,
};
use lexe_bot_core::log::{Connection, Grant};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::api::GoogleApis;
use crate::connections::{
    ApiError, ConnectionSource, Moment, Wrote,
    api::Api,
    calendar::{
        self, Attendee, Calendar, CalendarInfo, Event, EventChange, EventQuery,
        EventTime, NewEvent, Organizer, Pattern, Recurrence, Repeats, Response,
        SeriesEnd, Span, Zone,
    },
    mail::Address,
};

/// A connection's Google Calendar.
pub struct GoogleCalendar {
    api: Api<GoogleApis>,
}

/// A page of a list.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page<T> {
    #[serde(default = "Vec::new")]
    items: Vec<T>,
    /// A list of events': their calendar's zone.
    time_zone: Option<String>,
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
    time_zone: Option<String>,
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
    /// The series', for one of its occurrences.
    recurring_event_id: Option<String>,
    /// A series' rules.
    #[serde(default)]
    recurrence: Vec<String>,
}

/// A start or an end: a date, for an all-day event, whose end is the day
/// after its last; else a date and time, and the zone it is in, if Google
/// has one.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct When {
    date: Option<String>,
    date_time: Option<String>,
    time_zone: Option<String>,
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

    /// Event `id`, as Google has it, all of it: for a change of its lists
    /// or its rule, which keeps what this doesn't know of them.
    async fn raw(
        &self,
        calendar: Option<&str>,
        id: &str,
    ) -> Result<Value, ApiError> {
        self.api.get(&helpers::path(calendar, &[id]), &[]).await
    }

    /// The zone of `calendar`, the account's main one if `None`, if Google
    /// says.
    async fn zone(&self, calendar: Option<&str>) -> Option<String> {
        let calendar = calendar.unwrap_or("primary");
        let path = ["calendar", "v3", "users", "me", "calendarList", calendar];
        let entry = self.api.get::<ListEntry>(&path, &[]).await;
        entry.ok()?.time_zone
    }

    /// The properties that `change` of event `id` sets, reading the event
    /// now if the change keeps some of what it has or is to tell others of
    /// more than an answer; or why it can't be made, telling them if
    /// `notify`. Both [`Calendar::update`] and [`Calendar::check`] refuse by
    /// it, so that they agree.
    async fn change(
        &self,
        calendar: Option<&str>,
        id: &str,
        change: &EventChange,
        notify: bool,
    ) -> Result<Map<String, Value>, ApiError> {
        let mut body = Map::new();
        if let Some(title) = &change.title {
            body.insert("summary".to_owned(), json!(title));
        }
        if let Some(location) = &change.location {
            body.insert("location".to_owned(), json!(location));
        }
        if let Some(description) = &change.description {
            body.insert("description".to_owned(), json!(description));
        }
        let lists = change.attendees.is_some() || change.response.is_some();
        // Whether it is to tell others of more than an answer.
        let told = notify && !change.only_answers();
        let current = match change.span.is_some() || lists || told {
            true => self.raw(calendar, id).await?,
            false => Value::Null,
        };
        if told && helpers::guests_own(&current) {
            return Err(calendar::not_organizer());
        }
        if let Some(span) = &change.span {
            let (start, end, rule) = helpers::span(span);
            body.insert("start".to_owned(), start);
            body.insert("end".to_owned(), end);
            let lines = current["recurrence"].as_array().into_iter().flatten();
            let lines = lines.filter_map(Value::as_str).collect::<Vec<_>>();
            let rules = match (rule, span) {
                (Some(rule), _) => Some(vec![rule]),
                // A series at a time keeps its rule, moved with it.
                (None, Span::At { start, zone, .. }) if !lines.is_empty() => {
                    let from = helpers::first(&current["start"])?;
                    let to = start.to_zoned(zone.tz().clone());
                    let moved = helpers::moved(&lines, &from, &to);
                    Some(moved.map_err(ApiError::Refused)?)
                }
                (None, _) => None,
            };
            if let Some(rules) = rules {
                body.insert("recurrence".to_owned(), json!(rules));
            }
        }
        if lists {
            let current = current["attendees"].as_array().cloned();
            let attendees =
                self.attendees(&current.unwrap_or_default(), change)?;
            if let Some(attendees) = attendees {
                body.insert("attendees".to_owned(), Value::Array(attendees));
            }
        }
        Ok(body)
    }

    /// Refuses a delete of event `id`, telling its guests if `notify`, that
    /// can't tell them. Both [`Calendar::delete`] and [`Calendar::check`]
    /// refuse by it, so that they agree.
    async fn check_delete(
        &self,
        calendar: Option<&str>,
        id: &str,
        notify: bool,
    ) -> Result<(), ApiError> {
        if notify && helpers::guests_own(&self.raw(calendar, id).await?) {
            return Err(calendar::not_organizer());
        }
        Ok(())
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
        let zone = page.time_zone.as_deref();
        let events = page.items.into_iter();
        events.map(|event| helpers::event(event, zone)).collect()
    }

    async fn event(
        &self,
        calendar: Option<&str>,
        id: &str,
    ) -> Result<Event, ApiError> {
        let path = helpers::path(calendar, &[id]);
        let event = self.api.get::<GoogleEvent>(&path, &[]).await?;
        // An event's own zone, else its calendar's, which only a list of
        // events gives with it.
        let timed = event.start.date.is_none();
        let zone = match timed && event.start.time_zone.is_none() {
            true => self.zone(calendar).await,
            false => None,
        };
        helpers::event(event, zone.as_deref())
    }

    async fn create(
        &self,
        calendar: Option<&str>,
        event: &NewEvent,
        notify: bool,
    ) -> Result<Wrote<Event>, ApiError> {
        let (start, end, rule) = helpers::span(&event.span);
        let mut body = json!({
            "summary": event.title,
            "start": start,
            "end": end,
        });
        if let Some(rule) = rule {
            body["recurrence"] = json!([rule]);
        }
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
        let body = self.change(calendar, id, change, notify).await?;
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
        self.check_delete(calendar, id, notify).await?;
        let path = helpers::path(calendar, &[id]);
        let query = [helpers::send_updates(notify)];
        self.api.act(Method::DELETE, &path, &query, None).await
    }

    /// A guest's change or delete that is to tell others is refused, unless
    /// it only answers: Google would write the account's copy alone and tell
    /// nobody, even where guests may modify the event (see the module's
    /// doc). Any other change is refused only as it can't be made, and any
    /// other delete never is.
    async fn check(
        &self,
        calendar: Option<&str>,
        id: &str,
        change: Option<&EventChange>,
        notify: bool,
    ) -> Result<(), ApiError> {
        match change {
            Some(change) =>
                self.change(calendar, id, change, notify).await.map(drop),
            None => self.check_delete(calendar, id, notify).await,
        }
    }

    fn missing_day(&self) -> &'static str {
        "Google skips them"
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

    /// Whether a write to `event`, as Google has it, is a guest's own:
    /// someone else organizes it.
    pub(super) fn guests_own(event: &Value) -> bool {
        let organizer = &event["organizer"];
        organizer.is_object() && organizer["self"].as_bool() != Some(true)
    }

    /// `event`, in the tools' terms, of a calendar in `calendar_zone`, if
    /// known.
    pub(super) fn event(
        event: GoogleEvent,
        calendar_zone: Option<&str>,
    ) -> Result<Event, ApiError> {
        let attendees = event.attendees.into_iter().map(|attendee| Attendee {
            address: attendee.email,
            name: attendee.display_name,
            response: response(attendee.response_status.as_deref()),
            own: attendee.own,
        });
        let start = time(&event.start, false)?;
        let zone = match start {
            EventTime::Day(_) => None,
            EventTime::At(_) => {
                let zone = event.start.time_zone.as_deref();
                zone.or(calendar_zone).and_then(Zone::get)
            }
        };
        Ok(Event {
            id: event.id,
            title: event.summary,
            start,
            end: time(&event.end, true)?,
            zone,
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
            repeats: match (event.recurring_event_id, event.recurrence.len()) {
                (Some(series), _) => Repeats::Occurrence { series },
                (None, 0) => Repeats::Once,
                (None, _) => Repeats::Series,
            },
        })
    }

    /// `wrote`, with the event Google answered read as the tools' own; an
    /// event this can't read is unread.
    pub(super) fn written(wrote: Wrote<GoogleEvent>) -> Wrote<Event> {
        match wrote.map(|written| event(written, None)) {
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

    /// `date`, an all-day event's first day, or its last if `end`, as
    /// Google takes it.
    pub(super) fn date(date: Date, end: bool) -> Value {
        let date = match end {
            true => date.checked_add(1.day()).unwrap_or(date),
            false => date,
        };
        json!({ "date": date.to_string() })
    }

    /// `span`'s start and end, as Google takes them, and its RRULE if it
    /// repeats.
    pub(super) fn span(span: &Span) -> (Value, Value, Option<String>) {
        match span {
            Span::Days {
                first,
                last,
                repeat,
            } => {
                let rule = repeat.as_ref().map(|rule| rrule(rule, None));
                (date(*first, false), date(*last, true), rule)
            }
            Span::At {
                start,
                end,
                zone,
                repeat,
            } => {
                let rule = repeat.as_ref().map(|rule| rrule(rule, Some(zone)));
                (zoned(*start, zone), zoned(*end, zone), rule)
            }
        }
    }

    /// `at`, in the zone the event is in: with the zone's offset then, and
    /// its name.
    fn zoned(at: Timestamp, zone: &Zone) -> Value {
        let at = zone.moment(at);
        json!({ "dateTime": at.to_string(), "timeZone": zone.name() })
    }

    /// `when`, a series' start as Google has it, in the zone it repeats
    /// in, else at its offset.
    pub(super) fn first(when: &Value) -> Result<Zoned, ApiError> {
        let malformed = || {
            let why = "Google's series has a malformed start";
            ApiError::Refused(why.to_owned())
        };
        let at = when["dateTime"].as_str().ok_or_else(malformed)?;
        let at = Moment::parse(at).map_err(|_| malformed())?;
        let zone = when["timeZone"].as_str().map(TimeZone::get);
        let zone = zone.transpose().map_err(|_| malformed())?;
        Ok(at.at.to_zoned(zone.unwrap_or(at.offset.to_time_zone())))
    }

    /// `lines`, the rule of a series whose first occurrence starts at
    /// `from`, for the series moved to start at `to`, each in the zone it
    /// repeats in, so that it falls on the days it did: a UTC `UNTIL`
    /// becomes the end of the last of them where it now repeats, and each
    /// `EXDATE` its occurrence's new time. A line this can't read, or whose
    /// meaning it can't keep, as an `RDATE`'s, is refused, saying why.
    pub(super) fn moved(
        lines: &[&str],
        from: &Zoned,
        to: &Zoned,
    ) -> Result<Vec<String>, String> {
        let moved = lines.iter().map(|line| {
            moved_line(line, from, to).ok_or_else(|| {
                format!(
                    "Nothing was changed: lexebot can't move this series \
                     without changing the days it falls on, as its rule has \
                     the line {line:?}. The user can move it in Google \
                     Calendar"
                )
            })
        });
        moved.collect()
    }

    /// `line`, moved as [`moved`] says, if this can keep its meaning.
    fn moved_line(line: &str, from: &Zoned, to: &Zoned) -> Option<String> {
        let (name, value) = line.split_once(':')?;
        let (kind, params) = match name.split_once(';') {
            Some((kind, params)) => (kind, Some(params)),
            None => (name, None),
        };
        match (kind, params) {
            ("RRULE", None) => {
                let parts = value.split(';').map(|part| {
                    let (name, value) = part.split_once('=')?;
                    match name {
                        "FREQ" => matches!(
                            value,
                            "DAILY" | "WEEKLY" | "MONTHLY" | "YEARLY"
                        )
                        .then(|| part.to_owned()),
                        "UNTIL" => {
                            let until = moved_until(value, from, to)?;
                            Some(format!("UNTIL={until}"))
                        }
                        // Parts of days, which stay.
                        "COUNT" | "INTERVAL" | "BYDAY" | "BYMONTHDAY"
                        | "BYYEARDAY" | "BYWEEKNO" | "BYMONTH" | "BYSETPOS"
                        | "WKST" => Some(part.to_owned()),
                        // BYHOUR, BYMINUTE and BYSECOND name times.
                        _ => None,
                    }
                });
                let parts = parts.collect::<Option<Vec<_>>>()?;
                Some(format!("RRULE:{}", parts.join(";")))
            }
            ("EXDATE", params) => {
                let mut zone = None;
                for param in params.into_iter().flat_map(|p| p.split(';')) {
                    match param.split_once('=')? {
                        // Dates, which stay.
                        ("VALUE", "DATE") => return Some(line.to_owned()),
                        ("VALUE", "DATE-TIME") => {}
                        ("TZID", tz) => zone = Some(TimeZone::get(tz).ok()?),
                        _ => return None,
                    }
                }
                let excluded = value.split(',').map(|value| {
                    let (value, zone) = match value.strip_suffix('Z') {
                        Some(value) => (value, TimeZone::UTC),
                        None => (value, zone.clone()?),
                    };
                    let at = civil::DateTime::strptime("%Y%m%dT%H%M%S", value);
                    let at = at.ok()?.to_zoned(zone).ok()?.timestamp();
                    // It must be an occurrence's, which moves.
                    let day = at.to_zoned(from.time_zone().clone()).date();
                    (on(day, from)? == at).then_some(())?;
                    Some(utc(on(day, to)?))
                });
                let excluded = excluded.collect::<Option<Vec<_>>>()?;
                Some(format!("EXDATE:{}", excluded.join(",")))
            }
            _ => None,
        }
    }

    /// `until`, an `UNTIL`, moved as [`moved`] says, if this reads it: a
    /// date bounds days alone, so it stays.
    fn moved_until(until: &str, from: &Zoned, to: &Zoned) -> Option<String> {
        if Date::strptime("%Y%m%d", until).is_ok() {
            return Some(until.to_owned());
        }
        let until = civil::DateTime::strptime("%Y%m%dT%H%M%SZ", until).ok()?;
        let until = until.to_zoned(TimeZone::UTC).ok()?.timestamp();
        // The last day whose occurrence at the old time is by then.
        let mut last = until.to_zoned(from.time_zone().clone()).date();
        if on(last, from)? > until {
            last = last.yesterday().ok()?;
        }
        let end = last.at(23, 59, 59, 0).to_zoned(to.time_zone().clone());
        Some(utc(end.ok()?.timestamp()))
    }

    /// When the occurrence on `day` of a series whose first starts at
    /// `first` starts.
    fn on(day: Date, first: &Zoned) -> Option<Timestamp> {
        let at = day.to_datetime(first.time());
        Some(at.to_zoned(first.time_zone().clone()).ok()?.timestamp())
    }

    /// `at`, as an RRULE's UTC time.
    fn utc(at: Timestamp) -> String {
        at.strftime("%Y%m%dT%H%M%SZ").to_string()
    }

    /// `rule`, as an RRULE, of a series whose times are in `zone`, or whose
    /// dates are if `None`. Its weeks start on Monday, as at Microsoft.
    pub(super) fn rrule(rule: &Recurrence, zone: Option<&Zone>) -> String {
        let freq = match rule.pattern {
            Pattern::Daily => "DAILY",
            Pattern::Weekly(_) => "WEEKLY",
            Pattern::MonthlyOnDay | Pattern::MonthlyOnWeekday { .. } =>
                "MONTHLY",
            Pattern::Yearly => "YEARLY",
        };
        let mut parts = vec![format!("FREQ={freq}")];
        if rule.interval.get() > 1 {
            parts.push(format!("INTERVAL={}", rule.interval));
        }
        match rule.pattern {
            Pattern::Weekly(days) => {
                let days = days.iter().map(day).collect::<Vec<_>>();
                parts.push(format!("BYDAY={}", days.join(",")));
                parts.push("WKST=MO".to_owned());
            }
            Pattern::MonthlyOnWeekday { week, day: weekday } =>
                parts.push(format!("BYDAY={}{}", week.nth(), day(weekday))),
            Pattern::Daily | Pattern::MonthlyOnDay | Pattern::Yearly => {}
        }
        match (rule.end, zone) {
            (SeriesEnd::Never, _) => {}
            (SeriesEnd::Until(until), None) =>
                parts.push(format!("UNTIL={}", until.strftime("%Y%m%d"))),
            // The end of the until-day in the zone, in UTC, so that the
            // day's occurrences count. A day past what jiff knows ends the
            // series as late as it can.
            (SeriesEnd::Until(until), Some(zone)) => {
                let last = until.at(23, 59, 59, 0).to_zoned(zone.tz().clone());
                let last = last.map_or(Timestamp::MAX, |last| last.timestamp());
                let last = last.strftime("%Y%m%dT%H%M%SZ");
                parts.push(format!("UNTIL={last}"));
            }
            (SeriesEnd::Count(count), _) =>
                parts.push(format!("COUNT={count}")),
        }
        format!("RRULE:{}", parts.join(";"))
    }

    /// `day`, as an RRULE names it.
    fn day(day: Weekday) -> &'static str {
        match day {
            Weekday::Monday => "MO",
            Weekday::Tuesday => "TU",
            Weekday::Wednesday => "WE",
            Weekday::Thursday => "TH",
            Weekday::Friday => "FR",
            Weekday::Saturday => "SA",
            Weekday::Sunday => "SU",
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
    use std::num::NonZeroU32;

    use jiff::civil::date;

    use super::*;
    use crate::connections::calendar::{Week, Weekdays};

    fn rule(pattern: Pattern, interval: u32, end: SeriesEnd) -> Recurrence {
        let interval = NonZeroU32::new(interval).unwrap();
        Recurrence {
            pattern,
            interval,
            end,
        }
    }

    fn read(event: Value, calendar_zone: Option<&str>) -> Event {
        let event = serde_json::from_value::<GoogleEvent>(event).unwrap();
        helpers::event(event, calendar_zone).unwrap()
    }

    /// An all-day event's end is its last day here, and the day after at
    /// Google; it has no zone.
    #[test]
    fn an_all_day_end_is_its_last_day() {
        let day = date(2026, 11, 20);
        assert_eq!(helpers::date(day, false), json!({ "date": "2026-11-20" }));
        assert_eq!(helpers::date(day, true), json!({ "date": "2026-11-21" }));
        let event = json!({
            "id": "e1",
            "start": { "date": "2026-11-20" },
            "end": { "date": "2026-11-21" },
        });
        let event = read(event, Some("Europe/Berlin"));
        let day = EventTime::Day(day);
        assert_eq!((event.start, event.end, event.zone), (day, day, None));
    }

    /// An event at a time is in its start's zone, else its calendar's, if
    /// either is one.
    #[test]
    fn an_event_is_in_its_own_zone_else_its_calendars() {
        let at = |zone: Option<&str>| {
            let mut start = json!({ "dateTime": "2026-11-20T09:00:00Z" });
            if let Some(zone) = zone {
                start["timeZone"] = json!(zone);
            }
            json!({ "id": "e1", "start": start, "end": start })
        };
        let zone = |event, calendar| read(event, calendar).zone;
        let la = Zone::get("America/Los_Angeles");
        let berlin = Zone::get("Europe/Berlin");
        let own = Some("America/Los_Angeles");
        assert_eq!(zone(at(own), Some("Europe/Berlin")), la);
        assert_eq!(zone(at(None), Some("Europe/Berlin")), berlin);
        assert_eq!(zone(at(Some("Mars/Olympus")), None), None);
        assert_eq!(zone(at(None), None), None);
    }

    /// A series' rule is an RRULE whose weeks start on Monday, and whose
    /// until-day ends in the series' zone, in UTC, or is a date all day.
    #[test]
    fn a_series_rule_is_an_rrule() {
        let la = Zone::get("america/los_angeles").unwrap();
        let mon_wed = Weekdays::new([Weekday::Wednesday, Weekday::Monday]);
        let mon_wed = Pattern::Weekly(mon_wed.unwrap());
        let march = SeriesEnd::Until(date(2027, 3, 31));
        let three = SeriesEnd::Count(NonZeroU32::new(3).unwrap());
        let first_monday = Pattern::MonthlyOnWeekday {
            week: Week::First,
            day: Weekday::Monday,
        };
        let last_friday = Pattern::MonthlyOnWeekday {
            week: Week::Last,
            day: Weekday::Friday,
        };
        let cases = [
            (
                rule(mon_wed, 2, march),
                Some(&la),
                "RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;WKST=MO;\
                 UNTIL=20270401T065959Z",
            ),
            (
                rule(mon_wed, 1, SeriesEnd::Until(date(2027, 1, 31))),
                Some(&la),
                "RRULE:FREQ=WEEKLY;BYDAY=MO,WE;WKST=MO;UNTIL=20270201T075959Z",
            ),
            (
                rule(mon_wed, 1, march),
                None,
                "RRULE:FREQ=WEEKLY;BYDAY=MO,WE;WKST=MO;UNTIL=20270331",
            ),
            (
                rule(first_monday, 1, three),
                Some(&la),
                "RRULE:FREQ=MONTHLY;BYDAY=1MO;COUNT=3",
            ),
            (
                rule(last_friday, 3, SeriesEnd::Never),
                Some(&la),
                "RRULE:FREQ=MONTHLY;INTERVAL=3;BYDAY=-1FR",
            ),
            (
                rule(Pattern::Daily, 1, SeriesEnd::Never),
                Some(&la),
                "RRULE:FREQ=DAILY",
            ),
            (
                rule(Pattern::MonthlyOnDay, 1, three),
                None,
                "RRULE:FREQ=MONTHLY;COUNT=3",
            ),
            (
                rule(Pattern::Yearly, 2, SeriesEnd::Never),
                None,
                "RRULE:FREQ=YEARLY;INTERVAL=2",
            ),
        ];
        for (rule, zone, rrule) in cases {
            assert_eq!(helpers::rrule(&rule, zone), rrule);
        }
    }

    /// An event at a time is sent with its zone's name and offset, a
    /// series' rule beside it; an all-day series' times are dates.
    #[test]
    fn a_series_is_sent_in_its_zone() {
        let la = Zone::get("America/Los_Angeles").unwrap();
        let daily = rule(Pattern::Daily, 1, SeriesEnd::Never);
        let at = |at: &str| at.parse::<Timestamp>().unwrap();
        let span = Span::At {
            start: at("2027-03-08T17:00:00Z"),
            end: at("2027-03-08T17:15:00Z"),
            zone: la,
            repeat: Some(daily.clone()),
        };
        let (start, end, rule) = helpers::span(&span);
        let zone = "America/Los_Angeles";
        let in_la = |at: &str| json!({ "dateTime": at, "timeZone": zone });
        assert_eq!(start, in_la("2027-03-08T09:00:00-08:00"));
        assert_eq!(end, in_la("2027-03-08T09:15:00-08:00"));
        assert_eq!(rule.as_deref(), Some("RRULE:FREQ=DAILY"));

        let span = Span::Days {
            first: date(2027, 1, 15),
            last: date(2027, 1, 15),
            repeat: Some(daily),
        };
        let (start, end, rule) = helpers::span(&span);
        assert_eq!(start, json!({ "date": "2027-01-15" }));
        assert_eq!(end, json!({ "date": "2027-01-16" }));
        assert_eq!(rule.as_deref(), Some("RRULE:FREQ=DAILY"));
    }

    /// A series has its rules, and an occurrence its series' id.
    #[test]
    fn an_event_says_how_it_repeats() {
        let read = |event: Value| read(event, None).repeats;
        let start = json!({ "dateTime": "2027-03-08T09:00:00-08:00" });
        let event = json!({ "id": "e1", "start": start, "end": start });
        assert_eq!(read(event.clone()), Repeats::Once);
        let mut series = event.clone();
        series["recurrence"] = json!(["RRULE:FREQ=DAILY"]);
        assert_eq!(read(series), Repeats::Series);
        let mut occurrence = event;
        occurrence["id"] = json!("e1_20270308T170000Z");
        occurrence["recurringEventId"] = json!("e1");
        let series = "e1".to_owned();
        assert_eq!(read(occurrence), Repeats::Occurrence { series });
    }

    /// A change is a guest's own where someone else organizes the event,
    /// whether or not they let guests modify it.
    #[test]
    fn a_guests_own_change_is_of_someone_elses_event() {
        let bob = json!({ "email": "bob@example.com" });
        let own = json!({ "email": "ada@example.com", "self": true });
        let cases = [
            (json!({ "organizer": bob }), true),
            (json!({ "organizer": bob, "guestsCanModify": true }), true),
            (json!({ "organizer": own }), false),
            (json!({ "id": "e1" }), false),
        ];
        for (event, guests_own) in cases {
            assert_eq!(helpers::guests_own(&event), guests_own, "{event}");
        }
    }

    /// A series in Los Angeles at 9:00 on Mondays, moved to `to`.
    fn moved(lines: &[&str], to: &str) -> Result<Vec<String>, String> {
        let from = "2027-03-08T09:00:00-08:00[America/Los_Angeles]";
        let from = from.parse::<Zoned>().unwrap();
        let to = to.parse::<Zoned>().unwrap();
        helpers::moved(lines, &from, &to)
    }

    /// A moved series' UTC `UNTIL` ends the last day it fell on, where it
    /// now repeats, so that it gains and loses no last occurrence; its
    /// days and its count stay.
    #[test]
    fn a_moved_series_keeps_its_until() {
        let ten = "2027-03-08T10:00:00-08:00[America/Los_Angeles]";
        // The last Monday's 9:00, so that 10:00 that day would be past it.
        let until = "RRULE:FREQ=WEEKLY;BYDAY=MO;UNTIL=20270329T160000Z";
        let ends = "RRULE:FREQ=WEEKLY;BYDAY=MO;UNTIL=20270330T065959Z";
        assert_eq!(moved(&[until], ten), Ok(vec![ends.to_owned()]));
        // Before the last Monday's 9:00, so that day isn't its, though
        // 8:00 that day would be.
        let early = "RRULE:FREQ=WEEKLY;BYDAY=MO;UNTIL=20270329T150000Z";
        let eight = "2027-03-08T08:00:00-08:00[America/Los_Angeles]";
        let ends = "RRULE:FREQ=WEEKLY;BYDAY=MO;UNTIL=20270329T065959Z";
        assert_eq!(moved(&[early], eight), Ok(vec![ends.to_owned()]));
        // In New York, the same days end three hours sooner.
        let ny = "2027-03-08T09:00:00-05:00[America/New_York]";
        let ends = "RRULE:FREQ=WEEKLY;BYDAY=MO;UNTIL=20270330T035959Z";
        assert_eq!(moved(&[until], ny), Ok(vec![ends.to_owned()]));

        let kept = [
            "RRULE:FREQ=MONTHLY;BYMONTHDAY=8;COUNT=5",
            "RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO;WKST=SU;UNTIL=20270329",
        ];
        let kept = kept.map(str::to_owned).to_vec();
        let lines = kept.iter().map(String::as_str).collect::<Vec<_>>();
        assert_eq!(moved(&lines, ten), Ok(kept.clone()));
    }

    /// An `EXDATE` of an occurrence moves with it; one of a date stays.
    #[test]
    fn a_moved_series_keeps_its_exceptions() {
        let ten = "2027-03-08T10:00:00-08:00[America/Los_Angeles]";
        let lines = [
            "RRULE:FREQ=WEEKLY",
            "EXDATE;TZID=America/Los_Angeles:20270315T090000,20270322T090000",
            "EXDATE:20270329T160000Z",
            "EXDATE;VALUE=DATE:20270405",
        ];
        let expected = [
            "RRULE:FREQ=WEEKLY",
            "EXDATE:20270315T170000Z,20270322T170000Z",
            "EXDATE:20270329T170000Z",
            "EXDATE;VALUE=DATE:20270405",
        ];
        assert_eq!(
            moved(&lines, ten),
            Ok(expected.map(str::to_owned).to_vec())
        );
    }

    /// A line whose meaning a move would change, or that this can't read,
    /// is refused, naming it.
    #[test]
    fn a_rule_that_cant_move_is_refused() {
        let ten = "2027-03-08T10:00:00-08:00[America/Los_Angeles]";
        let lines = [
            "RRULE:FREQ=WEEKLY;BYHOUR=9",
            "RRULE:FREQ=HOURLY",
            "RRULE:FREQ=WEEKLY;X-NAME=1",
            "RRULE:FREQ=WEEKLY;UNTIL=20270329T090000",
            "RDATE;TZID=America/Los_Angeles:20270310T090000",
            "EXRULE:FREQ=WEEKLY;BYDAY=TU",
            // At no occurrence's time.
            "EXDATE:20270315T180000Z",
            "EXDATE;TZID=Mars/Olympus:20270315T090000",
            "X-WR-RULE:FREQ=WEEKLY",
        ];
        for line in lines {
            let why = moved(&["RRULE:FREQ=WEEKLY", line], ten).unwrap_err();
            let named = format!("as its rule has the line {line:?}");
            assert!(why.contains(&named), "{why}");
            assert!(why.starts_with("Nothing was changed"), "{why}");
        }
    }
}
