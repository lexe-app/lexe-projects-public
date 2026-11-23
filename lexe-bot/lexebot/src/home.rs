//! A running home: what its tasks share.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use lexe_bot_agent::{computer::Computer, harness::Turn};
use lexe_bot_core::{
    api::HomeConfig,
    ids::{ChatId, HomeId},
    keys::SessionPsk,
    log::{
        Body, Mode, Prompt, RecordRef, Request, SendMode,
        model::{Model, PendingRequest},
    },
    session::{ToClient, ToHome},
};
use tokio::sync::{mpsc, watch};

use crate::{
    agent::Agent,
    backend::Backend,
    connections::{Connections, flow},
    files::{self, InFlight},
    hub::{ClientId, Hub},
    in_use::InUse,
    lanes::LaneKey,
    log::{Append, AppendError, HomeLog},
    mark::Marks,
    pairing::Pairing,
    plan::{Answers, Rules},
    proxy::Proxied,
    secrets::Secrets,
    start::Place,
    tap::Tap,
    timings::StartClock,
};

/// A running home. See the crate docs.
pub struct Home {
    pub config: HomeConfig,
    pub place: Place,
    pub backend: Arc<Backend>,
    pub log: Arc<HomeLog>,
    pub hub: Hub,
    pub harness: Arc<dyn Agent>,
    pub computer: Arc<dyn Computer>,
    /// A cloud home's mark on its computer; `None` on a machine.
    pub marks: Option<Marks>,
    pub tap: Arc<Tap>,
    /// A machine home's `tinfoil-proxy`, if its turns go through one.
    pub proxy: Option<Proxied>,
    /// What a new chat on this home starts from.
    pub prompt: Prompt,
    pub psk: SessionPsk,
    /// A machine home's paired devices and open code; `None` on the cloud.
    pub pairing: Option<Mutex<Pairing>>,
    /// What the home holds in confidence.
    pub secrets: Arc<Secrets>,
    /// Its connections to the user's mail and calendar.
    pub connections: Arc<Connections>,
    /// Why a machine home's sandbox is off, if it is: every call that runs
    /// a program then asks for approval, whatever the mode.
    pub sandbox_off: Option<String>,
    /// The turns the user stopped, by their openers, whose acks the log
    /// doesn't show yet.
    pub stopped_turns: Mutex<BTreeSet<RecordRef>>,
    /// Each lane at work, to stop its chat's run.
    pub lanes: Mutex<BTreeMap<LaneKey, mpsc::UnboundedSender<()>>>,
    /// Whether the home is in use, which a cloud home reports.
    pub in_use: InUse,
    /// Times the start's steps, which a cloud home reports.
    pub clock: StartClock,
    /// The clients' requests for files in flight.
    pub files: InFlight,
    /// Set once the home starts to stop.
    pub shutdown: watch::Sender<bool>,
    /// Set once a client asks the halted home to start over, which it does
    /// once it stops.
    pub starting_over: watch::Sender<bool>,
}

impl Home {
    /// Why a home refuses to start over.
    pub const NOT_HALTED: &str =
        "This home hasn't halted, so it has nothing to start over";

    pub fn id(&self) -> HomeId {
        self.config.home
    }

    /// Stops `chat`'s run, if it has one.
    pub fn stop(&self, chat: ChatId) {
        if let Some(lane) = self.lanes.lock().unwrap().get(&Some(chat)) {
            let _ = lane.send(());
        }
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
        };
        Ok(self.log.append(vec![body]).await?[0])
    }

    /// What the home says to refuse a request of a kind only a later lexebot
    /// knows.
    pub fn too_old(&self) -> &'static str {
        match self.place {
            Place::Cloud { .. } =>
                "Your cloud computer's lexebot is too old for that. It \
                 updates by itself: try again later",
            Place::Machine { .. } =>
                "This computer's lexebot is too old for that: run `lexebot \
                 update` here, then try again",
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

    /// Whether the user stopped the turn of `opener`, whose acks the log
    /// doesn't show yet. Forgets those whose acks it shows.
    pub fn stopped_turn(&self, opener: &RecordRef) -> bool {
        let mut stopped = self.stopped_turns.lock().unwrap();
        let id = self.id();
        self.log.read(|model| {
            stopped.retain(|re| model.pending(&id).any(|p| p.re == *re));
        });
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

    /// Resolves once a client asks the halted home to start over.
    pub async fn starts_over(&self) {
        let mut starting_over = self.starting_over.subscribe();
        let _ = starting_over.wait_for(|starting| *starting).await;
    }

    /// What a turn of `chat` runs from now: the open turn of `opener`, or
    /// with `None` the next.
    pub fn turn(
        &self,
        model: &Model,
        chat: &ChatId,
        opener: Option<&PendingRequest>,
    ) -> Turn {
        let path = model.path(chat).into_iter().cloned().collect();
        let wanted = model.chat(chat).and_then(|chat| chat.model.as_ref());
        let prompt = model.prompt(&self.id()).unwrap_or(&self.prompt).clone();
        Turn {
            path,
            prompt,
            model: Rules::of(self).turn_model(model, wanted),
            mode: Self::turn_mode(model, opener),
        }
    }

    /// The mode a turn of `opener` runs in: the run of a routine with `auto`
    /// goes ahead without asking, and any other turn asks as the settings
    /// say.
    pub fn turn_mode(model: &Model, opener: Option<&PendingRequest>) -> Mode {
        match opener.is_some_and(|opener| opener.auto) {
            true => Mode::Auto,
            false => Self::mode(model),
        }
    }

    /// Prefills the provider's cache for `chat`'s next turn, in the
    /// background, unless the home halted or its log isn't checked yet.
    pub fn prefill(self: &Arc<Self>, chat: ChatId) {
        if self.log.halted().is_some() || !self.log.is_checked() {
            return;
        }
        let request = self.log.read(|model| {
            model.chat(&chat)?;
            self.harness.request(&self.turn(model, &chat, None))
        });
        let Some(request) = request else { return };
        let tap = self.tap.clone();
        tokio::spawn(async move { tap.prefill(chat, request).await });
    }

    /// Tells the backend that a cloud home is busy at `now`, so that its
    /// desktop doesn't sleep idle, if a report is due
    /// ([`InUse::report_due`]). One that fails, as on a 429, is still due.
    pub async fn report_busy(&self, now: Instant) {
        let cloud = matches!(self.place, Place::Cloud { .. });
        if !cloud || !self.in_use.report_due(now) {
            return;
        }
        match self.backend.report_busy(self.id()).await {
            Ok(()) => self.in_use.reported(now),
            Err(error) =>
                tracing::debug!("Failed to report the home busy: {error}"),
        }
    }

    /// Takes a message from admitted client `client`.
    pub fn take(self: &Arc<Self>, client: ClientId, message: ToHome) {
        // What a person does at a client, not what the client does by
        // itself, as a `watch` when it reconnects.
        let acted = matches!(
            message,
            ToHome::Focus { .. }
                | ToHome::Typing { .. }
                | ToHome::Stop { .. }
                | ToHome::Connect { .. }
                | ToHome::ConnectCancel { .. }
                | ToHome::ListFiles { .. }
                | ToHome::ReadFile { .. }
                | ToHome::StartOver
        );
        if acted {
            self.in_use.person_acted(Instant::now());
        }
        match message {
            ToHome::Watch { chat } => self.hub.watch(client, chat),
            ToHome::Typing { chat } => self.prefill(chat),
            ToHome::Stop { chat } => self.stop(chat),
            ToHome::Connect {
                flow,
                provider,
                grants,
            } => flow::begin(self, client, flow, provider, grants),
            ToHome::ConnectCancel { flow } => self.connections.cancel(&flow),
            ToHome::ListFiles { request, path } =>
                files::list(self, client, request, path),
            ToHome::ReadFile { request, path } =>
                files::read(self, client, request, path),
            ToHome::StartOver => self.start_over(client),
            // Nothing to make ready that a turn wouldn't start itself.
            ToHome::Focus { .. } => (),
            ToHome::Auth { .. }
            | ToHome::PairStart { .. }
            | ToHome::PairConfirm { .. }
            | ToHome::Unknown => (),
        }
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
}
