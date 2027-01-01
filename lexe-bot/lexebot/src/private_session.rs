//! One device's private transfers, turns and approval receipts.

use std::{
    collections::{HashMap, HashSet},
    future,
    sync::Arc,
    time::Duration,
};

use async_trait::async_trait;
use lexe_bot_agent::harness::{
    Approval, SinkError, TurnControl, TurnEnd, TurnHandle,
};
use lexe_bot_core::{
    ids::{BlobHash, ChatId, NodeId},
    log::{MAX_ATTACHMENTS, Node, Payload},
    session::{
        DeltaField, IncognitoEvent, IncognitoOutcome, IncognitoPath,
        IncognitoRefusal, IncognitoRequest, IncognitoRun,
        MAX_INCOGNITO_MESSAGE_LEN, MAX_INCOGNITO_PATH_LEN,
    },
};
use lexe_crypto::{ed25519, rng::SysRng};
use lexe_sha256::sha256;
use tokio::{sync::mpsc, task::JoinHandle, time::Instant};

use crate::{
    home::Home, hub::ClientId, incognito::Output, plan, title::Opening,
};

/// All private state drops with the owning session.
pub(super) struct PrivateSession {
    client: ClientId,
    transfer: Option<Transfer>,
    running: HashMap<ChatId, Running>,
    /// First turns that are done, whose tasks may still offer a title.
    titling: HashMap<ChatId, Running>,
    receipts: HashMap<ChatId, Receipt>,
    tx: mpsc::Sender<Queued>,
    rx: mpsc::Receiver<Queued>,
}

struct Transfer {
    id: NodeId,
    data: Vec<u8>,
    encoded_len: usize,
    complete: bool,
    expires: Instant,
}

struct Running {
    turn: NodeId,
    task: JoinHandle<()>,
    stop: Option<TurnHandle>,
}

struct Receipt {
    id: NodeId,
    call: NodeId,
    turn: NodeId,
    path: sha256::Hash,
    expires: Instant,
}

enum Queued {
    Output(IncognitoEvent),
    Finished {
        chat: ChatId,
        turn: NodeId,
        result: Result<TurnEnd, IncognitoRefusal>,
        path: sha256::Hash,
        /// Whether the turn's task goes on to make a title.
        titling: bool,
    },
}

struct Delivery {
    chat: ChatId,
    turn: NodeId,
    path: PathHash,
    opening: Option<Opening>,
    tx: mpsc::Sender<Queued>,
}

struct PathHash(sha256::Context);

struct Decision {
    allow: bool,
    call: NodeId,
    receipt: NodeId,
    sig: Option<ed25519::Signature>,
}

impl PrivateSession {
    const QUEUE: usize = 16;
    const MAX_RUNS: usize = 4;
    const MAX_RECEIPTS: usize = 16;
    const TRANSFER_IDLE: Duration = Duration::from_secs(30);
    const APPROVAL_TIME: Duration = Duration::from_secs(15 * 60);

    pub(super) fn new(client: ClientId) -> Self {
        let (tx, rx) = mpsc::channel(Self::QUEUE);
        Self {
            client,
            transfer: None,
            running: HashMap::new(),
            titling: HashMap::new(),
            receipts: HashMap::new(),
            tx,
            rx,
        }
    }

    pub(super) fn take(
        &mut self,
        home: &Arc<Home>,
        request: IncognitoRequest,
        encoded_len: usize,
    ) -> Option<IncognitoEvent> {
        let enabled = home.incognito.is_some();
        let failure = if encoded_len > MAX_INCOGNITO_MESSAGE_LEN {
            Err(IncognitoRefusal::TooLarge)
        } else if !enabled {
            Err(IncognitoRefusal::Unsupported)
        } else {
            Ok(())
        };

        match request {
            IncognitoRequest::Path {
                transfer,
                offset,
                data,
                last,
            } => {
                let taken = failure.and_then(|()| {
                    self.stage(transfer, offset, data, last, encoded_len)
                });
                Some(match taken {
                    Ok(taken) => IncognitoEvent::PathTaken { transfer, taken },
                    Err(why) => {
                        self.transfer = None;
                        IncognitoEvent::PathRefused { transfer, why }
                    }
                })
            }
            IncognitoRequest::Run { transfer, run } =>
                self.request_run(home, transfer, run, None, failure),
            IncognitoRequest::Approve {
                transfer,
                run,
                call,
                receipt,
                allow,
                sig,
            } => self.request_run(
                home,
                transfer,
                run,
                Some(Decision {
                    allow,
                    call,
                    receipt,
                    sig,
                }),
                failure,
            ),
            IncognitoRequest::Stop { chat, turn } => {
                if let Err(why) = failure {
                    return Some(IncognitoEvent::Refused { chat, turn, why });
                }
                self.stop(chat, turn)
            }
            IncognitoRequest::Unknown => None,
        }
    }

    pub(super) async fn next(&mut self) -> IncognitoEvent {
        loop {
            let expires = self
                .receipts
                .values()
                .map(|receipt| receipt.expires)
                .chain(self.transfer.iter().map(|transfer| transfer.expires))
                .min();
            let queued = tokio::select! {
                queued = self.rx.recv() => queued.expect("The session owns a sender"),
                () = async {
                    match expires {
                        Some(expires) => tokio::time::sleep_until(expires).await,
                        None => future::pending().await,
                    }
                } => {
                    let now = Instant::now();
                    self.receipts.retain(|_, receipt| receipt.expires > now);
                    if self.transfer.as_ref().is_some_and(|transfer| transfer.expires <= now) {
                        self.transfer = None;
                    }
                    continue;
                }
            };
            return match queued {
                Queued::Output(event) => event,
                Queued::Finished {
                    chat,
                    turn,
                    result,
                    path,
                    titling,
                } => {
                    let run = self.running.remove(&chat);
                    let stopped =
                        run.as_ref().is_some_and(|run| run.stop.is_none());
                    self.titling.retain(|_, run| !run.task.is_finished());
                    if titling && !stopped {
                        self.titling.extend(run.map(|run| (chat, run)));
                    }
                    let outcome =
                        self.finished(chat, turn, result, path, stopped);
                    IncognitoEvent::Finished {
                        chat,
                        turn,
                        outcome,
                    }
                }
            };
        }
    }

    fn stage(
        &mut self,
        id: NodeId,
        offset: usize,
        data: Vec<u8>,
        last: bool,
        encoded_len: usize,
    ) -> Result<usize, IncognitoRefusal> {
        let expires = Instant::now() + Self::TRANSFER_IDLE;
        if offset == 0 {
            if self.transfer.as_ref().is_some_and(|transfer| {
                transfer.id == id && transfer.expires > Instant::now()
            }) {
                return Err(IncognitoRefusal::Path);
            }
            self.transfer = Some(Transfer {
                id,
                data: Vec::new(),
                encoded_len: 0,
                complete: false,
                expires,
            });
        }
        let transfer = self
            .transfer
            .as_mut()
            .filter(|transfer| {
                transfer.id == id
                    && transfer.data.len() == offset
                    && !transfer.complete
                    && transfer.expires > Instant::now()
                    && !data.is_empty()
            })
            .ok_or(IncognitoRefusal::Path)?;
        transfer.encoded_len += encoded_len;
        if transfer.encoded_len > MAX_INCOGNITO_PATH_LEN {
            return Err(IncognitoRefusal::TooLarge);
        }
        transfer.data.extend_from_slice(&data);
        transfer.complete = last;
        transfer.expires = expires;
        Ok(transfer.data.len())
    }

    fn request_run(
        &mut self,
        home: &Arc<Home>,
        transfer: NodeId,
        run: IncognitoRun,
        decision: Option<Decision>,
        allowed: Result<(), IncognitoRefusal>,
    ) -> Option<IncognitoEvent> {
        let (chat, turn) = (run.chat, run.turn);
        let transfer = self.transfer.take().filter(|path| {
            path.id == transfer
                && path.complete
                && path.expires > Instant::now()
        });
        let result = allowed.and_then(|()| {
            let transfer = transfer.ok_or(IncognitoRefusal::Path)?;
            self.start(home, run, transfer, decision)
        });
        result
            .err()
            .map(|why| IncognitoEvent::Refused { chat, turn, why })
    }

    fn start(
        &mut self,
        home: &Arc<Home>,
        run: IncognitoRun,
        transfer: Transfer,
        decision: Option<Decision>,
    ) -> Result<(), IncognitoRefusal> {
        let private = home
            .incognito
            .as_ref()
            .ok_or(IncognitoRefusal::Unsupported)?;
        let IncognitoRun { chat, turn, .. } = run;
        if self.running.contains_key(&chat)
            || self.running.len() == Self::MAX_RUNS
        {
            return Err(IncognitoRefusal::Busy);
        }
        if decision.is_none()
            && self.receipts.get(&chat).is_some_and(|receipt| {
                receipt.turn == turn && receipt.expires > Instant::now()
            })
        {
            return Err(IncognitoRefusal::Approval);
        }

        let path = serde_json::from_slice::<IncognitoPath>(&transfer.data)
            .map_err(|_| IncognitoRefusal::Path)?;
        drop(transfer);
        let call = decision.as_ref().map(|decision| decision.call);
        let hash = Self::check_path(&run, &path, call)?;
        let root = path.nodes.first().expect("A checked path").id;
        let permit = private
            .reserve(self.client, chat, root)
            .ok_or(IncognitoRefusal::Busy)?;

        let (mut control, handle) = TurnControl::new();
        if let Some(decision) = decision {
            let receipt = self
                .receipts
                .get(&chat)
                .filter(|receipt| receipt.id == decision.receipt)
                .ok_or(IncognitoRefusal::Approval)?;
            if receipt.turn != turn
                || receipt.call != decision.call
                || receipt.expires <= Instant::now()
                || receipt.path != hash.digest()
            {
                return Err(IncognitoRefusal::Approval);
            }
            // A refusal keeps the receipt, for another answer.
            let head = path.nodes.last().expect("A checked path");
            let account_pk = &home.config.account_pk;
            plan::check_approval(
                head,
                decision.allow,
                decision.sig,
                account_pk,
            )
            .map_err(|_| IncognitoRefusal::Approval)?;
            self.receipts.remove(&chat);
            assert!(handle.approve(Approval {
                node: NodeId::from_rng(&mut SysRng::new()),
                call: decision.call,
                allow: decision.allow,
                sig: decision.sig,
            }));
        } else {
            // A fresh user node abandons the old turn and its pending call.
            self.receipts.remove(&chat);
        }

        let home = home.clone();
        let (cache, privacy) = (run.cache, run.privacy);
        let mut output = Delivery {
            chat,
            turn,
            path: hash,
            opening: Opening::of(&path.nodes),
            tx: self.tx.clone(),
        };
        let task = tokio::spawn(async move {
            let private = home.incognito.as_ref().expect("Private runner");
            let result = {
                let permit = permit;
                let _busy = home.in_use.private_turn();
                private
                    .run(&permit, run, path, &mut control, &mut output)
                    .await
            };
            let Delivery {
                path, opening, tx, ..
            } = output;
            let opening = opening.filter(|_| result == Ok(TurnEnd::Done));
            let finished = tx.send(Queued::Finished {
                chat,
                turn,
                result,
                path: path.digest(),
                titling: opening.is_some(),
            });
            // The title's bound runs from the turn's end, even while the
            // device is slow to take it.
            let title = async { private.title(opening?, cache, privacy).await };
            let (_, title) = tokio::join!(finished, title);
            if let Some(title) = title {
                let event = IncognitoEvent::Title { chat, turn, title };
                let _ = tx.send(Queued::Output(event)).await;
            }
        });
        self.running.insert(
            chat,
            Running {
                turn,
                task,
                stop: Some(handle),
            },
        );
        Ok(())
    }

    fn check_path(
        run: &IncognitoRun,
        input: &IncognitoPath,
        call: Option<NodeId>,
    ) -> Result<PathHash, IncognitoRefusal> {
        let IncognitoPath { nodes, images } = input;
        let Some(first) = nodes.first() else {
            return Err(IncognitoRefusal::Path);
        };
        if !matches!(first.payload, Payload::User { .. }) {
            return Err(IncognitoRefusal::Path);
        }
        let mut attached = HashMap::<NodeId, usize>::new();
        for image in images {
            let count = attached.entry(image.node).or_default();
            *count += 1;
            if *count > MAX_ATTACHMENTS {
                return Err(IncognitoRefusal::Attachment);
            }
        }

        let mut seen = HashSet::new();
        let mut parent = None;
        let mut user = None;
        let mut path = PathHash::new(run);
        if !images.is_empty() {
            path.append(images);
        }
        for node in nodes {
            if node.chat != run.chat
                || node.parent != parent
                || node.re.is_some()
                || !seen.insert(node.id)
            {
                return Err(IncognitoRefusal::Path);
            }
            match &node.payload {
                Payload::User {
                    attachments,
                    from: None,
                    tz,
                    ..
                } => {
                    if !attachments.is_empty() {
                        return Err(IncognitoRefusal::Attachment);
                    }
                    if plan::zone(tz.as_deref()) != *tz
                        || node.harness.is_some()
                    {
                        return Err(IncognitoRefusal::Path);
                    }
                    user = Some((node.id, tz));
                    attached.remove(&node.id);
                }
                Payload::Approval {
                    call, sig: None, ..
                } if Some(*call) == parent => (),
                Payload::Assistant { .. }
                | Payload::ToolCall { .. }
                | Payload::ToolResult { .. }
                | Payload::Summary { .. }
                | Payload::Effect { .. } => (),
                Payload::User { .. }
                | Payload::Approval { .. }
                | Payload::Unknown => return Err(IncognitoRefusal::Path),
            }
            parent = Some(node.id);
            path.node(node);
        }

        if !attached.is_empty() || user != Some((run.turn, &run.tz)) {
            return Err(IncognitoRefusal::Path);
        }
        let head = nodes.last().expect("Nonempty path");
        match call {
            Some(call)
                if head.id == call
                    && matches!(
                        head.payload,
                        Payload::ToolCall { gate: Some(_), .. }
                    ) =>
                Ok(path),
            Some(_) => Err(IncognitoRefusal::Approval),
            None if head.id == run.turn => Ok(path),
            None => Err(IncognitoRefusal::Path),
        }
    }

    fn stop(&mut self, chat: ChatId, turn: NodeId) -> Option<IncognitoEvent> {
        self.titling.remove(&chat);
        if let Some(active) =
            self.running.get_mut(&chat).filter(|run| run.turn == turn)
        {
            if let Some(handle) = active.stop.take() {
                let _ = handle.stop();
            }
        } else if self
            .receipts
            .get(&chat)
            .is_some_and(|receipt| receipt.turn == turn)
        {
            self.receipts.remove(&chat);
            return Some(IncognitoEvent::Finished {
                chat,
                turn,
                outcome: IncognitoOutcome::Stopped,
            });
        }
        None
    }

    fn finished(
        &mut self,
        chat: ChatId,
        turn: NodeId,
        result: Result<TurnEnd, IncognitoRefusal>,
        path: sha256::Hash,
        stopped: bool,
    ) -> IncognitoOutcome {
        match result {
            Ok(TurnEnd::Done) => IncognitoOutcome::Done,
            Ok(TurnEnd::Cut) => IncognitoOutcome::Cut,
            Ok(TurnEnd::Stopped) => IncognitoOutcome::Stopped,
            Ok(TurnEnd::Approval { .. }) if stopped =>
                IncognitoOutcome::Stopped,
            Ok(TurnEnd::Approval { call }) => {
                let now = Instant::now();
                self.receipts.retain(|_, receipt| receipt.expires > now);
                if self.receipts.len() == Self::MAX_RECEIPTS {
                    return IncognitoOutcome::Failed {
                        why: IncognitoRefusal::Busy,
                    };
                }
                let id = NodeId::from_rng(&mut SysRng::new());
                self.receipts.insert(
                    chat,
                    Receipt {
                        id,
                        call,
                        turn,
                        path,
                        expires: now + Self::APPROVAL_TIME,
                    },
                );
                IncognitoOutcome::Approval { call, receipt: id }
            }
            Err(why) => IncognitoOutcome::Failed { why },
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[async_trait]
impl Output for Delivery {
    fn delta(&mut self, item: NodeId, field: DeltaField, text: String) {
        let event = IncognitoEvent::Delta {
            chat: self.chat,
            turn: self.turn,
            item,
            field,
            text,
        };
        let _ = self.tx.try_send(Queued::Output(event));
    }

    async fn node(&mut self, node: Node) -> Result<(), SinkError> {
        self.path.node(&node);
        if let Some(opening) = &mut self.opening {
            opening.push(&node);
        }
        let event = IncognitoEvent::Node {
            chat: self.chat,
            turn: self.turn,
            node,
        };
        self.send(event).await
    }

    async fn picture(
        &mut self,
        hash: BlobHash,
        data: Vec<u8>,
    ) -> Result<(), SinkError> {
        let event = IncognitoEvent::Picture {
            chat: self.chat,
            turn: self.turn,
            hash,
            data,
        };
        self.send(event).await
    }
}

impl Delivery {
    async fn send(&self, event: IncognitoEvent) -> Result<(), SinkError> {
        self.tx
            .send(Queued::Output(event))
            .await
            .map_err(|_| SinkError("The incognito session ended.".to_owned()))
    }
}

impl PathHash {
    fn new(run: &IncognitoRun) -> Self {
        let mut hash = Self(sha256::Context::new());
        hash.append(run);
        hash
    }

    fn node(&mut self, node: &Node) {
        self.append(node);
    }

    fn append(&mut self, value: &impl serde::Serialize) {
        serde_json::to_writer(&mut self.0, value)
            .expect("Private values serialize");
        // JSON strings escape newlines, so each line binds one value.
        self.0.update(b"\n");
    }

    fn digest(&self) -> sha256::Hash {
        self.0.clone().finish()
    }
}
