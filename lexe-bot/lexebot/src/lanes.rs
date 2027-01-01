//! The home's work: each request pending at it, answered once.
//!
//! Requests go to *lanes*, one per chat and one for the requests about no
//! chat (routines and disconnects), which also sweeps routines into bots.
//! Lanes run concurrently. A chat's lane takes the next step [`plan`]
//! decides from the log, then decides again, so that it needs nothing but
//! the log. A lane with nothing pending ends.
//!
//! The lane for the requests about no chat also refuses what a machine home
//! withholds ([`HomeLog::withheld`](crate::log::HomeLog::withheld)), of any
//! chat, and nothing else acts on those. It puts the home's memory in order
//! too ([`HomeLog::tidy_memory`](crate::log::HomeLog::tidy_memory)): it
//! writes back the memory a machine home trusts over one it doesn't, and
//! enters the lines of an older text that wait.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    future::{self, Future},
    mem,
    panic::AssertUnwindSafe,
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use futures_util::FutureExt;
use lexe_bot_agent::{
    computer::local::Bounds,
    harness::{
        Approval, Ask, AttachError, HarnessError, SinkError, Steer,
        TurnControl, TurnEnd, TurnHandle, TurnSink,
    },
};
use lexe_bot_core::{
    api::AppendRequest,
    ids::{ChatId, ModelId, NodeId},
    log::{BlobRef, Body, Node, Outcome, Payload, RecordRef, Request, Usage},
    session::{ComputerState, DeltaField, RunState},
};
use lexe_crypto::rng::SysRng;
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
    time::Instant as TokioInstant,
};

use crate::{
    backend::BackendError,
    bots,
    connections::tools,
    connectors, files,
    folders::request,
    home::Home,
    log::{Append, AppendError},
    mark::Marks,
    plan::{self, Answers, Plan, Rules, TurnPlan},
    privacy, schedule,
    secrets::Streamed,
    share, time,
    timings::Step,
    title, uploads,
};

/// A lane: a chat's, or `None` for the requests about no chat.
pub type LaneKey = Option<ChatId>;

/// Starts a lane for each lane with pending work, for as long as the home
/// runs, then waits for the lanes to finish. First it hands the writer what
/// a new chat starts from, ahead of every lane's records.
///
/// A chat's lane starts at once, before the log is checked against the
/// home's mark, so that a waking home asks its model while its computer
/// starts. Until the check, a lane only starts a turn, and the turn stores
/// nothing, runs no tool and moves no mark. Everything else waits for the
/// check.
pub async fn dispatch(home: Arc<Home>) {
    let Ok(saving) = home.save_prompt().await else {
        return;
    };
    let mut tasks = JoinSet::new();
    let prompt_home = home.clone();
    tasks.spawn(async move {
        let mut saving = saving;
        loop {
            match saving.await {
                Ok(_) | Err(AppendError::Halted(_) | AppendError::Stopped) =>
                    return,
                Err(AppendError::Displaced) => {
                    let Ok(replanned) = prompt_home.save_prompt().await else {
                        return;
                    };
                    saving = replanned;
                }
                Err(error) => {
                    tracing::warn!(
                        "Failed to save the opening prompt: {error}"
                    );
                    return;
                }
            }
        }
    });
    let mut applied = home.log.subscribe();
    while !home.stopping() && home.log.halted().is_none() {
        let keys = home.log.read(|model| {
            let id = home.id();
            let pending = model.pending(&id).map(|p| p.chat);
            // What is withheld is refused in the lane about no chat, which
            // puts the memory in order too, sweeps routines into bots, and
            // writes in a routine the chat that its run made.
            let withheld = model.withheld(&id).map(|_| None);
            let memory = home.log.memory_due(model).then_some(None);
            let sweep = home.bots && bots::sweep_due(model, id);
            let made = schedule::made_chat_due(&home, model).is_some();
            pending
                .chain(withheld)
                .chain(memory)
                .chain(sweep.then_some(None))
                .chain(made.then_some(None))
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
                let lane = async {
                    match key {
                        Some(chat) =>
                            ChatLane::new(home.clone(), chat, stops).run().await,
                        None => routine_lane(&home).await,
                    }
                };
                let result = match AssertUnwindSafe(lane).catch_unwind().await {
                    Ok(result) => result,
                    Err(_) => {
                        home.end_if_poisoned();
                        helpers::abandon(&home, key).await
                    }
                };
                match result {
                    Ok(()) | Err(AppendError::Stopped) => (),
                    Err(error) => {
                        tracing::warn!("Lane {key:?} failed: {error}");
                        // Its next start picks up from the log.
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                }
                // However it ended, the next request starts a fresh lane.
                home.lanes.lock().unwrap().remove(&key);
            });
        }
        tokio::select! {
            _ = applied.changed() => (),
            // A lane that ended may have panicked, as may its cleanup.
            Some(_) = tasks.join_next() => home.end_if_poisoned(),
            () = home.stopped() => (),
            () = home.log.halts() => (),
        }
    }
    while tasks.join_next().await.is_some() {}
}

/// Refuses the requests withheld, puts the home's memory in order, then
/// answers the requests about no chat, until there is none of these, once
/// the log is checked. With bots on, it sweeps the home's routines into bots
/// ([`bots::sweep`]) ahead of those requests, so that no answer races a
/// move. It writes in a routine the chat that its run made
/// ([`schedule::keep_made_chat`]) here too, for the same reason.
pub(crate) async fn routine_lane(home: &Home) -> Result<(), AppendError> {
    const FIRST_STOP_RETRY: Duration = Duration::from_secs(1);
    const MAX_STOP_RETRY: Duration = Duration::from_secs(60);

    if home.log.checked().await.is_err() {
        return Ok(());
    }
    let mut applied = home.log.subscribe();
    let mut stop_retries =
        BTreeMap::<RecordRef, (TokioInstant, Duration)>::new();
    while !home.stopping() && home.log.halted().is_none() {
        applied.borrow_and_update();
        let mut withheld = home.log.withheld();
        if !withheld.is_empty() {
            withheld.truncate(AppendRequest::MAX_RECORDS);
            let requests = withheld.iter().map(|(re, _)| *re).collect();
            let result = home.answer(Answers::refused_each(withheld)).await;
            settle(home, requests, result).await?;
            continue;
        }
        if home.log.read(|model| home.log.memory_due(model)) {
            home.log.tidy_memory().await?;
            continue;
        }
        if home.bots && bots::sweep(home).await? {
            continue;
        }
        if schedule::keep_made_chat(home).await? {
            continue;
        }
        let (next, next_retry) = home.log.read(|model| {
            let mut retry = None;
            for pending in model
                .pending(&home.id())
                .filter(|pending| pending.chat.is_none())
            {
                let Some(&(at, _)) = stop_retries.get(&pending.re) else {
                    return (Some(pending.clone()), None);
                };
                if retry.is_none_or(|(earliest, _)| at < earliest) {
                    retry = Some((at, pending));
                }
            }
            // Give requests that have yet to be tried a turn before retries.
            match retry {
                Some((at, pending)) if at <= TokioInstant::now() =>
                    (Some(pending.clone()), None),
                Some((at, _)) => (None, Some(at)),
                None => (None, None),
            }
        });
        let Some(pending) = next else {
            let Some(at) = next_retry else { break };
            tokio::select! {
                _ = applied.changed() => (),
                () = tokio::time::sleep_until(at) => (),
                () = home.stopped() => (),
                () = home.log.halts() => (),
            }
            continue;
        };
        let answers = match pending.request {
            Request::Disconnect { connection } =>
                home.connections.disconnect(pending.re, connection).await,
            Request::RunRoutine { routine } =>
                schedule::run_now(home, pending.re, routine).await,
            Request::RemoveConnector { connector } =>
                home.connectors.remove(pending.re, connector).await,
            Request::StopShare { intent } => {
                let Some(answers) = share::stop(home, pending.re, intent).await
                else {
                    // Keep this stop pending and answer the other requests.
                    let delay = stop_retries
                        .get(&pending.re)
                        .map_or(FIRST_STOP_RETRY, |&(_, delay)| {
                            (delay * 2).min(MAX_STOP_RETRY)
                        });
                    let at = TokioInstant::now() + delay;
                    stop_retries.insert(pending.re, (at, delay));
                    continue;
                };
                stop_retries.remove(&pending.re);
                Ok(answers)
            }
            Request::SelectModel { .. } | Request::Unknown =>
                Ok(Answers::refused([pending.re], home.too_old())),
            _ => Ok(home.log.read(|model| {
                schedule::answer(
                    model,
                    &home.log,
                    home.id(),
                    home.bots,
                    &pending,
                )
            })),
        };
        let result = match answers {
            Ok(answers) => home.answer(answers).await,
            Err(error) => Err(error),
        };
        settle(home, vec![pending.re], result).await?;
    }
    Ok(())
}

/// Refuses requests whose records the log rejected for good. The writer
/// applied nothing for a stale or displaced batch. The lane plans again.
async fn settle(
    home: &Home,
    requests: Vec<RecordRef>,
    result: Result<(), AppendError>,
) -> Result<(), AppendError> {
    match result {
        Ok(()) | Err(AppendError::Stale(_) | AppendError::Displaced) => Ok(()),
        // A halted or stopping home answers nothing.
        Err(error @ (AppendError::Halted(_) | AppendError::Stopped)) =>
            Err(error),
        Err(error) => {
            tracing::warn!("Refusing {requests:?}: {error}");
            let refusal = Answers::refused(requests, &error.to_string());
            match home.answer(refusal).await {
                Err(AppendError::Stale(_) | AppendError::Displaced) => Ok(()),
                result => result,
            }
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
    /// Changes of the list of shared folders, if the home keeps one.
    folders: Option<watch::Receiver<Bounds>>,
    rng: SysRng,
}

impl ChatLane {
    /// What a turn that panicked ends with, in place of the panic's
    /// message, which the panic hook logged.
    const PANICKED: &str =
        "An error in lexe.bot itself stopped the agent. Try again.";

    fn new(
        home: Arc<Home>,
        chat: ChatId,
        stops: mpsc::UnboundedReceiver<()>,
    ) -> Self {
        Self {
            applied: home.log.subscribe(),
            folders: home.folders.as_ref().map(|folders| folders.bounds()),
            home,
            chat,
            stops,
            rng: SysRng::new(),
        }
    }

    async fn run(mut self) -> Result<(), AppendError> {
        let ran = self.take_requests().await;
        // However the lane ends, as at a halt mid-turn, it leaves no run
        // shown, nor what the run streamed.
        self.home.hub.set_run(self.chat, RunState::Idle, None);
        ran
    }

    /// Takes the chat's requests until none is pending, or the home stops
    /// or halts.
    async fn take_requests(&mut self) -> Result<(), AppendError> {
        while !self.home.stopping() && self.home.log.halted().is_none() {
            let rules = Rules::of(&self.home);
            let (next, read) = self.home.log.read_moves(|model, moves| {
                let moved = moves.get(&self.chat).copied();
                let next =
                    plan::plan(model, &rules, self.chat, moved, &mut self.rng);
                (next, model.seq())
            });
            // Before the log is checked, a step that writes waits for the
            // check, then the lane plans again.
            let checked = self.home.log.is_checked();
            let requests = next.requests();
            let result = match next {
                Plan::Done => break,
                Plan::Wait { suspended } => match self.approval() {
                    Some(_) if !checked => self.home.log.checked().await,
                    Some(approve) => {
                        let chat = Some(self.chat);
                        self.home.request(chat, approve).await.map(drop)
                    }
                    None => self.wait(suspended).await,
                },
                Plan::Stop(opener) => self.end_stopped(opener, None).await,
                Plan::Answer(_) | Plan::SelectModel(_) if !checked =>
                    self.home.log.checked().await,
                Plan::Answer(answers) => self.home.answer(answers).await,
                Plan::SelectModel(re) => self.choose_model(re).await,
                Plan::Turn(turn) => self.run_turn(*turn, read).await,
            };
            settle(&self.home, requests, result).await?;
        }
        Ok(())
    }

    /// Owns the choice through checked replay before planning more work.
    async fn choose_model(&self, re: RecordRef) -> Result<(), AppendError> {
        let home = &self.home;
        let why = match home.log.model_choice(&home.tap, self.chat, re).await {
            Ok(Some(_)) => {
                home.hub.answered(re, &Outcome::Done);
                return Ok(());
            }
            Err(AppendError::ChoiceRefused(why)) => why,
            Ok(None)
            | Err(AppendError::Stale(_) | AppendError::Displaced)
            | Err(AppendError::Backend(BackendError::NotSent)) =>
                "This model choice is unavailable. Choose a model again.",
            Err(error) => return Err(error),
        };
        if home
            .log
            .read(|model| model.pending(&home.id()).any(|p| p.re == re))
        {
            home.answer(Answers::refused([re], why)).await?;
        }
        Ok(())
    }

    /// The approval the home writes for the chat, if it waits at an offer
    /// of a connection or a connector that the log now shows, or at a
    /// request for a folder that the list now shares.
    fn approval(&self) -> Option<Request> {
        let home = &self.home;
        let home_id = home.id();
        let chat = self.chat;
        let folders = home.folders.as_deref();
        home.log.read(|model| {
            let connector =
                || connectors::tools::offer_approval(model, &home_id, chat);
            let folder = || request::approval(model, chat, folders?);
            let approval = tools::offer_approval(model, &home_id, chat)
                .or_else(connector)
                .or_else(folder)?;
            if home.tap.enforces_tee_only() {
                let rules = Rules::of(home);
                let found = model.chat(&chat)?;
                let chosen = rules.turn_model(model, found.model.as_ref());
                if let Ok(level) = rules.authorize(found, &chosen) {
                    // A refusal leaves the call waiting. Don't keep
                    // writing the same approval while the lock is on.
                    home.tap.check_lock(model, level).ok()?;
                }
            }
            Some(approval)
        })
    }

    /// Waits for the log, or the list of shared folders, to change. A stop
    /// ends the turn that waits for an approval, `suspended`'s, if any, and
    /// is dropped otherwise.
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
            () = helpers::listed(&mut self.folders) => (),
            Some(()) = self.stops.recv() =>
                if let Some(opener) = suspended
                    && self.home.log.stop_pending(self.chat)
                {
                    self.end_stopped(opener, None).await?;
                },
            () = self.home.stopped() => (),
        }
        Ok(())
    }

    /// Runs the chat's open turn to its end: prepares it, hands it the
    /// steers and the approval it takes, and stops it when asked. `read` is
    /// the last seq its plan read.
    ///
    /// The preparation goes to the writer, and the turn starts at once on
    /// what the preparation will leave, which its sink stores nothing
    /// before.
    async fn run_turn(
        &mut self,
        plan: TurnPlan,
        read: u64,
    ) -> Result<(), AppendError> {
        let (home, chat) = (self.home.clone(), self.chat);
        let rules = Rules::of(&home);
        let turn = home
            .log
            .read(|model| plan.turn(model, &rules, chat, &home.prompt));
        let TurnPlan {
            opener,
            mut prepare,
            approval,
            steers,
            ..
        } = plan;
        // In use until it ends, or waits at its gate. The requests its plan
        // read are no longer work.
        let _running = home.in_use.turn(read);
        // Stops sent before the turn began stop it only by their notes.
        while self.stops.try_recv().is_ok() {}
        let asked = home.log.stop_pending(chat);
        let nodes = prepare
            .iter()
            .filter_map(|body| match body {
                Body::Node(node) => Some(node.id),
                _ => None,
            })
            .collect::<Vec<_>>();
        // What prefills used counts in the request of the message they were
        // for, the opener's.
        let message = prepare.iter().find_map(|body| match body {
            Body::Node(node)
                if matches!(node.payload, Payload::User { .. }) =>
                Some(node.id),
            _ => None,
        });
        if let Some(message) = message {
            prepare.extend(home.prefill_usage(chat, message));
        }
        let preparing = home.log.queue(prepare).await?;
        home.hub.set_run(chat, RunState::Thinking, None);

        let (mut ctl, handle) = TurnControl::new();
        let mut handed = Handed::new(handle);
        if let Some((re, approval)) = approval {
            handed.approve(re, approval);
        }
        handed.steer(steers);
        // A move of the chat's head behind the turn stops the turn, as the
        // user's stop does, so that the move goes. A `send` that is word of
        // the user's stop stops it too.
        let stopped =
            home.log.read(|model| plan::stopped_behind(model, &opener));
        if stopped || asked {
            handed.stop();
        }
        let mut sink = ChatSink {
            home: home.clone(),
            chat,
            ties: handed.ties.clone(),
            stopped: handed.stopped.subscribe(),
            in_flight: None,
            streams: HashMap::new(),
            first_token: FirstToken::Unasked,
            preparation: Preparation::Queued(preparing, nodes),
        };
        let route = home.tap.enforces_tee_only().then(|| turn.model.clone());
        let mut refused = BTreeSet::new();
        // A change being answered, polled beside the turn, so that neither
        // waits on the other. A change waits for the check.
        let mut answering = None::<Answering>;
        let mut checked = home.log.is_checked();
        let mut interrupted = false;
        let end = {
            let run =
                home.harness.run(turn, &*home.computer, &mut sink, &mut ctl);
            let run = async {
                match route {
                    Some(model) => privacy::TURN_MODEL.scope(model, run).await,
                    None => run.await,
                }
            };
            let run = AssertUnwindSafe(run).catch_unwind();
            tokio::pin!(run);
            loop {
                tokio::select! {
                    end = &mut run => break end,
                    (requests, result) = helpers::poll(&mut answering) => {
                        answering = None;
                        match result {
                            Ok(()) | Err(AppendError::Stale(_) | AppendError::Displaced) => (),
                            Err(error) => {
                                tracing::warn!("Answering {requests:?}: {error}");
                                refused.extend(requests);
                            }
                        }
                        self.applied.mark_changed();
                    }
                    passed = home.log.checked(), if !checked => {
                        checked = true;
                        match passed {
                            // A change may have waited for the check.
                            Ok(()) => self.applied.mark_changed(),
                            // A halted home's turn stores nothing, so it
                            // ends at once.
                            Err(_) => handed.interrupt(),
                        }
                    }
                    _ = self.applied.changed() => {
                        let (more, stop) = home.log.read(|model| {
                            let steered = &handed.steered;
                            let rng = &mut self.rng;
                            let more = plan::steers(
                                model, chat, &opener, steered, rng,
                            );
                            // A new chat is absent until its preparation
                            // shows, but only a deletion cancels its opener.
                            let open = model
                                .pending(&home.id())
                                .any(|pending| pending.re == opener.re);
                            let deleted = model.chat(&chat).is_none() && !open;
                            let stopped = plan::stopped_behind(model, &opener);
                            (more, deleted || stopped)
                        });
                        // A deleted chat's turn writes nothing more, and a
                        // turn with a move of the head, or word of a stop,
                        // behind it stops.
                        if stop {
                            handed.stop();
                        }
                        handed.steer(more);

                        // A turn doesn't hold up a rename, or a change of
                        // the model or the effort. One the log refuses
                        // waits for the turn to end, to be refused then.
                        let change = home.log.read(|model| {
                            plan::change(model, &rules, chat).filter(|change| {
                                !change.requests().any(|re| refused.contains(&re))
                            })
                        });
                        let free = checked && answering.is_none();
                        if let Some(change) = change.filter(|_| free) {
                            let requests = change.requests().collect::<Vec<_>>();
                            let home = home.clone();
                            answering = Some(Box::pin(async move {
                                (requests, home.answer(change).await)
                            }));
                        }
                    }
                    Some(()) = self.stops.recv() =>
                        if home.log.stop_pending(chat) {
                            handed.stop();
                        },
                    () = home.stopped(), if !interrupted => {
                        interrupted = true;
                        handed.interrupt();
                    }
                }
            }
        };
        // Ahead of the cleanup below, whose own panic lands in the lane's
        // catch, which checks again.
        if end.is_err() {
            home.end_if_poisoned();
        }
        // A stopping home leaves the turn open in the log, unanswered, as if
        // killed, for its next start to go on with.
        if home.stopping() {
            return Ok(());
        }
        if *handed.stopped.borrow() {
            drop(answering);
            return self.end_stopped(opener.re, Some(&mut sink)).await;
        }
        // A turn whose preparation the log refused ends with the refusal.
        // Its run goes idle first, so that watchers drop what it streamed.
        sink.prepare().await;
        if let Preparation::Refused(error) = sink.preparation {
            home.hub.set_run(chat, RunState::Idle, None);
            return Err(error);
        }
        // A change still being answered may be on its way to the log, ahead
        // of the turn's ack.
        if let Some(answering) = answering {
            let (requests, result) = answering.await;
            if let Err(error) = result
                && !matches!(
                    error,
                    AppendError::Stale(_) | AppendError::Displaced
                )
            {
                tracing::warn!("Answering {requests:?}: {error}");
            }
        }

        let Ok(end) = end else {
            let message = Self::PANICKED.to_owned();
            return self.end_turn(Outcome::Failed { message }, false).await;
        };
        let cut = matches!(
            end,
            Ok(TurnEnd::Cut) | Err(HarnessError::Unanswered { cut: true })
        );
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
            Ok(TurnEnd::Done | TurnEnd::Cut) => Outcome::Done,
            Ok(TurnEnd::Stopped) => Outcome::Stopped,
            Err(HarnessError::NoCredit) => Outcome::NoCredit,
            Err(error @ HarnessError::Steps(steps)) => {
                tracing::info!("A turn of chat {chat} ended: {error}");
                let steps = u32::try_from(steps).unwrap_or(u32::MAX);
                Outcome::Steps { steps }
            }
            Err(error) => {
                if home.tap.enforces_tee_only()
                    && let Some(outcome) = privacy::refusal(&error)
                {
                    outcome
                } else {
                    tracing::warn!("A turn of chat {chat} failed: {error:?}");
                    let message = error.to_string();
                    Outcome::Failed { message }
                }
            }
        };
        let done = outcome == Outcome::Done;
        self.end_turn(outcome, cut).await?;
        if done {
            title::retitle(&home, chat, &opener);
        }
        Ok(())
    }

    /// Ends the chat's open turn with `outcome`, answering every request
    /// that joined it. `cut` if it stopped at the model's token limit.
    async fn end_turn(
        &self,
        outcome: Outcome,
        cut: bool,
    ) -> Result<(), AppendError> {
        self.home.answer(self.acks(&outcome, cut)).await?;
        let error = match outcome {
            Outcome::Failed { message } => Some(message),
            Outcome::NoCredit => Some(HarnessError::NoCredit.to_string()),
            Outcome::Steps { steps } =>
                Some(HarnessError::Steps(steps as usize).to_string()),
            _ => None,
        };
        self.home.hub.set_run(self.chat, RunState::Idle, error);
        Ok(())
    }

    /// Clears the live run, then confirms the stop once the log has its
    /// answers.
    async fn end_stopped(
        &self,
        opener: RecordRef,
        sink: Option<&mut ChatSink>,
    ) -> Result<(), AppendError> {
        self.home.hub.set_run(self.chat, RunState::Idle, None);
        if let Some(sink) = sink {
            sink.prepare().await;
            if let Some((item, joins, append)) = sink.in_flight.take() {
                // A user node already on its way can still join this turn.
                if joins {
                    if append.await.is_ok() {
                        self.home.hub.finish(self.chat, item);
                    }
                } else {
                    drop(append);
                    tokio::spawn(helpers::announce(
                        self.home.clone(),
                        self.chat,
                        item,
                    ));
                }
            }
        }
        let log = &self.home.log;
        let requests = log.read(|model| {
            let still_open = model.open_turn(&self.chat).next();
            if still_open.is_some_and(|turn| turn.re == opener) {
                plan::joined(model, &self.chat, &Outcome::Stopped)
            } else {
                Vec::new()
            }
        });
        for re in log.append_stopped(&requests).await? {
            self.home.hub.answered(re, &Outcome::Stopped);
        }
        Ok(())
    }

    /// The acks that end the chat's open turn with `outcome`, answering
    /// every request that joined it. Each says whether the turn was `cut`.
    fn acks(&self, outcome: &Outcome, cut: bool) -> Answers {
        let joined = self
            .home
            .log
            .read(|model| plan::joined(model, &self.chat, outcome));
        let bodies = joined
            .iter()
            .map(|re| Body::Ack {
                re: *re,
                outcome: outcome.clone(),
                cut,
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
    /// The node a stop cut the wait for, whether it joins a send, and its
    /// append.
    in_flight: Option<(NodeId, bool, Append)>,
    /// Each field of each item streaming, scrubbed as it goes.
    streams: HashMap<(NodeId, DeltaField), Streamed>,
    first_token: FirstToken,
    preparation: Preparation,
}

/// What became of a turn's preparation.
enum Preparation {
    /// On its way to the log, with the nodes it writes.
    Queued(Append, Vec<NodeId>),
    Taken,
    Refused(AppendError),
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

#[async_trait]
impl TurnSink for ChatSink {
    /// Until the log is checked and has the turn's preparation, only the
    /// turn's first ask for a response goes out, built from the log as
    /// read. Every ask waits for the vault's tokens, so that the scrub
    /// knows them.
    async fn asking(&mut self, ask: Ask) -> Result<(), SinkError> {
        let first = ask == Ask::Response
            && matches!(self.first_token, FirstToken::Unasked);
        if !first {
            self.ready().await?;
        }
        self.home.connections.tokens_learned().await;
        if first {
            let chat = self.chat;
            tracing::info!("Asked the model for chat {chat}");
            self.first_token = FirstToken::Asked(Instant::now());
            self.home.clock.reached(Step::Asked(chat));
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
            self.home.clock.reached(Step::FirstToken(chat));
        }
        let secrets = &self.home.secrets;
        // A call's name comes whole, so none of it is held back.
        let text = match field {
            DeltaField::ToolName => secrets.scrub(text).into_owned(),
            _ => self
                .streams
                .entry((item, field))
                .or_default()
                .push(secrets, text),
        };
        if !text.is_empty() {
            self.home.hub.delta(self.chat, item, field, &text);
        }
    }

    async fn finish(
        &mut self,
        item: NodeId,
        mut payload: Payload,
        harness: Option<String>,
    ) -> Result<u64, SinkError> {
        // A stopping home stores no more of a turn, as if killed, so that
        // its next start goes on with it.
        if self.home.stopping() {
            return Err(SinkError("The home is stopping".to_owned()));
        }
        // Nothing of the turn is stored until the log is checked and has
        // the turn's preparation, whose head is the node's parent. A stop
        // before the check leaves the item unstored.
        self.ready().await?;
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
        // A steered message takes what prefills used, as an opener does.
        let mut prefilled = Vec::new();
        match (tie, &mut payload) {
            (Some(Tie::Steer(send)), Payload::User { from, .. }) => {
                *from = Some(send);
                prefilled = self.home.prefill_usage(self.chat, item);
            }
            (Some(Tie::Approval(approve)), Payload::Approval { .. }) =>
                re = Some(approve),
            _ => (),
        }
        let runs_a_tool = helpers::runs_a_tool(&payload);
        let joins = matches!(&payload, Payload::User { from: Some(_), .. });
        let run = self.run_after(&payload);
        let parent = self
            .home
            .log
            .read(|model| model.chat(&self.chat).and_then(|chat| chat.head));
        let at = time::now_ms();
        let node = Node {
            id: item,
            chat: self.chat,
            parent,
            at,
            re,
            payload,
            harness,
        };
        let mut bodies = vec![Body::Node(node)];
        bodies.extend(prefilled);
        // A stop cuts short the wait for a node the log is slow to take,
        // whose append goes on. The nodes a harness finishes after the stop
        // are stored as usual.
        let stored = if *self.stopped.borrow() {
            self.home.log.append(bodies).await
        } else {
            let mut stopped = self.stopped.clone();
            let mut append = tokio::select! {
                queued = self.home.log.queue(bodies) =>
                    queued.map_err(helpers::unstored)?,
                _ = stopped.wait_for(|stopped| *stopped) =>
                    return Err(SinkError("The turn was stopped".to_owned())),
            };
            tokio::select! {
                stored = &mut append => stored,
                _ = stopped.wait_for(|stopped| *stopped) => {
                    self.in_flight = Some((item, joins, append));
                    return Err(SinkError("The turn was stopped".to_owned()));
                }
            }
        };
        stored.map_err(helpers::unstored)?;
        self.home.hub.finish(self.chat, item);
        if let Some(run) = run {
            self.home.hub.set_run(self.chat, run, None);
        }
        // A tool runs once the home read as far as each device's mark, and
        // at a cloud home once the mark on its computer has its call, as a
        // machine home's runs once its replica has it.
        if runs_a_tool {
            let vouched = self.home.log.vouched();
            helpers::unless_stopped(&self.stopped, vouched).await?;
            self.home.write_mark(Marks::AT_TOOL).await;
        }
        Ok(at)
    }

    /// Hands it to the log naming the chat's head, a node of the turn's
    /// request, unless that is the parent chat's, as in a fork. A stopping
    /// home logs none, as it stores no more of the turn.
    async fn used(&mut self, called: &ModelId, usage: Usage) {
        if self.home.stopping() {
            return;
        }
        let (home, chat) = (&self.home, self.chat);
        let record = home.log.read(|model| {
            let head = model.chat(&chat)?.head?;
            home.usage_record(model, chat, head, called.clone(), usage)
        });
        if let Some(record) = record {
            home.hand_usage(record);
        }
    }

    /// Nothing of the turn acts until the log is checked and has the
    /// turn's preparation, so neither do its attachments.
    async fn attach(
        &mut self,
        attachments: &[BlobRef],
    ) -> Result<(), AttachError> {
        self.ready().await?;
        uploads::place(&self.home, attachments)
            .await
            .map_err(AttachError::Unplaced)
    }
}

impl ChatSink {
    /// Waits until the log is checked and has taken the turn's
    /// preparation. Fails as [`Self::checked`] does, or if the log refuses
    /// the preparation.
    async fn ready(&mut self) -> Result<(), SinkError> {
        self.checked().await?;
        self.prepare().await;
        match &self.preparation {
            Preparation::Refused(error) => Err(helpers::unstored(error)),
            _ => Ok(()),
        }
    }

    /// Waits until the log is checked. Fails if the home halts or stops, or
    /// the user stops the turn, first.
    async fn checked(&mut self) -> Result<(), SinkError> {
        helpers::unless_stopped(&self.stopped, self.home.log.checked()).await
    }

    /// Waits for the log to take the turn's preparation or refuse it, if
    /// it hasn't yet, and tells the watchers of the nodes it took.
    async fn prepare(&mut self) {
        let Preparation::Queued(append, nodes) = &mut self.preparation else {
            return;
        };
        let stored = append.await;
        let nodes = mem::take(nodes);
        self.preparation = match stored {
            Ok(_) => {
                for node in nodes {
                    self.home.hub.finish(self.chat, node);
                }
                Preparation::Taken
            }
            Err(error) => Preparation::Refused(error),
        };
    }

    /// The run's state once `payload` is stored, if it changes.
    fn run_after(&self, payload: &Payload) -> Option<RunState> {
        if matches!(payload, Payload::ToolResult { .. }) {
            return Some(RunState::Thinking);
        }
        if !helpers::runs_a_tool(payload) {
            return None;
        }
        // Without a computer, a tool runs as on one that is ready.
        let ready = !self.home.place.has_computer()
            || self.home.computer.state() == ComputerState::Ready;
        Some(match ready {
            true => RunState::Tool,
            false => RunState::Waking,
        })
    }
}

mod helpers {
    use super::*;

    /// Waits for a change of the list of shared folders that `folders`
    /// watches, for good if there is none.
    pub(super) async fn listed(folders: &mut Option<watch::Receiver<Bounds>>) {
        let Some(bounds) = folders else {
            return future::pending().await;
        };
        if bounds.changed().await.is_err() {
            future::pending().await
        }
    }

    /// Fails each request pending in `key`'s lane, which panicked, so that
    /// none waits for good or panics the next lane too: a turn with
    /// [`ChatLane::PANICKED`], any other request with [`files::PANICKED`].
    /// A chat's run goes idle, saying so.
    pub(super) async fn abandon(
        home: &Home,
        key: LaneKey,
    ) -> Result<(), AppendError> {
        let mut held = home.log.read(|model| {
            model
                .pending(&home.id())
                .filter(|pending| pending.chat == key)
                .map(|pending| {
                    let why = match pending.request.is_turn() {
                        true => ChatLane::PANICKED,
                        false => files::PANICKED,
                    };
                    (pending.re, why)
                })
                .collect::<Vec<_>>()
        });
        if let Some(chat) = key {
            let why = ChatLane::PANICKED.to_owned();
            home.hub.set_run(chat, RunState::Idle, Some(why));
        }
        loop {
            home.log.checked().await?;
            let answers = Answers::refused_each(held.iter().copied());
            let result = home.answer(answers).await;
            let displaced = match result {
                Err(AppendError::Displaced) => true,
                Err(AppendError::Stale(_)) => false,
                _ => return result,
            };
            if home.stopping() {
                return Err(AppendError::Stopped);
            }

            // An earlier answer or a deletion can invalidate the batch.
            // Fail the remaining requests before dispatch can run the
            // turn again. Leave new arrivals alone.
            let before = held.len();
            home.log.read(|model| {
                let pending = model
                    .pending(&home.id())
                    .filter(|p| p.chat == key)
                    .map(|p| p.re)
                    .collect::<BTreeSet<_>>();
                held.retain(|(re, _)| pending.contains(re));
            });
            if held.len() == before && !displaced {
                return result;
            }
            if held.is_empty() {
                return Ok(());
            }
        }
    }

    /// Why the sink stores nothing: `error`, in the harness's terms.
    pub(super) fn unstored(error: impl ToString) -> SinkError {
        SinkError(error.to_string())
    }

    /// Waits for `wait`, failing as it does, or if the user stops the turn
    /// first, as `stopped` says.
    pub(super) async fn unless_stopped(
        stopped: &watch::Receiver<bool>,
        wait: impl Future<Output = Result<(), AppendError>>,
    ) -> Result<(), SinkError> {
        let mut stopped = stopped.clone();
        tokio::select! {
            biased;
            waited = wait => waited.map_err(unstored),
            _ = stopped.wait_for(|stopped| *stopped) =>
                Err(SinkError("The turn was stopped".to_owned())),
        }
    }

    /// Whether the harness runs a tool once `payload` is stored.
    pub(super) fn runs_a_tool(payload: &Payload) -> bool {
        match payload {
            Payload::ToolCall { gate, .. } => gate.is_none(),
            Payload::Approval { allow, .. } => *allow,
            _ => false,
        }
    }

    /// Announces a stopped turn's late item when the log shows it.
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
