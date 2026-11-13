//! The home's work: each request pending at it, answered once.
//!
//! Requests go to *lanes*, one per chat and one for the requests about no
//! chat (routines), which run concurrently. A chat's lane takes the next
//! step [`plan`] decides from the log, then decides again, so that it
//! needs nothing but the log. A lane with nothing pending ends.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    future::{self, Future},
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use lexe_bot_agent::harness::{
    Approval, SinkError, Steer, TurnControl, TurnEnd, TurnHandle, TurnSink,
};
use lexe_bot_core::{
    ids::{ChatId, NodeId},
    log::{Body, Node, Outcome, Payload, RecordRef},
    session::{ComputerState, DeltaField, RunState},
};
use lexe_crypto::rng::SysRng;
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
};

use crate::{
    home::Home,
    log::AppendError,
    plan::{self, Answers, Plan, Rules, TurnPlan},
    schedule,
    secrets::Streamed,
    time,
};

/// A lane: a chat's, or `None` for the requests about no chat.
pub type LaneKey = Option<ChatId>;

/// Starts a lane for each lane with pending work, for as long as the home
/// runs, then waits for the lanes to finish.
pub async fn dispatch(home: Arc<Home>) {
    let mut applied = home.log.subscribe();
    let mut tasks = JoinSet::new();
    while !home.stopping() && home.log.halted().is_none() {
        let keys = home.log.read(|model| {
            model
                .pending(&home.id())
                .map(|pending| pending.request.chat())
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

/// Answers the routine requests until none is pending.
async fn routine_lane(home: &Home) -> Result<(), AppendError> {
    while !home.stopping() && home.log.halted().is_none() {
        let next = home.log.read(|model| {
            let pending = model
                .pending(&home.id())
                .find(|pending| pending.request.chat().is_none())?;
            Some(schedule::answer(model, home.id(), pending))
        });
        let Some(answers) = next else { break };
        let requests = answers.requests().collect();
        let result = home.answer(answers).await;
        settle(home, requests, result).await?;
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
            let requests = next.requests();
            let result = match next {
                Plan::Done => break,
                Plan::Wait { suspended } => self.wait(suspended).await,
                Plan::Answer(answers) => self.home.answer(answers).await,
                Plan::Turn(turn) => self.run_turn(*turn).await,
            };
            settle(&self.home, requests, result).await?;
        }
        self.home.hub.set_run(self.chat, RunState::Idle, None);
        Ok(())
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
                if suspended.is_some() {
                    self.end_turn(Outcome::Stopped).await?;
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
        };
        let turn = home.log.read(|model| home.turn(model, &chat));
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
        // A change still being answered, and a stopped turn's node, may be
        // on their way to the log, ahead of the turn's ack.
        if let Some(answering) = answering {
            let (requests, result) = answering.await;
            if let Err(error) = result {
                tracing::warn!("Answering {requests:?}: {error}");
            }
        }
        if let Some((item, append)) = sink.in_flight.take() {
            match append.await {
                Ok(_) => home.hub.finish(chat, item),
                Err(error) =>
                    tracing::warn!("A stopped turn's last node failed: {error}"),
            }
        }

        let stopped = *handed.stopped.borrow();
        let outcome = match end {
            // A stop handed to a turn as it reached its gate stops it there.
            Ok(TurnEnd::Approval { .. }) if !stopped => {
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
            Ok(TurnEnd::Stopped | TurnEnd::Approval { .. }) => Outcome::Stopped,
            Err(_) if stopped => Outcome::Stopped,
            Err(error) => {
                tracing::warn!("A turn of chat {chat} failed: {error}");
                let message = error.to_string();
                Outcome::Failed { message }
            }
        };
        self.end_turn(outcome).await
    }

    /// Ends the chat's open turn with `outcome`, answering every request
    /// that joined it.
    async fn end_turn(&self, outcome: Outcome) -> Result<(), AppendError> {
        let joined = self
            .home
            .log
            .read(|model| plan::joined(model, &self.chat, &outcome));
        let bodies = joined
            .iter()
            .map(|re| Body::Ack {
                re: *re,
                outcome: outcome.clone(),
            })
            .collect();
        let answered = joined.iter().map(|re| (*re, outcome.clone())).collect();
        self.home.answer(Answers { bodies, answered }).await?;
        let error = match outcome {
            Outcome::Failed { message } => Some(message),
            _ => None,
        };
        self.home.hub.set_run(self.chat, RunState::Idle, error);
        Ok(())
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

/// The request a node answers, for the nodes whose ids `botd` drew.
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
    fn begin(&mut self) -> NodeId {
        let item = NodeId::from_rng(&mut SysRng::new());
        self.home.hub.begin(self.chat, item);
        item
    }

    fn delta(&mut self, item: NodeId, field: DeltaField, text: &str) {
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
        Ok(())
    }
}

impl ChatSink {
    /// The run's state once `payload` is stored, if it changes.
    fn run_after(&self, payload: &Payload) -> Option<RunState> {
        let runs_a_tool = match payload {
            Payload::ToolCall { gate, .. } => gate.is_none(),
            Payload::Approval { allow, .. } => *allow,
            Payload::ToolResult { .. } => return Some(RunState::Thinking),
            _ => false,
        };
        runs_a_tool.then(|| match self.home.computer.state() {
            ComputerState::Ready => RunState::Tool,
            _ => RunState::Waking,
        })
    }
}

mod helpers {
    use super::*;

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
