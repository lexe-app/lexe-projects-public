//! What the card that asks for a change or a delete of an event says, as
//! the tool knows it from the event as the provider has it: which event,
//! what the call does to it, and whom it emails, a line each, in plain
//! English. What a stranger wrote (a title, a place, an address) is made one
//! line, so that it can't pass for a line of its own.

use jiff::{
    Timestamp, Zoned,
    tz::{Offset, TimeZone},
};
use lexe_bot_core::text;

use super::{PlannedDelete, PlannedUpdate};
use crate::connections::{
    Moment,
    calendar::{Event, EventChange, EventTime, Repeats, Response, Span, Zone},
};

/// The most characters of a title or a place shown.
const MAX_CHARS: usize = 80;
/// How many addresses a list shows before it says how many more.
const MAX_ADDRESSES: usize = 3;
/// A day, as `Fri, Dec 18, 2026`.
const DAY: &str = "%a, %b %-d, %Y";
/// A time of day, as `3:00 PM`.
const CLOCK: &str = "%-I:%M %p";

/// What a card that asks for `planned` says: which event, for a user in
/// zone `user`, if known; what the change does to it; and whom it emails.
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
    let just_answer = EventChange {
        response: change.response,
        ..EventChange::default()
    };
    let answers_only = change.response.is_some() && *change == just_answer;
    let organizer = event.organizer.as_ref().filter(|organizer| {
        !organizer.own
            && !organizer.address.eq_ignore_ascii_case(&reached.address)
    });
    let organizer = organizer.and_then(|organizer| address(&organizer.address));
    let guests = event.guests(&reached.address);
    let told = shown(guests.iter().chain(invited));

    // A call that gives only an answer tells the organizer alone.
    let emailed = match organizer {
        Some(organizer) if answers_only && *others =>
            format!("Emails your answer to the organizer, {organizer}"),
        Some(_) if answers_only && !notify =>
            "Doesn't email your answer to the organizer".to_owned(),
        _ => emails(*others, *notify, &told),
    };
    [which(event, user), changes(planned, user), emailed].join("\n")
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
    let deletes = match event.repeats {
        Repeats::Once => "Deletes the event",
        Repeats::Series => "Deletes every occurrence",
        Repeats::Occurrence { .. } => "Deletes this occurrence",
    };
    let told = shown(&event.guests(&reached.address));
    let emailed = emails(*others, *notify, &told);
    [which(event, user), deletes.to_owned(), emailed].join("\n")
}

/// Which event it is: its title, and when it starts.
fn which(event: &Event, user: Option<&Zone>) -> String {
    let start = match event.start {
        EventTime::Day(day) => format!("{} (all day)", day.strftime(DAY)),
        EventTime::At(Moment { at, offset }) =>
            moment(at, offset, event.zone.as_ref(), user),
    };
    let when = match event.repeats {
        Repeats::Once => start,
        Repeats::Series => format!("first on {start}"),
        Repeats::Occurrence { .. } =>
            format!("{start} (an occurrence of a repeating event)"),
    };
    let title = text::cut_label(&event.title, MAX_CHARS);
    match (title, &event.repeats) {
        (Some(title), Repeats::Series) =>
            format!("“{title}”, a repeating event, {when}"),
        (None, Repeats::Series) =>
            format!("An untitled repeating event, {when}"),
        (Some(title), _) => format!("“{title}”, {when}"),
        (None, _) => format!("An untitled event, {when}"),
    }
}

/// What `planned` changes, a clause for each thing, in a fixed order.
fn changes(planned: &PlannedUpdate, user: Option<&Zone>) -> String {
    let PlannedUpdate {
        change,
        event,
        repeat,
        invited,
        uninvited,
        ..
    } = planned;
    let mut clauses = Vec::new();
    if let Some(title) = &change.title {
        clauses.push(match text::cut_label(title, MAX_CHARS) {
            Some(title) => format!("Renames the event to “{title}”"),
            None => "Removes the title".to_owned(),
        });
    }
    if let Some(to) = change.span.as_ref().filter(|to| moves(event, to)) {
        clauses.push(format!("Moves the event to {}", span(to, user)));
    }
    if *repeat {
        clauses.push("Changes how the event repeats".to_owned());
    }
    if let Some(location) = &change.location {
        clauses.push(match text::cut_label(location, MAX_CHARS) {
            Some(location) => format!("New place: {location}"),
            None => "Removes the place".to_owned(),
        });
    }
    if let Some(description) = &change.description {
        let removes = description.trim().is_empty();
        let clause = match removes {
            true => "Removes the description",
            false => "New description",
        };
        clauses.push(clause.to_owned());
    }
    let invited = shown(invited);
    if !invited.is_empty() {
        clauses.push(format!("Invites {}", list(&invited)));
    }
    let uninvited = shown(uninvited);
    if !uninvited.is_empty() {
        clauses.push(format!("Uninvites {}", list(&uninvited)));
    }
    if let Some(response) = change.response {
        clauses.push(format!("Answers: {}", answer(response)));
    }
    match clauses.is_empty() {
        true => "Changes nothing".to_owned(),
        false => clauses.join("; "),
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
/// `told`, those its event reaches and those it invites.
fn emails(others: bool, notify: bool, told: &[String]) -> String {
    let count = told.len();
    match told {
        [guest] if others => format!("Emails the guest, {guest}"),
        [_, ..] if others =>
            format!("Emails the {count} guests: {}", list(told)),
        [_] if !notify => "Doesn't email the guest".to_owned(),
        [_, ..] if !notify => format!("Doesn't email the {count} guests"),
        _ => "The event has no guests".to_owned(),
    }
}

/// `at`, an event's start, which the provider gave at `offset`: in the
/// user's zone, `user`, if known; else in the event's, `zone`, named; else
/// at `offset`, named.
fn moment(
    at: Timestamp,
    offset: Offset,
    zone: Option<&Zone>,
    user: Option<&Zone>,
) -> String {
    let (at, named) = match (user, zone) {
        (Some(user), _) => (at.to_zoned(user.tz().clone()), String::new()),
        (None, Some(zone)) =>
            (at.to_zoned(zone.tz().clone()), format!(" ({zone})")),
        (None, None) => {
            let at = at.to_zoned(TimeZone::fixed(offset));
            let named = format!(" (UTC{})", at.strftime("%:z"));
            (at, named)
        }
    };
    format!("{}, {}{named}", at.strftime(DAY), at.strftime(CLOCK))
}

/// When `span` is: its days, or its times in the user's zone, `user`, if
/// known, else in its own, named.
fn span(span: &Span, user: Option<&Zone>) -> String {
    match span {
        Span::Days { first, last, .. } if first == last =>
            format!("{} (all day)", first.strftime(DAY)),
        Span::Days { first, last, .. } => {
            let (first, last) = (first.strftime(DAY), last.strftime(DAY));
            format!("{first} – {last} (all day)")
        }
        Span::At {
            start, end, zone, ..
        } => {
            let (tz, named) = match user {
                Some(user) => (user.tz(), String::new()),
                None => (zone.tz(), format!(" ({zone})")),
            };
            let (start, end) =
                (start.to_zoned(tz.clone()), end.to_zoned(tz.clone()));
            format!("{}{named}", times(&start, &end))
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
    let from = match (start.hour() < 12) == (end.hour() < 12) {
        true => start.strftime("%-I:%M"),
        false => start.strftime(CLOCK),
    };
    format!("{day}, {from} – {}", end.strftime(CLOCK))
}

/// `addresses`, each made one line, in lowercase, sorted, each once.
fn shown<'a>(addresses: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    let addresses = addresses.into_iter().map(String::as_str);
    let mut shown = addresses.filter_map(address).collect::<Vec<_>>();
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
    use std::sync::Arc;

    use lexe_bot_core::{
        ids::{ConnectionId, HomeId},
        log::{Connection, ConnectionProvider, ConnectionState, Grant},
    };
    use lexe_byte_array::ByteArray;

    use super::*;
    use crate::{
        connections::{
            calendar::{Attendee, Calendar, Organizer},
            google::calendar::GoogleCalendar,
            mail::Address,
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

    /// Each card says which event, what the call does to it and whom it
    /// emails, whole.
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
        let zoneless = Event {
            zone: None,
            ..sync()
        };
        let long = format!(
            "“{}…”, Fri, Dec 18, 2026, 3:00 PM\nDeletes the event\n\
             The event has no guests",
            "a".repeat(79),
        );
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
        let renames_and_answers = EventChange {
            response: Some(Response::Accepted),
            ..titled("Sync")
        };
        let cases = [
            // Which event: its title made one line, cut at 80 characters,
            // or none.
            (
                deleting(event("Project\nsync\r\t"), false, berlin()),
                "“Project sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Deletes the event\n\
                 The event has no guests",
            ),
            (
                deleting(event("Say “hi”"), false, berlin()),
                "“Say “hi””, Fri, Dec 18, 2026, 3:00 PM\n\
                 Deletes the event\n\
                 The event has no guests",
            ),
            (
                deleting(event("\u{202E}Sync\u{200B}"), false, berlin()),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Deletes the event\n\
                 The event has no guests",
            ),
            (
                deleting(event(" \n\u{2066} "), false, berlin()),
                "An untitled event, Fri, Dec 18, 2026, 3:00 PM\n\
                 Deletes the event\n\
                 The event has no guests",
            ),
            (
                deleting(event(&"a".repeat(100)), false, berlin()),
                long.as_str(),
            ),
            // When it starts: in the user's zone; else in the event's,
            // named; else at its offset, named; or its first day.
            (
                deleting(sync(), false, ny),
                "“Sync”, Fri, Dec 18, 2026, 9:00 AM\n\
                 Deletes the event\n\
                 The event has no guests",
            ),
            (
                deleting(sync(), false, None),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM (Europe/Berlin)\n\
                 Deletes the event\n\
                 The event has no guests",
            ),
            (
                deleting(zoneless, false, None),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM (UTC+01:00)\n\
                 Deletes the event\n\
                 The event has no guests",
            ),
            (
                deleting(all_day(), false, berlin()),
                "“Offsite”, Fri, Dec 18, 2026 (all day)\n\
                 Deletes the event\n\
                 The event has no guests",
            ),
            // A series, and one of its occurrences.
            (
                deleting(series(), false, berlin()),
                "“Standup”, a repeating event, first on \
                 Fri, Dec 18, 2026, 3:00 PM\n\
                 Deletes every occurrence\n\
                 The event has no guests",
            ),
            (
                deleting(untitled_series, false, berlin()),
                "An untitled repeating event, first on \
                 Fri, Dec 18, 2026, 3:00 PM\n\
                 Deletes every occurrence\n\
                 The event has no guests",
            ),
            (
                deleting(occurrence, false, berlin()),
                "“Standup”, Fri, Dec 18, 2026, 3:00 PM \
                 (an occurrence of a repeating event)\n\
                 Deletes this occurrence\n\
                 The event has no guests",
            ),
            // Whom a delete emails, or doesn't.
            (
                deleting(with_guests(sync(), &[BO]), true, berlin()),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Deletes the event\n\
                 Emails the guest, bo@example.com",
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
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Deletes the event\n\
                 Emails the 4 guests: bo@example.com, cy@example.com, \
                 d@x.com and 1 more",
            ),
            (
                deleting(with_guests(sync(), &[BO]), false, berlin()),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Deletes the event\n\
                 Doesn't email the guest",
            ),
            (
                deleting(with_guests(sync(), &[BO, CY]), false, berlin()),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Deletes the event\n\
                 Doesn't email the 2 guests",
            ),
            (
                deleting(sync(), true, berlin()),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Deletes the event\n\
                 The event has no guests",
            ),
            // What a change changes, in order: its title, where and when,
            // its place and description.
            (
                changing(sync(), place, true),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Renames the event to “Weekly sync”; New place: Room 4; \
                 New description\n\
                 The event has no guests",
            ),
            (
                changing(sync(), no_place, true),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Removes the place; Removes the description\n\
                 The event has no guests",
            ),
            (
                changing(sync(), titled(" \n"), true),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Removes the title\n\
                 The event has no guests",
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
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Moves the event to Sat, Dec 19, 2026, 3:00 – 3:30 PM\n\
                 The event has no guests",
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
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Moves the event to Sat, Dec 19, 2026, 11:30 AM – 1:00 PM\n\
                 The event has no guests",
            ),
            (
                changing(
                    sync(),
                    moved(
                        "2026-12-19T23:00:00+01:00",
                        "2026-12-20T01:00:00+01:00",
                    ),
                    true,
                ),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Moves the event to Sat, Dec 19, 2026, 11:00 PM – \
                 Sun, Dec 20, 2026, 1:00 AM\n\
                 The event has no guests",
            ),
            (
                update(
                    &planned(
                        sync(),
                        moved(
                            "2026-12-19T15:00:00+01:00",
                            "2026-12-19T15:30:00+01:00",
                        ),
                        true,
                    ),
                    None,
                ),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM (Europe/Berlin)\n\
                 Moves the event to Sat, Dec 19, 2026, 3:00 – 3:30 PM \
                 (Europe/Berlin)\n\
                 The event has no guests",
            ),
            (
                changing(
                    all_day(),
                    moved_days("2026-12-19", "2026-12-19"),
                    true,
                ),
                "“Offsite”, Fri, Dec 18, 2026 (all day)\n\
                 Moves the event to Sat, Dec 19, 2026 (all day)\n\
                 The event has no guests",
            ),
            (
                changing(
                    all_day(),
                    moved_days("2026-12-19", "2026-12-20"),
                    true,
                ),
                "“Offsite”, Fri, Dec 18, 2026 (all day)\n\
                 Moves the event to Sat, Dec 19, 2026 – \
                 Sun, Dec 20, 2026 (all day)\n\
                 The event has no guests",
            ),
            (
                update(&moves_repeat, berlin().as_ref()),
                "“Standup”, a repeating event, first on \
                 Fri, Dec 18, 2026, 3:00 PM\n\
                 Moves the event to Mon, Dec 21, 2026, 3:00 – 4:00 PM; \
                 Changes how the event repeats\n\
                 The event has no guests",
            ),
            // A move to the times it has already, which says nothing.
            (
                update(&repeat_only, berlin().as_ref()),
                "“Standup”, a repeating event, first on \
                 Fri, Dec 18, 2026, 3:00 PM\n\
                 Changes how the event repeats\n\
                 The event has no guests",
            ),
            (
                changing(
                    all_day(),
                    moved_days("2026-12-18", "2026-12-18"),
                    true,
                ),
                "“Offsite”, Fri, Dec 18, 2026 (all day)\n\
                 Changes nothing\n\
                 The event has no guests",
            ),
            // Whom it invites and uninvites, and whom that emails.
            (
                changing(with_guests(sync(), &[BO, CY]), inviting(&all), true),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Invites dee@example.com, eve@example.com, fay@example.com \
                 and 1 more; Uninvites bo@example.com\n\
                 Emails the 6 guests: bo@example.com, cy@example.com, \
                 dee@example.com and 3 more",
            ),
            (
                changing(sync(), inviting(&[BO]), true),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Invites bo@example.com\n\
                 Emails the guest, bo@example.com",
            ),
            (
                changing(
                    with_guests(sync(), &[BO, CY]),
                    inviting(&[CY]),
                    false,
                ),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Uninvites bo@example.com\n\
                 Doesn't email the 2 guests",
            ),
            (
                changing(
                    with_guests(sync(), &[BO]),
                    inviting(&["Bo@Example.com"]),
                    true,
                ),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Changes nothing\n\
                 Emails the guest, bo@example.com",
            ),
            // An answer, emailed to the organizer, whose address is made
            // one line, or not.
            (
                changing(
                    organized_by(sync(), "\u{202E}Dee@example.com\n"),
                    answering(Response::Accepted),
                    true,
                ),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Answers: accepted\n\
                 Emails your answer to the organizer, dee@example.com",
            ),
            (
                changing(
                    organized_by(sync(), "dee@example.com"),
                    answering(Response::Declined),
                    false,
                ),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Answers: declined\n\
                 Doesn't email your answer to the organizer",
            ),
            (
                changing(
                    with_guests(sync(), &[BO]),
                    answering(Response::Tentative),
                    true,
                ),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Answers: tentative\n\
                 Emails the guest, bo@example.com",
            ),
            (
                changing(
                    with_guests(sync(), &[BO]),
                    answering(Response::Accepted),
                    false,
                ),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Answers: accepted\n\
                 Doesn't email the guest",
            ),
            (
                changing(
                    organized_by(sync(), "dee@example.com"),
                    renames_and_answers,
                    true,
                ),
                "“Sync”, Fri, Dec 18, 2026, 3:00 PM\n\
                 Renames the event to “Sync”; Answers: accepted\n\
                 Emails the guest, dee@example.com",
            ),
        ];
        for (shown, expected) in cases {
            assert_eq!(shown, expected);
            // Whole, as the harness keeps it and a client shows it.
            assert_eq!(text::preview(&shown).join("\n"), shown);
        }
    }
}
