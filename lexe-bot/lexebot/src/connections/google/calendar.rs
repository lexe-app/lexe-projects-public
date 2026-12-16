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
//!   A repeating event's is its first occurrence, its times with the zone
//!   it repeats in, and its RRULE, with no DTSTART:
//!   <https://developers.google.com/workspace/calendar/api/guides/recurringevents>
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
use jiff::{
    Timestamp, ToSpan,
    civil::{Date, Weekday},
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
        Attendee, Calendar, CalendarInfo, Event, EventChange, EventQuery,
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
    /// The series', for one of its occurrences.
    recurring_event_id: Option<String>,
    /// A series' rules.
    #[serde(default)]
    recurrence: Vec<String>,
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

    /// `span`'s start and end, as Google takes them, and its RRULE if it
    /// repeats.
    pub(super) fn span(span: &Span) -> (Value, Value, Option<String>) {
        let rule = match span {
            Span::Days { repeat, .. } =>
                repeat.as_ref().map(|rule| rrule(rule, None)),
            Span::At { repeat, .. } =>
                repeat.as_ref().map(|(rule, zone)| rrule(rule, Some(zone))),
        };
        match span {
            Span::At {
                start,
                end,
                repeat: Some((_, zone)),
            } => (zoned(start, zone), zoned(end, zone), rule),
            span => (when(&span.start(), false), when(&span.end(), true), rule),
        }
    }

    /// `at`, in the zone a series repeats in: with the zone's offset then,
    /// and its name.
    fn zoned(at: &Moment, zone: &Zone) -> Value {
        let offset = zone.tz().to_offset(at.at);
        let at = Moment { at: at.at, offset };
        json!({ "dateTime": at.to_string(), "timeZone": zone.name() })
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

    /// A timed series' times have its zone's name and offset; an all-day
    /// series' are dates.
    #[test]
    fn a_series_is_sent_in_its_zone() {
        let la = Zone::get("America/Los_Angeles").unwrap();
        let daily = rule(Pattern::Daily, 1, SeriesEnd::Never);
        let span = Span::At {
            start: Moment::parse("2027-03-08T17:00:00Z").unwrap(),
            end: Moment::parse("2027-03-08T17:15:00Z").unwrap(),
            repeat: Some((daily.clone(), la)),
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
        let read = |event: Value| {
            let event = serde_json::from_value::<GoogleEvent>(event);
            helpers::event(event.unwrap()).unwrap().repeats
        };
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
}
