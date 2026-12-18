//! Outlook's calendars as a [`Calendar`], over Microsoft Graph. The
//! endpoints it calls, under `/v1.0/me/calendar`, the account's main
//! calendar, or `/v1.0/me/calendars/{id}`, with their reference pages, each
//! `https://learn.microsoft.com/en-us/graph/api/<page>?view=graph-rest-1.0`:
//!
//! - `GET /v1.0/me/calendars`: `user-list-calendars`
//! - `GET …/calendarView`, which expands a repeating event into its
//!   occurrences: `calendar-list-calendarview`
//! - `GET …/events/{id}`: `event-get`
//! - `POST …/events`: `calendar-post-events`
//! - `PATCH …/events/{id}`: `event-update`
//! - `POST …/events/{id}/accept`, `…/tentativelyAccept` and `…/decline`:
//!   `event-accept`, `event-tentativelyaccept`, `event-decline`
//! - `DELETE …/events/{id}`: `event-delete`
//!
//! Each answers or takes an event: `resources/event`. The calls ask for
//! times in UTC, so an event's zone is its `originalStartTimeZone`, often a
//! Windows zone, which [`zones`] maps. An event at a time is written with
//! civil times in its zone, named as a Windows zone where one maps, as
//! Graph's pages promise those but not every IANA zone
//! (`resources/datetimetimezone`); an all-day event at midnight in UTC. A
//! series is written with its start, its end and its `recurrence`
//! together, which Graph expands in its `recurrenceTimeZone`:
//! `resources/recurrencepattern` and `resources/recurrencerange`. A series
//! moved keeps its pattern and its range's dates, which are days.
//!
//! Graph tells an event's attendees of every change its organizer makes,
//! and no call can stop it. An attendee's change or delete applies only to
//! their own copy and tells nobody, so only their answer reaches others.
//! Thus a write that Graph can't make tell whom the tools ask is refused.

use std::sync::Arc;

use async_trait::async_trait;
use jiff::{
    Timestamp, ToSpan,
    civil::{self, Weekday},
};
use lexe_bot_core::log::{Connection, Grant};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::{
    api::{self, Graph, ItemBody, Page, Recipient},
    zones,
};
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

/// A connection's Outlook calendars.
pub struct OutlookCalendar {
    api: Api<Graph>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphCalendar {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    can_edit: bool,
    #[serde(default)]
    is_default_calendar: bool,
}

/// An event, with the properties [`OutlookCalendar::EVENT`] asks for.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphEvent {
    id: String,
    subject: Option<String>,
    body: Option<ItemBody>,
    start: Option<When>,
    end: Option<When>,
    #[serde(default)]
    is_all_day: bool,
    #[serde(default)]
    is_organizer: bool,
    location: Option<Location>,
    organizer: Option<Recipient>,
    #[serde(default)]
    attendees: Vec<GraphAttendee>,
    /// The account's own answer.
    response_status: Option<Status>,
    /// `singleInstance`, `occurrence`, `exception` or `seriesMaster`.
    #[serde(default, rename = "type")]
    kind: String,
    /// The series', for one of its occurrences.
    series_master_id: Option<String>,
    /// The zone its start was written in, by Windows' name or IANA's.
    original_start_time_zone: Option<String>,
    /// A series' pattern and range.
    recurrence: Option<Value>,
}

/// A start or an end: a civil time in a zone, which the calls ask be UTC.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct When {
    date_time: String,
    time_zone: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Location {
    display_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GraphAttendee {
    email_address: api::EmailAddress,
    status: Option<Status>,
    /// `required`, `optional` or `resource`.
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct Status {
    response: Option<String>,
}

impl OutlookCalendar {
    /// What is read of each event.
    const EVENT: &str = "id,subject,body,start,end,isAllDay,isOrganizer,\
                         location,organizer,attendees,responseStatus,type,\
                         seriesMasterId,originalStartTimeZone,recurrence";
    /// How many events a page holds when they are checked for words, and
    /// how many pages are read.
    const PAGE: usize = 100;
    const PAGES: usize = 10;
    /// The most calendars it lists.
    const MAX_CALENDARS: &str = "250";

    /// `connection`'s Outlook calendars.
    pub fn new(
        source: Arc<dyn ConnectionSource>,
        connection: Connection,
        http: reqwest::Client,
    ) -> Result<Self, ApiError> {
        let api = Api::new(source, connection, Grant::Calendar, http)?;
        Ok(Self { api })
    }

    /// Event `id`, as Graph has it.
    async fn graph_event(
        &self,
        calendar: Option<&str>,
        id: &str,
    ) -> Result<GraphEvent, ApiError> {
        let path = helpers::path(calendar, &["events", id]);
        self.api.get(&path, &[("$select", Self::EVENT)]).await
    }

    /// The properties `change` sets on `current`. Its attendees replace
    /// the event's, each named one kept as Graph knows them if it does.
    fn change(
        &self,
        current: &GraphEvent,
        change: &EventChange,
    ) -> Result<Map<String, Value>, ApiError> {
        let mut body = Map::new();
        if let Some(title) = &change.title {
            body.insert("subject".to_owned(), json!(title));
        }
        if let Some(span) = &change.span {
            let (start, end, recurrence) = helpers::span(span);
            body.insert("start".to_owned(), start);
            body.insert("end".to_owned(), end);
            let all_day = matches!(span, Span::Days { .. });
            body.insert("isAllDay".to_owned(), json!(all_day));
            // A series keeps its rule, moved with it.
            let recurrence = match (recurrence, current.kind.as_str()) {
                (Some(recurrence), _) => Some(recurrence),
                (None, "seriesMaster") => {
                    let kept = current.recurrence.as_ref();
                    Some(helpers::moved(kept, span)?)
                }
                (None, _) => None,
            };
            if let Some(recurrence) = recurrence {
                body.insert("recurrence".to_owned(), recurrence);
            }
        }
        if let Some(location) = &change.location {
            let location = json!({ "displayName": location });
            body.insert("location".to_owned(), location);
        }
        if let Some(description) = &change.description {
            body.insert("body".to_owned(), helpers::text(description));
        }
        if let Some(named) = &change.attendees {
            let account = self.api.address();
            let named = named
                .iter()
                .filter(|a| !a.address().eq_ignore_ascii_case(account))
                .map(|address| {
                    let known = current.attendees.iter().find(|attendee| {
                        let known = attendee.email_address.address.as_deref();
                        let known = known.unwrap_or_default();
                        known.eq_ignore_ascii_case(address.address())
                    });
                    let kind = known.and_then(|a| a.kind.as_deref());
                    helpers::attendee(address, kind.unwrap_or("required"))
                });
            body.insert("attendees".to_owned(), named.collect());
        }
        Ok(body)
    }

    /// The properties that `change` of event `id` sets, as Graph has the
    /// event now, or its delete with no `change`, which sets none; or why
    /// Graph can't make it tell others as `notify` says. Both writes and
    /// [`Calendar::check`] refuse by it alone, so that they agree.
    async fn checked(
        &self,
        calendar: Option<&str>,
        id: &str,
        change: Option<&EventChange>,
        notify: bool,
    ) -> Result<Map<String, Value>, ApiError> {
        let current = self.graph_event(calendar, id).await?;
        let Some(change) = change else {
            self.check_notify(&current, &[], notify)?;
            return Ok(Map::new());
        };
        let body = self.change(&current, change)?;

        // An answer is an attendee's alone, and their other changes would
        // tell nobody.
        if change.response.is_some() {
            if current.is_organizer {
                return Err(ApiError::Refused(
                    "The account organizes this event, so it has no answer \
                     to give"
                        .to_owned(),
                ));
            }
            if !body.is_empty() {
                return Err(ApiError::Refused(
                    "Nothing was changed: on Outlook, answer an invitation in \
                     a call that changes nothing else"
                        .to_owned(),
                ));
            }
            return Ok(body);
        }

        let named = change.attendees.as_deref().unwrap_or_default();
        self.check_notify(&current, named, notify)?;
        Ok(body)
    }

    /// Refuses a change to `event` that adds `named`, or its delete, if
    /// Graph can't make it tell others as `notify` says.
    fn check_notify(
        &self,
        event: &GraphEvent,
        named: &[Address],
        notify: bool,
    ) -> Result<(), ApiError> {
        if !event.is_organizer {
            return match notify {
                true => Err(helpers::not_organizer()),
                false => Ok(()),
            };
        }
        let attendees = event.attendees.iter();
        let attendees =
            attendees.filter_map(|a| a.email_address.address.as_deref());
        let named = named.iter().map(Address::address);
        self.check_told(attendees.chain(named), notify)
    }

    /// Refuses a write whose `attendees` Graph would tell, if any besides
    /// the account, when the tools ask that it tell nobody.
    fn check_told<'a>(
        &self,
        mut attendees: impl Iterator<Item = &'a str>,
        notify: bool,
    ) -> Result<(), ApiError> {
        let account = self.api.address();
        let others = attendees.any(|a| !a.eq_ignore_ascii_case(account));
        match others && !notify {
            true => Err(ApiError::Refused(
                "Nothing was changed: Microsoft emails an event's guests of \
                 every change its organizer makes, so this needs `notify` \
                 true"
                    .to_owned(),
            )),
            false => Ok(()),
        }
    }

    /// Answers invitation `id` with `response`, telling its organizer if
    /// `notify`.
    async fn answer(
        &self,
        calendar: Option<&str>,
        id: &str,
        response: Response,
        notify: bool,
    ) -> Result<Wrote<Event>, ApiError> {
        let action = match response {
            Response::Accepted => "accept",
            Response::Tentative => "tentativelyAccept",
            Response::Declined => "decline",
            Response::NeedsAction =>
                return Err(ApiError::Refused(
                    "An invitation can't be answered with no answer".to_owned(),
                )),
        };
        let path = helpers::path(calendar, &["events", id, action]);
        let body = json!({ "sendResponse": notify });
        let answered = self.api.act(Method::POST, &path, &[], Some(&body));
        if let Wrote::Unanswered = answered.await? {
            return Ok(Wrote::Unanswered);
        }

        // Graph answers an answer with no event, so it is read.
        Ok(match self.event(calendar, id).await {
            Ok(event) => Wrote::Done(event),
            Err(_) => Wrote::Unread,
        })
    }

    /// `event`, in the tools' terms.
    fn event_of(&self, event: GraphEvent) -> Result<Event, ApiError> {
        let account = self.api.address();
        let own_response = helpers::response(event.response_status.as_ref());
        let attendees = event.attendees.into_iter().map(|attendee| {
            let api::EmailAddress { name, address } = attendee.email_address;
            let address = address.unwrap_or_default();
            let name = name.filter(|name| !name.is_empty() && *name != address);
            // Graph has the account's answer as its own, not its attendee's.
            let own = address.eq_ignore_ascii_case(account);
            let response = match own {
                true => own_response,
                false => helpers::response(attendee.status.as_ref()),
            };
            Attendee {
                address,
                name,
                response,
                own,
            }
        });
        let location = event.location.and_then(|place| place.display_name);
        let description = event.body.as_ref().map(ItemBody::text);
        let all_day = event.is_all_day;
        let zone = event.original_start_time_zone.as_deref();
        Ok(Event {
            id: event.id,
            title: event.subject.unwrap_or_default(),
            start: helpers::time(event.start.as_ref(), all_day, false)?,
            end: helpers::time(event.end.as_ref(), all_day, true)?,
            zone: zone.filter(|_| !all_day).and_then(helpers::zone),
            location: location.filter(|place| !place.is_empty()),
            description: description.filter(|text| !text.trim().is_empty()),
            organizer: event.organizer.and_then(|organizer| {
                Some(Organizer {
                    address: organizer.email_address.address?,
                    own: event.is_organizer,
                })
            }),
            attendees: attendees.collect(),
            repeats: match (event.kind.as_str(), event.series_master_id) {
                ("seriesMaster", _) => Repeats::Series,
                ("occurrence" | "exception", Some(series)) =>
                    Repeats::Occurrence { series },
                _ => Repeats::Once,
            },
        })
    }

    /// `wrote`, with the event Graph answered read as the tools' own; an
    /// event this can't read is unread.
    fn written(&self, wrote: Wrote<GraphEvent>) -> Wrote<Event> {
        match wrote.map(|event| self.event_of(event)) {
            Wrote::Done(Ok(event)) => Wrote::Done(event),
            Wrote::Done(Err(_)) | Wrote::Unread => Wrote::Unread,
            Wrote::Unanswered => Wrote::Unanswered,
        }
    }
}

#[async_trait]
impl Calendar for OutlookCalendar {
    async fn calendars(&self) -> Result<Vec<CalendarInfo>, ApiError> {
        let path = helpers::me(&["calendars"]);
        let query = [
            ("$select", "id,name,canEdit,isDefaultCalendar"),
            ("$top", Self::MAX_CALENDARS),
        ];
        let page = self.api.get::<Page<GraphCalendar>>(&path, &query).await?;
        let calendars = page.value.into_iter().map(|calendar| CalendarInfo {
            id: calendar.id,
            name: calendar.name,
            primary: calendar.is_default_calendar,
            writable: calendar.can_edit,
        });
        Ok(calendars.collect())
    }

    async fn events(&self, query: &EventQuery) -> Result<Vec<Event>, ApiError> {
        let words = query.text.iter().flat_map(|text| text.split_whitespace());
        let words = words.map(str::to_lowercase).collect::<Vec<_>>();

        // `calendarView` takes no words, so pages of events are checked
        // for them here.
        let (from, to) = (query.from.to_string(), query.to.to_string());
        let top = match words.is_empty() {
            true => query.limit,
            false => Self::PAGE,
        };
        let top = top.to_string();
        let params = [
            ("startDateTime", from.as_str()),
            ("endDateTime", to.as_str()),
            ("$orderby", "start/dateTime"),
            ("$select", Self::EVENT),
            ("$top", top.as_str()),
        ];
        let path = helpers::path(query.calendar.as_deref(), &["calendarView"]);
        let first = self.api.get(&path, &params).await?;
        let has_words = |event: &GraphEvent| {
            let place = event.location.as_ref();
            let place = place.and_then(|place| place.display_name.as_deref());
            let body = event.body.as_ref().map(ItemBody::text);
            let text = [event.subject.as_deref(), place, body.as_deref()];
            let text = text.into_iter().flatten().collect::<Vec<_>>();
            let text = text.join(" ").to_lowercase();
            words.iter().all(|word| text.contains(word.as_str()))
        };
        let (limit, pages) = (query.limit, Self::PAGES);
        let found = api::collect(&self.api, first, limit, pages, has_words);
        let found = found.await?.into_iter();
        found.map(|event| self.event_of(event)).collect()
    }

    async fn event(
        &self,
        calendar: Option<&str>,
        id: &str,
    ) -> Result<Event, ApiError> {
        self.event_of(self.graph_event(calendar, id).await?)
    }

    async fn create(
        &self,
        calendar: Option<&str>,
        event: &NewEvent,
        notify: bool,
    ) -> Result<Wrote<Event>, ApiError> {
        let attendees = event.attendees.iter().map(Address::address);
        self.check_told(attendees, notify)?;

        let (start, end, recurrence) = helpers::span(&event.span);
        let mut body = json!({
            "subject": event.title,
            "start": start,
            "end": end,
            "isAllDay": matches!(event.span, Span::Days { .. }),
        });
        if let Some(recurrence) = recurrence {
            body["recurrence"] = recurrence;
        }
        if let Some(location) = &event.location {
            body["location"] = json!({ "displayName": location });
        }
        if let Some(description) = &event.description {
            body["body"] = helpers::text(description);
        }
        if !event.attendees.is_empty() {
            let attendees = event.attendees.iter();
            let attendees = attendees.map(|a| helpers::attendee(a, "required"));
            body["attendees"] = attendees.collect();
        }
        let path = helpers::path(calendar, &["events"]);
        let created = self.api.write(Method::POST, &path, &[], &body).await?;
        Ok(self.written(created))
    }

    async fn update(
        &self,
        calendar: Option<&str>,
        id: &str,
        change: &EventChange,
        notify: bool,
    ) -> Result<Wrote<Event>, ApiError> {
        let body = self.checked(calendar, id, Some(change), notify).await?;
        if let Some(response) = change.response {
            return self.answer(calendar, id, response, notify).await;
        }
        let path = helpers::path(calendar, &["events", id]);
        let body = Value::Object(body);
        let changed = self.api.write(Method::PATCH, &path, &[], &body).await?;
        Ok(self.written(changed))
    }

    async fn delete(
        &self,
        calendar: Option<&str>,
        id: &str,
        notify: bool,
    ) -> Result<Wrote<()>, ApiError> {
        self.checked(calendar, id, None, notify).await?;
        let path = helpers::path(calendar, &["events", id]);
        self.api.act(Method::DELETE, &path, &[], None).await
    }

    async fn check(
        &self,
        calendar: Option<&str>,
        id: &str,
        change: Option<&EventChange>,
        notify: bool,
    ) -> Result<(), ApiError> {
        self.checked(calendar, id, change, notify).await?;
        Ok(())
    }

    /// Graph's `recurrencePattern` page doesn't say. Exchange Web Services'
    /// `AbsoluteMonthlyRecurrence` and `AbsoluteYearlyRecurrence` pages do:
    /// "If for a particular month this value is larger than the number of
    /// days in the month, the last day of the month is assumed".
    fn missing_day(&self) -> &'static str {
        "Microsoft's Graph docs don't say what Outlook does in them, but its \
         Exchange docs say the month's last day is taken"
    }
}

mod helpers {
    use super::*;

    /// `rest`, under the account's Graph.
    pub(super) fn me<'a>(rest: &[&'a str]) -> Vec<&'a str> {
        let me = ["v1.0", "me"];
        me.into_iter().chain(rest.iter().copied()).collect()
    }

    /// `rest`, under `calendar`, the account's main one if `None`.
    pub(super) fn path<'a>(
        calendar: Option<&'a str>,
        rest: &[&'a str],
    ) -> Vec<&'a str> {
        let calendar = match calendar {
            Some(id) => vec!["calendars", id],
            None => vec!["calendar"],
        };
        me(&[calendar.as_slice(), rest].concat())
    }

    /// The refusal of a write that would reach others to an event the
    /// account doesn't organize.
    pub(super) fn not_organizer() -> ApiError {
        ApiError::Refused(
            "Nothing was changed: someone else organizes this event, so \
             Microsoft changes or deletes only the user's own copy of it and \
             tells nobody. Call again with `notify` false, or answer the \
             invitation to tell the organizer"
                .to_owned(),
        )
    }

    /// `when`, an event's start, or its end if `end`, a day if `all_day`.
    pub(super) fn time(
        when: Option<&When>,
        all_day: bool,
        end: bool,
    ) -> Result<EventTime, ApiError> {
        let malformed = || {
            let why = "Microsoft's event has a malformed time";
            ApiError::Refused(why.to_owned())
        };
        let when = when.ok_or_else(malformed)?;
        let at = when.date_time.parse::<civil::DateTime>();
        let at = at.map_err(|_| malformed())?;
        if all_day {
            // Graph's all-day end is the midnight after the last day.
            let date = match end {
                true => at.date().checked_sub(1.day()),
                false => Ok(at.date()),
            };
            return date.map(EventTime::Day).map_err(|_| malformed());
        }
        let zone = match when.time_zone.eq_ignore_ascii_case("UTC") {
            true => Zone::utc(),
            false => zone(&when.time_zone).ok_or_else(malformed)?,
        };
        let at = at.to_zoned(zone.tz().clone()).map_err(|_| malformed())?;
        Ok(EventTime::At(Moment {
            at: at.timestamp(),
            offset: at.offset(),
        }))
    }

    /// The zone Graph names `name`: a Windows zone, as CLDR maps it, or an
    /// IANA one.
    pub(super) fn zone(name: &str) -> Option<Zone> {
        match name {
            "tzone://Microsoft/Utc" => Some(Zone::utc()),
            name => Zone::get(zones::iana(name).unwrap_or(name)),
        }
    }

    /// `zone`'s name as Graph takes it: its Windows zone's, where CLDR maps
    /// one, else its own.
    pub(super) fn zone_name(zone: &Zone) -> &str {
        zones::windows(zone.name()).unwrap_or(zone.name())
    }

    /// `date`, an all-day event's first day, or its last if `end`, as
    /// Graph takes it: at midnight in UTC, an end the midnight after.
    pub(super) fn midnight(date: civil::Date, end: bool) -> Value {
        let date = match end {
            true => date.checked_add(1.day()).unwrap_or(date),
            false => date,
        };
        let at = date.strftime("%Y-%m-%dT00:00:00").to_string();
        json!({ "dateTime": at, "timeZone": "UTC" })
    }

    /// `span`'s start and end, as Graph takes them, and its recurrence if it
    /// repeats.
    pub(super) fn span(span: &Span) -> (Value, Value, Option<Value>) {
        match span {
            Span::Days {
                first,
                last,
                repeat,
            } => {
                let recurrence = repeat.as_ref();
                let recurrence =
                    recurrence.map(|r| self::recurrence(r, *first));
                (midnight(*first, false), midnight(*last, true), recurrence)
            }
            Span::At {
                start,
                end,
                zone,
                repeat,
            } => {
                let recurrence = repeat.as_ref().map(|rule| {
                    let first = span.first_day();
                    in_zone(recurrence(rule, first), zone)
                });
                (zoned(*start, zone), zoned(*end, zone), recurrence)
            }
        }
    }

    /// `at`, as a civil time in `zone`.
    fn zoned(at: Timestamp, zone: &Zone) -> Value {
        let at = zone.tz().to_datetime(at);
        let at = at.strftime("%Y-%m-%dT%H:%M:%S").to_string();
        json!({ "dateTime": at, "timeZone": zone_name(zone) })
    }

    /// `recurrence`, whose range's dates are in `zone`.
    fn in_zone(mut recurrence: Value, zone: &Zone) -> Value {
        recurrence["range"]["recurrenceTimeZone"] = json!(zone_name(zone));
        recurrence
    }

    /// `kept`, a series' recurrence as Graph has it, for the series moved to
    /// `span`: its pattern and its range's dates stay, from `span`'s first
    /// day, in its zone.
    pub(super) fn moved(
        kept: Option<&Value>,
        span: &Span,
    ) -> Result<Value, ApiError> {
        let Some(mut kept) = kept.filter(|kept| kept.is_object()).cloned()
        else {
            let why = "Microsoft's series has no recurrence";
            return Err(ApiError::Refused(why.to_owned()));
        };
        kept["range"]["startDate"] = json!(span.first_day().to_string());
        Ok(match span.zone() {
            Some(zone) => in_zone(kept, zone),
            None => kept,
        })
    }

    /// `rule`, as Graph takes it, of a series whose first occurrence is on
    /// `first`. Its weeks start on Monday, as at Google.
    pub(super) fn recurrence(rule: &Recurrence, first: civil::Date) -> Value {
        let interval = rule.interval.get();
        let pattern = match rule.pattern {
            Pattern::Daily => json!({ "type": "daily", "interval": interval }),
            Pattern::Weekly(days) => json!({
                "type": "weekly",
                "interval": interval,
                "daysOfWeek": days.iter().map(day).collect::<Vec<_>>(),
                "firstDayOfWeek": "monday",
            }),
            Pattern::MonthlyOnDay => json!({
                "type": "absoluteMonthly",
                "interval": interval,
                "dayOfMonth": first.day(),
            }),
            Pattern::MonthlyOnWeekday { week, day: weekday } => json!({
                "type": "relativeMonthly",
                "interval": interval,
                "daysOfWeek": [day(weekday)],
                "index": week,
            }),
            Pattern::Yearly => json!({
                "type": "absoluteYearly",
                "interval": interval,
                "dayOfMonth": first.day(),
                "month": first.month(),
            }),
        };
        let start = first.to_string();
        let range = match rule.end {
            SeriesEnd::Never => json!({ "type": "noEnd", "startDate": start }),
            SeriesEnd::Until(until) => json!({
                "type": "endDate",
                "startDate": start,
                "endDate": until.to_string(),
            }),
            SeriesEnd::Count(count) => json!({
                "type": "numbered",
                "startDate": start,
                "numberOfOccurrences": count.get(),
            }),
        };
        json!({ "pattern": pattern, "range": range })
    }

    /// `day`, as Graph names it.
    fn day(day: Weekday) -> &'static str {
        match day {
            Weekday::Monday => "monday",
            Weekday::Tuesday => "tuesday",
            Weekday::Wednesday => "wednesday",
            Weekday::Thursday => "thursday",
            Weekday::Friday => "friday",
            Weekday::Saturday => "saturday",
            Weekday::Sunday => "sunday",
        }
    }

    /// `text`, as an event's body.
    pub(super) fn text(text: &str) -> Value {
        json!({ "contentType": "text", "content": text })
    }

    /// `address`, as an attendee of `kind`.
    pub(super) fn attendee(address: &Address, kind: &str) -> Value {
        let mut email = json!({ "address": address.address() });
        if let Some(name) = address.name() {
            email["name"] = json!(name);
        }
        json!({ "emailAddress": email, "type": kind })
    }

    pub(super) fn response(status: Option<&Status>) -> Response {
        let response = status.and_then(|status| status.response.as_deref());
        match response {
            Some("accepted" | "organizer") => Response::Accepted,
            Some("declined") => Response::Declined,
            Some("tentativelyAccepted") => Response::Tentative,
            _ => Response::NeedsAction,
        }
    }
}

#[cfg(test)]
mod test {
    use std::num::NonZeroU32;

    use jiff::{
        Timestamp,
        civil::{Date, date},
        tz::Offset,
    };
    use lexe_bot_core::{
        ids::{ConnectionId, HomeId},
        log::{ConnectionProvider, ConnectionState},
    };
    use lexe_byte_array::ByteArray;
    use reqwest::StatusCode;

    use super::*;
    use crate::{
        connections::calendar::{Week, Weekdays},
        test_utils::{
            connections::FakeConnections,
            microsoft::{
                FakeMicrosoft, GraphCall, GraphFailure, MicrosoftAccount,
                calendar::Told,
            },
        },
    };

    const HOUR: i64 = 60 * 60;
    const DAY: i64 = 24 * HOUR;
    const WEEK: i64 = 7 * DAY;

    /// Carol's Outlook calendars, at a fake Microsoft.
    struct World {
        microsoft: FakeMicrosoft,
        calendar: OutlookCalendar,
    }

    impl World {
        async fn new() -> Self {
            Self::granting(&["Calendars.ReadWrite"]).await
        }

        /// As [`Self::new`], the connection granting `scopes`.
        async fn granting(scopes: &[&str]) -> Self {
            let microsoft = FakeMicrosoft::start().await;
            microsoft.grant(&carol(), scopes);
            let api = format!("{}/microsoft", microsoft.url);
            let connections = Arc::new(FakeConnections::new(&api));
            let connection = Connection {
                id: ConnectionId::from_array([1; 16]),
                home: HomeId::from_array([1; 16]),
                provider: ConnectionProvider::Microsoft,
                address: carol().address,
                grants: vec![Grant::Calendar],
                state: ConnectionState::Connected,
            };
            let token = microsoft.access_token(&carol());
            connections.add(connection.clone(), Ok(token));
            let http = reqwest::Client::new();
            let calendar = OutlookCalendar::new(connections, connection, http);
            Self {
                microsoft,
                calendar: calendar.unwrap(),
            }
        }

        /// The calls to Graph so far whose method and path hold `call`.
        fn calls(&self, call: &str) -> Vec<GraphCall> {
            let calls = self.microsoft.calls().into_iter();
            calls
                .filter(|c| format!("{} {}", c.method, c.path).contains(call))
                .collect()
        }

        /// Changes event `id` of the main calendar as `change` says.
        async fn update(
            &self,
            id: &str,
            change: EventChange,
            notify: bool,
        ) -> Result<Wrote<Event>, ApiError> {
            self.calendar.update(None, id, &change, notify).await
        }

        /// What Graph mailed others.
        fn told(&self) -> Vec<Told> {
            self.microsoft.told(&carol())
        }
    }

    fn carol() -> MicrosoftAccount {
        let id = "00000000-0000-0000-66f3-3332eca7ea81";
        MicrosoftAccount::personal(id, "carol@outlook.com")
    }

    /// `secs` after 2027-01-15T08:00:00Z.
    fn at(secs: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + secs).unwrap()
    }

    /// The tools' time `secs` after 2027-01-15T08:00:00Z, in UTC.
    fn moment(secs: i64) -> EventTime {
        EventTime::At(Moment {
            at: at(secs),
            offset: Offset::UTC,
        })
    }

    /// A span from `start` to `end` seconds after 2027-01-15T08:00:00Z, in
    /// UTC, that doesn't repeat.
    fn span(start: i64, end: i64) -> Span {
        Span::At {
            start: at(start),
            end: at(end),
            zone: Zone::utc(),
            repeat: None,
        }
    }

    /// An event of `subject` for an hour from `secs`, as Graph has one.
    fn graph_event(subject: &str, secs: i64) -> Value {
        let when = |secs| {
            let at = at(secs).strftime("%Y-%m-%dT%H:%M:%S.0000000");
            json!({ "dateTime": at.to_string(), "timeZone": "UTC" })
        };
        json!({
            "subject": subject,
            "start": when(secs),
            "end": when(secs + HOUR),
        })
    }

    /// An all-day event of `subject`, from `first` to `last`, as Graph has
    /// one.
    fn all_day(subject: &str, first: Date, last: Date) -> Value {
        let midnight = |day: Date| {
            let at = day.strftime("%Y-%m-%dT00:00:00.0000000").to_string();
            json!({ "dateTime": at, "timeZone": "UTC" })
        };
        json!({
            "subject": subject,
            "start": midnight(first),
            "end": midnight(last.tomorrow().unwrap()),
            "isAllDay": true,
        })
    }

    /// An attendee of `kind` at `address`, as Graph has one.
    fn attendee(address: &str, kind: &str) -> Value {
        json!({
            "emailAddress": { "name": address, "address": address },
            "type": kind,
        })
    }

    /// Dan's invitation of Carol and Bob, a day on, as Carol's calendar
    /// has it.
    fn invitation() -> Value {
        let mut event = graph_event("Planning", DAY);
        let dan = "dan@contoso.example";
        event["organizer"] = json!({ "emailAddress": { "address": dan } });
        event["attendees"] = json!([
            attendee("carol@outlook.com", "required"),
            attendee("bob@example.com", "optional"),
        ]);
        event
    }

    fn told(what: &'static str, event: &str, to: &[&str]) -> Told {
        let to = to.iter().map(|to| to.to_string()).collect();
        let event = event.to_owned();
        Told { what, event, to }
    }

    fn answer(response: Response) -> EventChange {
        EventChange {
            response: Some(response),
            ..EventChange::default()
        }
    }

    fn retitle(title: &str) -> EventChange {
        EventChange {
            title: Some(title.to_owned()),
            ..EventChange::default()
        }
    }

    /// The calendars say which is the account's main one, and which it may
    /// change.
    #[tokio::test]
    async fn calendars_say_which_is_main_and_which_can_change() {
        let world = World::new().await;
        let team = world.microsoft.add_calendar(&carol(), "Team", false);
        let calendars = world.calendar.calendars().await.unwrap();
        let listed = calendars
            .iter()
            .map(|c| (c.name.as_str(), c.primary, c.writable))
            .collect::<Vec<_>>();
        assert_eq!(listed, [("Calendar", true, true), ("Team", false, false)]);
        assert_eq!(calendars[1].id, team);
    }

    /// A window holds each occurrence of a repeating event that overlaps
    /// it, and an all-day event as its days, in start order; words are
    /// found in a title, a place or a body.
    #[tokio::test]
    async fn a_window_holds_each_occurrence_of_a_series() {
        let world = World::new().await;
        let mut standup = graph_event("Standup", 0);
        let body = "<p>Weekly <b>sync</b> &amp; plans</p>";
        standup["body"] = json!({ "contentType": "html", "content": body });
        standup["recurrence"] = json!({
            "pattern": {
                "type": "weekly",
                "interval": 1,
                "daysOfWeek": ["friday"],
            },
            "range": {
                "type": "numbered",
                "startDate": "2027-01-15",
                "numberOfOccurrences": 4,
            },
        });
        let series = world.microsoft.add_event(&carol(), None, standup);
        let mut holiday =
            all_day("Holiday", date(2027, 1, 25), date(2027, 1, 26));
        holiday["location"] = json!({ "displayName": "Lisbon" });
        world.microsoft.add_event(&carol(), None, holiday);
        let later = graph_event("Later", 5 * WEEK);
        world.microsoft.add_event(&carol(), None, later);

        // The first standup ends before the window, and the fourth starts
        // as it ends.
        let query = EventQuery {
            calendar: None,
            from: at(DAY),
            to: at(3 * WEEK),
            text: None,
            limit: 10,
        };
        let events = world.calendar.events(&query).await.unwrap();
        let found = events
            .iter()
            .map(|e| (e.title.as_str(), e.start, e.repeats.clone()))
            .collect::<Vec<_>>();
        let holiday = EventTime::Day(date(2027, 1, 25));
        let of_series = || Repeats::Occurrence {
            series: series.clone(),
        };
        assert_eq!(
            found,
            [
                ("Standup", moment(WEEK), of_series()),
                ("Holiday", holiday, Repeats::Once),
                ("Standup", moment(2 * WEEK), of_series()),
            ]
        );
        assert_eq!(events[0].id, format!("{series}.1"));
        assert_eq!(events[0].end, moment(WEEK + HOUR));
        assert_eq!(
            events[0].description.as_deref(),
            Some("Weekly sync & plans")
        );
        assert_eq!(events[1].end, EventTime::Day(date(2027, 1, 26)));
        assert_eq!(events[1].location.as_deref(), Some("Lisbon"));
        let view = world.calls("calendarView");
        assert_eq!(
            view[0].param("startDateTime"),
            Some("2027-01-16T08:00:00Z")
        );
        assert_eq!(view[0].param("$top"), Some("10"));

        // Words are looked for in pages of events, as Graph finds none.
        let words = |text: &str| EventQuery {
            text: Some(text.to_owned()),
            ..query.clone()
        };
        let titles = async |text| {
            let found = world.calendar.events(&words(text)).await.unwrap();
            found.into_iter().map(|e| e.title).collect::<Vec<_>>()
        };
        assert_eq!(titles("SYNC plans").await, ["Standup", "Standup"]);
        assert_eq!(titles("lisbon").await, ["Holiday"]);
        assert_eq!(titles("standup lisbon").await, Vec::<String>::new());
        let view = world.calls("calendarView");
        assert_eq!(view[1].param("$top"), Some("100"));
    }

    /// A new event invites its attendees, as Graph always does, so one
    /// that is to tell nobody can't have any. An all-day event is at
    /// midnight, ending the day after its last.
    #[tokio::test]
    async fn a_new_event_invites_its_attendees() {
        let world = World::new().await;
        let bob = Address::parse("Bob <bob@example.com>").unwrap();
        let lunch = NewEvent {
            title: "Lunch".to_owned(),
            span: span(DAY, DAY + HOUR),
            location: Some("Café".to_owned()),
            description: Some("Pizza?".to_owned()),
            attendees: vec![bob],
        };
        let untold = world.calendar.create(None, &lunch, false).await;
        let why = "Nothing was changed: Microsoft emails an event's guests \
                   of every change its organizer makes, so this needs \
                   `notify` true";
        assert_eq!(untold, Err(ApiError::Refused(why.to_owned())));
        assert!(world.calls("POST").is_empty());

        let created = world.calendar.create(None, &lunch, true).await.unwrap();
        let Wrote::Done(created) = created else {
            panic!("Created: {created:?}");
        };
        let organizer = Organizer {
            address: "carol@outlook.com".to_owned(),
            own: true,
        };
        assert_eq!(created.organizer, Some(organizer));
        let bob = Attendee {
            address: "bob@example.com".to_owned(),
            name: Some("Bob".to_owned()),
            response: Response::NeedsAction,
            own: false,
        };
        assert_eq!(created.attendees, [bob]);
        assert_eq!(
            (created.start, created.end),
            (moment(DAY), moment(DAY + HOUR))
        );
        assert_eq!(created.location.as_deref(), Some("Café"));
        assert_eq!(created.description.as_deref(), Some("Pizza?"));
        let invited =
            vec![told("invitation", &created.id, &["bob@example.com"])];
        assert_eq!(world.told(), invited);

        let trip = NewEvent {
            title: "Trip".to_owned(),
            span: Span::Days {
                first: date(2027, 2, 1),
                last: date(2027, 2, 3),
                repeat: None,
            },
            location: None,
            description: None,
            attendees: Vec::new(),
        };
        let trip = world.calendar.create(None, &trip, false).await.unwrap();
        let Wrote::Done(trip) = trip else {
            panic!("Created: {trip:?}");
        };
        let days = (
            EventTime::Day(date(2027, 2, 1)),
            EventTime::Day(date(2027, 2, 3)),
        );
        assert_eq!((trip.start, trip.end), days);
        let kept = world.microsoft.event(&carol(), &trip.id).unwrap();
        assert_eq!(kept["isAllDay"], true);
        assert_eq!(kept["end"]["dateTime"], "2027-02-04T00:00:00.0000000");
        assert_eq!(world.told(), invited);
    }

    /// An answer tells the organizer, unless it is to tell nobody, and the
    /// event then has the account's answer.
    #[tokio::test]
    async fn an_answer_tells_the_organizer_if_asked() {
        let world = World::new().await;
        let id = world.microsoft.add_event(&carol(), None, invitation());
        let accepted = world.update(&id, answer(Response::Accepted), true);
        let Wrote::Done(accepted) = accepted.await.unwrap() else {
            panic!("Not answered");
        };
        let own = accepted.attendees.iter().find(|a| a.own).unwrap();
        assert_eq!(own.response, Response::Accepted);
        let bob = accepted.attendees.iter().find(|a| !a.own).unwrap();
        assert_eq!(bob.response, Response::NeedsAction);
        let dan = Organizer {
            address: "dan@contoso.example".to_owned(),
            own: false,
        };
        assert_eq!(accepted.organizer, Some(dan));
        let to_dan = vec![told("accept", &id, &["dan@contoso.example"])];
        assert_eq!(world.told(), to_dan);

        let tentative = answer(Response::Tentative);
        world.update(&id, tentative, false).await.unwrap();
        let kept = world.microsoft.event(&carol(), &id).unwrap();
        assert_eq!(kept["responseStatus"]["response"], "tentativelyAccepted");
        assert_eq!(world.told(), to_dan);
        let answers = world.calls("POST").into_iter().map(|c| c.path);
        let answers = answers.collect::<Vec<_>>();
        let path = |action| format!("calendar/events/{id}/{action}");
        assert_eq!(answers, [path("accept"), path("tentativelyAccept")]);
    }

    /// An attendee's change or delete would reach only their own copy, so
    /// one that is to tell others is refused, as are an answer with other
    /// changes and an organizer's answer.
    #[tokio::test]
    async fn an_attendee_changes_nothing_for_others() {
        let world = World::new().await;
        let id = world.microsoft.add_event(&carol(), None, invitation());
        let not_organizer = Err(helpers::not_organizer());
        let renamed = world.update(&id, retitle("Mine"), true);
        assert_eq!(renamed.await, not_organizer);
        let both = EventChange {
            response: Some(Response::Declined),
            ..retitle("Mine")
        };
        let both = world.update(&id, both, true).await;
        let why = "Nothing was changed: on Outlook, answer an invitation in a \
                   call that changes nothing else";
        assert_eq!(both, Err(ApiError::Refused(why.to_owned())));
        let deleted = world.calendar.delete(None, &id, true).await;
        assert_eq!(deleted, Err(helpers::not_organizer()));
        assert!(world.calls("PATCH").is_empty());
        assert!(world.calls("POST").is_empty());
        assert!(world.calls("DELETE").is_empty());

        let mut own = graph_event("Review", DAY);
        own["attendees"] = json!([attendee("bob@example.com", "required")]);
        let own = world.microsoft.add_event(&carol(), None, own);
        let answered = world.update(&own, answer(Response::Accepted), true);
        let why = "The account organizes this event, so it has no answer to \
                   give";
        assert_eq!(answered.await, Err(ApiError::Refused(why.to_owned())));
        assert!(world.told().is_empty());
    }

    /// An organizer's change and delete tell the attendees, and those
    /// only added or removed if only they change. Each attendee is kept as
    /// Graph knows them.
    #[tokio::test]
    async fn an_organizers_writes_tell_the_attendees() {
        let world = World::new().await;
        let mut review = graph_event("Review", DAY);
        review["attendees"] = json!([attendee("bob@example.com", "optional")]);
        let id = world.microsoft.add_event(&carol(), None, review);

        let untold = world.update(&id, retitle("Final"), false);
        let why = "Nothing was changed: Microsoft emails an event's guests \
                   of every change its organizer makes, so this needs \
                   `notify` true";
        assert_eq!(untold.await, Err(ApiError::Refused(why.to_owned())));
        let renamed = world.update(&id, retitle("Final"), true);
        let Wrote::Done(renamed) = renamed.await.unwrap() else {
            panic!("Not changed");
        };
        assert_eq!(renamed.title, "Final");
        let mut told_ = vec![told("update", &id, &["bob@example.com"])];
        assert_eq!(world.told(), told_);

        let invite = EventChange {
            attendees: Some(vec![
                Address::parse("bob@example.com").unwrap(),
                Address::parse("Erin <erin@example.com>").unwrap(),
                Address::parse("carol@outlook.com").unwrap(),
            ]),
            ..EventChange::default()
        };
        world.update(&id, invite, true).await.unwrap();
        told_.push(told("update", &id, &["erin@example.com"]));
        assert_eq!(world.told(), told_);
        let kept = world.microsoft.event(&carol(), &id).unwrap();
        let kinds = kept["attendees"].as_array().unwrap().iter();
        let kinds = kinds.map(|a| {
            let address = a["emailAddress"]["address"].as_str().unwrap();
            (address, a["type"].as_str().unwrap())
        });
        let kinds = kinds.collect::<Vec<_>>();
        let expected = [
            ("bob@example.com", "optional"),
            ("erin@example.com", "required"),
        ];
        assert_eq!(kinds, expected);

        let deleted = world.calendar.delete(None, &id, true).await;
        assert_eq!(deleted, Ok(Wrote::Done(())));
        let everyone = ["bob@example.com", "erin@example.com"];
        told_.push(told("cancellation", &id, &everyone));
        assert_eq!(world.told(), told_);
        assert!(world.microsoft.event(&carol(), &id).is_none());
    }

    /// A check refuses as the writes do, in their words, and writes
    /// nothing: an attendee's change or delete that is to tell others, an
    /// answer with other changes, an organizer's answer, and an organizer's
    /// change or delete that is to tell nobody of an event with attendees,
    /// or that adds one.
    #[tokio::test]
    async fn a_check_refuses_as_the_writes_do() {
        let world = World::new().await;
        let invited = world.microsoft.add_event(&carol(), None, invitation());
        let mut review = graph_event("Review", DAY);
        review["attendees"] = json!([attendee("bob@example.com", "required")]);
        let review = world.microsoft.add_event(&carol(), None, review);
        let run = graph_event("Run", 0);
        let alone = world.microsoft.add_event(&carol(), None, run);
        let both = EventChange {
            response: Some(Response::Declined),
            ..retitle("Mine")
        };
        let invite = EventChange {
            attendees: Some(vec![Address::parse("erin@example.com").unwrap()]),
            ..EventChange::default()
        };
        let changes = [
            (&invited, retitle("Mine"), true),
            (&invited, both, true),
            (&review, answer(Response::Accepted), true),
            (&review, retitle("Final"), false),
            (&alone, invite, false),
        ];
        for (id, change, notify) in changes {
            let checked = world.calendar.check(None, id, Some(&change), notify);
            let checked = checked.await;
            assert!(checked.is_err(), "{change:?}");
            let written = world.calendar.update(None, id, &change, notify);
            let written = written.await;
            assert_eq!(written.map(drop), checked, "{change:?}");
        }
        for (id, notify) in [(&invited, true), (&review, false)] {
            let checked = world.calendar.check(None, id, None, notify).await;
            assert!(checked.is_err(), "{id}");
            let deleted = world.calendar.delete(None, id, notify).await;
            assert_eq!(deleted.map(drop), checked, "{id}");
        }
        for write in ["PATCH", "POST", "DELETE"] {
            assert!(world.calls(write).is_empty(), "{write}");
        }
    }

    /// A throttled call says when to try again; Graph's errors say why,
    /// whether a connection without the calendar's scope or another.
    #[tokio::test]
    async fn graphs_calendar_errors_say_why() {
        let world = World::new().await;
        let query = EventQuery {
            calendar: None,
            from: at(0),
            to: at(WEEK),
            text: None,
            limit: 10,
        };
        let throttle = GraphFailure::Throttle { retry_after: 3 };
        world.microsoft.fail_next("calendarView", throttle);
        let later = "Microsoft limits how often lexe.bot calls it; try again \
                     in 3 seconds";
        let throttled = world.calendar.events(&query).await;
        assert_eq!(throttled, Err(ApiError::Later(later.to_owned())));

        let refuse = GraphFailure::Refuse {
            status: StatusCode::BAD_REQUEST,
            code: "ErrorInvalidParameter",
            message: "The value of the parameter is invalid.",
        };
        world.microsoft.fail_next("calendarView", refuse);
        let why = "Microsoft refused: The value of the parameter is invalid.";
        let refused = world.calendar.events(&query).await;
        assert_eq!(refused, Err(ApiError::Refused(why.to_owned())));
        assert_eq!(world.calendar.events(&query).await, Ok(Vec::new()));

        let world = World::granting(&["Mail.ReadWrite"]).await;
        let ungranted = world.calendar.calendars().await;
        let why = "Microsoft says the connection to carol@outlook.com \
                   doesn't grant its calendar: the user must connect \
                   carol@outlook.com's calendar again, in Settings";
        assert_eq!(ungranted, Err(ApiError::Refused(why.to_owned())));
    }

    fn rule(pattern: Pattern, interval: u32, end: SeriesEnd) -> Recurrence {
        let interval = NonZeroU32::new(interval).unwrap();
        Recurrence {
            pattern,
            interval,
            end,
        }
    }

    /// A timed series is sent as civil times in its zone, named as Windows
    /// names it, with its recurrence from its first day there; an all-day
    /// one at midnight in UTC, as any all-day event.
    #[test]
    fn a_series_is_sent_in_its_zone() {
        let la = Zone::get("America/Los_Angeles").unwrap();
        let mon_wed = Weekdays::new([Weekday::Monday, Weekday::Wednesday]);
        let weekly = rule(
            Pattern::Weekly(mon_wed.unwrap()),
            2,
            SeriesEnd::Until(date(2027, 3, 31)),
        );
        // A Monday at 21:00 in Los Angeles, a Tuesday in UTC.
        let span = Span::At {
            start: "2027-03-09T05:00:00Z".parse().unwrap(),
            end: "2027-03-09T06:00:00Z".parse().unwrap(),
            zone: la,
            repeat: Some(weekly.clone()),
        };
        let (start, end, recurrence) = helpers::span(&span);
        let zone = "Pacific Standard Time";
        let in_la = |at: &str| json!({ "dateTime": at, "timeZone": zone });
        assert_eq!(start, in_la("2027-03-08T21:00:00"));
        assert_eq!(end, in_la("2027-03-08T22:00:00"));
        let expected = json!({
            "pattern": {
                "type": "weekly",
                "interval": 2,
                "daysOfWeek": ["monday", "wednesday"],
                "firstDayOfWeek": "monday",
            },
            "range": {
                "type": "endDate",
                "startDate": "2027-03-08",
                "endDate": "2027-03-31",
                "recurrenceTimeZone": zone,
            },
        });
        assert_eq!(recurrence, Some(expected));

        // A zone by its modern name, which CLDR spells otherwise, is sent by
        // its Windows name; one that CLDR doesn't map, by its IANA name.
        let sent = |zone: &str| {
            let span = Span::At {
                start: "2027-03-09T05:00:00Z".parse().unwrap(),
                end: "2027-03-09T06:00:00Z".parse().unwrap(),
                zone: Zone::get(zone).unwrap(),
                repeat: None,
            };
            let (start, _, recurrence) = helpers::span(&span);
            (start, recurrence)
        };
        let in_kolkata = json!({
            "dateTime": "2027-03-09T10:30:00",
            "timeZone": "India Standard Time",
        });
        assert_eq!(sent("Asia/Kolkata"), (in_kolkata, None));
        let in_troll = json!({
            "dateTime": "2027-03-09T05:00:00",
            "timeZone": "Antarctica/Troll",
        });
        assert_eq!(sent("Antarctica/Troll"), (in_troll, None));

        let span = Span::Days {
            first: date(2027, 1, 15),
            last: date(2027, 1, 16),
            repeat: Some(weekly),
        };
        let (start, end, recurrence) = helpers::span(&span);
        let midnight = |day: &str| {
            let at = format!("{day}T00:00:00");
            json!({ "dateTime": at, "timeZone": "UTC" })
        };
        assert_eq!(
            (start, end),
            (midnight("2027-01-15"), midnight("2027-01-17"))
        );
        let recurrence = recurrence.unwrap();
        assert_eq!(recurrence["range"]["startDate"], "2027-01-15");
    }

    /// An event is in the zone its start was written in, which Graph names
    /// by Windows' name or IANA's, though it gives the times in UTC; an
    /// event in a zone the tools don't know has none, and one all day none
    /// either.
    #[tokio::test]
    async fn an_event_is_in_its_original_zone() {
        let world = World::new().await;
        let cases = [
            ("Pacific Standard Time", Some("America/Los_Angeles")),
            ("India Standard Time", Some("Asia/Kolkata")),
            ("Europe/Paris", Some("Europe/Paris")),
            ("UTC", Some("Etc/UTC")),
            ("tzone://Microsoft/Utc", Some("UTC")),
            ("tzone://Microsoft/Custom", None),
        ];
        for (name, zone) in cases {
            let mut event = graph_event("Call", 0);
            event["originalStartTimeZone"] = json!(name);
            let id = world.microsoft.add_event(&carol(), None, event);
            let event = world.calendar.event(None, &id).await.unwrap();
            let zone = zone.map(|zone| Zone::get(zone).unwrap());
            assert_eq!(event.zone, zone, "{name}");
            assert_eq!(event.start, moment(0), "{name}");
        }
        let holiday = all_day("Holiday", date(2027, 1, 25), date(2027, 1, 25));
        let holiday = world.microsoft.add_event(&carol(), None, holiday);
        let holiday = world.calendar.event(None, &holiday).await.unwrap();
        assert_eq!(holiday.zone, None);
    }

    /// A series moved keeps its pattern and its range, which starts on its
    /// new first day, in its new zone; a new rule replaces them.
    #[tokio::test]
    async fn a_moved_series_keeps_its_recurrence() {
        let world = World::new().await;
        // Mondays at 9:00 in Los Angeles, 17:00 in UTC, from 2027-03-01.
        let mut standup = json!({
            "subject": "Standup",
            "start": {
                "dateTime": "2027-03-01T09:00:00",
                "timeZone": "Pacific Standard Time",
            },
            "end": {
                "dateTime": "2027-03-01T09:15:00",
                "timeZone": "Pacific Standard Time",
            },
        });
        standup["recurrence"] = json!({
            "pattern": {
                "type": "weekly",
                "interval": 1,
                "daysOfWeek": ["monday"],
                "firstDayOfWeek": "sunday",
            },
            "range": {
                "type": "endDate",
                "startDate": "2027-03-01",
                "endDate": "2027-03-29",
            },
        });
        let id = world.microsoft.add_event(&carol(), None, standup);

        // To 10:00 in New York.
        let ny = Zone::get("America/New_York").unwrap();
        let moved = EventChange {
            span: Some(Span::At {
                start: "2027-03-01T15:00:00Z".parse().unwrap(),
                end: "2027-03-01T15:15:00Z".parse().unwrap(),
                zone: ny.clone(),
                repeat: None,
            }),
            ..EventChange::default()
        };
        let Wrote::Done(moved) = world.update(&id, moved, false).await.unwrap()
        else {
            panic!("Not moved");
        };
        assert_eq!(moved.zone, Some(ny));
        let kept = world.microsoft.event(&carol(), &id).unwrap();
        let eastern = "Eastern Standard Time";
        let start = json!({
            "dateTime": "2027-03-01T10:00:00.0000000",
            "timeZone": eastern,
        });
        assert_eq!(kept["start"], start);
        assert_eq!(kept["originalStartTimeZone"], eastern);
        let recurrence = &kept["recurrence"];
        assert_eq!(recurrence["pattern"]["daysOfWeek"], json!(["monday"]));
        assert_eq!(recurrence["pattern"]["firstDayOfWeek"], "sunday");
        let range = json!({
            "type": "endDate",
            "startDate": "2027-03-01",
            "endDate": "2027-03-29",
            "recurrenceTimeZone": eastern,
        });
        assert_eq!(recurrence["range"], range);

        // A series without its recurrence isn't moved.
        let mut broken = graph_event("Broken", 0);
        broken["type"] = json!("seriesMaster");
        let broken = world.microsoft.add_event(&carol(), None, broken);
        let change = EventChange {
            span: Some(span(HOUR, 2 * HOUR)),
            ..EventChange::default()
        };
        let why = "Microsoft's series has no recurrence";
        let refused = world.update(&broken, change, false).await;
        assert_eq!(refused, Err(ApiError::Refused(why.to_owned())));
    }

    /// Each pattern and end is Graph's.
    #[test]
    fn a_rule_is_graphs_recurrence() {
        let first = date(2027, 2, 1);
        let three = SeriesEnd::Count(NonZeroU32::new(3).unwrap());
        let first_monday = Pattern::MonthlyOnWeekday {
            week: Week::First,
            day: Weekday::Monday,
        };
        let numbered = json!({
            "type": "numbered",
            "startDate": "2027-02-01",
            "numberOfOccurrences": 3,
        });
        let no_end = json!({ "type": "noEnd", "startDate": "2027-02-01" });
        let cases = [
            (
                rule(Pattern::Daily, 1, SeriesEnd::Never),
                json!({ "type": "daily", "interval": 1 }),
                &no_end,
            ),
            (
                rule(Pattern::MonthlyOnDay, 1, three),
                json!({
                    "type": "absoluteMonthly",
                    "interval": 1,
                    "dayOfMonth": 1,
                }),
                &numbered,
            ),
            (
                rule(first_monday, 3, three),
                json!({
                    "type": "relativeMonthly",
                    "interval": 3,
                    "daysOfWeek": ["monday"],
                    "index": "first",
                }),
                &numbered,
            ),
            (
                rule(Pattern::Yearly, 1, SeriesEnd::Never),
                json!({
                    "type": "absoluteYearly",
                    "interval": 1,
                    "dayOfMonth": 1,
                    "month": 2,
                }),
                &no_end,
            ),
        ];
        for (rule, pattern, range) in cases {
            let recurrence = helpers::recurrence(&rule, first);
            assert_eq!(
                recurrence,
                json!({ "pattern": pattern, "range": range })
            );
        }
    }
}
