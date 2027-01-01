//! The agent sessions: one with each home that is up, through the backend's
//! relay, end-to-end encrypted with Noise ([`ClientSession`]). A session
//! carries what need not last: the computer's state, runs, and the items a
//! home is still making. It also pairs this device with a machine home.
//!
//! Each home's session is a task that connects again after a break, for as
//! long as the account is unlocked; the client sends it [`Command`]s.

use std::{collections::BTreeSet, time::Duration};

use futures_channel::{
    mpsc::{self, UnboundedReceiver},
    oneshot,
};
use futures_util::{StreamExt, future, stream};
use lexe_bot_core::{
    api::{BotErrorKind, DesktopState, Empty, RELAY_WAITING, TokenMessage},
    ids::{AccountNumber, ChatId, ConnectFlowId, HomeId},
    log::{Body, HomeKind, RecordRef},
    session::{
        Abilities, ClientEvent, ClientSession, PairError, RunState,
        ShareOutcome, ToClient, ToHome,
    },
};
use lexe_crypto::rng::SysRng;
use serde::{Deserialize, Serialize};

use crate::{
    account::AccountState,
    connections::{self, ConnectFlow},
    files,
    intent::Secret,
    platform::{Socket, SocketMessage},
    remote::{Ctx, TaskError},
    verification::EnclaveChecks,
    view::{
        DeletionState, ErrorKind, ErrorView, HomeState, PairingState,
        SyncState, WakeStep,
    },
};

/// The cloud home a sign-up on this device made, which the device keeps
/// until the log has its `home` record: the one home whose record it writes
/// again, if that was lost. What the server lists is no reason to write one.
#[derive(Serialize, Deserialize)]
pub(super) struct MadeHome {
    pub account: AccountNumber,
    pub home: HomeId,
}

/// What [`Ctx::repair_home`] found to do.
enum Repair {
    /// Nothing yet: the log isn't caught up, or the record is on its way.
    Wait,
    Wrote,
    /// Nothing ever: the log has the record, or the home is another
    /// account's.
    Done,
}

#[cfg(test)]
thread_local! {
    /// What each session on this thread kept of the flow that it sent as it
    /// opened, as JSON, which a test reads for a pasted token.
    pub(super) static FLOWS_KEPT: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// What the client asks of a home's session.
#[allow(clippy::large_enum_variant)] // Few, and short-lived
pub(super) enum Command {
    Send(ToHome),
    /// Sends the start of flow `flow`, read as it is sent, if the device
    /// runs the flow and the flow starts still.
    Start(ConnectFlowId),
    /// Sends the stop that the device holds for `chat`, through `turn`, once
    /// a session, as soon as the home's status says how it takes stops.
    Stop {
        chat: ChatId,
        turn: RecordRef,
    },
    /// Pairs with the code the home shows, as typed.
    Pair(Secret),
    /// Sends what the incognito chats have for the home, which stays with
    /// them until the session takes it ([`AccountState::take_incognito`]).
    Incognito,
}

/// What a session's task waits on.
#[allow(clippy::large_enum_variant)] // Few, and short-lived
enum Input {
    Socket(SocketMessage),
    /// The socket closed.
    Closed,
    Command(Command),
    /// The client stopped sending commands: the account locked or signed
    /// out.
    Stop,
}

/// How a session ended.
enum Ended {
    /// The socket closed, so the home may be gone: connect again later,
    /// sooner if the session did any good.
    Closed { useful: bool },
    /// The relay said the home isn't connected: connect again once the
    /// server says it is, or a wake. `waited` if the relay held the
    /// session for the home first.
    NotConnected { waited: bool },
    /// The socket closed while a `start_over` that the session sent still
    /// held, so the home starts over: connect again once it is up.
    StartedOver,
    /// The account is no longer unlocked.
    Stopped,
}

/// A home whose `lexebot` this client expects to join the relay soon, so
/// that its session waits for the home rather than take its absence for
/// sleep.
#[derive(Copy, Clone, Eq, PartialEq)]
pub(super) struct Start {
    /// By when, in unix milliseconds.
    by: u64,
    /// Whether it joins again after its session closed, rather than starts
    /// after this client woke it, so that not joining fails nothing.
    rejoin: bool,
}

impl Ctx {
    /// Where the device keeps the [`MadeHome`].
    pub(super) const MADE_HOME: &str = "made-home";
    /// How long a cloud home that this client woke, or provisioned, has to
    /// start: until then, the relay saying its `lexebot` isn't connected means
    /// it is still starting.
    const START_GRACE: Duration = match cfg!(test) {
        true => Duration::from_secs(2),
        false => Duration::from_secs(60),
    };
    /// How long a home whose session closed after it opened has to join the
    /// relay again, from the session's next try. `lexebot` tries the relay
    /// again at most 30 s apart, as its `Backoff` says, and connects within
    /// a few seconds.
    const REJOIN_GRACE: Duration = match cfg!(test) {
        true => Duration::from_secs(2),
        false => Duration::from_secs(35),
    };
    /// What sets when a session with a home that is starting is tried
    /// again, as [`Self::start_retry_at`] says.
    const START_RETRY: Duration = match cfg!(test) {
        true => Duration::from_millis(50),
        false => Duration::from_secs(1),
    };
    const START_RETRY_MAX: Duration = match cfg!(test) {
        true => Duration::from_millis(250),
        false => Duration::from_secs(5),
    };
    /// How often a deletion looks for its home retired in the log: at
    /// first, twice as long after each look, and at most.
    const RETIRE_POLL: Duration = match cfg!(test) {
        true => Duration::from_millis(20),
        false => Duration::from_millis(250),
    };
    const RETIRE_POLL_MAX: Duration = match cfg!(test) {
        true => Duration::from_millis(80),
        false => Duration::from_secs(4),
    };
    /// How long a deletion waits for the log to take its home's retirement,
    /// as a device out of reach of the server can't, before it fails.
    const RETIRE_WAIT: Duration = match cfg!(test) {
        true => Duration::from_millis(500),
        false => Duration::from_secs(2 * 60),
    };
    /// How often the homes' states are read while the account is unlocked.
    pub(super) const HOMES_POLL: Duration = match cfg!(test) {
        true => Duration::from_millis(100),
        false => Duration::from_secs(30),
    };
    /// Usage listing and the feed take about 70 seconds. Nine reads
    /// ten seconds apart leave room for a late charge.
    const CHARGE_READS: u8 = 9;
    /// The longest message a home's session sends: one Noise message.
    const MAX_RELAYED: usize = 65_535;

    /// Keeps the homes' states and the account's credit, and a session with
    /// each home that is up, while the account is unlocked.
    pub(super) async fn watch_homes(&self, mut turns: mpsc::Receiver<()>) {
        let mut fast_reads = 0u8;
        while self.check_current().is_ok() {
            // A failed read leaves the last balance in place.
            let _ = self.read_homes().await;
            let wait = match fast_reads.checked_sub(1) {
                Some(left) => {
                    fast_reads = left;
                    Self::HOMES_POLL / 3
                }
                None => Self::HOMES_POLL,
            };
            match future::select(turns.next(), self.platform.sleep(wait)).await
            {
                future::Either::Left((None, _)) => return,
                future::Either::Left((Some(()), _)) =>
                    fast_reads = Self::CHARGE_READS,
                future::Either::Right(_) => (),
            }
        }
    }

    /// Once the sync is live again, after lexe.bot was away and may have
    /// ended a wake: reads the homes at once, and has each cloud home that a
    /// request of the user's waits on ready, unless listed connected.
    pub(super) async fn rejoined(&self) {
        // A failed read leaves the last listing to go by.
        let _ = self.read_homes().await;
        let listed = self.lock().listed_homes.clone().unwrap_or_default();
        let connected =
            |home| listed.iter().any(|h| h.home == home && h.connected);
        let Ok(awaited) = self.read_account(|a| a.state.awaited_homes()) else {
            return;
        };
        let awaited = awaited
            .into_iter()
            .filter(|home| !connected(*home))
            .collect::<BTreeSet<_>>();
        for home in awaited {
            self.make_ready(home, true);
        }
    }

    /// Reads what the server says of the homes, and acts on it: it fails if
    /// the read does, and shows what acting on it failed with.
    pub(super) async fn read_homes(&self) -> Result<(), TaskError> {
        let found = self.read_bot_account().await?;
        self.lock().listed_homes = Some(found.homes);
        if let Err(e) = self.show_homes().await {
            self.error(e);
        }
        Ok(())
    }

    /// Deletes machine home `home` from the server, once the log has it
    /// retired: then the server forgets it, its key and its place in the
    /// quota. Before that, the log could bring it back.
    pub(super) async fn delete_home(&self, home: HomeId) {
        let deletion = |state| {
            self.update_account(|account| {
                account.state.deletions.insert(home, state);
            });
        };
        let (mut poll, mut waited) = (Self::RETIRE_POLL, Duration::ZERO);
        loop {
            let found = self.read_account(|account| {
                let found = account.state.model.home(&home);
                let retired = found.is_some_and(|found| found.retired);
                (retired, found.map(|found| found.name.clone()))
            });
            match found {
                Ok((true, _)) => break,
                Ok((false, name)) if waited >= Self::RETIRE_WAIT => {
                    let name = name.as_deref().unwrap_or("the computer");
                    let error = format!(
                        "lexe.bot couldn't remove {name}. Check your \
                         connection and try again."
                    );
                    let error = ErrorView::new(ErrorKind::Network, error);
                    return deletion(DeletionState::Failed { error });
                }
                Ok((false, _)) => (),
                Err(_) => return,
            }
            self.platform.sleep(poll).await;
            waited += poll;
            poll = (poll * 2).min(Self::RETIRE_POLL_MAX);
        }
        deletion(DeletionState::Working);
        let deleted = async {
            let token = self.token().await?;
            let path = format!("/homes/{home}");
            self.bot.delete::<Empty>(&path, Some(&token)).await?;
            Ok::<_, TaskError>(())
        };
        match deleted.await {
            Ok(()) => {
                self.update_account(|account| {
                    account.state.deletions.remove(&home);
                    account.state.deleted.insert(home);
                    account.state.home_states.remove(&home);
                });
            }
            Err(TaskError::Stopped) => (),
            Err(e) => deletion(DeletionState::Failed { error: e.view() }),
        }
    }

    /// Acts on what the server last said of the homes: connects to those it
    /// says are up, and shows the rest.
    pub(super) async fn show_homes(&self) -> Result<(), TaskError> {
        if let Err(e) = self.repair_home().await {
            self.error(e);
        }
        // A read may list the homes anew while the repair waits on the
        // store, and an older listing acted on after it would undo what it
        // did, as forget a home it deleted. So the listing is taken only now.
        let Some(homes) = self.lock().listed_homes.clone() else {
            return Ok(());
        };
        self.update_account(|account| {
            let alarms = homes.iter().filter_map(|status| {
                let outcome = status.alarm.as_ref()?.outcome.clone()?;
                Some((status.home, outcome))
            });
            account.state.alarms = alarms.collect();
            let deleted = homes.iter().filter_map(|status| {
                Some((status.home, status.deleted.clone()?))
            });
            account.state.deleted_desktops = deleted.collect();
            for (home, deleted) in account.state.deleted_desktops.clone() {
                account.state.desktop_deleted(home, &deleted);
            }
            let next_wakes =
                homes.iter().map(|status| (status.home, status.next_wake));
            account.state.next_wakes = next_wakes.collect();
        });
        // A machine home the log retired, which the server still lists, as
        // when the app closed before it was deleted, is deleted now. One this
        // session deleted is left alone while a listing names it, as one
        // read before the deletion does.
        let undeleted = self.update_account(|account| {
            let state = &mut account.state;
            state
                .deleted
                .retain(|home| homes.iter().any(|h| h.home == *home));
            let homes = homes.iter().filter(|h| h.kind == HomeKind::Machine);
            let retired = homes.filter(|h| {
                let found = state.model.home(&h.home);
                found.is_some_and(|found| found.retired)
                    && !state.deletions.contains_key(&h.home)
                    && !state.deleted.contains(&h.home)
            });
            let retired = retired.map(|h| h.home).collect::<Vec<_>>();
            for home in &retired {
                state.deletions.insert(*home, DeletionState::Asked);
            }
            retired
        });
        for home in undeleted.into_iter().flatten() {
            let ctx = self.clone();
            self.spawn_task(Box::pin(
                async move { ctx.delete_home(home).await },
            ));
        }
        self.send_owed_keys(&homes);
        // Only a home the log names is reached: the server's word adds none.
        let known = self.read_account(|account| {
            let model = &account.state.model;
            let homes = homes.iter();
            let known = homes
                .filter(|h| model.home(&h.home).is_some_and(|h| !h.retired));
            known.map(|h| h.home).collect::<BTreeSet<_>>()
        })?;
        for home in homes.into_iter().filter(|h| known.contains(&h.home)) {
            if home.connected {
                self.connect(home.home);
                continue;
            }
            if self.lock().sessions.contains_key(&home.home)
                || self.lock().waking.contains_key(&home.home)
            {
                continue;
            }
            // A home woken without its computer has its desktop asleep; a
            // client that may not start one so goes by its desktop alone.
            let without_computer = self.config.without_computer;
            let woken = home.without_computer.filter(|_| without_computer);
            let desktop = woken.or(home.desktop);
            let state = match (home.kind, desktop) {
                (HomeKind::Cloud, Some(DesktopState::Waking)) =>
                    HomeState::Waking {
                        step: WakeStep::Placing,
                    },
                (HomeKind::Cloud, _) => HomeState::Asleep,
                _ => HomeState::Offline,
            };
            self.show_idle(home.home, state);
        }
        Ok(())
    }

    /// Writes the `home` record of the cloud home this device made, if the
    /// log, once caught up, has none, as when the sign-up's was lost.
    async fn repair_home(&self) -> Result<(), TaskError> {
        let Some(made) = self.load_json::<MadeHome>(Self::MADE_HOME).await?
        else {
            return Ok(());
        };
        let now = self.platform.now_ms();
        let repair = self.update_account(|account| {
            let state = &mut account.state;
            if account.number != made.account
                || state.model.home(&made.home).is_some()
            {
                return Repair::Done;
            }
            let writing = state.outbox.iter().any(|mine| {
                matches!(&mine.record.body, Body::Home(h) if h.home == made.home)
            });
            if state.sync != SyncState::Live || writing {
                return Repair::Wait;
            }
            let record = Self::cloud_home_record(&account.keys, made.home);
            match state.write(now, record, &account.keys) {
                Ok(_) => Repair::Wrote,
                Err(_) => Repair::Wait,
            }
        });
        match repair {
            Some(Repair::Done) =>
                self.keep_json::<MadeHome>(Self::MADE_HOME, None).await,
            Some(Repair::Wrote) => {
                self.outbox_changed();
                Ok(())
            }
            Some(Repair::Wait) | None => Ok(()),
        }
    }

    /// Opens a session with `home`, unless one is open, and keeps it open
    /// while the account is unlocked. One that waits to try again tries at
    /// once.
    pub(super) fn connect(&self, home: HomeId) {
        let mut shared = self.lock();
        if shared.sessions.contains_key(&home) {
            drop(shared);
            return self.retry_session(home);
        }
        let (tx, rx) = mpsc::unbounded();
        shared.sessions.insert(home, tx);
        let epoch = shared.epoch;
        drop(shared);
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move {
            ctx.keep_session(home, epoch, rx).await;
            // Its sender is closed, unless another session took its place.
            let mut shared = ctx.lock();
            let ended =
                shared.sessions.get(&home).is_some_and(|tx| tx.is_closed());
            if ended {
                shared.sessions.remove(&home);
            }
        }));
    }

    /// Gives `home`, which this client just woke, provisioned or started
    /// over, [`Self::START_GRACE`] to start, unless its session is open
    /// already.
    pub(super) fn expect_start(&self, home: HomeId) {
        if self.is_online(home) {
            return;
        }
        let by = self.platform.now_ms() + Self::START_GRACE.as_millis() as u64;
        let start = Start { by, rejoin: false };
        self.lock().starting.insert(home, start);
    }

    /// A rejoin whose grace runs from the next try of its home's session,
    /// at most `wait` from now.
    fn rejoin_after(&self, wait: Duration) -> Start {
        let grace = (wait + Self::REJOIN_GRACE).as_millis() as u64;
        let by = self.platform.now_ms() + grace;
        Start { by, rejoin: true }
    }

    /// The home can't join the relay while lexe.bot is out of reach, so the
    /// grace of `home`, if it rejoins, runs again from its session's next
    /// try, at most `wait` from now.
    fn defer_rejoin(&self, home: HomeId, wait: Duration) {
        let rejoin = self.rejoin_after(wait);
        let mut shared = self.lock();
        if let Some(start) = shared.starting.get_mut(&home)
            && start.rejoin
        {
            *start = rejoin;
        }
    }

    /// Has `home`'s session, if it waits to try again, try at once. For
    /// when this client learns that the home is up.
    pub(super) fn retry_session(&self, home: HomeId) {
        if let Some(retry) = self.lock().session_retries.remove(&home) {
            let _ = retry.send(());
        }
    }

    /// Lets [`Self::retry_session`], from now on, cut short the next wait of
    /// `home`'s session to try again.
    fn hear_retry(&self, home: HomeId) -> oneshot::Receiver<()> {
        let (retry, up) = oneshot::channel();
        self.lock().session_retries.insert(home, retry);
        up
    }

    /// Waits `wait` before a session with `home` is tried again, or less if
    /// [`Self::retry_session`] said the home is up since
    /// [`Self::hear_retry`] made `up`.
    async fn wait_to_retry(
        &self,
        home: HomeId,
        up: oneshot::Receiver<()>,
        wait: Duration,
    ) {
        future::select(self.platform.sleep(wait), up).await;
        self.lock().session_retries.remove(&home);
    }

    /// When a session with a home that is starting is tried again for the
    /// `retry`th time, counting from 0, as a time since its first refusal.
    ///
    /// A woken cloud home's first try often comes just before its `lexebot`
    /// joins the relay, so the first retries come at a quarter and a half of
    /// [`Self::START_RETRY`]. The rest come at it, then twice as far apart
    /// each time, up to [`Self::START_RETRY_MAX`]. Each keeps to its time
    /// however long the tries before it took, so the first two put off none
    /// of the rest.
    pub(super) fn start_retry_at(retry: u32) -> Duration {
        match retry {
            0 => Self::START_RETRY / 4,
            1 => Self::START_RETRY / 2,
            _ => {
                let apart = (2..retry).scan(Self::START_RETRY, |apart, _| {
                    *apart = (*apart * 2).min(Self::START_RETRY_MAX);
                    Some(*apart)
                });
                Self::START_RETRY + apart.sum::<Duration>()
            }
        }
    }

    /// Whether `home` is still starting, after this client woke it.
    pub(super) fn is_starting(&self, home: HomeId) -> bool {
        self.starting(home).is_some_and(|start| !start.rejoin)
    }

    /// Whether `home` is still starting, or rejoining after its session
    /// closed, so that its `lexebot` should join the relay soon.
    fn is_joining(&self, home: HomeId) -> bool {
        self.starting(home).is_some()
    }

    /// The start or rejoin of `home`, unless its grace is over.
    fn starting(&self, home: HomeId) -> Option<Start> {
        let start = self.lock().starting.get(&home).copied()?;
        (self.platform.now_ms() < start.by).then_some(start)
    }

    /// Ends the start of `home`, whose wake ended without it up, unless the
    /// home rejoins, which a wake doesn't end. Returns whether it does.
    pub(super) fn end_start(&self, home: HomeId) -> bool {
        let mut shared = self.lock();
        let rejoins = shared.starting.get(&home).is_some_and(|s| s.rejoin);
        if !rejoins {
            shared.starting.remove(&home);
        }
        rejoins
    }

    /// Whether this client wakes `home` now.
    fn is_waking(&self, home: HomeId) -> bool {
        self.lock().waking.contains_key(&home)
    }

    /// Ends `home`'s session of `epoch`, which didn't connect, and returns
    /// whether this client had started the home, or `None` if the home is
    /// still waking, starting or rejoining. A wake on another thread may
    /// expect the home to start and connect it at any moment, so its start
    /// is read and the session ended under one lock. The wake then finds
    /// either the home starting, for this session to try again, or no
    /// session, and opens one.
    fn end_unconnected(&self, home: HomeId, epoch: u64) -> Option<bool> {
        let now = self.platform.now_ms();
        let mut shared = self.lock();
        if shared.waking.contains_key(&home)
            || shared.starting.get(&home).is_some_and(|s| now < s.by)
        {
            return None;
        }
        if shared.epoch == epoch {
            shared.sessions.remove(&home);
        }
        let start = shared.starting.remove(&home);
        Some(start.is_some_and(|start| !start.rejoin))
    }

    /// Whether `home`, which is starting or rejoining, is a cloud home whose
    /// computer went to sleep since, so that it can't connect, and no wake
    /// expects it to start. If so, its start and its session of `epoch` end,
    /// under one lock, as in [`Self::end_unconnected`].
    async fn start_slept(&self, home: HomeId, epoch: u64) -> bool {
        if !self.is_cloud(home) || self.is_waking(home) {
            return false;
        }
        let start = self.lock().starting.get(&home).copied();
        let read = self.read_desktop().await;
        if !read.is_ok_and(|desktop| desktop.is_none_or(|d| d.asleep())) {
            return false;
        }
        // A home awake without its computer has its desktop asleep.
        let without_computer = self.config.without_computer;
        if without_computer && self.awake_without_computer().await {
            return false;
        }
        // A wake under way, or one that ran while the desktop was read,
        // expects the home to start.
        let mut shared = self.lock();
        if shared.waking.contains_key(&home)
            || shared.starting.get(&home).copied() != start
        {
            return false;
        }
        shared.starting.remove(&home);
        if shared.epoch == epoch {
            shared.sessions.remove(&home);
        }
        true
    }

    /// Shows `state` for `home`, whose session ended for good, unless a wake
    /// under way shows its steps.
    fn leave_session(&self, home: HomeId, state: HomeState) {
        if !self.lock().waking.contains_key(&home) {
            self.show_idle(home, state);
        }
    }

    /// Shows cloud home `home` asleep, as its computer went to sleep after
    /// this client woke it, unless a wake since shows its steps. A hold of
    /// an account out of credit sleeps it too, so the credit is read again.
    pub(super) fn show_slept(&self, home: HomeId) {
        self.lock().starting.remove(&home);
        self.leave_session(home, HomeState::Asleep);
        self.refresh_credit();
    }

    /// Shows `state` for `home`, which has no session open, unless it shows
    /// why its start failed: only a wake, or its session, says more. A home
    /// asleep under a turn of the user's is woken for it, once
    /// ([`AccountState::wake_for_turn`]).
    fn show_idle(&self, home: HomeId, state: HomeState) {
        let waking = matches!(state, HomeState::Waking { .. });
        {
            let mut shared = self.lock();
            if waking {
                shared.failed_starts.remove(&home);
            } else if shared.failed_starts.contains(&home) {
                return;
            }
        }
        let asleep = state == HomeState::Asleep;
        let wake = self.update_account(|account| {
            account.state.set_home_state(home, state);
            asleep && account.state.wake_for_turn(home)
        });
        if wake == Some(true) {
            self.make_ready(home, true);
        }
    }

    /// Shows `home` connecting, unless it shows why its session failed,
    /// which stays through each try.
    fn show_connecting(&self, home: HomeId) {
        self.update_account(|account| {
            let shown = account.state.home_states.get(&home);
            if !matches!(shown, Some(HomeState::Unreachable { .. })) {
                account.state.set_home_state(home, HomeState::Connecting);
            }
        });
    }

    /// Whether this client tells `home` how far it read the log: a cloud
    /// home, if [`Config::without_computer`] says it may start one without
    /// its computer.
    ///
    /// [`Config::without_computer`]: crate::config::Config::without_computer
    fn sends_seen(&self, home: HomeId) -> bool {
        self.config.without_computer && self.is_cloud(home)
    }

    /// Tells each cloud home with a session how far this device read the
    /// log, once the replica grew. A session that isn't open drops it, and
    /// tells its home as it opens.
    pub(super) fn send_seen(&self) {
        if !self.config.without_computer {
            return;
        }
        let Ok(read) = self.read_account(|account| account.state.seen()) else {
            return;
        };
        let homes = self.lock().sessions.keys().copied().collect::<Vec<_>>();
        for home in homes.into_iter().filter(|&home| self.is_cloud(home)) {
            self.command(home, Command::Send(ToHome::Seen { read }));
        }
    }

    /// Hands `command` to `home`'s session; `false` if there is none.
    pub(super) fn command(&self, home: HomeId, command: Command) -> bool {
        let shared = self.lock();
        let session = shared.sessions.get(&home);
        session.is_some_and(|tx| tx.unbounded_send(command).is_ok())
    }

    async fn keep_session(
        &self,
        home: HomeId,
        epoch: u64,
        commands: UnboundedReceiver<Command>,
    ) {
        let commands = commands
            .map(Input::Command)
            .chain(stream::once(async { Input::Stop }));
        let mut commands = Box::pin(commands);
        let mut backoff = Duration::from_secs(1);
        // While the home starts, when its session was first refused, and how
        // many times it was tried since.
        let mut start_tries = None::<(u64, u32)>;
        while self.check_epoch(epoch).is_ok() {
            // A starting home heard from during the try is up, so the wait
            // after the try ends at once.
            let up = self.hear_retry(home);
            let scheduled = start_tries.is_some();
            let mut flow_sent = None;
            let ended = self
                .session(home, scheduled, &mut flow_sent, &mut commands)
                .await;
            // A flow this session sent, which starts still, has from its
            // close as long as from a send for the home to say a word of it.
            if let Some(flow) = flow_sent
                && let Some(Some(deadline)) = self.update_account(|account| {
                    account.state.home_flow_sent(home, flow)
                })
            {
                let wait = connections::SILENT_WAIT;
                self.flow_deadline(home, flow, deadline, wait);
            }
            let now = self.platform.now_ms();
            self.update_account(|account| {
                // A call in flight fails as the session did, such as for a
                // read budget spent; else as `session_ended` says.
                if let Err(e) = &ended {
                    account.state.fail_calls(home, e.view());
                }
                account.state.session_ended(home, now);
            });
            match ended {
                Ok(Ended::Stopped) | Err(TaskError::Stopped) => return,
                Ok(Ended::NotConnected { waited }) => {
                    let Some(started) = self.end_unconnected(home, epoch)
                    else {
                        if self.start_slept(home, epoch).await {
                            return self.show_slept(home);
                        }
                        // The relay held the session as long as it holds
                        // one, so it asks again at once.
                        if waited {
                            start_tries = None;
                            continue;
                        }
                        // A relay that holds no session, as an older one,
                        // refuses at once: the wake's next step has the
                        // session try again, and the schedule follows it.
                        if self.is_waking(home) {
                            self.wait_to_retry(home, up, Self::START_GRACE)
                                .await;
                            continue;
                        }
                        let now = self.platform.now_ms();
                        let (first, tries) = start_tries.unwrap_or((now, 0));
                        start_tries = Some((first, tries + 1));
                        let since =
                            Duration::from_millis(now.saturating_sub(first));
                        let retry =
                            Self::start_retry_at(tries).saturating_sub(since);
                        tracing::info!(
                            "Home {home} isn't connected yet: trying again \
                             in {retry:?}"
                        );
                        self.wait_to_retry(home, up, retry).await;
                        continue;
                    };
                    // One this client started, whose session never opened
                    // in the time it had, failed to start, unless it shows
                    // a reason already.
                    if started && !self.lock().failed_starts.contains(&home) {
                        let error = "The home started but did not connect";
                        let error = ErrorView::new(ErrorKind::Other, error);
                        return self.fail_start(home, error);
                    }
                    let state = match self.is_cloud(home) {
                        true => HomeState::Asleep,
                        false => HomeState::Offline,
                    };
                    return self.leave_session(home, state);
                }
                // The home went, or lexe.bot did, and either may be back
                // soon, so the home has a grace to join again, unless its
                // computer went to sleep. A start it had is over.
                Ok(Ended::Closed { useful: true }) => {
                    backoff = Duration::from_secs(1);
                    let rejoin = self.rejoin_after(backoff);
                    self.lock().starting.insert(home, rejoin);
                    self.set_home_state(home, HomeState::Connecting);
                    if self.start_slept(home, epoch).await {
                        return self.show_slept(home);
                    }
                }
                // Connecting shows before the start over ends, which an
                // online home shows as connecting too.
                Ok(Ended::StartedOver) => {
                    self.set_home_state(home, HomeState::Connecting);
                    self.update_account(|account| {
                        account.state.starting_over.remove(&home);
                        account.state.disks.remove(&home);
                    });
                    self.expect_start(home);
                    backoff = Duration::from_secs(1);
                }
                Ok(Ended::Closed { useful: false }) => (),
                // The sync says so, and the home shows as it did.
                Err(e) if e.bot_unreachable() =>
                    self.defer_rejoin(home, backoff),
                Err(e) if !self.lock().failed_starts.contains(&home) => {
                    // The server's words name its limit, so only the log
                    // keeps them.
                    let error = match e.bot_kind() {
                        Some(BotErrorKind::RateLimited) => {
                            let said = e.view().message;
                            tracing::warn!("Home {home} refused: {said}");
                            ErrorView::server_busy()
                        }
                        _ => e.view(),
                    };
                    self.set_home_state(home, HomeState::Unreachable { error });
                }
                Err(_) => (),
            }
            start_tries = None;
            // A home may write all through a session that opened, so only
            // what it writes from here on cuts the backoff short.
            let up = self.hear_retry(home);
            self.wait_to_retry(home, up, Self::jittered(backoff)).await;
            backoff = (backoff * 2).min(Self::MAX_BACKOFF);
        }
    }

    /// One session with `home`, until its socket closes. While the home
    /// wakes, starts or rejoins, the session asks the relay to hold it until
    /// the home joins. `scheduled` if it is a try of a starting home's
    /// schedule. `flow_sent` takes the flow this device runs on the home
    /// once the session sends its start: its id alone, as a start may carry
    /// a pasted token.
    async fn session(
        &self,
        home: HomeId,
        scheduled: bool,
        flow_sent: &mut Option<ConnectFlowId>,
        commands: &mut (impl stream::Stream<Item = Input> + Unpin),
    ) -> Result<Ended, TaskError> {
        let token = self.token().await?;
        let base = self.ws_base();
        let wait = self.is_waking(home) || self.is_joining(home);
        let wait = if wait { "&wait=true" } else { "" };
        let url = format!("{base}/v1/relay/client?home={home}{wait}");
        let connected =
            self.platform
                .connect(url, Self::MAX_RELAYED, Self::READ_IDLE);
        let Socket { tx, rx } =
            connected.await.map_err(|e| self.bot.unreachable(e))?;
        // A home waking or starting shows that, or what a wake since shows,
        // and one whose start or session failed shows why, until its session
        // opens. lexe.bot's absence is the sync's to show, so any other home
        // shows connecting only once lexe.bot answers.
        let failed = self.lock().failed_starts.contains(&home);
        let starting = self.is_waking(home) || self.is_joining(home);
        if !scheduled && !starting && !failed {
            self.show_connecting(home);
        }
        let first = serde_json::to_string(&TokenMessage {
            token,
            client: Some(self.config.software.clone()),
        })
        .expect("A token serializes");
        let _ = tx.unbounded_send(SocketMessage::Text(first));

        let device = self.lock().device.as_ref().map(|d| d.key_pair());
        let device = device.ok_or(TaskError::Stopped)?;
        let abilities = Abilities {
            sends_seen: self.sends_seen(home),
            shows_connectors: self.config.shows_connectors,
            shows_another_connector: self.config.shows_another_connector,
            reads_incognito: true,
        };
        let mut session = self.with_keys(|keys| {
            let psk = keys.agent.derive_session_psk(&home);
            let account = keys.seed.derive_account_key_pair();
            let software = self.config.software.clone();
            let rng = &mut SysRng::new();
            ClientSession::new(
                rng, &psk, &home, account, device, software, abilities,
            )
        })?;
        let send = |session: &mut ClientSession| {
            for message in session.outgoing() {
                let _ = tx.unbounded_send(SocketMessage::Binary(message));
            }
        };
        send(&mut session);

        let socket = rx
            .map(Input::Socket)
            .chain(stream::once(async { Input::Closed }));
        let mut inputs = stream::select(Box::pin(socket), commands);
        let mut useful = false;
        // When the start over that this session sent was asked.
        let mut sent_start_over = None;
        // Whether the home has streamed anything this session.
        let mut streamed = false;
        // Whether the relay held the session for the home.
        let mut waited = false;
        // The requests that this session's stops named, each sent once.
        let mut stops_sent = BTreeSet::new();
        // Whether the home stops through a named request, once its first
        // status says.
        let mut through = None;
        let mut share_receiver = false;
        while let Some(input) = inputs.next().await {
            match input {
                Input::Socket(SocketMessage::Binary(message)) => {
                    // Its `lexebot` answered, so the home started.
                    if !useful {
                        let mut shared = self.lock();
                        shared.starting.remove(&home);
                        shared.failed_starts.remove(&home);
                        drop(shared);
                        self.time_wake(home, |t| &mut t.joined_ms);
                    }
                    useful = true;
                    let event = session.recv(&message).map_err(|e| {
                        let message = format!("The home's session broke: {e}");
                        TaskError::Other(ErrorView::new(
                            ErrorKind::Other,
                            message,
                        ))
                    })?;
                    if let Some(mut event) = event {
                        let opened = matches!(
                            event,
                            ClientEvent::Open | ClientEvent::Paired
                        );
                        let delta = matches!(
                            event,
                            ClientEvent::Message(ToClient::Delta { .. })
                        );
                        if delta && !streamed {
                            streamed = true;
                            tracing::info!("First words from home {home}");
                            self.time_wake(home, |t| &mut t.first_delta_ms);
                            self.report_wake(home);
                        }
                        if opened {
                            self.time_open(home);
                        }
                        let status = match &event {
                            ClientEvent::Message(ToClient::Status {
                                stops_through,
                                ..
                            }) => Some(*stops_through),
                            _ => None,
                        };
                        if let ClientEvent::Message(ToClient::Status {
                            shares_files,
                            ..
                        }) = &mut event
                        {
                            if *shares_files
                                && self.config.shows_shared_links
                                && !share_receiver
                            {
                                share_receiver = session
                                    .send(&ToHome::ShareReceiver)
                                    .is_ok();
                            }
                            *shares_files &= share_receiver;
                        }
                        self.on_event(home, &mut session, event);
                        // A start over asked while the session was closed.
                        if opened && sent_start_over.is_none() {
                            sent_start_over =
                                self.send_start_over(home, &mut session);
                        }
                        // The flows cancelled while the home was out of
                        // reach, then one started.
                        if opened {
                            self.send_held_cancels(home, None, &mut session);
                            *flow_sent =
                                self.send_flow_start(home, None, &mut session);
                            #[cfg(test)]
                            FLOWS_KEPT.with_borrow_mut(|kept| {
                                let json = serde_json::to_string(&*flow_sent);
                                kept.push(json.expect("An id serializes"));
                            });
                        }
                        // A change of the home's secrets asked while it was
                        // out of reach.
                        if opened
                            && let Some(Some((request, message))) = self
                                .update_account(|a| {
                                    a.state.secret_to_send(home)
                                })
                        {
                            let _ = session.send(&message);
                            let ctx = self.clone();
                            self.spawn_task(Box::pin(async move {
                                ctx.secret_deadline(home, request).await
                            }));
                        }
                        // The stops held, which the home may not have, once
                        // its first status says how it takes them.
                        if let Some(said) = status
                            && through.is_none()
                        {
                            through = Some(said);
                            self.send_held_stops(
                                home,
                                &mut session,
                                &mut stops_sent,
                                said,
                            );
                        }
                    }
                }
                Input::Socket(SocketMessage::Text(text))
                    if text == RELAY_WAITING =>
                    waited = true,
                // A refusal that stops the client stops this too; any other
                // but the home's absence or a 401 fails it.
                Input::Socket(message) =>
                    if let Some(e) = self.bot.close_refusal(&message) {
                        return match e.bot_kind() {
                            Some(BotErrorKind::NotConnected) =>
                                Ok(Ended::NotConnected { waited }),
                            Some(
                                BotErrorKind::AccountDeleted
                                | BotErrorKind::AccountReset
                                | BotErrorKind::UpdateRequired,
                            ) => Ok(Ended::Stopped),
                            // It asks the socket to authenticate again, as a
                            // password change does. A token refused at open
                            // closes it so too, which only the sync's refused
                            // requests tell apart, and drop.
                            Some(BotErrorKind::Unauthorized) =>
                                Ok(Ended::Closed { useful }),
                            _ => Err(e.into()),
                        };
                    },
                Input::Closed => {
                    let started_over = sent_start_over
                        .is_some_and(|asked| self.starts_over(home, asked));
                    return Ok(match started_over {
                        true => Ended::StartedOver,
                        false => Ended::Closed { useful },
                    });
                }
                Input::Command(Command::Send(ToHome::StartOver)) =>
                    sent_start_over = self
                        .send_start_over(home, &mut session)
                        .or(sent_start_over),
                // A held stop goes once a session, once its status came.
                Input::Command(Command::Stop { chat, turn }) =>
                    if let Some(through) = through {
                        let sent = &mut stops_sent;
                        self.send_stop(&mut session, sent, chat, turn, through);
                    },
                // A cancel goes only while held. One this session can't
                // send goes as the next opens.
                Input::Command(Command::Send(ToHome::ConnectCancel {
                    flow,
                })) => self.send_held_cancels(home, Some(flow), &mut session),
                Input::Command(Command::Send(
                    message @ ToHome::ShareFile { request, .. },
                )) => {
                    let waiting = self
                        .read_account(|account| {
                            account.state.file_share_waiting(home, request)
                        })
                        .unwrap_or(false);
                    // A command queued as a session closed cannot share on
                    // its replacement. Closing the session ends that request.
                    if waiting
                        && (!share_receiver || session.send(&message).is_err())
                    {
                        self.update_account(|account| {
                            account.state.file_share_finished(
                                home,
                                request,
                                ShareOutcome::Unknown,
                            )
                        });
                    }
                }
                Input::Command(Command::Incognito) => {
                    let requests = self.update_account(|account| {
                        account.state.take_incognito(home)
                    });
                    for request in requests.into_iter().flatten() {
                        let _ = session.send(&ToHome::Incognito { request });
                    }
                }
                // A message the session doesn't take now is dropped: it
                // matters only to the session it was meant for.
                Input::Command(Command::Send(message)) => {
                    let _ = session.send(&message);
                }
                // A flow's start goes once per session.
                Input::Command(Command::Start(flow))
                    if *flow_sent != Some(flow) =>
                    *flow_sent = self
                        .send_flow_start(home, Some(flow), &mut session)
                        .or(*flow_sent),
                Input::Command(Command::Start(_)) => (),
                Input::Command(Command::Pair(code)) => {
                    let paired =
                        session.pair(&mut SysRng::new(), code.expose());
                    let pairing = match paired {
                        Ok(()) => PairingState::Checking,
                        Err(PairError::InvalidCode) =>
                            PairingState::NeedsCode {
                                error: Some(ErrorView::new(
                                    ErrorKind::Other,
                                    "A pairing code is 8 digits",
                                )),
                            },
                        Err(_) => continue,
                    };
                    self.set_home_state(home, HomeState::Unpaired { pairing });
                }
                Input::Stop => return Ok(Ended::Stopped),
            }
            send(&mut session);
        }
        Ok(Ended::Stopped)
    }

    /// Sends on `session` the start over asked of `home`, if any, and
    /// returns when it was asked. The ask ends after [`Self::START_GRACE`]
    /// if the home has neither refused it nor closed by then.
    fn send_start_over(
        &self,
        home: HomeId,
        session: &mut ClientSession,
    ) -> Option<u64> {
        let asked = self
            .read_account(|a| a.state.starting_over.get(&home).copied())
            .ok()
            .flatten()?;
        session.send(&ToHome::StartOver).ok()?;
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move {
            ctx.platform.sleep(Self::START_GRACE).await;
            // A home that neither refused it nor closed, as a `lexebot` that
            // doesn't know it, shows as its status says again.
            ctx.update_account(|account| {
                let starting_over = &mut account.state.starting_over;
                if starting_over.get(&home) == Some(&asked) {
                    starting_over.remove(&home);
                }
            });
        }));
        Some(asked)
    }

    /// Sends on `session` the stops held for `home`'s chats whose requests
    /// the log has, as its first status comes, saying whether the home stops
    /// `through` a named request.
    fn send_held_stops(
        &self,
        home: HomeId,
        session: &mut ClientSession,
        sent: &mut BTreeSet<RecordRef>,
        through: bool,
    ) {
        let stops = self.read_account(|a| a.state.stops_due(home));
        for (chat, turn) in stops.into_iter().flatten() {
            self.send_stop(session, sent, chat, turn, through);
        }
    }

    /// Sends on `session` the stop of `chat` through `turn`, unless `sent`
    /// shows the session sent it already. Retries require a home that
    /// honors the name, while the device waits for replay.
    fn send_stop(
        &self,
        session: &mut ClientSession,
        sent: &mut BTreeSet<RecordRef>,
        chat: ChatId,
        turn: RecordRef,
        through: bool,
    ) {
        let stop = ToHome::Stop {
            chat,
            turn: Some(turn),
        };
        if sent.contains(&turn) {
            return;
        }
        let sent_now = self.update_account(|a| {
            a.state.send_held_stop(chat, turn, through, || {
                session.send(&stop).is_ok()
            })
        });
        if sent_now == Some(true) {
            sent.insert(turn);
        }
    }

    /// Sends on `session` the cancels held for `home`'s flows, or for flow
    /// `only` if given. Under the account's lock, so that none goes once its
    /// flow's end is heard.
    fn send_held_cancels(
        &self,
        home: HomeId,
        only: Option<ConnectFlowId>,
        session: &mut ClientSession,
    ) {
        self.update_account(|account| {
            let send = |cancel: ToHome| session.send(&cancel).is_ok();
            account.state.send_held_cancels(home, only, send);
        });
    }

    /// Whether the start over asked of `home` at `asked` still holds.
    fn starts_over(&self, home: HomeId, asked: u64) -> bool {
        self.read_account(|a| a.state.starting_over.get(&home) == Some(&asked))
            .unwrap_or(false)
    }

    /// Fails `home`'s file request `request` if it is still unanswered after
    /// `wait`.
    pub(super) async fn files_deadline(
        &self,
        home: HomeId,
        request: u64,
        wait: Duration,
    ) {
        self.platform.sleep(wait).await;
        let now = self.platform.now_ms();
        self.update_account(|account| {
            account.state.files_unanswered(home, request, now);
        });
    }

    /// Sends on `session` the start of the flow this device runs on `home`,
    /// if it starts still and is `only`, when given, and returns it. Its
    /// deadline is then [`connections::SILENT_WAIT`] away. Under the
    /// account's lock, so that a flow that failed or was dismissed is never
    /// sent, nor its token.
    fn send_flow_start(
        &self,
        home: HomeId,
        only: Option<ConnectFlowId>,
        session: &mut ClientSession,
    ) -> Option<ConnectFlowId> {
        let sent = self.update_account(|account| {
            let start = account.state.home_flow_start(home)?;
            let flow = started_flow(&start)?;
            if only.is_some_and(|only| only != flow) {
                return None;
            }
            session.send(&start).ok()?;
            Some((flow, account.state.home_flow_sent(home, flow)?))
        });
        let (flow, deadline) = sent.flatten()?;
        self.flow_deadline(home, flow, deadline, connections::SILENT_WAIT);
        Some(flow)
    }

    /// Fails flow `flow` on `home` once `wait` passes, if its deadline
    /// `deadline` counts still, and cancels it there. The press's deadline
    /// waits `wait` more each time it finds this client waking or starting
    /// the home, and a failed start fails the flow at once.
    pub(super) fn flow_deadline(
        &self,
        home: HomeId,
        flow: ConnectFlowId,
        deadline: u32,
        wait: Duration,
    ) {
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move {
            ctx.platform.sleep(wait).await;
            while deadline == ConnectFlow::PRESSED
                && (ctx.is_waking(home) || ctx.is_starting(home))
            {
                ctx.platform.sleep(wait).await;
            }
            let effects = ctx.update_account(|account| {
                account.state.home_flow_unheard(home, flow, deadline)
            });
            ctx.run_effects(effects.unwrap_or_default());
        }));
    }

    /// Fails `home`'s change of its secrets `request` if it is still
    /// unanswered after [`files::ANSWER_WAIT`].
    pub(super) async fn secret_deadline(&self, home: HomeId, request: u64) {
        self.platform.sleep(files::ANSWER_WAIT).await;
        self.update_account(|account| {
            account.state.secret_unanswered(home, request);
        });
    }

    /// Waits out count `count` of the quiet of `chat`'s run, as long as
    /// [`AccountState::quiet_left`] says.
    pub(super) async fn model_quiet(&self, chat: ChatId, count: u64) {
        let mut wait = Duration::from_millis(AccountState::MODEL_QUIET_MS);
        loop {
            self.platform.sleep(wait).await;
            let now = self.platform.now_ms();
            let left = self.update_account(|account| {
                account.state.quiet_left(chat, count, now)
            });
            let Some(Some(left)) = left else {
                return;
            };
            wait = left;
        }
    }

    /// Drops, once its time is up, what was streamed for a run that ended
    /// and that the log never had.
    fn prune_live_later(&self) {
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move {
            let grace = Duration::from_millis(AccountState::LIVE_GRACE_MS);
            ctx.platform.sleep(grace).await;
            let now = ctx.platform.now_ms();
            ctx.update_account(|account| account.state.prune_live(now));
        }));
    }

    fn on_event(
        &self,
        home: HomeId,
        session: &mut ClientSession,
        event: ClientEvent,
    ) {
        let unpaired = |error| HomeState::Unpaired {
            pairing: PairingState::NeedsCode { error },
        };
        match event {
            ClientEvent::Open | ClientEvent::Paired => {
                tracing::info!("Opened the session with home {home}");
                if self.is_cloud(home) {
                    self.keep_deposit();
                }
                self.update_account(|account| {
                    account.state.session_opened(home);
                });
                // Stream the open chat if it is this home's. The home's first
                // delta per item then carries all of it.
                let watch = self.update_account(|account| {
                    let chat = account.state.open?;
                    (account.state.chat_home(&chat) == Some(home)).then(|| {
                        account.state.forget_live(chat);
                        chat
                    })
                });
                if let Some(chat) = watch.flatten() {
                    let _ = session.send(&ToHome::Watch { chat: Some(chat) });
                }
                // A keystroke's `typing` from while the session was closed.
                let typing = self.update_account(|account| {
                    account.state.take_held_typing(home)
                });
                if let Some(typing) = typing.flatten() {
                    let _ = session.send(&typing);
                }
                // How far this device read the log, which a cloud home
                // started without its computer waits for before it writes.
                if self.sends_seen(home)
                    && let Ok(read) =
                        self.read_account(|account| account.state.seen())
                {
                    let _ = session.send(&ToHome::Seen { read });
                }
            }
            ClientEvent::Message(message) => {
                let idle = matches!(
                    &message,
                    ToClient::Run(run) if run.state == RunState::Idle
                );
                let now = self.platform.now_ms();
                // Only the cloud home's report of its checkers shows.
                if let ToClient::Status {
                    enclaves: Some(enclaves),
                    ..
                } = &message
                    && self.is_cloud(home)
                {
                    let checks = EnclaveChecks::new(now, enclaves.clone());
                    self.keep_enclave_checks(checks);
                }
                let effects = self.update_account(|account| {
                    account.state.on_message(home, message, now)
                });
                if let Some(client) = self.client.upgrade() {
                    client.run(effects.unwrap_or_default());
                }
                if idle {
                    self.prune_live_later();
                }
            }
            ClientEvent::PairRequired =>
                self.set_home_state(home, unpaired(None)),
            ClientEvent::PairFailed => self.set_home_state(
                home,
                unpaired(Some(ErrorView::wrong_pairing_code())),
            ),
        }
    }
}

/// The flow that `message` starts, if it starts one.
pub(super) fn started_flow(message: &ToHome) -> Option<ConnectFlowId> {
    match message {
        ToHome::Connect { flow, .. }
        | ToHome::ConnectConnector { flow, .. } => Some(*flow),
        _ => None,
    }
}
