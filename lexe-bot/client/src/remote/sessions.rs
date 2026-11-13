//! The agent sessions: one with each home that is up, through the backend's
//! relay, end-to-end encrypted with Noise ([`ClientSession`]). A session
//! carries what need not last: the computer's state, runs, and the items a
//! home is still making. It also pairs this device with a machine home.
//!
//! Each home's session is a task that connects again after a break, for as
//! long as the account is unlocked; the client sends it [`Command`]s.

use std::time::Duration;

use futures_channel::mpsc::{self, UnboundedReceiver};
use futures_util::{StreamExt, stream};
use lexe_bot_core::{
    api::{HomeStatus, HomesResponse, TokenMessage},
    ids::HomeId,
    log::{Body, Home, HomeKind},
    session::{
        ClientEvent, ClientSession, PairError, RunState, ToClient, ToHome,
    },
};
use lexe_cloud_core::api::DesktopState;
use lexe_crypto::rng::SysRng;

use crate::{
    account::AccountState,
    platform::{Socket, SocketMessage},
    remote::{Ctx, TaskError},
    view::{
        ComputerView, ErrorKind, ErrorView, HomeState, PairingState, SyncState,
        WakeStep,
    },
};

/// What the client asks of a home's session.
pub(super) enum Command {
    Send(ToHome),
    /// Pairs with the code the home shows, as typed.
    Pair(String),
}

/// What a session's task waits on.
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
    /// The socket closed, so the home may be gone: connect again later.
    Closed,
    /// The account is no longer unlocked.
    Stopped,
}

impl Ctx {
    /// How often the homes' states are read while the account is unlocked.
    const HOMES_POLL: Duration = match cfg!(test) {
        true => Duration::from_millis(100),
        false => Duration::from_secs(30),
    };
    /// The longest message a home's session sends: one Noise message.
    const MAX_RELAYED: usize = 65_535;

    /// Keeps the homes' states, and a session with each that is up, while
    /// the account is unlocked.
    pub(super) async fn watch_homes(&self) {
        while self.check_current().is_ok() {
            if let Err(e) = self.read_homes().await {
                self.error(e);
            }
            self.platform.sleep(Self::HOMES_POLL).await;
        }
    }

    /// Reads the homes from the server: connects to those up, and shows the
    /// rest.
    async fn read_homes(&self) -> Result<(), TaskError> {
        let token = self.token().await?;
        let homes = self
            .bot
            .get::<HomesResponse>("/homes", Some(&token))
            .await?;
        self.repair_homes(&homes.homes);
        for home in homes.homes {
            if home.connected {
                self.connect(home.home);
                continue;
            }
            if self.lock().sessions.contains_key(&home.home)
                || self.lock().waking.contains(&home.home)
            {
                continue;
            }
            let state = match (home.kind, home.desktop) {
                (HomeKind::Cloud, Some(DesktopState::Waking)) =>
                    HomeState::Waking {
                        step: WakeStep::Placing,
                    },
                (HomeKind::Cloud, _) => HomeState::Asleep,
                _ => HomeState::Offline,
            };
            self.connection(home.home, state);
        }
        Ok(())
    }

    /// Writes the `home` record of each cloud home the server lists that the
    /// log, once caught up, has none for, as when a sign-up's was lost. Its
    /// key derives from the agent secret, so any device can.
    fn repair_homes(&self, homes: &[HomeStatus]) {
        let now = self.platform.now_ms();
        let wrote = self.update_account(|account| {
            let state = &mut account.state;
            if state.sync != SyncState::Live {
                return false;
            }
            let mut wrote = false;
            for listed in homes.iter().filter(|h| h.kind == HomeKind::Cloud) {
                let home = listed.home;
                let writing = state.outbox.iter().any(|mine| {
                    matches!(&mine.record.body, Body::Home(h) if h.home == home)
                });
                if writing || state.model.home(&home).is_some() {
                    continue;
                }
                let pk =
                    *account.keys.agent.derive_home_key(&home).public_key();
                let record = Body::Home(Home {
                    home,
                    home_kind: HomeKind::Cloud,
                    name: listed.name.clone(),
                    pk,
                    retired: false,
                });
                wrote |= state.write(now, record, &account.keys).is_ok();
            }
            wrote
        });
        if wrote == Some(true) {
            self.outbox_changed();
        }
    }

    /// Opens a session with `home`, unless one is open, and keeps it open
    /// while the account is unlocked.
    pub(super) fn connect(&self, home: HomeId) {
        let mut shared = self.lock();
        if shared.sessions.contains_key(&home) {
            return;
        }
        let (tx, rx) = mpsc::unbounded();
        shared.sessions.insert(home, tx);
        let epoch = shared.epoch;
        drop(shared);
        let ctx = self.clone();
        self.spawn_task(Box::pin(async move {
            ctx.keep_session(home, epoch, rx).await;
            let mut shared = ctx.lock();
            if shared.epoch == epoch {
                shared.sessions.remove(&home);
            }
        }));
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
        while self.check_epoch(epoch).is_ok() {
            self.connection(home, HomeState::Connecting);
            let ended = self.session(home, &mut commands).await;
            self.update_account(|account| account.state.session_ended(home));
            match ended {
                Ok(Ended::Stopped) | Err(TaskError::Stopped) => return,
                Ok(Ended::Closed) => backoff = Duration::from_secs(1),
                Err(e) =>
                    self.connection(home, HomeState::Failed { error: e.view() }),
            }
            self.platform.sleep(backoff).await;
            backoff = (backoff * 2).min(Self::MAX_BACKOFF);
        }
    }

    /// One session with `home`, until its socket closes.
    async fn session(
        &self,
        home: HomeId,
        commands: &mut (impl stream::Stream<Item = Input> + Unpin),
    ) -> Result<Ended, TaskError> {
        let token = self.token().await?;
        let base = self.ws_base();
        let url = format!("{base}/v1/relay/client?home={home}");
        let connected =
            self.platform
                .connect(url, Self::MAX_RELAYED, Self::READ_IDLE);
        let Socket { tx, rx } = connected.await?;
        let first = serde_json::to_string(&TokenMessage { token })
            .expect("A token serializes");
        let _ = tx.unbounded_send(SocketMessage::Text(first));

        let device = self.lock().device.as_ref().map(|d| d.key_pair());
        let device = device.ok_or(TaskError::Stopped)?;
        let mut session = self.with_keys(|keys| {
            let psk = keys.agent.derive_session_psk(&home);
            let account = keys.seed.derive_account_key_pair();
            ClientSession::new(&mut SysRng::new(), &psk, &home, account, device)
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
        while let Some(input) = inputs.next().await {
            match input {
                Input::Socket(SocketMessage::Binary(message)) => {
                    let event = session.recv(&message).map_err(|e| {
                        let message = format!("The home's session broke: {e}");
                        TaskError::Other(ErrorView::new(
                            ErrorKind::Other,
                            message,
                        ))
                    })?;
                    if let Some(event) = event {
                        self.on_event(home, &mut session, event);
                    }
                }
                Input::Socket(SocketMessage::Text(_)) => (),
                Input::Closed => return Ok(Ended::Closed),
                Input::Command(Command::Send(message)) => {
                    // A message the session doesn't take now is dropped: it
                    // matters only to the session it was meant for.
                    let _ = session.send(&message);
                }
                Input::Command(Command::Pair(code)) => {
                    let paired = session.pair(&mut SysRng::new(), &code);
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
                    self.connection(home, HomeState::Unpaired { pairing });
                }
                Input::Stop => return Ok(Ended::Stopped),
            }
            send(&mut session);
        }
        Ok(Ended::Stopped)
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
        let unpaired = |error: Option<&str>| HomeState::Unpaired {
            pairing: PairingState::NeedsCode {
                error: error.map(|e| ErrorView::new(ErrorKind::Other, e)),
            },
        };
        match event {
            ClientEvent::Open | ClientEvent::Paired => {
                if self.is_cloud(home) {
                    self.keep_deposit(home);
                }
                self.connection(
                    home,
                    HomeState::Online {
                        computer: ComputerView::Absent,
                    },
                );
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
            }
            ClientEvent::Message(message) => {
                let idle = matches!(
                    &message,
                    ToClient::Run(run) if run.state == RunState::Idle
                );
                let now = self.platform.now_ms();
                self.update_account(|account| {
                    account.state.on_message(home, message, now);
                });
                if idle {
                    self.prune_live_later();
                }
            }
            ClientEvent::PairRequired => self.connection(home, unpaired(None)),
            ClientEvent::PairFailed => self.connection(
                home,
                unpaired(Some("That code is wrong, or it expired")),
            ),
        }
    }
}
