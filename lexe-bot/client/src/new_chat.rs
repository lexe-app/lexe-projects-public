//! What a new chat on a home starts from: the opening that an account's
//! first chat shows as its agent's, or else the plain page's suggestions.
//! Both pages draw these words, which live here alone.

use lexe_bot_core::{
    api::NextWake,
    ids::HomeId,
    log::{ConnectionState, Grant, HomeKind},
};

use crate::{
    account::AccountState,
    intent::Intent,
    view::{DrawnOpening, NewChatView},
};

/// What the agent can do, on a home whose wake starts its computer.
const WITH_COMPUTER: &str = "I have a computer of my own, with a browser and \
                             room for your files, and it keeps working when \
                             yours is off. I can look things up and get them \
                             done on the web, watch your mail and calendar \
                             once you connect them, and do a job again every \
                             morning or every week.";

/// What the agent can do, on a free account's home, which wakes without its
/// computer.
const FREE: &str = "I can search the web and read pages for you, and work \
                    with your mail and calendar once you connect them. With \
                    a plan I get a computer of my own, with a browser and \
                    room for your files, that keeps working when yours is \
                    off.";

/// The opening's last paragraph.
const QUESTION: &str = "What would you rather not do yourself?";

/// The first task, which shows the agent's browser at work.
const BROWSER_TASK: &str =
    "Compare the three best-reviewed robot vacuums under $400";

/// The first task on a home without its computer.
const FREE_TASK: &str = "Plan a long weekend in Lisbon for two";

/// The opening's last task, and the plain page's first suggestion once mail
/// is connected.
const MAIL: &str = "What needs my reply in this week's mail?";

/// The plain page's suggestion once a calendar is connected.
const CALENDAR: &str = "What is on tomorrow, and what should I prepare?";

/// The opening's second task, and the plain page's first suggestion while
/// nothing is connected.
const BLOOD_TEST: &str = "Help me understand my blood test results";

/// The plain page's suggestions after those of what is connected.
const SUGGESTIONS: [&str; 3] = [
    BLOOD_TEST,
    "What should I check before I sign a job offer?",
    "Help me log my mood every night",
];

/// The quiet line under the opening's tasks, which connects mail.
const CONNECT: &str =
    "Or connect your mail, and I'll find something to take off your hands.";

/// What the first chat asks once the connect line's mail is connected.
const AFTER_CONNECT: &str = "Look through this week's mail and tell me what \
                             you could take off my hands.";

/// The opening that the Debug page shows again on `home`'s new chat, in a
/// free account's words if `free`.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Replay {
    pub home: HomeId,
    pub free: bool,
}

impl NewChatView {
    #[cfg(test)]
    pub(crate) fn drawn(&self, home: String) -> DrawnOpening {
        let Self::Opening {
            greeting,
            paragraphs,
            ..
        } = self
        else {
            panic!("Expected the opening, saw {self:?}");
        };
        DrawnOpening {
            home,
            greeting: greeting.clone(),
            paragraphs: paragraphs.clone(),
        }
    }

    /// The opening, greeting the user by `name` if the account has one: a
    /// free account's if `free`, and with the connect line if `connect`.
    pub(crate) fn opening(
        name: Option<&str>,
        free: bool,
        connect: bool,
    ) -> Self {
        let greeting = match name {
            Some(name) =>
                format!("Hi {name}, I'm your agent. Nice to meet you."),
            None => "Hi, I'm your agent. Nice to meet you.".to_owned(),
        };
        let (can, first_task) = match free {
            true => (FREE, FREE_TASK),
            false => (WITH_COMPUTER, BROWSER_TASK),
        };
        Self::Opening {
            greeting,
            paragraphs: vec![can.to_owned(), QUESTION.to_owned()],
            tasks: [first_task, BLOOD_TEST, MAIL].map(str::to_owned).to_vec(),
            connect: connect.then(|| CONNECT.to_owned()),
        }
    }

    /// The plain page, whose suggestions lead with those of what its home
    /// has connected: `mail`, then a `calendar`.
    fn plain(mail: bool, calendar: bool) -> Self {
        let connected = [(mail, MAIL), (calendar, CALENDAR)]
            .into_iter()
            .filter(|(connected, _)| *connected)
            .map(|(_, suggestion)| suggestion);
        let suggestions = connected.chain(SUGGESTIONS).take(SUGGESTIONS.len());
        Self::Plain {
            suggestions: suggestions.map(str::to_owned).collect(),
        }
    }

    /// The opening's text as drawn, its paragraphs apart, which a first
    /// chat's request quotes to its home; `None` for the plain page.
    pub(crate) fn opening_text(&self) -> Option<String> {
        let Self::Opening {
            greeting,
            paragraphs,
            ..
        } = self
        else {
            return None;
        };
        let drawn = std::iter::once(greeting).chain(paragraphs);
        Some(drawn.map(String::as_str).collect::<Vec<_>>().join("\n\n"))
    }
}

impl AccountState {
    /// What a new chat on `home` starts from: the opening while it would be
    /// the account's first chat or the Debug page shows it again, the wait
    /// while the sync can't yet say, or else the plain page.
    pub fn new_chat_view(&self, home: HomeId) -> NewChatView {
        let connected = |grant| {
            self.model.connections().any(|c| {
                c.home == home
                    && c.state == ConnectionState::Connected
                    && c.grants.contains(&grant)
            })
        };
        let mail = connected(Grant::Mail);
        if self.first_sync {
            return NewChatView::Waiting;
        }
        let replay = self.replay.filter(|replay| replay.home == home);
        match (replay, self.opens_first_chat(home)) {
            (Some(_), _) | (None, Some(true)) => (),
            (None, Some(false)) =>
                return NewChatView::plain(mail, connected(Grant::Calendar)),
            (None, None) => return NewChatView::Waiting,
        }

        let name = self.about().and_then(|entry| entry.about.shown_name());
        let free = match replay {
            Some(replay) => replay.free,
            None =>
                self.next_wakes.get(&home)
                    == Some(&Some(NextWake::WithoutComputer)),
        };
        let connect = !mail && self.may_connect(home, Grant::Mail);
        NewChatView::opening(name.as_deref(), free, connect)
    }

    /// Only quote words this home would still show. Mail can change the
    /// connect line while the words stay the same.
    pub(crate) fn matching_opening(
        &self,
        home: HomeId,
        drawn: &DrawnOpening,
    ) -> Option<String> {
        let view = self.new_chat_view(home);
        let NewChatView::Opening {
            greeting,
            paragraphs,
            ..
        } = &view
        else {
            return None;
        };
        if drawn.home != home.to_string()
            || drawn.greeting != *greeting
            || drawn.paragraphs != *paragraphs
        {
            return None;
        }
        view.opening_text()
    }

    /// A stale mail approval must not start even a plain chat.
    pub(crate) fn take_mail_chat(&mut self) -> Option<Intent> {
        let first = self.connected_mail.take()?;
        let home = self.new_chat_home()?;
        if self.opens_first_chat(home) != Some(true) {
            return None;
        }
        self.matching_opening(home, &first.opening)?;
        Some(Intent::SendFromOpening {
            opening: first.opening,
            text: AFTER_CONNECT.to_owned(),
            model: first.model,
            effort: first.effort,
            names_effort: first.names_effort,
            attachments: Vec::new(),
        })
    }

    /// Whether a new chat on `home` would be the account's first, which
    /// starts from the opening: on the cloud home while the account has had
    /// no chat. A stale copy may lack another device's chat, so it is `None`
    /// on the cloud home until this session's sync has caught up with the
    /// log, or while a first sync runs.
    fn opens_first_chat(&self, home: HomeId) -> Option<bool> {
        let cloud = self
            .home(&home)
            .is_some_and(|found| *found.home_kind == HomeKind::Cloud);
        if !cloud || !self.has_had_no_chat() {
            return Some(false);
        }
        if !self.read_to_end() {
            return None;
        }
        // Keep the plain page usable if the first read never arrives.
        // Only a completed legacy listing implies a computer.
        Some(matches!(
            self.next_wakes.get(&home),
            Some(None | Some(NextWake::Computer | NextWake::WithoutComputer))
        ))
    }

    /// Whether the account has had no chat: the log has none, deleted or
    /// not, and no device asks for one.
    fn has_had_no_chat(&self) -> bool {
        self.model.chats().next().is_none()
            && self.model.deleted_chats().next().is_none()
            && self
                .unanswered()
                .all(|asked| asked.request.creates().is_none())
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{
        ids::{ConnectFlowId, ConnectionId},
        log::{About, Body, ConnectionProvider, Request},
        session::{ConnectOutcome, ConnectionsState},
    };
    use lexe_byte_array::ByteArray;
    use serde_json::Map;

    use super::*;
    use crate::{
        blocks::test::{
            Log, asks, chat, connection, home, other_device, started,
        },
        connections::{ConnectFlow, FirstChat, FlowTo},
        view::SyncState,
    };

    fn opening(log: &Log) -> bool {
        log.state.new_chat_view(home()).opening_text().is_some()
    }

    fn suggestions(log: &Log) -> Vec<String> {
        match log.state.new_chat_view(home()) {
            NewChatView::Plain { suggestions } => suggestions,
            opening => panic!("The plain page: {opening:?}"),
        }
    }

    /// Connects `grants` at Google to the cloud home, as connection `n`.
    fn add_connection(log: &mut Log, n: u8, grants: Vec<Grant>) {
        let google = ConnectionProvider::Google;
        let address = format!("{n}@example.com");
        log.connect(connection(home(), n, google, &address, grants));
    }

    /// The cloud home starts a new chat from the opening while the account
    /// has had no chat, once its sync has caught up: not while a first sync
    /// runs, nor once a device asks for a chat, nor once one is created,
    /// deleted or not. A machine home never does.
    #[test]
    fn the_opening_shows_until_the_account_has_a_chat() {
        let mut log = Log::new();
        assert!(opening(&log));
        log.state.first_sync = true;
        assert!(!opening(&log));
        log.state.first_sync = false;
        let request = Request::NewChat {
            chat: chat(),
            text: "Hi".to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        log.write(other_device(), asks(None, request));
        assert!(!opening(&log));

        let mut log = started();
        assert!(!opening(&log));
        log.write(other_device(), Body::Delete { chat: chat() });
        assert!(!opening(&log));

        assert!(!opening(&Log::with_home(HomeKind::Machine)));
    }

    /// A copy with no chat waits until this session's sync catches up with
    /// the log, as a stale copy may lack another device's chat: then a log
    /// with a chat starts a new chat from the plain page, and one with none
    /// from the opening. A copy with a chat starts from the plain page at
    /// once.
    #[test]
    fn a_copy_without_chats_waits_for_the_catch_up() {
        let stale = || {
            let mut log = Log::new();
            log.state.caught_up = false;
            log
        };
        let waits =
            |log: &Log| log.state.new_chat_view(home()) == NewChatView::Waiting;
        let mut log = stale();
        assert!(waits(&log));
        let request = Request::NewChat {
            chat: chat(),
            text: "Hi".to_owned(),
            attachments: Vec::new(),
            model: None,
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: false,
        };
        log.write(other_device(), asks(None, request));
        let _ = log.state.set_sync(SyncState::Live);
        assert_eq!(suggestions(&log), SUGGESTIONS);

        let mut log = stale();
        let _ = log.state.set_sync(SyncState::Connecting);
        assert!(waits(&log));
        let _ = log.state.set_sync(SyncState::Live);
        assert!(opening(&log));
        // Once caught up, a dropped socket keeps the opening.
        let _ = log.state.set_sync(SyncState::Connecting);
        assert!(opening(&log));

        let mut log = started();
        log.state.caught_up = false;
        assert_eq!(suggestions(&log), SUGGESTIONS);
    }

    #[test]
    fn a_live_sync_can_precede_the_homes_listing() {
        let mut log = Log::new();
        let _ = log.state.set_sync(SyncState::Live);
        log.state.next_wakes.clear();
        assert_eq!(suggestions(&log), SUGGESTIONS);
        for wake in [NextWake::Unknown, NextWake::NoCredit] {
            log.state.next_wakes.insert(home(), Some(wake));
            assert!(!opening(&log));
        }
        log.state
            .next_wakes
            .insert(home(), Some(NextWake::WithoutComputer));
        assert!(
            log.state
                .new_chat_view(home())
                .opening_text()
                .unwrap()
                .contains(FREE)
        );
        for wake in [None, Some(NextWake::Computer)] {
            log.state.next_wakes.insert(home(), wake);
            assert!(
                log.state
                    .new_chat_view(home())
                    .opening_text()
                    .unwrap()
                    .contains(WITH_COMPUTER)
            );
        }
    }

    /// The opening greets the user by name once the account has one, and
    /// is a free account's while the cloud home's next wake would start it
    /// without its computer. Its connect line shows until mail is
    /// connected, unless the home can't connect mail.
    #[test]
    fn the_opening_follows_the_name_the_computer_and_mail() {
        let mut log = Log::new();
        let to_owned = |words: &[&str]| -> Vec<String> {
            words.iter().copied().map(str::to_owned).collect()
        };
        let greeting = "Hi, I'm your agent. Nice to meet you.";
        let mut shown = NewChatView::Opening {
            greeting: greeting.to_owned(),
            paragraphs: to_owned(&[WITH_COMPUTER, QUESTION]),
            tasks: to_owned(&[BROWSER_TASK, BLOOD_TEST, MAIL]),
            connect: Some(CONNECT.to_owned()),
        };
        assert_eq!(log.state.new_chat_view(home()), shown);
        let text = format!("{greeting}\n\n{WITH_COMPUTER}\n\n{QUESTION}");
        assert_eq!(shown.opening_text(), Some(text));

        let about = About {
            name: Some("Sam".to_owned()),
            tz: None,
            rest: Map::new(),
        };
        log.write(other_device(), Body::About(about));
        log.state
            .next_wakes
            .insert(home(), Some(NextWake::WithoutComputer));
        let NewChatView::Opening {
            greeting,
            paragraphs,
            tasks,
            ..
        } = &mut shown
        else {
            unreachable!("The opening");
        };
        *greeting = "Hi Sam, I'm your agent. Nice to meet you.".to_owned();
        *paragraphs = to_owned(&[FREE, QUESTION]);
        *tasks = to_owned(&[FREE_TASK, BLOOD_TEST, MAIL]);
        assert_eq!(log.state.new_chat_view(home()), shown);

        let connect = |log: &Log| match log.state.new_chat_view(home()) {
            NewChatView::Opening { connect, .. } => connect,
            plain => panic!("The opening: {plain:?}"),
        };
        let why = "Cloud couldn't open your connected accounts".to_owned();
        let unavailable = ConnectionsState::Unavailable { why };
        log.state.connectable.insert(home(), unavailable);
        assert_eq!(connect(&log), None);
        log.state.connectable.clear();
        add_connection(&mut log, 1, vec![Grant::Calendar]);
        assert_eq!(connect(&log), Some(CONNECT.to_owned()));
        add_connection(&mut log, 2, vec![Grant::Mail]);
        assert_eq!(connect(&log), None);
    }

    /// The Debug page shows the opening again on its home, whatever chats
    /// the account has had, in a free account's words if asked.
    #[test]
    fn a_replay_shows_the_opening_again() {
        let mut log = started();
        let shown = |log: &Log| match log.state.new_chat_view(home()) {
            NewChatView::Opening { paragraphs, .. } =>
                Some(paragraphs[0].clone()),
            NewChatView::Plain { .. } | NewChatView::Waiting => None,
        };
        assert_eq!(shown(&log), None);
        let replay = |free| Some(Replay { home: home(), free });
        log.state.replay = replay(false);
        assert_eq!(shown(&log).as_deref(), Some(WITH_COMPUTER));
        log.state.replay = replay(true);
        assert_eq!(shown(&log).as_deref(), Some(FREE));
        log.state.first_sync = true;
        assert_eq!(log.state.new_chat_view(home()), NewChatView::Waiting);
        log.state.first_sync = false;
        assert_eq!(shown(&log).as_deref(), Some(FREE));
    }

    /// Past the first chat, a new chat starts from the plain page, whose
    /// suggestions lead with those of the mail and the calendar that its
    /// home has connected.
    #[test]
    fn the_plain_page_suggests_by_what_is_connected() {
        let mut log = started();
        assert_eq!(suggestions(&log), SUGGESTIONS);
        add_connection(&mut log, 1, vec![Grant::Calendar]);
        let [first, second, _] = SUGGESTIONS;
        assert_eq!(suggestions(&log), [CALENDAR, first, second]);
        add_connection(&mut log, 2, vec![Grant::Mail]);
        assert_eq!(suggestions(&log), [MAIL, CALENDAR, first]);
    }

    #[test]
    fn a_late_connection_cannot_start_a_cancelled_or_failed_chat() {
        for cancelled in [true, false] {
            let mut log = Log::new();
            let to = FlowTo::Provider {
                provider: ConnectionProvider::Google,
                grants: vec![Grant::Mail],
            };
            let first = FirstChat {
                opening: log
                    .state
                    .new_chat_view(home())
                    .drawn(home().to_string()),
                model: Some("B".to_owned()),
                effort: None,
                names_effort: false,
            };
            let flow = ConnectFlow::new(to, Some(first));
            let id = flow.id;
            log.state.connect_flows.insert(home(), flow);
            if cancelled {
                let _ = log.state.dismiss_home_flow(home());
            } else {
                let failed = ConnectOutcome::Failed {
                    why: "Denied".to_owned(),
                };
                log.state.home_flow_ended(home(), id, failed);
            }
            let connection = ConnectionId::from_array([1; 16]);
            log.state.home_flow_ended(
                home(),
                id,
                ConnectOutcome::Connected { connection },
            );
            assert_eq!(log.state.take_mail_chat(), None);
        }
    }

    /// Mail that a flow from the connect line connected starts the first
    /// chat, while a new chat would still be the account's first: not mail
    /// from a flow started elsewhere, a flow that connected no mail, nor
    /// mail connected once the account has a chat, even from the opening
    /// that the Debug page shows again.
    #[test]
    fn mail_from_the_connect_line_starts_the_first_chat() {
        let drawn = Log::new()
            .state
            .new_chat_view(home())
            .drawn(home().to_string());
        let connected = |log: &mut Log, first_chat: bool, grants| {
            let id = ConnectFlowId::from_array([1; 16]);
            let to = FlowTo::Provider {
                provider: ConnectionProvider::Google,
                grants,
            };
            let first = first_chat.then(|| FirstChat {
                opening: drawn.clone(),
                model: Some("B".to_owned()),
                effort: Some("high".to_owned()),
                names_effort: true,
            });
            let mut flow = ConnectFlow::new(to, first);
            flow.id = id;
            log.state.connect_flows.insert(home(), flow);
            let connection = ConnectionId::from_array([1; 16]);
            let outcome = ConnectOutcome::Connected { connection };
            log.state.home_flow_ended(home(), id, outcome);
            log.state.take_mail_chat()
        };
        let asked = Some(Intent::SendFromOpening {
            opening: drawn.clone(),
            text: AFTER_CONNECT.to_owned(),
            model: Some("B".to_owned()),
            effort: Some("high".to_owned()),
            names_effort: true,
            attachments: Vec::new(),
        });

        let mut log = Log::new();
        let mail = || vec![Grant::Mail];
        // Completion before the grant, and the grant before completion.
        assert_eq!(connected(&mut log, true, mail()), asked);
        add_connection(&mut log, 1, mail());
        assert_eq!(log.state.take_mail_chat(), None);
        let mut log = Log::new();
        add_connection(&mut log, 1, mail());
        assert_eq!(connected(&mut log, true, mail()), asked);
        assert_eq!(connected(&mut log, false, mail()), None);
        assert_eq!(connected(&mut log, true, vec![Grant::Calendar]), None);
        log.state
            .next_wakes
            .insert(home(), Some(NextWake::WithoutComputer));
        assert_eq!(connected(&mut log, true, mail()), None);
        let mut log = started();
        assert_eq!(connected(&mut log, true, mail()), None);
        log.state.replay = Some(Replay {
            home: home(),
            free: false,
        });
        assert_eq!(connected(&mut log, true, mail()), None);
    }
}
