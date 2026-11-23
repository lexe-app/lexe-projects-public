//! The home's work: each request pending at it, answered once.
//!
//! Requests go to *lanes*, one per chat and one for the requests about no
//! chat (routines and disconnects), which run concurrently. A chat's lane
//! takes the next step [`plan`] decides from the log, then decides again,
//! so that it needs nothing but the log. A lane with nothing pending ends.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    future::{self, Future},
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use lexe_bot_agent::harness::{
    Approval, Ask, HarnessError, SinkError, Steer, TurnControl, TurnEnd,
    TurnHandle, TurnSink,
};
use lexe_bot_core::{
    ids::{ChatId, NodeId},
    log::{Body, Node, Outcome, Payload, RecordRef, Request},
    session::{ComputerState, DeltaField, RunState},
};
use lexe_crypto::rng::SysRng;
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
};

use crate::{
    connections::tools,
    home::Home,
    log::AppendError,
    mark::Marks,
    plan::{self, Answers, Plan, Rules, TurnPlan},
    schedule,
    secrets::Streamed,
    time,
};

/// A lane: a chat's, or `None` for the requests about no chat.
pub type LaneKey = Option<ChatId>;

/// Starts a lane for each lane with pending work, from when the log is
/// checked for as long as the home runs, then waits for the lanes to
/// finish. First it saves what a new chat starts from.
pub async fn dispatch(home: Arc<Home>) {
    if home.log.checked().await.is_err() {
        return;
    }
    match home.save_prompt().await {
        Ok(()) | Err(AppendError::Halted(_) | AppendError::Stopped) => (),
        Err(error) =>
            tracing::warn!("Failed to save the opening prompt: {error}"),
    }
    let mut applied = home.log.subscribe();
    let mut tasks = JoinSet::new();
    while !home.stopping() && home.log.halted().is_none() {
        let keys = home.log.read(|model| {
            model
                .pending(&home.id())
                .map(|pending| pending.chat)
                .collect::<BTreeSet<_>>()
        });
        for key in keys {
            let mut lanes = home.lanes.lock().unwrap();
            if lanes.contains_key(&key) {
                continue;
            }
            let (tx, stops) = mpsc::unbounded_channel();
            lanes.insert(key, tx);
            let home = home.clone();
            tasks.spawn(async move {
                let result = match key {
                    Some(chat) =>
                        ChatLane::new(home.clone(), chat, stops).run().await,
                    None => routine_lane(&home).await,
                };
                match result {
                    Ok(()) | Err(AppendError::Stopped) => (),
                    Err(error) => {
                        tracing::warn!("Lane {key:?} failed: {error}");
                        // Its next start picks up from the log.
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                }
                home.lanes.lock().unwrap().remove(&key);
            });
        }
        tokio::select! {
            _ = applied.changed() => (),
            Some(_) = tasks.join_next() => (),
            () = home.stopped() => (),
            () = home.log.halts() => (),
        }
    }
    while tasks.join_next().await.is_some() {}
}

/// Answers the requests about no chat until none is pending.
async fn routine_lane(home: &Home) -> Result<(), AppendError> {
    while !home.stopping() && home.log.halted().is_none() {
        let next = home.log.read(|model| {
            model
                .pending(&home.id())
                .find(|pending| pending.chat.is_none())
                .cloned()
        });
        let Some(pending) = next else { break };
        let answers = match pending.request {
            Request::Disconnect { connection } =>
                home.connections.disconnect(pending.re, connection).await,
            Request::Unknown =>
                Ok(Answers::refused([pending.re], home.too_old())),
            _ => Ok(home
                .log
                .read(|model| schedule::answer(model, home.id(), &pending))),
        };
        let result = match answers {
            Ok(answers) => home.answer(answers).await,
            Err(error) => Err(error),
        };
        settle(home, vec![pending.re], result).await?;
    }
    Ok(())
}

/// Settles a step that answers `requests`, by `result`: refuses the
/// requests if the log will never take the step's records. An append retries
/// the network and the server itself, so it fails for good.
async fn settle(
    home: &Home,
    requests: Vec<RecordRef>,
    result: Result<(), AppendError>,
) -> Result<(), AppendError> {
    match result {
        Ok(()) => Ok(()),
        // A halted or stopping home answers nothing.
        Err(error @ (AppendError::Halted(_) | AppendError::Stopped)) =>
            Err(error),
        Err(error) => {
            tracing::warn!("Refusing {requests:?}: {error}");
            let refusal = Answers::refused(requests, &error.to_string());
            home.answer(refusal).await
        }
    }
}

/// A chat's lane: takes the chat's requests until none is pending.
struct ChatLane {
    home: Arc<Home>,
    chat: ChatId,
    /// Stops from the chat's sessions.
    stops: mpsc::UnboundedReceiver<()>,
    applied: watch::Receiver<u64>,
    rng: SysRng,
}

impl ChatLane {
    fn new(
        home: Arc<Home>,
        chat: ChatId,
        stops: mpsc::UnboundedReceiver<()>,
    ) -> Self {
        Self {
            applied: home.log.subscribe(),
            home,
            chat,
            stops,
            rng: SysRng::new(),
        }
    }

    async fn run(mut self) -> Result<(), AppendError> {
        while !self.home.stopping() && self.home.log.halted().is_none() {
            let rules = Rules::of(&self.home);
            let next = self.home.log.read_moves(|model, moves| {
                let moved = moves.get(&self.chat).copied();
                plan::plan(model, &rules, self.chat, moved, &mut self.rng)
            });
            // A turn the user stopped isn't run again while its acks are on
            // their way.
            if let Plan::Turn(turn) = &next
                && self.home.stopped_turn(&turn.opener.re)
            {
                self.wait(None).await?;
                continue;
            }
            let requests = next.requests();
            let result = match next {
                Plan::Done => break,
                Plan::Wait { suspended } => match self.offer_approval() {
                    Some(approve) => {
                        let chat = Some(self.chat);
                        self.home.request(chat, approve).await.map(drop)
                    }
                    None => self.wait(suspended).await,
                },
                Plan::Answer(answers) => self.home.answer(answers).await,
                Plan::Turn(turn) => self.run_turn(*turn).await,
            };
            settle(&self.home, requests, result).await?;
        }
        self.home.hub.set_run(self.chat, RunState::Idle, None);
        Ok(())
    }

    /// The approval the home writes for the chat, if it waits at an offer
    /// of a connection that the log now shows.
    fn offer_approval(&self) -> Option<Request> {
        let home = self.home.id();
        let chat = self.chat;
        let approval = |model: &_| tools::offer_approval(model, &home, chat);
        self.home.log.read(approval)
    }

    /// Waits for the log to change. A stop ends the turn that waits for an
    /// approval, `suspended`'s, if any, and is dropped otherwise.
    async fn wait(
        &mut self,
        suspended: Option<RecordRef>,
    ) -> Result<(), AppendError> {
        if suspended.is_some() {
            let waiting = RunState::WaitingApproval;
            self.home.hub.set_run(self.chat, waiting, None);
        }
        tokio::select! {
            _ = self.applied.changed() => (),
            Some(()) = self.stops.recv() =>
                if let Some(opener) = suspended {
                    self.end_stopped(opener).await?;
                },
            () = self.home.stopped() => (),
        }
        Ok(())
    }

    /// Runs the chat's open turn to its end: prepares it, hands it the
    /// steers and the approval it takes, and stops it when asked.
    async fn run_turn(&mut self, plan: TurnPlan) -> Result<(), AppendError> {
        let TurnPlan {
            opener,
            prepare,
            approval,
            steers,
        } = plan;
        let (home, chat) = (self.home.clone(), self.chat);
        // In use until it ends, or waits at its gate.
        let _running = home.in_use.turn();
        // Stops sent before the turn began stop nothing.
        while self.stops.try_recv().is_ok() {}
        if !prepare.is_empty() {
            let nodes = prepare
                .iter()
                .filter_map(|body| match body {
                    Body::Node(node) => Some(node.id),
                    _ => None,
                })
                .collect::<Vec<_>>();
            home.log.append(prepare).await?;
            for node in nodes {
                home.hub.finish(chat, node);
            }
        }
        home.hub.set_run(chat, RunState::Thinking, None);

        let (mut ctl, handle) = TurnControl::new();
        let mut handed = Handed::new(handle);
        if let Some((re, approval)) = approval {
            handed.approve(re, approval);
        }
        handed.steer(steers);
        let mut sink = ChatSink {
            home: home.clone(),
            chat,
            ties: handed.ties.clone(),
            stopped: handed.stopped.subscribe(),
            in_flight: None,
            streams: HashMap::new(),
            first_token: FirstToken::Unasked,
        };
        let turn = home
            .log
            .read(|model| home.turn(model, &chat, Some(&opener)));
        let rules = Rules::of(&home);
        let mut refused = BTreeSet::new();
        // A change being answered, polled beside the turn, so that neither
        // waits on the other.
        let mut answering = None::<Answering>;
        let mut interrupted = false;
        let end = {
            let run =
                home.harness.run(turn, &*home.computer, &mut sink, &mut ctl);
            tokio::pin!(run);
            loop {
                tokio::select! {
                    end = &mut run => break end,
                    (requests, result) = helpers::poll(&mut answering) => {
                        answering = None;
                        if let Err(error) = result {
                            tracing::warn!("Answering {requests:?}: {error}");
                            refused.extend(requests);
                        }
                        // Another change may wait already.
                        self.applied.mark_changed();
                    }
                    _ = self.applied.changed() => {
                        let (more, deleted) = home.log.read(|model| {
                            let steered = &handed.steered;
                            let rng = &mut self.rng;
                            let more = plan::steers(
                                model, &rules, chat, &opener, steered, rng,
                            );
                            (more, model.chat(&chat).is_none())
                        });
                        // A deleted chat's turn writes nothing more.
                        if deleted {
                            handed.stop();
                        }
                        handed.steer(more);

                        // A turn doesn't hold up a rename or a model
                        // change. One the log refuses waits for the turn
                        // to end, to be refused then.
                        let change = home.log.read(|model| {
                            plan::change(model, &rules, chat).filter(|change| {
                                !change.requests().any(|re| refused.contains(&re))
                            })
                        });
                        if let Some(change) = change.filter(|_| answering.is_none()) {
                            let requests = change.requests().collect::<Vec<_>>();
                            let home = home.clone();
                            answering = Some(Box::pin(async move {
                                (requests, home.answer(change).await)
                            }));
                        }
                    }
                    Some(()) = self.stops.recv() => handed.stop(),
                    () = home.stopped(), if !interrupted => {
                        interrupted = true;
                        handed.interrupt();
                    }
                }
            }
        };
        // A stopping home leaves the turn open in the log, unanswered, as if
        // killed, for its next start to go on with.
        if home.stopping() {
            return Ok(());
        }
        // The user's stop, even one handed to a turn as it reached its gate,
        // stops it, and detaches its waits: the log takes what is on its
        // way, if it ever shows, and the watchers hear of the stopped node
        // then.
        if *handed.stopped.borrow() {
            drop(answering);
            if let Some((item, _)) = sink.in_flight.take() {
                tokio::spawn(helpers::announce(home.clone(), chat, item));
            }
            return self.end_stopped(opener.re).await;
        }
        // A change still being answered may be on its way to the log, ahead
        // of the turn's ack.
        if let Some(answering) = answering {
            let (requests, result) = answering.await;
            if let Err(error) = result {
                tracing::warn!("Answering {requests:?}: {error}");
            }
        }

        let outcome = match end {
            Ok(TurnEnd::Approval { .. }) => {
                let waiting = RunState::WaitingApproval;
                home.hub.set_run(chat, waiting, None);
                // A harness takes a steer at its gate, so one left there
                // would only be handed to it again. Wait for the log
                // instead.
                let left = home.log.read(|model| {
                    model.pending(&home.id()).any(|pending| {
                        handed.steered.contains(&pending.re)
                            && pending.user_node.is_none()
                    })
                });
                if left {
                    tracing::error!("The harness left a message at a gate");
                    let _ = self.applied.changed().await;
                }
                return Ok(());
            }
            Ok(TurnEnd::Done) => Outcome::Done,
            Ok(TurnEnd::Stopped) => Outcome::Stopped,
            Err(HarnessError::NoCredit) => Outcome::NoCredit,
            Err(error) => {
                tracing::warn!("A turn of chat {chat} failed: {error:?}");
                let message = error.to_string();
                Outcome::Failed { message }
            }
        };
        self.end_turn(outcome).await
    }

    /// Ends the chat's open turn with `outcome`, answering every request
    /// that joined it.
    async fn end_turn(&self, outcome: Outcome) -> Result<(), AppendError> {
        self.home.answer(self.acks(&outcome)).await?;
        let error = match outcome {
            Outcome::Failed { message } => Some(message),
            Outcome::NoCredit => Some(HarnessError::NoCredit.to_string()),
            _ => None,
        };
        self.home.hub.set_run(self.chat, RunState::Idle, error);
        Ok(())
    }

    /// Ends the turn of `opener`, which the user stopped, waiting for
    /// nothing: its acks go to the writer, and no lane runs the turn again
    /// until the log shows them.
    async fn end_stopped(&self, opener: RecordRef) -> Result<(), AppendError> {
        let Answers { bodies, answered } = self.acks(&Outcome::Stopped);
        self.home.stopped_turns.lock().unwrap().insert(opener);
        self.home.log.hand(bodies).await?;
        for (re, outcome) in answered {
            self.home.hub.answered(re, &outcome);
        }
        self.home.hub.set_run(self.chat, RunState::Idle, None);
        Ok(())
    }

    /// The acks that end the chat's open turn with `outcome`, answering
    /// every request that joined it.
    fn acks(&self, outcome: &Outcome) -> Answers {
        let joined = self
            .home
            .log
            .read(|model| plan::joined(model, &self.chat, outcome));
        let bodies = joined
            .iter()
            .map(|re| Body::Ack {
                re: *re,
                outcome: outcome.clone(),
            })
            .collect();
        let answered = joined.iter().map(|re| (*re, outcome.clone())).collect();
        Answers { bodies, answered }
    }
}

/// What a running turn was handed, and the requests its nodes answer.
struct Handed {
    handle: TurnHandle,
    /// Shared with the turn's sink.
    ties: Arc<Mutex<BTreeMap<NodeId, Tie>>>,
    /// The `send`s handed as steers.
    steered: BTreeSet<RecordRef>,
    /// Set once the turn is asked to stop, which the sink heeds too.
    stopped: watch::Sender<bool>,
}

impl Handed {
    fn new(handle: TurnHandle) -> Self {
        Self {
            handle,
            ties: Arc::new(Mutex::new(BTreeMap::new())),
            steered: BTreeSet::new(),
            stopped: watch::channel(false).0,
        }
    }

    /// Stops the turn, even one waiting for its sink, as the user asked.
    fn stop(&self) {
        self.stopped.send_replace(true);
        self.handle.stop();
    }

    /// Stops the turn as the home stops, which isn't the user's stop.
    fn interrupt(&self) {
        self.handle.stop();
    }

    /// Hands the turn the answer to its gated call, from `approve`.
    fn approve(&mut self, approve: RecordRef, approval: Approval) {
        let tie = Tie::Approval(approve);
        self.ties.lock().unwrap().insert(approval.node, tie);
        self.handle.approve(approval);
    }

    /// Hands the turn `steers`, each from its `send`.
    fn steer(&mut self, steers: Vec<(RecordRef, Steer)>) {
        for (send, steer) in steers {
            self.ties
                .lock()
                .unwrap()
                .insert(steer.node, Tie::Steer(send));
            self.steered.insert(send);
            self.handle.steer(steer);
        }
    }
}

// --- Sink --- //

/// The request a node answers, for the nodes whose ids `lexebot` drew.
#[derive(Copy, Clone, Debug)]
enum Tie {
    /// A steer's user node names its `send` in `from`.
    Steer(RecordRef),
    /// An approval node answers its `approve`.
    Approval(RecordRef),
}

/// Where a turn of a chat puts what it makes: deltas to the chat's
/// watchers, and each finished node into the log at the chat's head.
struct ChatSink {
    home: Arc<Home>,
    chat: ChatId,
    ties: Arc<Mutex<BTreeMap<NodeId, Tie>>>,
    stopped: watch::Receiver<bool>,
    /// The node a stop cut the wait for short, and its append.
    in_flight: Option<(NodeId, Append)>,
    /// Each field of each item streaming, scrubbed as it goes.
    streams: HashMap<(NodeId, DeltaField), Streamed>,
    first_token: FirstToken,
}

/// Where a turn is in its wait for the model's first token, so that the
/// wait is traced once.
enum FirstToken {
    Unasked,
    Asked(Instant),
    Came,
}

/// A change being answered: the requests it answers, and how.
type Answering = Pin<
    Box<dyn Future<Output = (Vec<RecordRef>, Result<(), AppendError>)> + Send>,
>;

/// An append, on its way.
type Append =
    Pin<Box<dyn Future<Output = Result<Vec<RecordRef>, AppendError>> + Send>>;

#[async_trait]
impl TurnSink for ChatSink {
    async fn asking(&mut self, ask: Ask) -> Result<(), SinkError> {
        if ask == Ask::Response
            && let FirstToken::Unasked = self.first_token
        {
            let chat = self.chat;
            tracing::info!("Asked the model for chat {chat}");
            self.first_token = FirstToken::Asked(Instant::now());
        }
        Ok(())
    }

    fn begin(&mut self) -> NodeId {
        let item = NodeId::from_rng(&mut SysRng::new());
        self.home.hub.begin(self.chat, item);
        item
    }

    fn delta(&mut self, item: NodeId, field: DeltaField, text: &str) {
        if let FirstToken::Asked(asked) = self.first_token {
            let (chat, waited) = (self.chat, asked.elapsed());
            tracing::info!("First token for chat {chat} after {waited:?}");
            self.first_token = FirstToken::Came;
        }
        let secrets = &self.home.secrets;
        let streamed = self.streams.entry((item, field)).or_default();
        let text = streamed.push(secrets, text);
        if !text.is_empty() {
            self.home.hub.delta(self.chat, item, field, &text);
        }
    }

    async fn finish(
        &mut self,
        item: NodeId,
        mut payload: Payload,
        harness: Option<String>,
    ) -> Result<(), SinkError> {
        // A stopping home stores no more of a turn, as if killed, so that
        // its next start goes on with it.
        if self.home.stopping() {
            return Err(SinkError("The home is stopping".to_owned()));
        }
        // What the item's streams held back goes out, and nothing of it
        // carries a secret.
        let secrets = &self.home.secrets;
        let fields = self.streams.keys().filter(|(of, _)| *of == item);
        for (item, field) in fields.copied().collect::<Vec<_>>() {
            let streamed = self.streams.remove(&(item, field)).expect("Has");
            let text = streamed.finish(secrets);
            if !text.is_empty() {
                self.home.hub.delta(self.chat, item, field, &text);
            }
        }
        secrets.scrub_payload(&mut payload);
        let harness =
            harness.map(|harness| secrets.scrub(&harness).into_owned());
        let tie = self.ties.lock().unwrap().remove(&item);
        let mut re = None;
        match (tie, &mut payload) {
            (Some(Tie::Steer(send)), Payload::User { from, .. }) =>
                *from = Some(send),
            (Some(Tie::Approval(approve)), Payload::Approval { .. }) =>
                re = Some(approve),
            _ => (),
        }
        let runs_a_tool = helpers::runs_a_tool(&payload);
        let run = self.run_after(&payload);
        let parent = self
            .home
            .log
            .read(|model| model.chat(&self.chat).and_then(|chat| chat.head));
        let node = Node {
            id: item,
            chat: self.chat,
            parent,
            at: time::now_ms(),
            re,
            payload,
            harness,
        };
        // A stop cuts short the wait for a node the log is slow to take,
        // whose append goes on. The nodes a harness finishes after the stop
        // are stored as usual.
        let log = self.home.log.clone();
        let mut append: Append =
            Box::pin(async move { log.append(vec![Body::Node(node)]).await });
        let stored = if *self.stopped.borrow() {
            append.await
        } else {
            let mut stopped = self.stopped.clone();
            tokio::select! {
                stored = &mut append => stored,
                _ = stopped.wait_for(|stopped| *stopped) => {
                    self.in_flight = Some((item, append));
                    return Err(SinkError("The turn was stopped".to_owned()));
                }
            }
        };
        stored.map_err(|error| SinkError(error.to_string()))?;
        self.home.hub.finish(self.chat, item);
        if let Some(run) = run {
            self.home.hub.set_run(self.chat, run, None);
        }
        // A cloud home's tool runs once the mark on its computer has its
        // call, as a machine home's runs once its replica has it.
        if runs_a_tool {
            self.home.write_mark(Marks::AT_TOOL).await;
        }
        Ok(())
    }
}

impl ChatSink {
    /// The run's state once `payload` is stored, if it changes.
    fn run_after(&self, payload: &Payload) -> Option<RunState> {
        if matches!(payload, Payload::ToolResult { .. }) {
            return Some(RunState::Thinking);
        }
        helpers::runs_a_tool(payload).then(|| {
            match self.home.computer.state() {
                ComputerState::Ready => RunState::Tool,
                _ => RunState::Waking,
            }
        })
    }
}

mod helpers {
    use super::*;

    /// Whether the harness runs a tool once `payload` is stored.
    pub(super) fn runs_a_tool(payload: &Payload) -> bool {
        match payload {
            Payload::ToolCall { gate, .. } => gate.is_none(),
            Payload::Approval { allow, .. } => *allow,
            _ => false,
        }
    }

    /// Tells `chat`'s watchers of `item`, a stopped turn's node on its way,
    /// once the log shows it, unless the home stops first.
    pub(super) async fn announce(home: Arc<Home>, chat: ChatId, item: NodeId) {
        let mut applied = home.log.subscribe();
        loop {
            if home.log.read(|model| model.node(&item).is_some()) {
                return home.hub.finish(chat, item);
            }
            tokio::select! {
                changed = applied.changed() =>
                    if changed.is_err() {
                        return;
                    },
                () = home.stopped() => return,
            }
        }
    }

    /// What `answering` answers, once it has; pending while there is none.
    pub(super) async fn poll(
        answering: &mut Option<Answering>,
    ) -> (Vec<RecordRef>, Result<(), AppendError>) {
        match answering {
            Some(answering) => answering.await,
            None => future::pending().await,
        }
    }
}
