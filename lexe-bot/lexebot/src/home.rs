//! A running home: what its tasks share.

use std::{
    collections::{BTreeMap, BTreeSet},
    panic::AssertUnwindSafe,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use futures_util::FutureExt;
use lexe_bot_agent::{computer::Computer, harness::Turn};
use lexe_bot_core::{
    api::HomeConfig,
    ids::{ChatId, HomeId, ModelId, NodeId},
    keys::SessionPsk,
    log::{
        Body, Mode, Prompt, RecordRef, Request, SendMode, Usage,
        model::{Model, PendingRequest},
    },
    secret::Refusal,
    session::{SecretOutcome, ToClient, ToHome},
};
use tokio::sync::{mpsc, watch};

use crate::{
    about,
    agent::Agent,
    agent_memory,
    backend::Backend,
    browser::{self, Browser},
    connections::{Connections, flow},
    connectors::{self, Connectors},
    files::{
        self, InFlight, Piece, Uploads, trash,
        watch::{self as file_watch, Watches},
    },
    first_chat,
    folders::Folders,
    hub::{ClientId, Hub},
    in_use::InUse,
    lanes::LaneKey,
    log::{Append, AppendError, HomeLog},
    mark::Marks,
    pairing::Pairing,
    plan::{self, Answers, Rules},
    proxy::Proxied,
    secrets::Secrets,
    start::Place,
    tap::Tap,
    timings::StartClock,
    update::{NotDownloaded, Update},
};

/// A running home. See the crate docs.
pub struct Home {
    pub config: HomeConfig,
    pub place: Place,
    /// Whether the home keeps each routine that repeats in a bot, as the
    /// backend said at its start
    /// ([`HomeStartResponse::bots`](lexe_bot_core::api::HomeStartResponse::bots)).
    pub bots: bool,
    pub backend: Arc<Backend>,
    pub log: Arc<HomeLog>,
    pub hub: Hub,
    pub harness: Arc<dyn Agent>,
    pub computer: Arc<dyn Computer>,
    /// A cloud home's browser for the agent; `None` on a machine, and on a
    /// cloud home without a computer.
    pub browser: Option<Browser>,
    /// A cloud home's mark on its computer; `None` on a machine.
    pub marks: Option<Marks>,
    pub tap: Arc<Tap>,
    /// A machine home's `tinfoil-proxy`, if its turns go through one.
    pub proxy: Option<Proxied>,
    /// What a new chat on this home starts from.
    pub prompt: Prompt,
    pub psk: SessionPsk,
    /// A machine home's paired devices and open code, which its log reads
    /// too; `None` on the cloud.
    pub pairing: Option<Arc<Mutex<Pairing>>>,
    /// What the home holds in confidence.
    pub secrets: Arc<Secrets>,
    /// Its connections to the user's mail and calendar.
    pub connections: Arc<Connections>,
    /// Its connectors to services' own MCP servers.
    pub(crate) connectors: Arc<Connectors>,
    /// Why a machine home's sandbox is off, if it is: every call that runs
    /// a program then asks for approval, whatever the mode.
    pub sandbox_off: Option<String>,
    /// A machine home's shared folders; `None` on the cloud, and where a
    /// test's agent reaches all but the protected places.
    pub folders: Option<Arc<Folders>>,
    /// The turns stopped, by their openers, whose acks the log doesn't show
    /// yet.
    pub stopped_turns: Mutex<BTreeSet<RecordRef>>,
    /// Each lane at work, to stop its chat's run.
    pub lanes: Mutex<BTreeMap<LaneKey, mpsc::UnboundedSender<()>>>,
    /// The stops of each chat: the chat's lane stops every turn it begins
    /// while one is left. A note is let go at the next stop or turn begun,
    /// in any chat, once its request has ended, or at
    /// [`Self::UNREAD_STOP_LASTS`] while the home hasn't read the request.
    /// See [`Self::stop`].
    pub asked_stops: Mutex<AskedStops>,
    /// The chats with a prefill waiting for the log's check
    /// ([`Self::prefill`]).
    pub waiting_prefills: Mutex<BTreeSet<ChatId>>,
    /// Whether the home is in use, which a cloud home reports.
    pub in_use: InUse,
    /// Times the start's steps, which a cloud home reports.
    pub clock: StartClock,
    /// The clients' requests for files in flight.
    pub files: InFlight,
    /// The clients' uploads under way.
    pub uploads: Uploads,
    /// The files on a cloud home's computer that its clients watch.
    pub watches: Watches,
    /// Set once the home starts to stop.
    pub shutdown: watch::Sender<bool>,
    /// Set once a task of the home panicked, or a panic poisoned the state
    /// the whole home shares, either of which stops it.
    pub panicked: Arc<watch::Sender<bool>>,
    /// Set once a client asks the halted home to start over, which it does
    /// once it stops.
    pub starting_over: watch::Sender<bool>,
    /// A machine home's `lexebot`, if it is a release as lexe.bot's
    /// installer lays one out, which updates itself.
    pub update: Option<Arc<Update>>,
    /// Set once the link is switched to a staged release, as a client asks,
    /// which `lexebot` restarts into once the home stops.
    pub updating: watch::Sender<bool>,
}

/// When the home noted each stop of each chat, by the request it names or
/// found open.
pub type AskedStops =
    BTreeMap<ChatId, BTreeMap<RecordRef, tokio::time::Instant>>;

impl Home {
    /// Why a home refuses to start over.
    pub const NOT_HALTED: &str =
        "This home hasn't stopped, so there is nothing to restart";
    /// Why a home refuses to update.
    pub const NO_UPDATE: &str = "No update is ready";
    /// Why a machine home refuses a secret.
    pub const NO_SECRETS: &str = "Only Cloud keeps secrets";
    /// How long a stop lasts that names a request the home hasn't read. A
    /// client names only a request the log has, which the home reads within
    /// seconds, and sends its stop again as each session opens. Without a
    /// limit, a stop naming a request the home never reads would stop the
    /// chat's turns for good.
    pub const UNREAD_STOP_LASTS: Duration = Duration::from_secs(5 * 60);

    pub fn id(&self) -> HomeId {
        self.config.home
    }

    /// Stops `chat`'s turns through the request that `through` names, or
    /// else through the turn open: stops the turn running, and notes the
    /// request, so that the chat's lane stops each turn it begins until the
    /// request ends. A stop naming a request that has ended stops nothing.
    /// A note lasts at most [`Self::UNREAD_STOP_LASTS`] while the home hasn't
    /// read its request.
    ///
    /// What this does not cover:
    /// - A device whose log lags its session names a request that has ended
    ///   while another device's later turn runs: that stop stops nothing, and
    ///   the next, once the device's log has caught up, does.
    /// - The stop runs through its request in the log's order, so a request
    ///   that another writer logged between the press and the logging of the
    ///   request named, as a routine's run, stops too.
    pub fn stop(&self, chat: ChatId, through: Option<RecordRef>) {
        let now = tokio::time::Instant::now();
        let mut asked_stops = self.asked_stops.lock().unwrap();
        let (late, open) = self.log.read(|model| {
            Self::let_go_ended(&mut asked_stops, model, now);
            let late = through.is_some_and(|re| Self::ended(model, chat, re));
            let open = model.open_turn(&chat).next().map(|pending| pending.re);
            (late, open)
        });
        if late {
            return;
        }
        if let Some(re) = through.or(open) {
            asked_stops.entry(chat).or_default().insert(re, now);
        }
        drop(asked_stops);
        if let Some(lane) = self.lanes.lock().unwrap().get(&Some(chat)) {
            let _ = lane.send(());
        }
    }

    /// Whether the lane of `chat` stops the turn it begins: whether a stop
    /// of the chat is noted still, once those that ended are let go.
    pub fn stops_begun(&self, chat: ChatId) -> bool {
        let now = tokio::time::Instant::now();
        let mut asked_stops = self.asked_stops.lock().unwrap();
        self.log
            .read(|model| Self::let_go_ended(&mut asked_stops, model, now));
        asked_stops.contains_key(&chat)
    }

    /// Lets go of every chat's stops whose requests have ended, or that the
    /// home still hasn't read [`Self::UNREAD_STOP_LASTS`] after noting them.
    fn let_go_ended(
        asked_stops: &mut AskedStops,
        model: &Model,
        now: tokio::time::Instant,
    ) {
        asked_stops.retain(|chat, stops| {
            stops.retain(|re, noted| match Self::has_read(model, re) {
                true => !Self::ended(model, *chat, *re),
                false => now < *noted + Self::UNREAD_STOP_LASTS,
            });
            !stops.is_empty()
        });
    }

    /// Whether the request of `chat` that `re` names has ended: the home has
    /// read it, and it is open no longer.
    fn ended(model: &Model, chat: ChatId, re: RecordRef) -> bool {
        let open = model.open_turn(&chat).any(|pending| pending.re == re);
        Self::has_read(model, &re) && !open
    }

    /// Whether the home has read the record `re` names.
    fn has_read(model: &Model, re: &RecordRef) -> bool {
        re.n < model.next_n(&re.writer)
    }

    /// Writes `request`, about `chat`, as the home's own, as its CLI does.
    pub async fn request(
        &self,
        chat: Option<ChatId>,
        request: Request,
    ) -> Result<RecordRef, AppendError> {
        let body = Body::Request {
            home: self.id(),
            chat,
            request,
            run: None,
            trial: None,
        };
        Ok(self.log.append(vec![body]).await?[0])
    }

    /// What the home says to refuse a request of a kind only a later lexebot
    /// knows.
    pub fn too_old(&self) -> &'static str {
        match self.place {
            Place::Cloud { .. } =>
                "Cloud's software is too old for this request. Cloud \
                 updates by itself, so try again later",
            Place::Machine { .. } =>
                "This computer's lexebot is too old for this request, so run \
                 `lexebot update` on this computer, then try again",
        }
    }

    /// Hands the writer what a new chat starts from, if the log has
    /// another, and returns the wait for the log to take it.
    pub async fn save_prompt(&self) -> Result<Append, AppendError> {
        let id = self.id();
        let saved = self
            .log
            .read(|model| model.prompt(&id) == Some(&self.prompt));
        let body = (!saved).then(|| Body::Prompt(self.prompt.clone()));
        self.log.queue(body.into_iter().collect()).await
    }

    /// Writes a cloud home's mark where its log is now, waiting at most
    /// `wait` for its computer, unless the log isn't checked yet or the
    /// home halted.
    pub async fn write_mark(&self, wait: Duration) {
        if let (Some(marks), Some(mark)) = (&self.marks, self.log.mark()) {
            marks.write(mark, wait).await;
        }
    }

    /// Writes `answers`, and tells the clients that submitted them.
    pub async fn answer(&self, answers: Answers) -> Result<(), AppendError> {
        self.log.append(answers.bodies).await?;
        for (re, outcome) in answers.answered {
            self.hub.answered(re, &outcome);
        }
        Ok(())
    }

    /// Whether the turn of `opener` stopped, and `model` doesn't show its
    /// acks yet. Forgets those whose acks it shows.
    pub fn stopped_turn(&self, model: &Model, opener: &RecordRef) -> bool {
        let mut stopped = self.stopped_turns.lock().unwrap();
        let id = self.id();
        stopped.retain(|re| model.pending(&id).any(|p| p.re == *re));
        stopped.contains(opener)
    }

    /// The mode the account's settings give, or a new account's without
    /// any. An unknown mode is `ask`.
    pub fn mode(model: &Model) -> Mode {
        let settings = model.settings();
        match settings.map_or(Mode::default(), |settings| *settings.mode) {
            Mode::Auto => Mode::Auto,
            Mode::Ask | Mode::Unknown => Mode::Ask,
        }
    }

    /// Whether the account's settings let the agent reach other people
    /// without asking. Absent or unknown, it is `ask`.
    pub fn send_mode(model: &Model) -> SendMode {
        match model.settings().map(|settings| *settings.send) {
            Some(SendMode::Auto) => SendMode::Auto,
            _ => SendMode::Ask,
        }
    }

    /// Whether the home is stopping.
    pub fn stopping(&self) -> bool {
        *self.shutdown.borrow()
    }

    /// Resolves once the home starts to stop.
    pub async fn stopped(&self) {
        let mut shutdown = self.shutdown.subscribe();
        let _ = shutdown.wait_for(|stopping| *stopping).await;
    }

    /// Ends the home, as a panic in one of its tasks does, if a panic
    /// poisoned a lock on state the whole home shares, which it may have
    /// left half changed. Called where a panic is caught, ahead of the
    /// cleanup, which may wait for good, as for the log's check, or panic on
    /// the poisoned lock. So the stop may cut the cleanup off, as a kill
    /// would.
    pub fn end_if_poisoned(&self) {
        if self.is_poisoned() {
            tracing::error!("A panic poisoned the home's state; stopping");
            self.panicked.send_replace(true);
        }
    }

    /// Whether a panic poisoned a lock on state the whole home shares. The
    /// harness's images and a proxied provider's client have locks it can't
    /// see, under which nothing can panic.
    fn is_poisoned(&self) -> bool {
        let pairing = self.pairing.as_ref().is_some_and(|p| p.is_poisoned());
        pairing
            || self.stopped_turns.is_poisoned()
            || self.lanes.is_poisoned()
            || self.asked_stops.is_poisoned()
            || self.hub.is_poisoned()
            || self.log.is_poisoned()
            || self.tap.is_poisoned()
            || self.connections.is_poisoned()
            || self.files.is_poisoned()
            || self.uploads.is_poisoned()
            || self.watches.is_poisoned()
            || self.in_use.is_poisoned()
            || self.secrets.is_poisoned()
            || self.browser.as_ref().is_some_and(Browser::is_poisoned)
    }

    /// Resolves once a client asks the halted home to start over.
    pub async fn starts_over(&self) {
        let mut starting_over = self.starting_over.subscribe();
        let _ = starting_over.wait_for(|starting| *starting).await;
    }

    /// Resolves once the link is switched to a staged release, as a client
    /// asks.
    pub async fn updates(&self) {
        let mut updating = self.updating.subscribe();
        let _ = updating.wait_for(|updating| *updating).await;
    }

    /// What a turn of `chat` runs from now: the open turn of `opener`, or
    /// with `None` the next.
    pub fn turn(
        &self,
        model: &Model,
        chat: &ChatId,
        opener: Option<&PendingRequest>,
    ) -> Turn {
        let path = model.path(chat).into_iter().cloned().collect::<Vec<_>>();
        let runs = plan::runs(model, &path);
        let found = model.chat(chat);
        let wanted = found.and_then(|chat| chat.model.as_ref());
        let effort = found.and_then(|chat| chat.effort.as_ref());
        let prompt = model.prompt(&self.id()).unwrap_or(&self.prompt);
        let rules = Rules::of(self);
        let turn_model = rules.turn_model(model, wanted);
        let effort = rules.turn_effort(&turn_model, effort);
        let sections = rules.sections(model, *chat, &path);
        let prompt = agent_memory::prompt(
            model,
            &self.log.memory(model),
            plan::opening_zone(&path),
            &about::prompt(model, prompt),
        );
        Turn {
            chat: *chat,
            path,
            runs,
            prompt: first_chat::prompt(
                model,
                opener,
                rules.has_computer,
                prompt,
            ),
            model: turn_model,
            effort,
            mode: Self::turn_mode(model, opener),
            unattended: Self::unattended(opener),
            sections,
        }
    }

    /// The mode a turn of `opener` runs in: the run or try of a routine with
    /// `auto` goes ahead without asking, and any other turn asks as the
    /// settings say.
    pub fn turn_mode(model: &Model, opener: Option<&PendingRequest>) -> Mode {
        match opener.is_some_and(|opener| opener.auto) {
            true => Mode::Auto,
            false => Self::mode(model),
        }
    }

    /// Whether nobody attends a turn of `opener`: a routine's run, or a try
    /// of one.
    pub fn unattended(opener: Option<&PendingRequest>) -> bool {
        opener.is_some_and(|opener| opener.routine().is_some())
    }

    /// The `usage` records of what `chat`'s prefills used since the last
    /// were taken, which name `node`, its next user node: the prefills were
    /// for the request it opens.
    pub fn prefill_usage(&self, chat: ChatId, node: NodeId) -> Vec<Body> {
        let used = self.tap.take_prefilled(chat);
        used.into_iter()
            .map(|(model, usage)| Body::Usage {
                chat,
                node,
                model,
                usage,
            })
            .collect()
    }

    /// The `usage` record of what a model call for `chat` that no node keeps
    /// used, naming `node`, if `model` would take it: the chat is the
    /// home's and not deleted, and `node` is its own, as in a fork the
    /// parent's isn't. A rejected record fails its append, though the
    /// records beside it land, so the guard keeps the title's wait for a
    /// model change going, and keeps rejections out of the log.
    pub fn usage_record(
        &self,
        model: &Model,
        chat: ChatId,
        node: NodeId,
        called: ModelId,
        usage: Usage,
    ) -> Option<Body> {
        let ours = model.chat(&chat).is_some_and(|it| it.home == self.id());
        let its = model.node(&node).is_some_and(|it| it.node.chat == chat);
        (ours && its).then_some(Body::Usage {
            chat,
            node,
            model: called,
            usage,
        })
    }

    /// Hands the log `record`, of [`Self::usage_record`], if the writer's
    /// line has room, so that it never waits. A full line or a stopped
    /// writer loses it.
    pub fn hand_usage(&self, record: Body) {
        if !self.log.try_hand(vec![record]) {
            tracing::debug!(
                "Lost what a call used: the log's writer is full or stopped"
            );
        }
    }

    /// Prefills the provider's cache for `chat`'s next turn, in the
    /// background, once the home's log is checked, unless the home halts or
    /// stops first. A chat of another home gets none, nor one whose turn the
    /// home would refuse ([`Rules::authorize`]). Each prefill is a
    /// charged request, so while one of a chat's prefills waits for the
    /// check, the chat gets no other. One that waited does nothing if a turn
    /// of the chat is under way when the check ends, as that turn's own first
    /// request fills the cache.
    pub fn prefill(self: &Arc<Self>, chat: ChatId) {
        // The home writes nothing before the check, so a turn under way now
        // is still under way when the check ends.
        let waits = !self.log.is_checked();
        if waits && self.log.read(|model| model.running(&chat)) {
            return;
        }
        if !self.waiting_prefills.lock().unwrap().insert(chat) {
            return;
        }
        let home = self.clone();
        tokio::spawn(async move {
            let checked = home.log.checked().await;
            let turn = checked.ok().and_then(|()| {
                home.log.read(|model| {
                    let found = model.chat(&chat)?;
                    let ours = found.home == home.id();
                    let under_way = waits && model.running(&chat);
                    if !ours || under_way {
                        return None;
                    }
                    let turn = home.turn(model, &chat, None);
                    let rules = Rules::of(&home);
                    let level = rules.authorize(found, &turn.model).ok()?;
                    rules.tap.can_prefill(level).then_some(turn)
                })
            });
            home.waiting_prefills.lock().unwrap().remove(&chat);
            let Some(turn) = turn else { return };
            let request = home.harness.request(&turn, &*home.computer).await;
            if let Some(request) = request {
                home.tap.prefill(chat, request).await;
            }
        });
    }

    /// Tells the backend that a cloud home is busy at `now`, so that its
    /// desktop doesn't sleep idle, and whether it works
    /// ([`InUse::working`]), if a report is due ([`InUse::report_due`]).
    /// One that fails, as on a 429, is still due.
    pub async fn report_busy(&self, now: Instant) {
        let cloud = matches!(self.place, Place::Cloud { .. });
        if !cloud || !self.in_use.report_due(now) {
            return;
        }
        let working = self.in_use.working(now);
        match self.backend.report_busy(self.id(), working).await {
            Ok(()) => self.in_use.reported(now),
            Err(error) =>
                tracing::debug!("Failed to report the home busy: {error}"),
        }
    }

    /// Takes a message from admitted client `client`.
    pub fn take(self: &Arc<Self>, client: ClientId, message: ToHome) {
        // What a person does at a client, not what the client does by
        // itself, as a `watch` when it reconnects, or the refresh of a copy.
        let acted = matches!(
            message,
            ToHome::Focus { .. }
                | ToHome::Typing { .. }
                | ToHome::Stop { .. }
                | ToHome::Connect { .. }
                | ToHome::ConnectConnector { .. }
                | ToHome::ConnectCancel { .. }
                | ToHome::ListFiles { .. }
                | ToHome::ReadFile { .. }
                | ToHome::ReadFileRange { refresh: false, .. }
                | ToHome::WriteFile { .. }
                | ToHome::WriteCancel { .. }
                | ToHome::MakeFolder { .. }
                | ToHome::RenameFile { .. }
                | ToHome::RemoveFile { .. }
                | ToHome::TrashFile { .. }
                | ToHome::ListTrash { .. }
                | ToHome::RestoreTrash { .. }
                | ToHome::DeleteTrash { .. }
                | ToHome::PutSecret { .. }
                | ToHome::SetSecretUses { .. }
                | ToHome::DeleteSecret { .. }
                | ToHome::StartOver
                | ToHome::Update
                | ToHome::BrowserFrame { .. }
                | ToHome::BrowserControl { .. }
                | ToHome::BrowserInput { .. }
                | ToHome::DesktopControl { .. }
        );
        if acted {
            self.in_use.person_acted(Instant::now());
        }
        match message {
            ToHome::Watch { chat } => self.hub.watch(client, chat),
            ToHome::Typing { chat } => self.prefill(chat),
            ToHome::Stop { chat, turn } => self.stop(chat, turn),
            ToHome::Connect {
                flow,
                provider,
                grants,
            } => flow::begin(self, client, flow, provider, grants),
            ToHome::ConnectConnector {
                flow,
                target,
                token,
            } => connectors::connect::begin(self, client, flow, target, token),
            ToHome::ConnectCancel { flow } => self.connections.cancel(&flow),
            ToHome::ListFiles {
                request,
                path,
                after,
            } => files::list(self, client, request, path, after),
            ToHome::ReadFile { request, path } =>
                files::read(self, client, request, path),
            ToHome::ReadFileRange {
                request,
                path,
                offset,
                len,
                refresh: _,
            } => files::read_range(self, client, request, path, offset, len),
            ToHome::WatchFiles { files } =>
                file_watch::watch(self, client, files),
            ToHome::WriteFile {
                request,
                path,
                upload,
                offset,
                data,
                last,
                replace,
                base,
            } => {
                let piece = Piece {
                    path,
                    upload,
                    offset,
                    data,
                    last,
                    replace,
                    base,
                };
                files::write(self, client, request, piece);
            }
            ToHome::WriteCancel { upload } =>
                files::cancel(self, client, upload),
            ToHome::MakeFolder { request, path } =>
                files::make_folder(self, client, request, path),
            ToHome::RenameFile { request, from, to } =>
                files::rename(self, client, request, from, to),
            ToHome::RemoveFile {
                request,
                path,
                recursive,
            } => files::remove(self, client, request, path, recursive),
            ToHome::TrashFile { request, path } =>
                trash::trash(self, client, request, path),
            ToHome::ListTrash { request } => trash::list(self, client, request),
            ToHome::RestoreTrash { request, id } =>
                trash::restore(self, client, request, id),
            ToHome::DeleteTrash { request, id } =>
                trash::delete(self, client, request, id),
            ToHome::StartOver => self.start_over(client),
            ToHome::Update => self.switch_release(client),
            ToHome::BrowserFrame {
                request,
                chat,
                after,
                max_width,
            } => browser::frame(self, client, request, chat, after, max_width),
            ToHome::BrowserControl {
                request,
                chat,
                take,
            } => browser::control(self, client, request, chat, take),
            ToHome::BrowserInput { chat, events } =>
                browser::input(self, client, chat, events),
            ToHome::DesktopControl { take } =>
                browser::desktop_control(self, client, take),
            ToHome::Seen { read } => self.log.vouch(read),
            // Nothing to make ready that a turn wouldn't start itself.
            ToHome::Focus { .. } => (),
            ToHome::PutSecret {
                request,
                name,
                value,
                uses,
                sites,
            } =>
                self.change_secret(client, request, |connections| async move {
                    connections.put_secret(name, value, uses, sites).await
                }),
            ToHome::SetSecretUses {
                request,
                name,
                uses,
                sites,
            } =>
                self.change_secret(client, request, |connections| async move {
                    connections.set_secret_uses(name, uses, sites).await
                }),
            ToHome::DeleteSecret { request, name } =>
                self.change_secret(client, request, |connections| async move {
                    connections.delete_secret(name).await
                }),
            ToHome::Auth { .. }
            | ToHome::PairStart { .. }
            | ToHome::PairConfirm { .. }
            | ToHome::Unknown => (),
        }
    }

    /// Forgets `client`, which has gone, stops its uploads and its watch of
    /// files, and ends its view of the browser.
    pub fn disconnect(self: &Arc<Self>, client: ClientId) {
        self.hub.disconnect(client);
        files::client_gone(self, client);
        self.watches.remove(client);
        browser::client_gone(self, client);
    }

    /// Answers `client`'s `request` to change a secret with what `change`
    /// gives, served off the task that reads its session, which the vault's
    /// first read may hold up. A machine home keeps no secrets.
    fn change_secret<F>(
        self: &Arc<Self>,
        client: ClientId,
        request: u64,
        change: impl FnOnce(Arc<Connections>) -> F,
    ) where
        F: Future<Output = SecretOutcome> + Send + 'static,
    {
        let answer =
            move |outcome| ToClient::SecretChanged { request, outcome };
        let refused =
            |why: &str| SecretOutcome::Refused(Refusal::whole(why.to_owned()));
        if !matches!(self.place, Place::Cloud { .. }) {
            let outcome = refused(Self::NO_SECRETS);
            self.hub.send_to(client, answer(outcome));
            return;
        }
        let changed =
            AssertUnwindSafe(change(self.connections.clone())).catch_unwind();
        let home = self.clone();
        tokio::spawn(async move {
            let outcome = tokio::select! {
                changed = changed => changed.unwrap_or_else(|_| {
                    home.end_if_poisoned();
                    refused("Cloud failed to change the secret")
                }),
                () = home.stopped() => return,
            };
            home.hub.send_to(client, answer(outcome));
        });
    }

    /// Starts the halted home over, as `client` asks, or tells it why not:
    /// see [`ToHome::StartOver`].
    fn start_over(&self, client: ClientId) {
        if self.log.halted().is_none() {
            let why = Self::NOT_HALTED.to_owned();
            self.hub.send_to(client, ToClient::StartOverRefused { why });
            return;
        }
        tracing::warn!("Starting over, as a client asks");
        self.starting_over.send_replace(true);
    }

    /// Switches the link to the staged release, as `client` asks, which
    /// `lexebot` restarts into once the home stops, or tells it why not: see
    /// [`ToHome::Update`].
    fn switch_release(&self, client: ClientId) {
        let refuse = |why| {
            self.hub.send_to(client, ToClient::UpdateRefused { why });
        };
        let (Some(update), Some(release)) = (&self.update, self.hub.update())
        else {
            return refuse(Self::NO_UPDATE.to_owned());
        };
        let name = release.name();
        if let Err(e) = update.switch(&release) {
            let why = format!("Failed to switch to lexebot {name}: {e:#}");
            tracing::warn!("{why}");
            // The release is gone, so the clients stop offering it until a
            // check stages one again.
            if e.is::<NotDownloaded>() {
                self.hub.set_update(None);
            }
            return refuse(why);
        }
        tracing::warn!("Restarting into lexebot {name}, as a client asks");
        self.updating.send_replace(true);
    }
}
