//! A calendar, as the agent's calendar tools see one at any provider.

use std::fmt;

use async_trait::async_trait;
use jiff::{Timestamp, civil::Date};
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
    pub location: Option<String>,
    pub description: Option<String>,
    pub organizer: Option<Organizer>,
    pub attendees: Vec<Attendee>,
    /// Whether it is an occurrence of a repeating event.
    pub recurring: bool,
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
    pub start: EventTime,
    pub end: EventTime,
    pub location: Option<String>,
    pub description: Option<String>,
    pub attendees: Vec<Address>,
}

/// A change to an event: each field given replaces the event's.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct EventChange {
    pub title: Option<String>,
    pub start: Option<EventTime>,
    pub end: Option<EventTime>,
    pub location: Option<String>,
    pub description: Option<String>,
    /// Everyone invited besides the account.
    pub attendees: Option<Vec<Address>>,
    /// The account's own answer.
    pub response: Option<Response>,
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

impl Event {
    /// The account's own answer, if it is invited.
    pub fn response(&self) -> Option<Response> {
        let own = self.attendees.iter().find(|attendee| attendee.own)?;
        Some(own.response)
    }

    /// Whether a change to it reaches anyone besides the account, at
    /// `account`: someone else organizes it, or is invited.
    pub fn reaches_others(&self, account: &str) -> bool {
        let other = |address: &str, own: bool| {
            !own && !address.eq_ignore_ascii_case(account)
        };
        let organizer = self.organizer.as_ref();
        organizer.is_some_and(|o| other(&o.address, o.own))
            || self.attendees.iter().any(|a| other(&a.address, a.own))
    }
}
