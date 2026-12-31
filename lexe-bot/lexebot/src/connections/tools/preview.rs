//! What the card that asks for a new event, or for a change or a delete of
//! one, says, as the tool knows it from the call, or from the event as the
//! provider has it, in plain English lines whose forms a client can lay out:
//!
//! 1. Which event: its title, then ` · ` and when it starts, or, of a new one,
//!    when it is.
//! 2. Whom the call emails, if anyone: `Note: ` and a sentence. It comes second
//!    so that an older app, which keeps a preview's first four lines, never
//!    drops it. Two guests or more end it as a list that a client can lay out:
//!    after `: `, apart by `, `, with ` and N more` past the first few.
//! 3. What the call does, a line each: `Label: value` for what it sets, as
//!    `Time: <as it is> → <as it will be>`, and a sentence for the rest. A
//!    delete of an event that doesn't repeat has none, as the card's title says
//!    what it does. A new event has a line for each thing it has besides its
//!    title and time, as `Place: <where>`.
//! 4. That the call emails nobody though the event has guests, if so, in a
//!    sentence, which first says if the call reaches only the user's own copy
//!    of the event.
//!
//! What a stranger or the model wrote (a title, a place, a description, an
//! address) is made one line, inside a line that starts with the tool's own
//! words, so that it can't pass for a line or a label of its own; and each
//! `→` in a title, a place or a description in a field is made `->`, so that
//! a field holds one ` → ` at most.

use std::{fmt, iter};

use jiff::{
    Zoned,
    civil::{Date, Weekday},
    tz::TimeZone,
};
use lexe_bot_core::text;

use super::{PlannedCreate, PlannedDelete, PlannedUpdate};
use crate::connections::{
    Moment,
    calendar::{
        Event, EventTime, NewEvent, Pattern, Repeats, Response, SeriesEnd,
        Span, Week, Zone,
    },
    mail::Address,
};

/// The most characters of a title or a place shown.
const MAX_CHARS: usize = 80;
/// How many addresses a list shows before it says how many more.
const MAX_ADDRESSES: usize = 3;
/// A day, as `Fri, Dec 18, 2026`.
const DAY: &str = "%a, %b %-d, %Y";
/// A time of day, as `3:00 PM`.
const CLOCK: &str = "%-I:%M %p";

/// What a card that asks for the new event `planned` says: its title and
/// when it is, for a user in zone `user`, if known; whom the call invites;
/// and what else the event has, a line each.
pub(super) fn create(planned: &PlannedCreate, user: Option<&Zone>) -> String {
    let NewEvent {
        title,
        span,
        location,
        description,
        attendees: _,
    } = &planned.event;
    let told = shown(planned.invited().map(Address::address));
    // A guest is always told of the event they are invited to.
    let emailed = emails(!told.is_empty(), true, &told);
    let place = location.as_deref().and_then(side);
    let description = description.as_deref().and_then(one_line);
    // The description is last, as it alone can be long enough for the cap on
    // a whole preview to cut it.
    let has = [
        repeats(span, user),
        place.map(|place| format!("Place: {place}")),
        description.map(|description| format!("Description: {description}")),
    ];
    let which = named(title, &When::span(span, user).to_string());
    card(which, emailed, has.into_iter().flatten())
}

/// What a card that asks for `planned` says: which event, for a user in
/// zone `user`, if known; whom the change emails; and what it does.
pub(super) fn update(planned: &PlannedUpdate, user: Option<&Zone>) -> String {
    let PlannedUpdate {
        reached,
        notify,
        change,
        event,
        invited,
        others,
        ..
    } = planned;
    let answers_only = change.only_answers();
    let organizer = event.organizer.as_ref().filter(|organizer| {
        !organizer.own
            && !organizer.address.eq_ignore_ascii_case(&reached.address)
    });
    let organizer = organizer.and_then(|organizer| address(&organizer.address));
    let guests = event.guests(&reached.address);
    let told = shown(guests.iter().chain(invited));

    // A call that gives only an answer tells the organizer alone.
    let emailed = match organizer {
        Some(organizer) if answers_only && *others => Some(Emailed::Someone(
            format!("Emails your answer to the organizer, {organizer}"),
        )),
        Some(_) if answers_only && !notify => Some(Emailed::Nobody(
            "Doesn't email your answer to the organizer".to_owned(),
        )),
        _ if planned.own_copy() => Some(Emailed::Nobody(
            match change.response {
                Some(_) =>
                    "Changes only your copy of the event, but for your \
                     answer. Nobody is emailed",
                None =>
                    "Changes only your copy of the event. Nobody is emailed",
            }
            .to_owned(),
        )),
        _ => emails(*others, *notify, &told),
    };
    card(which(event, user), emailed, changes(planned, user))
}

/// As [`update`], for a delete.
pub(super) fn delete(planned: &PlannedDelete, user: Option<&Zone>) -> String {
    let PlannedDelete {
        reached,
        notify,
        event,
        others,
        ..
    } = planned;
    let does = match event.repeats {
        Repeats::Once => None,
        Repeats::Series => Some("Deletes every occurrence"),
        Repeats::Occurrence { .. } => Some("Deletes this occurrence"),
    };
    let told = shown(event.guests(&reached.address));
    let emailed = match planned.own_copy() {
        true => Some(Emailed::Nobody(
            "Removes it from your calendar only. Nobody is emailed".to_owned(),
        )),
        false => emails(*others, *notify, &told),
    };
    card(which(event, user), emailed, does.map(str::to_owned))
}

/// Whom a call emails, in a sentence.
enum Emailed {
    /// Someone, which the user should know before answering.
    Someone(String),
    /// Nobody.
    Nobody(String),
}

/// A card's lines: `which` event; whom the call emails, if anyone, as a
/// note; what it `does`, a line each, if the card's title doesn't say it;
/// and that it emails nobody, where `emailed` says so.
fn card(
    which: String,
    emailed: Option<Emailed>,
    does: impl IntoIterator<Item = String>,
) -> String {
    let (note, nobody) = match emailed {
        Some(Emailed::Someone(whom)) => (Some(format!("Note: {whom}")), None),
        Some(Emailed::Nobody(nobody)) => (None, Some(nobody)),
        None => (None, None),
    };
    let lines = iter::once(which).chain(note).chain(does).chain(nobody);
    lines.collect::<Vec<_>>().join("\n")
}

/// Which event it is: its title, then ` · ` and when it starts.
fn which(event: &Event, user: Option<&Zone>) -> String {
    let start = starts(event, user);
    let when = match event.repeats {
        Repeats::Once => start,
        Repeats::Series => format!("a repeating event, first on {start}"),
        Repeats::Occurrence { .. } =>
            format!("{start} (an occurrence of a repeating event)"),
    };
    named(&event.title, &when)
}

/// The line that names an event: its `title`, then ` · ` and `when`.
fn named(title: &str, when: &str) -> String {
    match text::cut_label(title, MAX_CHARS) {
        Some(title) => format!("“{title}” · {when}"),
        None => format!("An untitled event · {when}"),
    }
}

/// When `event` starts, for a user in zone `user`, if known.
fn starts(event: &Event, user: Option<&Zone>) -> String {
    match event.start {
        EventTime::Day(day) => format!("{} (all day)", day.strftime(DAY)),
        EventTime::At(at) => {
            let (at, named) = zoned(at, event.zone.as_ref(), user);
            format!("{}, {}{named}", at.strftime(DAY), at.strftime(CLOCK))
        }
    }
}

/// What `planned` does, a line each, in a fixed order.
fn changes(planned: &PlannedUpdate, user: Option<&Zone>) -> Vec<String> {
    let PlannedUpdate {
        change,
        event,
        repeat,
        invited,
        uninvited,
        ..
    } = planned;
    let mut lines = Vec::new();
    if let Some(title) = &change.title {
        let quoted = |title: &str| Some(format!("“{}”", side(title)?));
        lines.push(field("Title", quoted(&event.title), quoted(title)));
    }
    if let Some(to) = change.span.as_ref().filter(|to| moves(event, to)) {
        lines.push(time(event, to, user));
    }
    if *repeat {
        lines.push("Changes how the event repeats".to_owned());
    }
    if let Some(location) = &change.location {
        let was = event.location.as_deref().and_then(side);
        lines.push(field("Place", was, side(location)));
    }
    if let Some(description) = &change.description {
        let removes = description.trim().is_empty();
        let line = match removes {
            true => "Removes the description",
            false => "New description",
        };
        lines.push(line.to_owned());
    }
    let invited = shown(invited);
    if !invited.is_empty() {
        lines.push(format!("Invites: {}", list(&invited)));
    }
    let uninvited = shown(uninvited);
    if !uninvited.is_empty() {
        lines.push(format!("Uninvites: {}", list(&uninvited)));
    }
    if let Some(response) = change.response {
        lines.push(format!("Answers: {}", answer(response)));
    }
    if lines.is_empty() {
        lines.push("Changes nothing".to_owned());
    }
    lines
}

/// How a new event at `span` repeats, if it does: `Repeats: every 2 weeks on
/// Mon and Wed, until Fri, Mar 5, 2027`. Its days are those of its own zone,
/// which is named if the user's, `user`, is known and another.
fn repeats(span: &Span, user: Option<&Zone>) -> Option<String> {
    let rule = span.repeat()?;
    let first = span.first_day();
    let (unit, on) = match rule.pattern {
        Pattern::Daily => ("day", String::new()),
        Pattern::Weekly(days) => {
            let days = days.iter().map(short).collect::<Vec<_>>();
            let days = match &days[..] {
                [days @ .., last] if !days.is_empty() =>
                    format!("{} and {last}", days.join(", ")),
                _ => days.concat(),
            };
            ("week", format!(" on {days}"))
        }
        Pattern::MonthlyOnDay => ("month", format!(" on day {}", first.day())),
        Pattern::MonthlyOnWeekday { week, day } => {
            let week = match week {
                Week::First => "first",
                Week::Second => "second",
                Week::Third => "third",
                Week::Fourth => "fourth",
                Week::Last => "last",
            };
            ("month", format!(" on the {week} {}", short(day)))
        }
        Pattern::Yearly =>
            ("year", format!(" on {}", first.strftime("%b %-d"))),
    };
    let every = match rule.interval.get() {
        1 => format!("every {unit}"),
        interval => format!("every {interval} {unit}s"),
    };
    let zone = span
        .zone()
        .filter(|zone| user.is_some_and(|user| user != *zone));
    let zone = zone.map_or_else(String::new, |zone| format!(" ({zone})"));
    let end = match rule.end {
        SeriesEnd::Never => String::new(),
        SeriesEnd::Until(day) => format!(", until {}", day.strftime(DAY)),
        SeriesEnd::Count(count) if count.get() == 1 => ", once".to_owned(),
        SeriesEnd::Count(count) => format!(", {count} times"),
    };
    Some(format!("Repeats: {every}{on}{zone}{end}"))
}

/// `day`, as `Mon`.
fn short(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "Mon",
        Weekday::Tuesday => "Tue",
        Weekday::Wednesday => "Wed",
        Weekday::Thursday => "Thu",
        Weekday::Friday => "Fri",
        Weekday::Saturday => "Sat",
        Weekday::Sunday => "Sun",
    }
}

/// A title or a place, `text`, as a side of a field: made [`one_line`], cut
/// at [`MAX_CHARS`]. `None` if nothing is left.
fn side(text: &str) -> Option<String> {
    text::cut_label(&one_line(text)?, MAX_CHARS)
}

/// `text`, whole, made one line, with each `→` made `->`, so that a field
/// holds one ` → ` at most. `None` if nothing is left.
fn one_line(text: &str) -> Option<String> {
    text::label(&text.replace('→', "->"), usize::MAX)
}

/// A change of the field `label` from `from` to `to`, a missing side as
/// `none`.
fn field(label: &str, from: Option<String>, to: Option<String>) -> String {
    let from = from.as_deref().unwrap_or("none");
    let to = to.as_deref().unwrap_or("none");
    format!("{label}: {from} → {to}")
}

/// The field of a move of `event` to `to`: when it is and when it will be,
/// for a user in zone `user`, if known, the second without its day if both
/// are at times, all on one day as shown.
fn time(event: &Event, to: &Span, user: Option<&Zone>) -> String {
    let was = When::event(event, user);
    let will = When::span(to, user);
    let one_day = was.as_ref().and_then(When::day);
    let one_day = one_day.is_some_and(|day| will.day() == Some(day));
    let to = match &will {
        When::At(start, end, named) if one_day =>
            format!("{}{named}", hours(start, end)),
        _ => will.to_string(),
    };
    let from = was.map_or_else(|| starts(event, user), |was| was.to_string());
    format!("Time: {from} → {to}")
}

/// When an event is or will be, as a card shows it.
enum When {
    /// Whole days, from the first to the last.
    Days(Date, Date),
    /// From a start until an end, as shown, and the name of the zone they
    /// are shown in, as " (Europe/Berlin)", or nothing for the user's.
    At(Zoned, Zoned, String),
}

impl When {
    /// When `event` is, for a user in zone `user`, if known. `None` if it
    /// starts on a day and ends at a time, or the other way.
    fn event(event: &Event, user: Option<&Zone>) -> Option<Self> {
        match (event.start, event.end) {
            (EventTime::Day(first), EventTime::Day(last)) =>
                Some(Self::Days(first, last)),
            (EventTime::At(start), EventTime::At(end)) => {
                let (start, named) = zoned(start, event.zone.as_ref(), user);
                let end = end.at.to_zoned(start.time_zone().clone());
                Some(Self::At(start, end, named))
            }
            _ => None,
        }
    }

    /// When `span` is: its days, or its times in the user's zone, `user`,
    /// if known, else in its own, named.
    fn span(span: &Span, user: Option<&Zone>) -> Self {
        match span {
            Span::Days { first, last, .. } => Self::Days(*first, *last),
            Span::At {
                start, end, zone, ..
            } => {
                let (tz, named) = match user {
                    Some(user) => (user.tz(), String::new()),
                    None => (zone.tz(), format!(" ({zone})")),
                };
                let (start, end) =
                    (start.to_zoned(tz.clone()), end.to_zoned(tz.clone()));
                Self::At(start, end, named)
            }
        }
    }

    /// The day it is on, as shown, if it is at times all on one day.
    fn day(&self) -> Option<Date> {
        match self {
            Self::At(start, end, _) if start.date() == end.date() =>
                Some(start.date()),
            _ => None,
        }
    }
}

impl fmt::Display for When {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Days(first, last) if first == last =>
                write!(f, "{} (all day)", first.strftime(DAY)),
            Self::Days(first, last) => {
                let (first, last) = (first.strftime(DAY), last.strftime(DAY));
                write!(f, "{first} – {last} (all day)")
            }
            Self::At(start, end, named) =>
                write!(f, "{}{named}", times(start, end)),
        }
    }
}

/// Whether `span` puts `event` at other times than it has: other instants,
/// or other days.
fn moves(event: &Event, span: &Span) -> bool {
    match (span, event.start, event.end) {
        (
            Span::Days { first, last, .. },
            EventTime::Day(on),
            EventTime::Day(to),
        ) => (*first, *last) != (on, to),
        (Span::At { start, end, .. }, EventTime::At(on), EventTime::At(to)) =>
            (*start, *end) != (on.at, to.at),
        _ => true,
    }
}

/// Whom a call emails, which tells others if `others` as `notify` asks:
/// `told`, those its event reaches and those it invites. `None` if there is
/// nobody to tell.
fn emails(others: bool, notify: bool, told: &[String]) -> Option<Emailed> {
    let count = told.len();
    let emailed = match told {
        [guest] if others =>
            Emailed::Someone(format!("Emails the guest, {guest}")),
        [_, ..] if others => Emailed::Someone(format!(
            "Emails the {count} guests: {}",
            list(told)
        )),
        [_] if !notify => Emailed::Nobody("Doesn't email the guest".to_owned()),
        [_, ..] if !notify =>
            Emailed::Nobody(format!("Doesn't email the {count} guests")),
        _ => return None,
    };
    Some(emailed)
}

/// `at`, an event's time, in the zone a card shows its event in, with the
/// zone's name, as " (Europe/Berlin)": the user's, `user`, if known,
/// unnamed; else the event's, `zone`; else the offset the provider gave.
fn zoned(
    at: Moment,
    zone: Option<&Zone>,
    user: Option<&Zone>,
) -> (Zoned, String) {
    let Moment { at, offset } = at;
    match (user, zone) {
        (Some(user), _) => (at.to_zoned(user.tz().clone()), String::new()),
        (None, Some(zone)) =>
            (at.to_zoned(zone.tz().clone()), format!(" ({zone})")),
        (None, None) => {
            let at = at.to_zoned(TimeZone::fixed(offset));
            let named = format!(" (UTC{})", at.strftime("%:z"));
            (at, named)
        }
    }
}

/// From `start` until `end`: the day once if both are on it, and the AM or
/// PM once if both share it.
fn times(start: &Zoned, end: &Zoned) -> String {
    let day = start.strftime(DAY);
    if start.date() != end.date() {
        let (from, to) = (start.strftime(CLOCK), end.strftime(DAY));
        return format!("{day}, {from} – {to}, {}", end.strftime(CLOCK));
    }
    format!("{day}, {}", hours(start, end))
}

/// From `start` until `end`, on one day, without it: the AM or PM once if
/// both share it.
fn hours(start: &Zoned, end: &Zoned) -> String {
    let from = match (start.hour() < 12) == (end.hour() < 12) {
        true => start.strftime("%-I:%M"),
        false => start.strftime(CLOCK),
    };
    format!("{from} – {}", end.strftime(CLOCK))
}

/// `addresses`, each made one line, in lowercase, sorted, each once.
fn shown<A: AsRef<str>>(addresses: impl IntoIterator<Item = A>) -> Vec<String> {
    let addresses = addresses.into_iter();
    let mut shown = addresses
        .filter_map(|given| address(given.as_ref()))
        .collect::<Vec<_>>();
    shown.sort();
    shown.dedup();
    shown
}

/// `address`, as the provider or the call gave it, made one line, in
/// lowercase; `None` if nothing is left.
fn address(address: &str) -> Option<String> {
    let address = text::label(address, usize::MAX)?;
    Some(address.to_ascii_lowercase())
}

/// `addresses`: the first few, then how many more.
fn list(addresses: &[String]) -> String {
    let first = &addresses[..addresses.len().min(MAX_ADDRESSES)];
    let first = first.join(", ");
    match addresses.len().saturating_sub(MAX_ADDRESSES) {
        0 => first,
        more => format!("{first} and {more} more"),
    }
}

/// `response`, in a plain word.
fn answer(response: Response) -> &'static str {
    match response {
        Response::Accepted => "accepted",
        Response::Declined => "declined",
        Response::Tentative => "tentative",
        Response::NeedsAction => "undecided",
    }
}

#[cfg(test)]
mod test {
    use std::{num::NonZeroU32, sync::Arc};

    use lexe_bot_core::{
        ids::{ConnectionId, HomeId},
        log::{Connection, ConnectionProvider, ConnectionState, Grant},
    };
    use lexe_byte_array::ByteArray;

    use super::*;
    use crate::{
        connections::{
            calendar::{
                Attendee, Calendar, EventChange, Organizer, Recurrence,
                Weekdays,
            },
            google::calendar::GoogleCalendar,
            tools::{Reached, helpers},
        },
        test_utils::connections::FakeConnections,
    };

    const ADA: &str = "ada@example.com";
    const BO: &str = "bo@example.com";
    const CY: &str = "cy@example.com";

    /// A calendar of Ada's that nothing reaches, as a plan holds one.
    fn calendar() -> Box<dyn Calendar> {
        let source = Arc::new(FakeConnections::new("http://unreached.invalid"));
        let connection = Connection {
            id: ConnectionId::from_array([1; 16]),
            home: HomeId::from_array([2; 16]),
            provider: ConnectionProvider::Google,
            address: ADA.to_owned(),
            grants: vec![Grant::Calendar],
            state: ConnectionState::Connected,
        };
        let http = reqwest::Client::new();
        Box::new(GoogleCalendar::new(source, connection, http).unwrap())
    }

    fn ada() -> Reached {
        Reached {
            id: ConnectionId::from_array([1; 16]),
            name: "Ada".to_owned(),
            address: ADA.to_owned(),
        }
    }

    fn zone(name: &str) -> Option<Zone> {
        Zone::get(name)
    }

    fn berlin() -> Option<Zone> {
        zone("Europe/Berlin")
    }

    /// `text`, an RFC 3339 time with an offset.
    fn at(text: &str) -> Moment {
        Moment::parse(text).unwrap()
    }

    /// An event of Ada's titled `title`, once, from 3:00 to 4:00 PM on
    /// Friday, 18 December 2026, in Berlin, with nobody else.
    fn event(title: &str) -> Event {
        Event {
            id: "e1".to_owned(),
            title: title.to_owned(),
            start: EventTime::At(at("2026-12-18T15:00:00+01:00")),
            end: EventTime::At(at("2026-12-18T16:00:00+01:00")),
            zone: berlin(),
            location: None,
            description: None,
            organizer: Some(Organizer {
                address: ADA.to_owned(),
                own: true,
            }),
            attendees: Vec::new(),
            repeats: Repeats::Once,
        }
    }

    /// `event`, to which Ada and `guests` are invited.
    fn with_guests(event: Event, guests: &[&str]) -> Event {
        let ada = Attendee {
            address: ADA.to_owned(),
            name: None,
            response: Response::NeedsAction,
            own: true,
        };
        let guests = guests.iter().map(|guest| Attendee {
            address: (*guest).to_owned(),
            name: None,
            response: Response::Accepted,
            own: false,
        });
        Event {
            attendees: [ada].into_iter().chain(guests).collect(),
            ..event
        }
    }

    /// `event`, to which `organizer` invited Ada.
    fn organized_by(event: Event, organizer: &str) -> Event {
        Event {
            organizer: Some(Organizer {
                address: organizer.to_owned(),
                own: false,
            }),
            ..with_guests(event, &[organizer])
        }
    }

    /// What the card of a new event called `title` at `span`, with `fields`
    /// set, says to a user in `user`.
    fn creating(
        title: &str,
        span: Span,
        user: Option<Zone>,
        fields: impl FnOnce(&mut NewEvent),
    ) -> String {
        let mut event = NewEvent {
            title: title.to_owned(),
            span,
            location: None,
            description: None,
            attendees: Vec::new(),
        };
        fields(&mut event);
        let planned = PlannedCreate {
            reached: ada(),
            calendar: calendar(),
            on: None,
            event,
        };
        create(&planned, user.as_ref())
    }

    /// 3:00 to 4:00 PM in Berlin on Fri, Dec 18, 2026, repeating as `repeat`
    /// says.
    fn afternoon(repeat: Option<Recurrence>) -> Span {
        Span::At {
            start: at("2026-12-18T15:00:00+01:00").at,
            end: at("2026-12-18T16:00:00+01:00").at,
            zone: berlin().unwrap(),
            repeat,
        }
    }

    /// The change of `event` by `change`, telling its guests if `notify`,
    /// planned as `plan` plans it.
    fn planned(
        event: Event,
        change: EventChange,
        notify: bool,
    ) -> PlannedUpdate {
        let (invited, uninvited) = match &change.attendees {
            Some(named) => helpers::invites(&event, named, ADA),
            None => (Vec::new(), Vec::new()),
        };
        let reaches = event.reaches_others(ADA) || !invited.is_empty();
        PlannedUpdate {
            reached: ada(),
            calendar: calendar(),
            on: None,
            id: event.id.clone(),
            notify,
            moved: change.span.is_some(),
            change,
            event,
            repeat: false,
            invited,
            uninvited,
            others: notify && reaches,
        }
    }

    /// What the card of `change` of `event`, telling its guests if
    /// `notify`, says to a user in Berlin.
    fn changing(event: Event, change: EventChange, notify: bool) -> String {
        update(&planned(event, change, notify), berlin().as_ref())
    }

    /// What the card of a delete of `event`, telling its guests if
    /// `notify`, says to a user in `user`.
    fn deleting(event: Event, notify: bool, user: Option<Zone>) -> String {
        let planned = PlannedDelete {
            reached: ada(),
            calendar: calendar(),
            on: None,
            id: event.id.clone(),
            notify,
            others: notify && event.reaches_others(ADA),
            event,
        };
        delete(&planned, user.as_ref())
    }

    fn titled(title: &str) -> EventChange {
        EventChange {
            title: Some(title.to_owned()),
            ..EventChange::default()
        }
    }

    /// A move to `start` until `end`, in Berlin.
    fn moved(start: &str, end: &str) -> EventChange {
        EventChange {
            span: Some(Span::At {
                start: at(start).at,
                end: at(end).at,
                zone: berlin().unwrap(),
                repeat: None,
            }),
            ..EventChange::default()
        }
    }

    /// A move to whole days, `first` to `last`.
    fn moved_days(first: &str, last: &str) -> EventChange {
        EventChange {
            span: Some(Span::Days {
                first: first.parse().unwrap(),
                last: last.parse().unwrap(),
                repeat: None,
            }),
            ..EventChange::default()
        }
    }

    /// A change that makes `attendees` everyone invited besides Ada.
    fn inviting(attendees: &[&str]) -> EventChange {
        let attendees = attendees.iter().map(|a| Address::parse(a).unwrap());
        EventChange {
            attendees: Some(attendees.collect()),
            ..EventChange::default()
        }
    }

    fn answering(response: Response) -> EventChange {
        EventChange {
            response: Some(response),
            ..EventChange::default()
        }
    }

    /// The card of a new event says its title and when it is, whole; whom it
    /// invites, if anyone; and its place and description, if given, each on
    /// one line.
    #[test]
    fn a_new_events_card_says_what_it_is() {
        let ny = zone("America/New_York");
        let parse = |a: &&str| Address::parse(a).unwrap();
        let days = |first: &str, last: &str| Span::Days {
            first: first.parse().unwrap(),
            last: last.parse().unwrap(),
            repeat: None,
        };
        let cases = [
            (
                creating(
                    "Lunch\nwith Jess",
                    afternoon(None),
                    berlin(),
                    |event| {
                        // The account's own address is no guest's.
                        let guests = [BO, "Ada@Example.com", CY];
                        event.attendees = guests.iter().map(parse).collect();
                        event.location =
                            Some("Harbor Room,\n4th floor".to_owned());
                        event.description =
                            Some("Agenda → budget\n\n…".to_owned());
                    },
                ),
                "“Lunch with Jess” · Fri, Dec 18, 2026, 3:00 – 4:00 PM\n\
                 Note: Emails the 2 guests: bo@example.com, cy@example.com\n\
                 Place: Harbor Room, 4th floor\n\
                 Description: Agenda -> budget …"
                    .to_owned(),
            ),
            (
                creating("Run", afternoon(None), ny, |event| {
                    event.attendees = vec![parse(&BO)];
                    event.location = Some(" ".to_owned());
                    event.description = Some("d".repeat(100));
                }),
                format!(
                    "“Run” · Fri, Dec 18, 2026, 9:00 – 10:00 AM\n\
                     Note: Emails the guest, bo@example.com\n\
                     Description: {}",
                    "d".repeat(100),
                ),
            ),
            (
                creating("", afternoon(None), None, |event| {
                    event.attendees = vec![parse(&ADA)];
                }),
                "An untitled event · \
                 Fri, Dec 18, 2026, 3:00 – 4:00 PM (Europe/Berlin)"
                    .to_owned(),
            ),
            (
                creating(
                    "Offsite",
                    days("2026-12-18", "2026-12-18"),
                    berlin(),
                    |_| (),
                ),
                "“Offsite” · Fri, Dec 18, 2026 (all day)".to_owned(),
            ),
            (
                creating(
                    "Offsite",
                    days("2026-12-18", "2026-12-20"),
                    berlin(),
                    |_| (),
                ),
                "“Offsite” · Fri, Dec 18, 2026 – Sun, Dec 20, 2026 (all day)"
                    .to_owned(),
            ),
        ];
        for (shown, expected) in cases {
            assert_eq!(shown, expected);
            assert_eq!(text::preview(&shown).join("\n"), shown);
        }
    }

    /// A description too long for a preview is cut at its end, and nothing
    /// else of the card is.
    #[test]
    fn a_long_description_is_all_that_a_preview_cuts() {
        let card = creating("Lunch", afternoon(None), berlin(), |event| {
            event.attendees = vec![Address::parse(BO).unwrap()];
            event.location = Some("Harbor Room".to_owned());
            event.description = Some("d".repeat(3_000));
        });
        let lines = text::preview(&card);
        let [rest @ .., description] = &lines[..] else {
            panic!("No lines");
        };
        assert_eq!(
            rest,
            [
                "“Lunch” · Fri, Dec 18, 2026, 3:00 – 4:00 PM",
                "Note: Emails the guest, bo@example.com",
                "Place: Harbor Room",
            ],
        );
        assert!(description.starts_with("Description: ddd"));
        assert!(description.ends_with("d…"));
        assert_eq!(lines.join("\n").chars().count(), text::PREVIEW_CHARS);
    }

    /// The card of a new event that repeats says how, naming the event's
    /// zone, whose days the rule falls on, where the user's is another.
    #[test]
    fn a_new_events_card_says_how_it_repeats() {
        let weekly = |days: &[Weekday]| {
            Pattern::Weekly(Weekdays::new(days.iter().copied()).unwrap())
        };
        let first_monday = Pattern::MonthlyOnWeekday {
            week: Week::First,
            day: Weekday::Monday,
        };
        let count = |count| SeriesEnd::Count(NonZeroU32::new(count).unwrap());
        let until = SeriesEnd::Until("2027-03-05".parse().unwrap());
        let weekdays = [Weekday::Monday, Weekday::Wednesday, Weekday::Friday];
        let never = SeriesEnd::Never;
        let cases = [
            (Pattern::Daily, 1, never, "every day"),
            (Pattern::Daily, 3, count(10), "every 3 days, 10 times"),
            (Pattern::Daily, 1, count(1), "every day, once"),
            (weekly(&weekdays[2..]), 1, never, "every week on Fri"),
            (
                weekly(&weekdays[1..]),
                2,
                until,
                "every 2 weeks on Wed and Fri, until Fri, Mar 5, 2027",
            ),
            (
                weekly(&weekdays),
                1,
                never,
                "every week on Mon, Wed and Fri",
            ),
            (Pattern::MonthlyOnDay, 1, never, "every month on day 18"),
            (first_monday, 1, never, "every month on the first Mon"),
            (Pattern::Yearly, 1, never, "every year on Dec 18"),
        ];
        let creating = |rule: &Recurrence, user: Option<Zone>| {
            creating("Standup", afternoon(Some(rule.clone())), user, |_| ())
        };
        for (pattern, interval, end, expected) in cases {
            let rule = Recurrence {
                pattern,
                interval: NonZeroU32::new(interval).unwrap(),
                end,
            };
            assert_eq!(
                creating(&rule, berlin()),
                format!(
                    "“Standup” · Fri, Dec 18, 2026, 3:00 – 4:00 PM\n\
                     Repeats: {expected}"
                ),
            );
        }

        let rule = Recurrence {
            pattern: weekly(&weekdays[2..]),
            interval: NonZeroU32::MIN,
            end: count(4),
        };
        assert_eq!(
            creating(&rule, zone("Asia/Tokyo")),
            "“Standup” · Fri, Dec 18, 2026, 11:00 PM – \
             Sat, Dec 19, 2026, 12:00 AM\n\
             Repeats: every week on Fri (Europe/Berlin), 4 times",
        );
        assert_eq!(
            creating(&rule, None),
            "“Standup” · Fri, Dec 18, 2026, 3:00 – 4:00 PM (Europe/Berlin)\n\
             Repeats: every week on Fri, 4 times",
        );
    }

    /// Each card says which event; whom the call emails, if anyone, second;
    /// what the call does, a line each; and that it emails nobody, though
    /// the event has guests, last; whole.
    #[test]
    fn a_card_says_what_the_call_does() {
        let sync = || event("Sync");
        let ny = zone("America/New_York");
        let all_day = || Event {
            start: EventTime::Day("2026-12-18".parse().unwrap()),
            end: EventTime::Day("2026-12-18".parse().unwrap()),
            zone: None,
            ..event("Offsite")
        };
        let series = || Event {
            repeats: Repeats::Series,
            ..event("Standup")
        };
        let occurrence = Event {
            repeats: Repeats::Occurrence {
                series: "s1".to_owned(),
            },
            ..event("Standup")
        };
        let zoneless = || Event {
            zone: None,
            ..sync()
        };
        let placed = Event {
            location: Some("Room 4".to_owned()),
            ..sync()
        };
        let long =
            format!("“{}…” · Fri, Dec 18, 2026, 3:00 PM", "a".repeat(79));
        let moves_repeat = PlannedUpdate {
            repeat: true,
            ..planned(
                series(),
                moved("2026-12-21T15:00:00+01:00", "2026-12-21T16:00:00+01:00"),
                true,
            )
        };
        let repeat_only = PlannedUpdate {
            repeat: true,
            ..planned(
                series(),
                moved("2026-12-18T15:00:00+01:00", "2026-12-18T16:00:00+01:00"),
                true,
            )
        };
        let untitled_series = Event {
            repeats: Repeats::Series,
            ..event("")
        };
        let all = [
            CY,
            "Gil@example.com",
            "dee@example.com",
            "fay@example.com",
            "eve@example.com",
            ADA,
        ];
        let place = EventChange {
            location: Some("Room\n4 \u{202E}".to_owned()),
            description: Some("Bring notes".to_owned()),
            ..titled("Weekly\nsync")
        };
        let no_place = EventChange {
            location: Some(String::new()),
            description: Some(" ".to_owned()),
            ..EventChange::default()
        };
        let arrows = Event {
            location: Some("Hall → Room 4".to_owned()),
            ..event("Plan → do")
        };
        let arrowed = EventChange {
            location: Some("Room→5".to_owned()),
            ..titled("Do → review")
        };
        let renames_and_answers = EventChange {
            response: Some(Response::Accepted),
            ..titled("Lunch")
        };

        // A change of everything, at its longest but for the addresses.
        let guests = [BO, CY, "dee@example.com", "eve@example.com"];
        let crowded = Event {
            location: Some("p".repeat(100)),
            repeats: Repeats::Series,
            ..with_guests(event(&"t".repeat(100)), &guests)
        };
        let invited = [
            "fay@example.com",
            "gil@example.com",
            "hal@example.com",
            "ivy@example.com",
        ];
        let everything = EventChange {
            title: Some("u".repeat(100)),
            location: Some("q".repeat(100)),
            description: Some("Bring notes".to_owned()),
            attendees: inviting(&invited).attendees,
            response: Some(Response::Accepted),
            ..moved("2026-12-19T23:00:00+01:00", "2026-12-20T01:00:00+01:00")
        };
        let changes_everything = PlannedUpdate {
            repeat: true,
            ..planned(crowded, everything, true)
        };
        let [t, u, p, q] = ["t", "u", "p", "q"].map(|c| c.repeat(79) + "…");
        let everything_said = format!(
            "“{t}” · a repeating event, first on Fri, Dec 18, 2026, 3:00 PM \
             (Europe/Berlin)\n\
             Note: Emails the 8 guests: bo@example.com, cy@example.com, \
             dee@example.com and 5 more\n\
             Title: “{t}” → “{u}”\n\
             Time: Fri, Dec 18, 2026, 3:00 – 4:00 PM (Europe/Berlin) → \
             Sat, Dec 19, 2026, 11:00 PM – Sun, Dec 20, 2026, 1:00 AM \
             (Europe/Berlin)\n\
             Changes how the event repeats\n\
             Place: {p} → {q}\n\
             New description\n\
             Invites: fay@example.com, gil@example.com, hal@example.com \
             and 1 more\n\
             Uninvites: bo@example.com, cy@example.com, dee@example.com \
             and 1 more\n\
             Answers: accepted",
        );

        let cases = [
            // Which event: its title made one line, cut at 80 characters,
            // or none.
            (
                deleting(event("Project\nsync\r\t"), false, berlin()),
                "“Project sync” · Fri, Dec 18, 2026, 3:00 PM",
            ),
            (
                deleting(event("Say “hi”"), false, berlin()),
                "“Say “hi”” · Fri, Dec 18, 2026, 3:00 PM",
            ),
            (
                deleting(event("\u{202E}Sync\u{200B}"), false, berlin()),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM",
            ),
            (
                deleting(event(" \n\u{2066} "), false, berlin()),
                "An untitled event · Fri, Dec 18, 2026, 3:00 PM",
            ),
            (
                deleting(event(&"a".repeat(100)), false, berlin()),
                long.as_str(),
            ),
            // When it starts: in the user's zone; else in the event's,
            // named; else at its offset, named; or its first day.
            (
                deleting(sync(), false, ny),
                "“Sync” · Fri, Dec 18, 2026, 9:00 AM",
            ),
            (
                deleting(sync(), false, None),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM (Europe/Berlin)",
            ),
            (
                deleting(zoneless(), false, None),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM (UTC+01:00)",
            ),
            (
                deleting(all_day(), false, berlin()),
                "“Offsite” · Fri, Dec 18, 2026 (all day)",
            ),
            // A series, and one of its occurrences.
            (
                deleting(series(), false, berlin()),
                "“Standup” · a repeating event, first on \
                 Fri, Dec 18, 2026, 3:00 PM\n\
                 Deletes every occurrence",
            ),
            (
                deleting(untitled_series, false, berlin()),
                "An untitled event · a repeating event, first on \
                 Fri, Dec 18, 2026, 3:00 PM\n\
                 Deletes every occurrence",
            ),
            (
                deleting(occurrence, false, berlin()),
                "“Standup” · Fri, Dec 18, 2026, 3:00 PM \
                 (an occurrence of a repeating event)\n\
                 Deletes this occurrence",
            ),
            // Whom a delete emails, as a note second, or that it emails
            // nobody, last.
            (
                deleting(with_guests(sync(), &[BO]), true, berlin()),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Note: Emails the guest, bo@example.com",
            ),
            (
                deleting(
                    with_guests(
                        sync(),
                        &["Cy@Example.com", BO, "d@x.com", "e@x.com"],
                    ),
                    true,
                    berlin(),
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Note: Emails the 4 guests: bo@example.com, cy@example.com, \
                 d@x.com and 1 more",
            ),
            (
                deleting(with_guests(sync(), &[BO]), false, berlin()),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Doesn't email the guest",
            ),
            (
                deleting(with_guests(sync(), &[BO, CY]), false, berlin()),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Doesn't email the 2 guests",
            ),
            (
                deleting(sync(), true, berlin()),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM",
            ),
            // What a change changes, a line each, in order: its title,
            // when, its place and description.
            (
                changing(sync(), place, true),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Title: “Sync” → “Weekly sync”\n\
                 Place: none → Room 4\n\
                 New description",
            ),
            (
                changing(placed, no_place, true),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Place: Room 4 → none\n\
                 Removes the description",
            ),
            (
                changing(sync(), titled(" \n"), true),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Title: “Sync” → none",
            ),
            (
                changing(event(""), titled("Kickoff"), true),
                "An untitled event · Fri, Dec 18, 2026, 3:00 PM\n\
                 Title: none → “Kickoff”",
            ),
            // A `→` in a title or a place of a field, made `->`, so that
            // the field holds one; elsewhere, kept.
            (
                changing(arrows, arrowed, true),
                "“Plan → do” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Title: “Plan -> do” → “Do -> review”\n\
                 Place: Hall -> Room 4 → Room->5",
            ),
            // When it is and will be: the second without its day if both
            // are at times on one day.
            (
                changing(
                    sync(),
                    moved(
                        "2026-12-18T17:00:00+01:00",
                        "2026-12-18T18:00:00+01:00",
                    ),
                    true,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Time: Fri, Dec 18, 2026, 3:00 – 4:00 PM → 5:00 – 6:00 PM",
            ),
            (
                changing(
                    sync(),
                    moved(
                        "2026-12-18T11:30:00+01:00",
                        "2026-12-18T13:00:00+01:00",
                    ),
                    true,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Time: Fri, Dec 18, 2026, 3:00 – 4:00 PM → \
                 11:30 AM – 1:00 PM",
            ),
            (
                changing(
                    sync(),
                    moved(
                        "2026-12-19T15:00:00+01:00",
                        "2026-12-19T15:30:00+01:00",
                    ),
                    true,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Time: Fri, Dec 18, 2026, 3:00 – 4:00 PM → \
                 Sat, Dec 19, 2026, 3:00 – 3:30 PM",
            ),
            (
                changing(
                    sync(),
                    moved(
                        "2026-12-19T11:30:00+01:00",
                        "2026-12-19T13:00:00+01:00",
                    ),
                    true,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Time: Fri, Dec 18, 2026, 3:00 – 4:00 PM → \
                 Sat, Dec 19, 2026, 11:30 AM – 1:00 PM",
            ),
            (
                changing(
                    sync(),
                    moved(
                        "2026-12-18T23:00:00+01:00",
                        "2026-12-19T01:00:00+01:00",
                    ),
                    true,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Time: Fri, Dec 18, 2026, 3:00 – 4:00 PM → \
                 Fri, Dec 18, 2026, 11:00 PM – Sat, Dec 19, 2026, 1:00 AM",
            ),
            // Each side in its zone, named, if the user's isn't known.
            (
                update(
                    &planned(
                        sync(),
                        moved(
                            "2026-12-18T17:00:00+01:00",
                            "2026-12-18T18:00:00+01:00",
                        ),
                        true,
                    ),
                    None,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM (Europe/Berlin)\n\
                 Time: Fri, Dec 18, 2026, 3:00 – 4:00 PM (Europe/Berlin) → \
                 5:00 – 6:00 PM (Europe/Berlin)",
            ),
            (
                update(
                    &planned(
                        zoneless(),
                        moved(
                            "2026-12-19T15:00:00+01:00",
                            "2026-12-19T15:30:00+01:00",
                        ),
                        true,
                    ),
                    None,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM (UTC+01:00)\n\
                 Time: Fri, Dec 18, 2026, 3:00 – 4:00 PM (UTC+01:00) → \
                 Sat, Dec 19, 2026, 3:00 – 3:30 PM (Europe/Berlin)",
            ),
            // Whole days, and a move from them to times and back.
            (
                changing(
                    all_day(),
                    moved_days("2026-12-19", "2026-12-19"),
                    true,
                ),
                "“Offsite” · Fri, Dec 18, 2026 (all day)\n\
                 Time: Fri, Dec 18, 2026 (all day) → \
                 Sat, Dec 19, 2026 (all day)",
            ),
            (
                changing(
                    all_day(),
                    moved_days("2026-12-19", "2026-12-20"),
                    true,
                ),
                "“Offsite” · Fri, Dec 18, 2026 (all day)\n\
                 Time: Fri, Dec 18, 2026 (all day) → \
                 Sat, Dec 19, 2026 – Sun, Dec 20, 2026 (all day)",
            ),
            (
                changing(
                    all_day(),
                    moved(
                        "2026-12-18T15:00:00+01:00",
                        "2026-12-18T15:30:00+01:00",
                    ),
                    true,
                ),
                "“Offsite” · Fri, Dec 18, 2026 (all day)\n\
                 Time: Fri, Dec 18, 2026 (all day) → \
                 Fri, Dec 18, 2026, 3:00 – 3:30 PM",
            ),
            (
                changing(sync(), moved_days("2026-12-18", "2026-12-18"), true),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Time: Fri, Dec 18, 2026, 3:00 – 4:00 PM → \
                 Fri, Dec 18, 2026 (all day)",
            ),
            (
                update(&moves_repeat, berlin().as_ref()),
                "“Standup” · a repeating event, first on \
                 Fri, Dec 18, 2026, 3:00 PM\n\
                 Time: Fri, Dec 18, 2026, 3:00 – 4:00 PM → \
                 Mon, Dec 21, 2026, 3:00 – 4:00 PM\n\
                 Changes how the event repeats",
            ),
            // A move to the times it has already, which says nothing.
            (
                update(&repeat_only, berlin().as_ref()),
                "“Standup” · a repeating event, first on \
                 Fri, Dec 18, 2026, 3:00 PM\n\
                 Changes how the event repeats",
            ),
            (
                changing(
                    all_day(),
                    moved_days("2026-12-18", "2026-12-18"),
                    true,
                ),
                "“Offsite” · Fri, Dec 18, 2026 (all day)\n\
                 Changes nothing",
            ),
            // Whom it invites and uninvites, and whom that emails.
            (
                changing(with_guests(sync(), &[BO, CY]), inviting(&all), true),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Note: Emails the 6 guests: bo@example.com, cy@example.com, \
                 dee@example.com and 3 more\n\
                 Invites: dee@example.com, eve@example.com, fay@example.com \
                 and 1 more\n\
                 Uninvites: bo@example.com",
            ),
            (
                changing(sync(), inviting(&[BO]), true),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Note: Emails the guest, bo@example.com\n\
                 Invites: bo@example.com",
            ),
            (
                changing(
                    with_guests(sync(), &[BO, CY]),
                    inviting(&[CY]),
                    false,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Uninvites: bo@example.com\n\
                 Doesn't email the 2 guests",
            ),
            (
                changing(
                    with_guests(sync(), &[BO]),
                    inviting(&["Bo@Example.com"]),
                    true,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Note: Emails the guest, bo@example.com\n\
                 Changes nothing",
            ),
            // An answer, emailed to the organizer, whose address is made
            // one line, or not.
            (
                changing(
                    organized_by(sync(), "\u{202E}Dee@example.com\n"),
                    answering(Response::Accepted),
                    true,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Note: Emails your answer to the organizer, dee@example.com\n\
                 Answers: accepted",
            ),
            (
                changing(
                    organized_by(sync(), "dee@example.com"),
                    answering(Response::Declined),
                    false,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Answers: declined\n\
                 Doesn't email your answer to the organizer",
            ),
            (
                changing(
                    with_guests(sync(), &[BO]),
                    answering(Response::Tentative),
                    true,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Note: Emails the guest, bo@example.com\n\
                 Answers: tentative",
            ),
            (
                changing(
                    with_guests(sync(), &[BO]),
                    answering(Response::Accepted),
                    false,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Answers: accepted\n\
                 Doesn't email the guest",
            ),
            (
                changing(
                    organized_by(sync(), "dee@example.com"),
                    renames_and_answers.clone(),
                    true,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Note: Emails the guest, dee@example.com\n\
                 Title: “Sync” → “Lunch”\n\
                 Answers: accepted",
            ),
            // A guest's change or delete that emails nobody, which reaches
            // only the user's copy, but for an answer.
            (
                changing(
                    organized_by(sync(), "dee@example.com"),
                    titled("Lunch"),
                    false,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Title: “Sync” → “Lunch”\n\
                 Changes only your copy of the event. Nobody is emailed",
            ),
            (
                changing(
                    organized_by(sync(), "dee@example.com"),
                    renames_and_answers,
                    false,
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Title: “Sync” → “Lunch”\n\
                 Answers: accepted\n\
                 Changes only your copy of the event, but for your answer. \
                 Nobody is emailed",
            ),
            (
                deleting(
                    organized_by(sync(), "dee@example.com"),
                    false,
                    berlin(),
                ),
                "“Sync” · Fri, Dec 18, 2026, 3:00 PM\n\
                 Removes it from your calendar only. Nobody is emailed",
            ),
            // A change of everything: ten lines, whole under the caps.
            (update(&changes_everything, None), everything_said.as_str()),
        ];
        for (shown, expected) in cases {
            assert_eq!(shown, expected);
            // Whole, as the harness keeps it and a client shows it.
            assert_eq!(text::preview(&shown).join("\n"), shown);
        }
    }
}
