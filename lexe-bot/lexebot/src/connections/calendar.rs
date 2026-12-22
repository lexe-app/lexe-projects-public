//! A calendar, as the agent's calendar tools see one at any provider.

use std::{
    fmt,
    num::{NonZeroU8, NonZeroU32},
};

use async_trait::async_trait;
use jiff::{
    Timestamp, ToSpan,
    civil::{Date, Weekday},
    tz::TimeZone,
};
use serde::{Deserialize, Serialize};

use super::{ApiError, Moment, Wrote, mail::Address};

/// A connection's calendars, at its provider. A call without a calendar is
/// on the account's main one. A write's error means nothing happened; else
/// [`Wrote`] says what did.
#[async_trait]
pub trait Calendar: Send + Sync {
    /// The calendars the account sees.
    async fn calendars(&self) -> Result<Vec<CalendarInfo>, ApiError>;

    /// The events `query` finds, each occurrence of a repeating event as an
    /// event of its own, in start order.
    async fn events(&self, query: &EventQuery) -> Result<Vec<Event>, ApiError>;

    /// Event `id`.
    async fn event(
        &self,
        calendar: Option<&str>,
        id: &str,
    ) -> Result<Event, ApiError>;

    /// Creates `event`, telling its attendees if `notify`.
    async fn create(
        &self,
        calendar: Option<&str>,
        event: &NewEvent,
        notify: bool,
    ) -> Result<Wrote<Event>, ApiError>;

    /// Changes event `id` as `change` says, telling its attendees if
    /// `notify`.
    async fn update(
        &self,
        calendar: Option<&str>,
        id: &str,
        change: &EventChange,
        notify: bool,
    ) -> Result<Wrote<Event>, ApiError>;

    /// Deletes event `id`, telling its attendees if `notify`.
    async fn delete(
        &self,
        calendar: Option<&str>,
        id: &str,
        notify: bool,
    ) -> Result<Wrote<()>, ApiError>;

    /// Refuses what [`Self::update`] of event `id` as `change` says would
    /// refuse before it writes, or [`Self::delete`] of it with no `change`,
    /// telling its attendees if `notify`. Nothing is written.
    async fn check(
        &self,
        calendar: Option<&str>,
        id: &str,
        change: Option<&EventChange>,
        notify: bool,
    ) -> Result<(), ApiError>;

    /// What the provider says a series does in the months or years that lack
    /// its day, as the 31st or 29 February: words for the model, which call
    /// those months or years "them".
    fn missing_day(&self) -> &'static str;
}

/// A calendar the account sees. Its name is as its owner wrote it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CalendarInfo {
    pub id: String,
    pub name: String,
    /// Whether it is the account's main calendar.
    pub primary: bool,
    /// Whether the account may change its events.
    pub writable: bool,
}

/// A search of a calendar's events, between two moments.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EventQuery {
    pub calendar: Option<String>,
    pub from: Timestamp,
    pub to: Timestamp,
    /// Words to find in the events.
    pub text: Option<String>,
    /// The most events found.
    pub limit: usize,
}

/// An event. Its text is as its organizer wrote it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Event {
    pub id: String,
    pub title: String,
    pub start: EventTime,
    pub end: EventTime,
    /// The zone it is in, if it is at a time and the provider's zone is
    /// known.
    pub zone: Option<Zone>,
    pub location: Option<String>,
    pub description: Option<String>,
    pub organizer: Option<Organizer>,
    pub attendees: Vec<Attendee>,
    pub repeats: Repeats,
}

/// Whether an event repeats, and how its id reaches it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Repeats {
    Once,
    /// It is a repeating event's series, whose id reaches every occurrence.
    Series,
    /// It is one occurrence of the series whose id is `series`.
    Occurrence {
        series: String,
    },
}

/// When an event starts or ends: a day, for an all-day event, whose end is
/// its last day; else a moment, whose end is when it is over.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum EventTime {
    Day(Date),
    At(Moment),
}

/// Who organizes an event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Organizer {
    pub address: String,
    /// Whether it is the account itself.
    pub own: bool,
}

/// Someone invited to an event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Attendee {
    pub address: String,
    pub name: Option<String>,
    pub response: Response,
    /// Whether it is the account itself.
    pub own: bool,
}

/// An attendee's answer to an invitation.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    Accepted,
    Declined,
    Tentative,
    NeedsAction,
}

/// An event to create.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NewEvent {
    pub title: String,
    pub span: Span,
    pub location: Option<String>,
    pub description: Option<String>,
    pub attendees: Vec<Address>,
}

/// When an event is, and how it repeats, if it does: then this is its
/// first occurrence, which is on its rule.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Span {
    /// Whole days, `first` to `last`, repeating by date.
    Days {
        first: Date,
        last: Date,
        repeat: Option<Recurrence>,
    },
    /// From `start` until `end`, in `zone`, which it keeps: it repeats at
    /// the civil time `start` has there, which it keeps when the clocks
    /// change. Its days and its until-day are the zone's.
    At {
        start: Timestamp,
        end: Timestamp,
        zone: Zone,
        repeat: Option<Recurrence>,
    },
}

/// How a series repeats: on `pattern`'s days of every `interval`th day,
/// week, month or year, from its first occurrence until `end`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Recurrence {
    pub pattern: Pattern,
    pub interval: NonZeroU32,
    pub end: SeriesEnd,
}

/// The days a series falls on.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Pattern {
    Daily,
    Weekly(Weekdays),
    /// On the first occurrence's day of the month.
    MonthlyOnDay,
    /// On one weekday of a week of the month, as on its first Monday.
    MonthlyOnWeekday {
        week: Week,
        day: Weekday,
    },
    /// On the first occurrence's date.
    Yearly,
}

/// Which of a month's weekdays of one kind.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Week {
    First,
    Second,
    Third,
    Fourth,
    Last,
}

/// Days of the week, at least one.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Weekdays(NonZeroU8);

/// When a series ends.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SeriesEnd {
    Never,
    /// With its last occurrence on or before this day.
    Until(Date),
    /// After this many occurrences.
    Count(NonZeroU32),
}

/// A time zone of the IANA database.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Zone(TimeZone);

/// A change to an event: each field given replaces the event's.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EventChange {
    pub title: Option<String>,
    /// When it is. Its `repeat` replaces the event's rule; without one, a
    /// single event stays one, and a series keeps its rule, moved with it
    /// to its new first day and time.
    pub span: Option<Span>,
    pub location: Option<String>,
    pub description: Option<String>,
    /// Everyone invited besides the account.
    pub attendees: Option<Vec<Address>>,
    /// The account's own answer.
    pub response: Option<Response>,
}

/// The refusal of a guest's write that is to tell others, and does more than
/// answer, to an event that someone else organizes.
pub fn not_organizer() -> ApiError {
    ApiError::Refused(
        "Nothing was changed: someone else organizes this event, so only the \
         user's answer to it reaches anyone. To tell the organizer, answer \
         the invitation or write to them. To change or delete the user's own \
         copy alone, call again with `notify` false."
            .to_owned(),
    )
}

impl EventChange {
    /// Whether it gives the account's answer and changes nothing else.
    pub fn only_answers(&self) -> bool {
        let answer = Self {
            response: self.response,
            ..Self::default()
        };
        self.response.is_some() && *self == answer
    }
}

impl EventTime {
    /// `text`: a date, such as `2026-11-20`, or an RFC 3339 time with an
    /// offset.
    pub fn parse(text: &str) -> Result<Self, String> {
        match text.len() == 10 {
            true => text.parse::<Date>().map(Self::Day).map_err(|_| {
                format!("{text:?} isn't a date, such as 2026-11-20")
            }),
            false => Moment::parse(text).map(Self::At),
        }
    }
}

impl fmt::Display for EventTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Day(date) => write!(f, "{date}"),
            Self::At(at) => write!(f, "{at}"),
        }
    }
}

impl Span {
    pub fn start(&self) -> EventTime {
        match self {
            Self::Days { first, .. } => EventTime::Day(*first),
            Self::At { start, zone, .. } => EventTime::At(zone.moment(*start)),
        }
    }

    pub fn end(&self) -> EventTime {
        match self {
            Self::Days { last, .. } => EventTime::Day(*last),
            Self::At { end, zone, .. } => EventTime::At(zone.moment(*end)),
        }
    }

    pub fn zone(&self) -> Option<&Zone> {
        match self {
            Self::Days { .. } => None,
            Self::At { zone, .. } => Some(zone),
        }
    }

    /// Its rule, if it is a series' first occurrence.
    pub fn repeat(&self) -> Option<&Recurrence> {
        match self {
            Self::Days { repeat, .. } | Self::At { repeat, .. } =>
                repeat.as_ref(),
        }
    }

    /// The day it starts on, in its zone if it is at a time.
    pub fn first_day(&self) -> Date {
        match self {
            Self::Days { first, .. } => *first,
            Self::At { start, zone, .. } =>
                zone.tz().to_datetime(*start).date(),
        }
    }
}

impl Pattern {
    /// The first day from `day` that it falls on: `day` itself if it
    /// falls on its first occurrence's day of the month or date; `None`
    /// past the last date.
    pub fn first_from(self, day: Date) -> Option<Date> {
        match self {
            Self::Daily | Self::MonthlyOnDay | Self::Yearly => Some(day),
            Self::Weekly(days) => {
                let mut week = day.series(1.day()).take(7);
                week.find(|day| days.contains(day.weekday()))
            }
            // This month's, else the next's, as every month has one.
            Self::MonthlyOnWeekday { week, day: weekday } => {
                let months = day.first_of_month().series(1.month()).take(2);
                let found = months.map(|month| {
                    month.nth_weekday_of_month(week.nth(), weekday).ok()
                });
                found.flatten().find(|found| *found >= day)
            }
        }
    }
}

impl Week {
    /// Which of the month's weekdays it is: from 1 for the first, -1 for the
    /// last.
    pub fn nth(self) -> i8 {
        match self {
            Self::First => 1,
            Self::Second => 2,
            Self::Third => 3,
            Self::Fourth => 4,
            Self::Last => -1,
        }
    }
}

impl Weekdays {
    /// `days`, unless there are none.
    pub fn new(days: impl IntoIterator<Item = Weekday>) -> Option<Self> {
        let bit = |day: Weekday| 1 << day.to_monday_zero_offset();
        let bits = days.into_iter().fold(0, |bits, day| bits | bit(day));
        NonZeroU8::new(bits).map(Self)
    }

    pub fn contains(self, day: Weekday) -> bool {
        self.0.get() & 1 << day.to_monday_zero_offset() != 0
    }

    /// Its days, Monday first.
    pub fn iter(self) -> impl Iterator<Item = Weekday> {
        let week = Weekday::Monday.cycle_forward().take(7);
        week.filter(move |day| self.contains(*day))
    }
}

impl Zone {
    /// The zone `name` names, in any case, as Europe/Berlin.
    pub fn get(name: &str) -> Option<Self> {
        let zone = TimeZone::get(name).ok()?;
        zone.iana_name().is_some().then_some(Self(zone))
    }

    pub fn utc() -> Self {
        Self(TimeZone::UTC)
    }

    /// Its name, as the database spells it.
    pub fn name(&self) -> &str {
        self.0.iana_name().expect("A zone of the database")
    }

    pub fn tz(&self) -> &TimeZone {
        &self.0
    }

    /// `at`, told at the zone's offset then.
    pub fn moment(&self, at: Timestamp) -> Moment {
        let offset = self.0.to_offset(at);
        Moment { at, offset }
    }
}

impl fmt::Display for Zone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl Event {
    /// The account's own answer, if it is invited.
    pub fn response(&self) -> Option<Response> {
        let own = self.attendees.iter().find(|attendee| attendee.own)?;
        Some(own.response)
    }

    /// Whether someone else organizes it, so that the account is a guest:
    /// only its answer reaches anyone, and any other change or a delete is
    /// of its own copy alone.
    pub fn someone_elses(&self) -> bool {
        self.organizer
            .as_ref()
            .is_some_and(|organizer| !organizer.own)
    }

    /// Whom a change to it reaches besides the account, at `account`: its
    /// organizer, if someone else, and each attendee who isn't the account,
    /// by address, in lowercase, sorted, each once.
    pub fn guests(&self, account: &str) -> Vec<String> {
        let organizer = self.organizer.iter().map(|o| (&o.address, o.own));
        let attendees = self.attendees.iter().map(|a| (&a.address, a.own));
        let mut guests = organizer
            .chain(attendees)
            .filter(|(address, own)| {
                !own && !address.eq_ignore_ascii_case(account)
            })
            .map(|(address, _)| address.to_ascii_lowercase())
            .collect::<Vec<_>>();
        guests.sort();
        guests.dedup();
        guests
    }

    /// Whether a change to it reaches anyone besides the account, at
    /// `account`: someone else organizes it, or is invited.
    pub fn reaches_others(&self, account: &str) -> bool {
        !self.guests(account).is_empty()
    }
}
