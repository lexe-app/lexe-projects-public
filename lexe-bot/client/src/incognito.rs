//! The owner of this client's incognito chats, which are never saved.
//!
//! [`Incognito`] holds all there is of each chat: its nodes and images, its
//! draft, its picks, what the person confirmed, and its turn. It lives in the
//! account's state and goes with it, as the account locks or signs out or the
//! client closes. Nothing here reaches the log's replica, the outbox, a store
//! of the platform's or a tape.
//!
//! What a chat sends waits in the owner too, for its home's open session to
//! take. A session that ends clears what it didn't take, so nothing private
//! goes to the next one by itself.
//!
//! A run that calls the browser gets a private one from its home, which
//! closes as the run ends. The owner holds no picture, address or title of
//! the browser's: a live view has them, and closes with the run.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt::Display,
    mem,
    sync::Arc,
};

use lexe_bot_core::{
    enclave::PrivacyLevel,
    ids::{BlobHash, ChatId, Effort, HomeId, ModelId, NodeId, WriterId},
    log::{Node, Part, Payload, PrivacyRevision},
    session::{
        IncognitoCache, IncognitoImage, IncognitoPath, IncognitoRefusal,
        IncognitoRequest, IncognitoRun, MAX_INCOGNITO_MESSAGE_LEN,
        MAX_INCOGNITO_PATH_LEN, ToHome,
    },
};
use lexe_crypto::{
    ed25519,
    rng::{RngExt, SysRng},
};

use crate::{
    live_view::{LiveView, Watcher},
    view::{AttachmentView, RunView},
};

/// What a turn says that ended with its home's last word of it unheard.
pub(crate) const INTERRUPTED: &str = "Turn interrupted. An action the agent \
    started may have finished.";

/// What the model reads of a call that may have run.
const CALL_INTERRUPTED: &str = "Interrupted: it may have run in part, and \
    isn't run again.";
/// What the model reads of a call that nobody approved.
const CALL_NOT_APPROVED: &str = "Not run: it was never approved.";

/// This client's incognito chats. See the [module docs](self).
#[derive(Default)]
pub(crate) struct Incognito {
    /// The homes that offer incognito chats, by their open session's status.
    homes: BTreeSet<HomeId>,
    chats: BTreeMap<ChatId, IncognitoChat>,
    outgoing: VecDeque<Outgoing>,
    /// How many turns were queued, which orders them.
    queued: u64,
}

/// A request that `home`'s open session has yet to take.
struct Outgoing {
    home: HomeId,
    chat: ChatId,
    request: IncognitoRequest,
}

/// An incognito chat.
pub(crate) struct IncognitoChat {
    pub id: ChatId,
    pub home: HomeId,
    /// The title its home gave it, once its first turn was done.
    pub title: Option<String>,
    /// The last thing that happened in it, in unix milliseconds.
    pub updated_at: u64,
    /// Its one path, each node the parent of the next.
    pub nodes: Vec<Node>,
    /// The images of its user nodes.
    images: BTreeMap<NodeId, Vec<Image>>,
    /// The pictures that its home sent ahead of the tool results that name
    /// them.
    pub pictures: BTreeMap<BlobHash, Arc<Vec<u8>>>,
    pub draft: Draft,
    /// The model picked; `None` follows the settings.
    pub model: Option<ModelId>,
    /// The effort picked, where an inner `None` is the model's default;
    /// `None` follows the settings.
    pub effort: Option<Option<Effort>>,
    /// The route outside a TEE that the person last confirmed.
    pub confirmed: Option<Route>,
    /// The least private level a turn of it was sent at.
    pub level: Option<PrivacyLevel>,
    /// Random, so that no provider cache ties it to the account.
    pub cache: IncognitoCache,
    turn: Turn,
}

/// The message being written.
#[derive(Default)]
pub(crate) struct Draft {
    pub text: String,
    pub images: Vec<Image>,
}

/// An image of a draft or of a user node.
pub(crate) struct Image {
    id: NodeId,
    name: String,
    media_type: &'static str,
    pub data: Arc<Vec<u8>>,
}

/// A route that the person confirmed, and the privacy settings it was
/// confirmed under.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Route {
    pub model: ModelId,
    pub level: PrivacyLevel,
    pub revision: Option<PrivacyRevision>,
}

/// Where a chat's turn stands.
enum Turn {
    Idle,
    /// Waits for its home, or for another chat's transfer to it.
    Queued {
        order: u64,
        transfer: Transfer,
        /// The paused run that an approval resumes; `None` for a new turn.
        resumes: Option<(IncognitoRun, Answer)>,
    },
    /// The path goes to the home, a piece at a time.
    Sending {
        transfer: Transfer,
        run: IncognitoRun,
        answer: Option<Answer>,
    },
    /// The home has the run.
    Running {
        run: IncognitoRun,
        answer: Option<Answer>,
        stopping: bool,
        /// How many nodes its path had as it began.
        began: usize,
        /// The views of its browser, which close with it.
        watchers: Vec<Watcher>,
    },
    /// The run paused at gated call `call`.
    Waiting {
        run: IncognitoRun,
        call: NodeId,
        receipt: NodeId,
    },
}

/// The person's answer to a gated call.
#[derive(Copy, Clone)]
struct Answer {
    call: NodeId,
    receipt: NodeId,
    allow: bool,
    /// The account's signature, if the call's gate asks for one. It is
    /// dropped as it is sent.
    sig: Option<ed25519::Signature>,
}

/// What a stop left of a turn.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(crate) enum Stopped {
    /// No turn was open, or its home still has to say how it ended.
    Nothing,
    /// The message never ran.
    Unsent,
    /// The turn paused at a call, and ends there.
    Paused,
}

impl Incognito {
    /// Whether `home` offers incognito chats, as its open session says.
    pub fn offered(&self, home: &HomeId) -> bool {
        self.homes.contains(home)
    }

    /// Notes whether `home`'s status `offers` incognito chats.
    pub fn status(&mut self, home: HomeId, offers: bool) {
        match offers {
            true => self.homes.insert(home),
            false => self.homes.remove(&home),
        };
    }

    pub fn chats(&self) -> impl Iterator<Item = &IncognitoChat> {
        self.chats.values()
    }

    pub fn chat(&self, chat: &ChatId) -> Option<&IncognitoChat> {
        self.chats.get(chat)
    }

    pub fn chat_mut(&mut self, chat: &ChatId) -> Option<&mut IncognitoChat> {
        self.chats.get_mut(chat)
    }

    /// Whether `node` is one of an incognito chat.
    pub fn has_node(&self, node: &NodeId) -> bool {
        self.chats()
            .any(|chat| chat.nodes.iter().any(|n| n.id == *node))
    }

    /// The bytes of the file that an [`AttachmentView`] names as `name`: a
    /// picture of a tool's, or an image of the person's.
    pub fn file(&self, name: &str) -> Option<Arc<Vec<u8>>> {
        let id = name.strip_prefix(Image::PREFIX)?;
        if let Ok(hash) = id.parse::<BlobHash>() {
            return self.chats().find_map(|c| c.pictures.get(&hash).cloned());
        }
        let id = id.parse::<NodeId>().ok()?;
        self.chats()
            .flat_map(|chat| {
                chat.images.values().flatten().chain(&chat.draft.images)
            })
            .find(|image| image.id == id)
            .map(|image| image.data.clone())
    }

    /// Starts an empty chat on `home` at `now`.
    pub fn start(&mut self, home: HomeId, now: u64) -> ChatId {
        let rng = &mut SysRng::new();
        let id = ChatId::from_rng(rng);
        let cache = IncognitoCache {
            key: rng.gen_bytes(),
            namespace: rng.gen_bytes(),
        };
        let chat = IncognitoChat {
            id,
            home,
            title: None,
            updated_at: now,
            nodes: Vec::new(),
            images: BTreeMap::new(),
            pictures: BTreeMap::new(),
            draft: Draft::default(),
            model: None,
            effort: None,
            confirmed: None,
            level: None,
            cache,
            turn: Turn::Idle,
        };
        self.chats.insert(id, chat);
        id
    }

    /// Ends `chat`, dropping all there is of it, and has its home stop a run
    /// or forget a receipt it may have.
    pub fn end(&mut self, chat: ChatId) {
        let Some(ended) = self.chats.remove(&chat) else {
            return;
        };
        self.outgoing.retain(|outgoing| outgoing.chat != chat);
        if let Some(turn) = ended.turn.at_home() {
            self.push(ended.home, chat, IncognitoRequest::Stop { chat, turn });
        }
    }

    /// Queues `chat`'s draft as its next message, at `now`, or refuses a path
    /// too large to send and leaves the draft. The chat must be idle.
    pub fn send(
        &mut self,
        chat: ChatId,
        author: WriterId,
        tz: Option<String>,
        now: u64,
    ) -> Result<(), IncognitoRefusal> {
        let order = self.next_order();
        let Some(chat) = self.chats.get_mut(&chat) else {
            return Ok(());
        };
        let Draft { text, images } = mem::take(&mut chat.draft);
        let payload = Payload::User {
            text,
            attachments: Vec::new(),
            author,
            from: None,
            tz,
        };
        let node = chat.push(payload, now);
        if !images.is_empty() {
            chat.images.insert(node, images);
        }
        match Transfer::new(chat) {
            Ok(transfer) => {
                chat.updated_at = now;
                chat.turn = Turn::Queued {
                    order,
                    transfer,
                    resumes: None,
                };
                Ok(())
            }
            Err(why) => {
                chat.unsend();
                Err(why)
            }
        }
    }

    /// Queues the person's answer to `call`, which `chat`'s paused run waits
    /// for.
    pub fn answer(
        &mut self,
        chat: ChatId,
        call: NodeId,
        allow: bool,
        sig: Option<ed25519::Signature>,
    ) -> Result<(), IncognitoRefusal> {
        let order = self.next_order();
        let Some(chat) = self.chats.get_mut(&chat) else {
            return Err(IncognitoRefusal::Approval);
        };
        let (run, receipt) = match &chat.turn {
            Turn::Waiting {
                run,
                call: waits,
                receipt,
            } if *waits == call => (run.clone(), *receipt),
            _ => return Err(IncognitoRefusal::Approval),
        };
        let answer = Answer {
            call,
            receipt,
            allow,
            sig,
        };
        chat.turn = Turn::Queued {
            order,
            transfer: Transfer::new(chat)?,
            resumes: Some((run, answer)),
        };
        Ok(())
    }

    /// The chat whose turn goes to `home` next: the first queued, unless
    /// another's path is on its way, as a session takes one at a time.
    pub fn next_queued(&self, home: HomeId) -> Option<&IncognitoChat> {
        let chats = || self.chats().filter(|chat| chat.home == home);
        if chats().any(|chat| matches!(chat.turn, Turn::Sending { .. })) {
            return None;
        }
        chats()
            .filter_map(|chat| match chat.turn {
                Turn::Queued { order, .. } => Some((order, chat)),
                _ => None,
            })
            .min_by_key(|(order, _)| *order)
            .map(|(_, chat)| chat)
    }

    /// Begins to send `chat`'s queued turn, as `run`.
    pub fn transfer(&mut self, chat: ChatId, run: IncognitoRun) {
        let Some(chat) = self.chats.get_mut(&chat) else {
            return;
        };
        match mem::replace(&mut chat.turn, Turn::Idle) {
            Turn::Queued {
                mut transfer,
                resumes,
                ..
            } => {
                let piece = transfer.next_piece();
                let (home, id) = (chat.home, chat.id);
                chat.turn = Turn::Sending {
                    transfer,
                    run,
                    answer: resumes.map(|(_, answer)| answer),
                };
                self.push(home, id, piece);
            }
            turn => chat.turn = turn,
        }
    }

    /// Takes `home`'s word that it has `taken` bytes of `transfer`, and sends
    /// the next piece or, after the last, the run. Fails with the chat if the
    /// home lost count.
    pub fn taken(
        &mut self,
        home: HomeId,
        transfer: NodeId,
        taken: usize,
    ) -> Result<(), ChatId> {
        let Some(id) = self.sending(home, transfer) else {
            return Ok(());
        };
        let chat = self.chats.get_mut(&id).expect("Found above");
        let Turn::Sending {
            transfer,
            run,
            answer,
        } = &mut chat.turn
        else {
            return Ok(());
        };
        if taken != transfer.sent {
            return Err(id);
        }
        if taken < transfer.path.len() {
            let piece = transfer.next_piece();
            self.push(home, id, piece);
            return Ok(());
        }

        let (run, mut answer) = (run.clone(), *answer);
        let transfer = transfer.id;
        let request = match &mut answer {
            None => IncognitoRequest::Run {
                transfer,
                run: run.clone(),
            },
            Some(Answer {
                call,
                receipt,
                allow,
                sig,
            }) => IncognitoRequest::Approve {
                transfer,
                run: run.clone(),
                call: *call,
                receipt: *receipt,
                allow: *allow,
                sig: sig.take(),
            },
        };
        chat.level = chat.level.max(Some(run.privacy.level));
        chat.turn = Turn::Running {
            run,
            answer,
            stopping: false,
            began: chat.nodes.len(),
            watchers: Vec::new(),
        };
        self.push(home, id, request);
        Ok(())
    }

    /// The chat whose path goes to `home` as `transfer`.
    pub fn sending(&self, home: HomeId, transfer: NodeId) -> Option<ChatId> {
        self.chats()
            .filter(|chat| chat.home == home)
            .find(|chat| match &chat.turn {
                Turn::Sending { transfer: t, .. } => t.id == transfer,
                _ => false,
            })
            .map(|chat| chat.id)
    }

    /// `chat`, if `home` runs its `turn`.
    pub fn running(
        &mut self,
        home: HomeId,
        chat: ChatId,
        turn: NodeId,
    ) -> Option<&mut IncognitoChat> {
        self.chats.get_mut(&chat).filter(|chat| {
            let runs = match &chat.turn {
                Turn::Running { run, .. } => run.turn == turn,
                _ => false,
            };
            runs && chat.home == home
        })
    }

    /// Stops `chat`'s turn. Only a run that its home has stays open, until
    /// the home says how it ended.
    pub fn stop(&mut self, chat: ChatId) -> Stopped {
        let Some(found) = self.chats.get_mut(&chat) else {
            return Stopped::Nothing;
        };
        let home = found.home;
        let at_home = found.turn.at_home();
        let stopped = match &mut found.turn {
            Turn::Idle | Turn::Running { stopping: true, .. } =>
                return Stopped::Nothing,
            Turn::Running { stopping, .. } => {
                *stopping = true;
                Stopped::Nothing
            }
            Turn::Queued { .. }
            | Turn::Sending { .. }
            | Turn::Waiting { .. } => {
                self.outgoing.retain(|outgoing| outgoing.chat != chat);
                match at_home {
                    Some(_) => Stopped::Paused,
                    None => Stopped::Unsent,
                }
            }
        };
        if let Some(turn) = at_home {
            self.push(home, chat, IncognitoRequest::Stop { chat, turn });
        }
        stopped
    }

    /// Has `chat`'s home stop its turn, which the client gives up on.
    pub fn give_up(&mut self, chat: ChatId) {
        if let Some(found) = self.chats.get(&chat)
            && let Some(turn) = found.turn.at_home()
        {
            let home = found.home;
            self.push(home, chat, IncognitoRequest::Stop { chat, turn });
        }
    }

    /// Forgets what `home`'s session said and hadn't taken, as it ends, and
    /// returns the chats whose turns end with it. A new message that no piece
    /// was sent of waits for the next session.
    pub fn session_ended(&mut self, home: HomeId) -> Vec<ChatId> {
        self.homes.remove(&home);
        self.outgoing.retain(|outgoing| outgoing.home != home);
        self.chats()
            .filter(|chat| chat.home == home)
            .filter(|chat| {
                !matches!(
                    chat.turn,
                    Turn::Idle | Turn::Queued { resumes: None, .. }
                )
            })
            .map(|chat| chat.id)
            .collect()
    }

    /// Whether requests wait for `home`'s session.
    pub fn has_outgoing(&self, home: HomeId) -> bool {
        self.outgoing.iter().any(|outgoing| outgoing.home == home)
    }

    /// Takes the requests that wait for `home`'s session, in order.
    pub fn take_outgoing(&mut self, home: HomeId) -> Vec<IncognitoRequest> {
        let (taken, kept) = mem::take(&mut self.outgoing)
            .into_iter()
            .partition::<VecDeque<_>, _>(|outgoing| outgoing.home == home);
        self.outgoing = kept;
        taken.into_iter().map(|outgoing| outgoing.request).collect()
    }

    fn push(&mut self, home: HomeId, chat: ChatId, request: IncognitoRequest) {
        self.outgoing.push_back(Outgoing {
            home,
            chat,
            request,
        });
    }

    fn next_order(&mut self) -> u64 {
        self.queued += 1;
        self.queued
    }
}

impl IncognitoChat {
    /// Its first message's text and first image's name, which title it until
    /// its home does.
    pub fn opening(&self) -> Option<(&str, Option<&str>)> {
        let first = self.nodes.first()?;
        let Payload::User { text, .. } = &first.payload else {
            return None;
        };
        let image = self.images.get(&first.id).and_then(|i| i.first());
        Some((text, image.map(|image| image.name.as_str())))
    }

    /// The images of user node `node`.
    pub fn attachments(&self, node: &NodeId) -> Vec<AttachmentView> {
        let images = self.images.get(node).into_iter().flatten();
        images.map(Image::view).collect()
    }

    pub fn idle(&self) -> bool {
        matches!(self.turn, Turn::Idle)
    }

    /// Whether its home has a run of it that goes on.
    pub fn runs(&self) -> bool {
        matches!(self.turn, Turn::Running { .. })
    }

    /// Whether its run has called its private browser.
    pub fn browses(&self) -> bool {
        self.browser_calls().next().is_some()
    }

    /// The browser calls of its run, if one goes: an earlier run's browser is
    /// closed.
    pub fn browser_calls(&self) -> impl Iterator<Item = NodeId> {
        let began = match self.turn {
            Turn::Running { began, .. } => began,
            _ => self.nodes.len(),
        };
        let nodes = self.nodes.iter().skip(began);
        nodes
            .filter(|node| match &node.payload {
                Payload::ToolCall { name, .. } => LiveView::shows_tool(name),
                _ => false,
            })
            .map(|node| node.id)
    }

    /// Has the view that `watcher` holds close with its run, or at once if
    /// none goes.
    pub fn watch(&mut self, watcher: Watcher) {
        if let Turn::Running { watchers, .. } = &mut self.turn {
            watchers.retain(Watcher::is_held);
            watchers.push(watcher);
        }
    }

    /// The paused run that its queued turn resumes.
    pub fn resumes(&self) -> Option<&IncognitoRun> {
        match &self.turn {
            Turn::Queued {
                resumes: Some((run, _)),
                ..
            } => Some(run),
            _ => None,
        }
    }

    /// What its turn does, where `heard` says whether its home is online.
    pub fn run(&self, heard: bool) -> RunView {
        match &self.turn {
            Turn::Idle => RunView::Idle,
            Turn::Queued { resumes: None, .. } if !heard => RunView::Queued,
            Turn::Queued { .. } | Turn::Sending { .. } => RunView::Thinking,
            Turn::Running { stopping: true, .. } => RunView::Stopping,
            Turn::Running { .. } if self.open_call().is_some() => RunView::Tool,
            Turn::Running { .. } => RunView::Thinking,
            Turn::Waiting { .. } => RunView::WaitingApproval,
        }
    }

    /// The person's answer to `call`, while it goes to the home.
    pub fn answering(&self, call: NodeId) -> Option<bool> {
        let answer = self.turn.answer()?;
        (answer.call == call).then_some(answer.allow)
    }

    /// Takes `node`, which its home committed, if it follows the path.
    pub fn take_node(&mut self, node: Node) -> bool {
        let follows = node.chat == self.id
            && node.parent == self.head()
            && node.re.is_none()
            && !matches!(node.payload, Payload::User { .. });
        if follows {
            self.nodes.push(node);
        }
        follows
    }

    /// Pauses its run at `call`, if that is the gated call it ends with.
    pub fn pause(&mut self, call: NodeId, receipt: NodeId) -> bool {
        let gated = self.nodes.last().is_some_and(|node| {
            let gated =
                matches!(node.payload, Payload::ToolCall { gate: Some(_), .. });
            gated && node.id == call
        });
        match mem::replace(&mut self.turn, Turn::Idle) {
            Turn::Running { run, .. } if gated => {
                self.turn = Turn::Waiting { run, call, receipt };
                true
            }
            turn => {
                self.turn = turn;
                false
            }
        }
    }

    /// Ends its turn, at `now`. A call without a result gets one that says it
    /// was interrupted, so that the next turn runs nothing again.
    pub fn end_turn(&mut self, now: u64) {
        let turn = mem::replace(&mut self.turn, Turn::Idle);
        self.updated_at = now;
        let Some((node, call, gated)) = self.open_call() else {
            return;
        };
        let allowed = turn
            .answer()
            .is_some_and(|answer| answer.call == node && answer.allow);
        let text = match gated && !allowed {
            true => CALL_NOT_APPROVED,
            false => CALL_INTERRUPTED,
        };
        let payload = Payload::ToolResult {
            call: call.to_owned(),
            output: vec![Part::Text {
                text: text.to_owned(),
            }],
            is_error: true,
        };
        self.push(payload, now);
    }

    /// Whether the turn's message is the last of its path, so that nothing
    /// came of it yet.
    pub fn unanswered(&self) -> bool {
        self.nodes
            .last()
            .is_some_and(|node| matches!(node.payload, Payload::User { .. }))
    }

    /// Takes the last message back into the draft, before what was written
    /// since.
    pub fn unsend(&mut self) {
        let Some(node) = self
            .nodes
            .pop_if(|node| matches!(node.payload, Payload::User { .. }))
        else {
            return;
        };
        let Payload::User { mut text, .. } = node.payload else {
            return;
        };
        let mut images = self.images.remove(&node.id).unwrap_or_default();
        images.append(&mut self.draft.images);
        if !text.is_empty() && !self.draft.text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&self.draft.text);
        self.draft = Draft { text, images };
    }

    /// The call that its path ends with and that has no result, with the
    /// node's id, and whether it still waits at its gate.
    fn open_call(&self) -> Option<(NodeId, &str, bool)> {
        let (last, answered) = match self.nodes.as_slice() {
            [.., call, node]
                if matches!(node.payload, Payload::Approval { .. }) =>
                (call, true),
            [.., call] => (call, false),
            [] => return None,
        };
        match &last.payload {
            Payload::ToolCall { call, gate, .. } =>
                Some((last.id, call, gate.is_some() && !answered)),
            _ => None,
        }
    }

    fn head(&self) -> Option<NodeId> {
        self.nodes.last().map(|node| node.id)
    }

    /// Adds a node of this device's to the path.
    fn push(&mut self, payload: Payload, now: u64) -> NodeId {
        let id = NodeId::from_rng(&mut SysRng::new());
        self.nodes.push(Node {
            id,
            chat: self.id,
            parent: self.head(),
            at: now,
            re: None,
            payload,
            harness: None,
        });
        id
    }
}

impl Image {
    /// Marks an [`AttachmentView`]'s `hash` as a file of an incognito chat,
    /// which no server has.
    const PREFIX: &str = "incognito-";
    /// The most bytes of an image that fits in a transfer, where base64 adds
    /// a third to it twice.
    const MAX_LEN: usize = MAX_INCOGNITO_PATH_LEN / 16 * 9;

    /// An image of `data`, of `media_type`, unless no transfer could hold it.
    pub fn new(
        name: String,
        media_type: &'static str,
        data: Vec<u8>,
    ) -> Result<Self, IncognitoRefusal> {
        if data.len() > Self::MAX_LEN {
            return Err(IncognitoRefusal::TooLarge);
        }
        Ok(Self {
            id: NodeId::from_rng(&mut SysRng::new()),
            name,
            media_type,
            data: Arc::new(data),
        })
    }

    pub fn view(&self) -> AttachmentView {
        AttachmentView {
            hash: Self::name(self.id),
            name: Some(self.name.clone()),
            media_type: self.media_type.to_owned(),
            size: self.data.len() as u64,
        }
    }

    /// Whether [`Self::view`] names it as `hash`.
    pub fn is(&self, hash: &str) -> bool {
        hash.strip_prefix(Self::PREFIX) == Some(&self.id.to_string())
    }

    /// The `hash` of the [`AttachmentView`] of file `id` of an incognito chat.
    pub fn name(id: impl Display) -> String {
        format!("{}{id}", Self::PREFIX)
    }

    /// Whether `hash` names a file of an incognito chat, ended or not.
    pub fn names(hash: &str) -> bool {
        hash.starts_with(Self::PREFIX)
    }
}

impl Turn {
    /// The turn, if its home may run it or hold a receipt for it.
    fn at_home(&self) -> Option<NodeId> {
        match self {
            Self::Queued {
                resumes: Some((run, _)),
                ..
            }
            | Self::Sending {
                run,
                answer: Some(_),
                ..
            }
            | Self::Running { run, .. }
            | Self::Waiting { run, .. } => Some(run.turn),
            Self::Idle
            | Self::Queued { resumes: None, .. }
            | Self::Sending { answer: None, .. } => None,
        }
    }

    fn answer(&self) -> Option<Answer> {
        match self {
            Self::Queued { resumes, .. } =>
                resumes.as_ref().map(|(_, answer)| *answer),
            Self::Sending { answer, .. } | Self::Running { answer, .. } =>
                *answer,
            Self::Idle | Self::Waiting { .. } => None,
        }
    }
}

/// A chat's path on its way to its home, in pieces.
struct Transfer {
    id: NodeId,
    /// The [`IncognitoPath`], as JSON.
    path: Vec<u8>,
    /// How many of its bytes the pieces so far hold.
    sent: usize,
}

impl Transfer {
    /// `chat`'s path, unless all its pieces together are over
    /// [`MAX_INCOGNITO_PATH_LEN`].
    fn new(chat: &IncognitoChat) -> Result<Self, IncognitoRefusal> {
        // Skip copying images that can't fit.
        let images = chat.images.values().flatten();
        let held = images.map(|image| image.data.len()).sum::<usize>();
        if held > Image::MAX_LEN {
            return Err(IncognitoRefusal::TooLarge);
        }

        let images = chat.nodes.iter().flat_map(|node| {
            let images = chat.images.get(&node.id).into_iter().flatten();
            images.map(|image| IncognitoImage {
                node: node.id,
                media_type: image.media_type.to_owned(),
                data: image.data.to_vec(),
            })
        });
        let path = IncognitoPath {
            images: images.collect(),
            nodes: chat.nodes.clone(),
        };
        let transfer = Self {
            id: NodeId::from_rng(&mut SysRng::new()),
            path: serde_json::to_vec(&path).expect("A path serializes"),
            sent: 0,
        };
        match transfer.encoded_len() > MAX_INCOGNITO_PATH_LEN {
            true => Err(IncognitoRefusal::TooLarge),
            false => Ok(transfer),
        }
    }

    /// The next piece, which the home acknowledges before the one after.
    fn next_piece(&mut self) -> IncognitoRequest {
        let (start, end) = (self.sent, self.piece_end(self.sent));
        self.sent = end;
        self.piece(start, end, self.path[start..end].to_vec())
    }

    /// The length of all its pieces as the home counts them.
    fn encoded_len(&self) -> usize {
        let mut len = 0;
        let mut start = 0;
        while start < self.path.len() {
            let end = self.piece_end(start);
            len += self.overhead(start, end) + (end - start).div_ceil(3) * 4;
            start = end;
        }
        len
    }

    /// Where the piece from `start` ends, by [`MAX_INCOGNITO_MESSAGE_LEN`].
    fn piece_end(&self, start: usize) -> usize {
        // `last` is longest when false, as for a piece that holds nothing.
        let room = MAX_INCOGNITO_MESSAGE_LEN - self.overhead(start, start);
        self.path.len().min(start + room / 4 * 3)
    }

    /// The length of the message of the piece from `start` to `end`, less
    /// that of its bytes.
    fn overhead(&self, start: usize, end: usize) -> usize {
        let request = self.piece(start, end, Vec::new());
        let message = ToHome::Incognito { request };
        let json = serde_json::to_vec(&message).expect("A piece serializes");
        json.len()
    }

    fn piece(
        &self,
        start: usize,
        end: usize,
        data: Vec<u8>,
    ) -> IncognitoRequest {
        IncognitoRequest::Path {
            transfer: self.id,
            offset: start,
            data,
            last: end == self.path.len(),
        }
    }
}
