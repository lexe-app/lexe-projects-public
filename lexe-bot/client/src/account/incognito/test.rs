//! Incognito chats against a home's messages, on native and wasm alike.

use lexe_bot_core::{
    enclave::{EnclaveCheck, Enclaves},
    ids::{BlobHash, ChatId, ModelId, NodeId},
    log::{
        BlobRef, Body, Gate, HomeKind, MAX_ATTACHMENTS, Node, Part, Payload,
        Privacy, PrivacyChange, Request,
    },
    session::{
        ComputerState, DeltaField, IncognitoEvent, IncognitoOutcome,
        IncognitoPath, IncognitoRefusal, IncognitoRequest, IncognitoRun,
        MAX_INCOGNITO_MESSAGE_LEN, MAX_INCOGNITO_PATH_LEN, ToClient, ToHome,
    },
};
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::SysRng;

use crate::{
    account::{AccountState, TEE_ONLY_ROUTE_REFUSAL},
    blocks::test::{Log, home, id, keys, other_device},
    client::Effect,
    incognito::{INTERRUPTED, Image},
    intent::{Intent, ModelChoiceWarning},
    verification::EnclaveChecks,
    view::{
        ApprovalState, BlockContent, ChatSummary, ChatView, ConfirmModelView,
        ErrorKind, ErrorView, HomeState, IncognitoView, ModelView,
        PrivacyLevelView, RunView, TurnOutcome,
    },
};

/// A model in a TEE, the default.
const TEE: &str = "glm-5.3";
/// A model outside one.
const ZDR: &str = "kimi-k3";

/// This device's state, its home online and, unless it is an old one,
/// offering incognito chats.
struct Device {
    log: Log,
    now: u64,
}

impl Device {
    /// On a cloud home, whose models run in TEEs.
    fn new(incognito: bool) -> Self {
        Self::on(Log::new(), status(incognito))
    }

    /// On a computer that calls its models directly.
    fn direct() -> Self {
        let mut status = status(true);
        if let ToClient::Status {
            enclaves,
            enforces_tee_only,
            ..
        } = &mut status
        {
            *enforces_tee_only = true;
            *enclaves = Some(Enclaves {
                models: EnclaveCheck::Direct,
                search: None,
            });
        }
        Self::on(Log::with_home(HomeKind::Machine), status)
    }

    fn on(mut log: Log, status: ToClient) -> Self {
        let model = |id: &str, level| ModelView {
            id: id.to_owned(),
            name: id.to_owned(),
            default: id == TEE,
            relative_cost: None,
            price: None,
            sees_images: true,
            with_plan: None,
            efforts: vec!["low".to_owned()],
            level,
        };
        log.state.models = vec![
            model(TEE, PrivacyLevelView::Tee),
            model(ZDR, PrivacyLevelView::Zdr),
        ];
        let checks = Enclaves {
            models: EnclaveCheck::Checking,
            search: None,
        };
        log.state.verification.enclaves = Some(EnclaveChecks::new(0, checks));
        let mut device = Self { log, now: 1_000 };
        device.state().session_opened(home());
        device.hear(status);
        device
    }

    fn state(&mut self) -> &mut AccountState {
        &mut self.log.state
    }

    /// Opens the home's session, which says whether it is `incognito`.
    fn connect(&mut self, incognito: bool) -> Vec<Effect> {
        self.state().session_opened(home());
        self.hear(status(incognito))
    }

    /// The home's session ends, and the home sleeps.
    fn disconnect(&mut self) {
        let now = self.now;
        self.state().session_ended(home(), now);
        self.state().set_home_state(home(), HomeState::Asleep);
    }

    fn hear(&mut self, message: ToClient) -> Vec<Effect> {
        self.now += 1_000;
        let now = self.now;
        self.state().on_message(home(), message, now)
    }

    fn event(&mut self, event: IncognitoEvent) -> Vec<Effect> {
        self.hear(ToClient::Incognito { event })
    }

    /// Does an incognito chat's `intent`.
    fn act(&mut self, intent: Intent) -> Result<Vec<Effect>, ErrorView> {
        self.now += 1_000;
        let now = self.now;
        self.state()
            .dispatch_incognito(&intent, &keys(), now, Some("Europe/Paris"))
            .expect("An incognito chat's intent")
    }

    /// Starts a chat, which opens.
    fn start(&mut self) -> String {
        self.act(Intent::StartIncognito).unwrap();
        self.view().id
    }

    /// Writes and sends `text` in `chat`.
    fn send(&mut self, chat: &str, text: &str) -> Result<(), ErrorView> {
        self.act(Intent::SetIncognitoDraft {
            chat: chat.to_owned(),
            text: text.to_owned(),
        })?;
        self.act(Intent::SendIncognito {
            chat: chat.to_owned(),
        })
        .map(drop)
    }

    /// What the home's session takes now.
    fn taken(&mut self) -> Vec<IncognitoRequest> {
        self.state().take_incognito(home())
    }

    /// Takes the one request the home's session gets now.
    fn taken_one(&mut self) -> IncognitoRequest {
        let taken = self.taken();
        assert_eq!(taken.len(), 1);
        taken.into_iter().next().unwrap()
    }

    /// Takes a path as a home does, a piece for each answer, and returns it
    /// with the request that follows it.
    fn take_path(&mut self) -> (IncognitoPath, IncognitoRequest) {
        let mut path = Vec::new();
        let mut counted = 0;
        loop {
            let request = self.taken_one();
            counted += encoded_len(&request);
            let IncognitoRequest::Path {
                transfer,
                offset,
                data,
                last,
            } = request
            else {
                panic!("A piece of a path");
            };
            assert_eq!(offset, path.len());
            assert!(self.taken().is_empty(), "A piece before its answer");
            path.extend(data);
            let taken = path.len();
            self.event(IncognitoEvent::PathTaken { transfer, taken });
            if last {
                break;
            }
        }
        assert!(counted <= MAX_INCOGNITO_PATH_LEN);
        (serde_json::from_slice(&path).unwrap(), self.taken_one())
    }

    /// The home takes `piece`, a whole path.
    fn take_piece(&mut self, piece: &IncognitoRequest) {
        let IncognitoRequest::Path {
            transfer,
            data,
            last: true,
            ..
        } = piece
        else {
            panic!("A whole path");
        };
        let (transfer, taken) = (*transfer, data.len());
        self.event(IncognitoEvent::PathTaken { transfer, taken });
    }

    /// Takes a path and the run that follows it.
    fn take_run(&mut self) -> (IncognitoPath, IncognitoRun) {
        let (path, request) = self.take_path();
        let IncognitoRequest::Run { run, .. } = request else {
            panic!("A run");
        };
        (path, run)
    }

    /// The home commits `payload` after `parent`, as node `node`.
    fn commit(
        &mut self,
        run: &IncognitoRun,
        node: NodeId,
        parent: NodeId,
        payload: Payload,
    ) {
        let (chat, turn) = (run.chat, run.turn);
        let node = Node {
            id: node,
            chat,
            parent: Some(parent),
            at: self.now,
            re: None,
            payload,
            harness: None,
        };
        self.event(IncognitoEvent::Node { chat, turn, node });
    }

    fn finish(&mut self, run: &IncognitoRun, outcome: IncognitoOutcome) {
        let (chat, turn) = (run.chat, run.turn);
        self.event(IncognitoEvent::Finished {
            chat,
            turn,
            outcome,
        });
    }

    /// The home's whole answer `text` to `run`.
    fn answer(&mut self, run: &IncognitoRun, node: NodeId, text: &str) {
        self.commit(run, node, run.turn, reply(text));
        self.finish(run, IncognitoOutcome::Done);
    }

    fn view(&mut self) -> ChatView {
        self.state().chat_view().expect("An open chat")
    }

    fn composer(&mut self) -> IncognitoView {
        self.view().incognito.expect("An incognito chat")
    }

    fn blocks(&mut self) -> Vec<BlockContent> {
        let now = self.now;
        let chat = self.state().open.unwrap();
        let blocks = self.state().blocks(chat, now);
        blocks.into_iter().map(|block| block.content).collect()
    }

    /// The outcomes the open chat shows of its turns.
    fn outcomes(&mut self) -> Vec<TurnOutcome> {
        let blocks = self.blocks().into_iter();
        blocks
            .filter_map(|block| match block {
                BlockContent::TurnEnd { outcome, .. } => Some(outcome),
                _ => None,
            })
            .collect()
    }

    /// The payloads of `chat`'s path.
    fn path(&mut self, chat: &str) -> Vec<Payload> {
        let chat = self.state().incognito_chat(chat).unwrap();
        chat.nodes.iter().map(|n| n.payload.clone()).collect()
    }

    /// The rows of the list that are incognito.
    fn rows(&mut self) -> Vec<ChatSummary> {
        let mut chats = self.state().chat_summaries();
        assert!(chats.iter().all(|chat| !chat.incognito));
        self.state().add_incognito(&mut chats);
        chats.into_iter().filter(|chat| chat.incognito).collect()
    }
}

/// A home's status, which says whether it is `incognito`.
fn status(incognito: bool) -> ToClient {
    ToClient::Status {
        computer: ComputerState::Ready,
        runs: Vec::new(),
        sandbox: None,
        lexebot: None,
        update: None,
        halted: None,
        disk: None,
        changes_files: false,
        checks_writes: false,
        watches_files: false,
        has_trash: false,
        sets_secret_uses: false,
        stops_through: true,
        sets_effort: true,
        selects_model: false,
        shares_files: false,
        enforces_tee_only: false,
        incognito,
        no_computer: false,
        privacy_edit: None,
        reaches_outside_tee: false,
        enclaves: None,
    }
}

fn encoded_len(request: &IncognitoRequest) -> usize {
    let request = request.clone();
    let message = ToHome::Incognito { request };
    let len = serde_json::to_vec(&message).unwrap().len();
    assert!(len <= MAX_INCOGNITO_MESSAGE_LEN);
    len
}

fn reply(text: &str) -> Payload {
    Payload::Assistant {
        text: text.to_owned(),
        reasoning: None,
        model: ModelId::from(TEE),
        usage: None,
    }
}

/// Call `call` of the shell, which waits at its gate if `gated`.
fn tool_call(call: &str, gated: bool) -> Payload {
    Payload::ToolCall {
        call: call.to_owned(),
        name: "shell".to_owned(),
        input: r#"{"command":"ls"}"#.to_owned(),
        gate: gated.then_some(Gate::Approval),
        reason: None,
        preview: None,
    }
}

/// A PNG of 1 by 1 pixels as its header says, `len` bytes long.
fn png(len: usize) -> Vec<u8> {
    let mut png =
        b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01".to_vec();
    png.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    png.extend(b"\0\0\0\0IDAT\0\0\0\0");
    png.resize(len.max(png.len()), 0);
    png
}

fn attach(
    device: &mut Device,
    chat: &str,
    len: usize,
) -> Result<(), ErrorView> {
    let name = "tide.png".to_owned();
    device
        .state()
        .attach_incognito(chat, name, "image/png", png(len))
        .map(drop)
}

fn failed(why: IncognitoRefusal) -> TurnOutcome {
    let message = why.to_string();
    match why {
        IncognitoRefusal::NoCredit => TurnOutcome::NoCredit { message },
        _ => TurnOutcome::Failed { message },
    }
}

fn interrupted() -> TurnOutcome {
    TurnOutcome::Failed {
        message: INTERRUPTED.to_owned(),
    }
}

/// A result that says its call was cut short.
fn is_error_result(payload: &Payload, of: &str) -> bool {
    matches!(
        payload,
        Payload::ToolResult { call, is_error: true, .. } if call == of
    )
}

/// A chat sends its path and a run, streams, and keeps what its home
/// commits. The next message goes with all of it.
#[test]
fn a_chat_runs_turn_by_turn() {
    let mut device = Device::new(true);
    assert!(device.state().home_views()[0].incognito);
    let chat = device.start();
    assert_eq!(device.view().title, "Incognito chat");
    assert_eq!(device.view().run, RunView::Idle);

    attach(&mut device, &chat, 100).unwrap();
    assert_eq!(device.composer().images.len(), 1);
    device.send(&chat, "**High** tide?\nToday").unwrap();
    assert_eq!(device.view().title, "High tide?");
    assert_eq!(device.view().run, RunView::Thinking);
    assert_eq!(device.composer().text, "");
    assert!(device.composer().images.is_empty());

    let (path, run) = device.take_run();
    assert_eq!(run.chat.to_string(), chat);
    assert_eq!(run.model, ModelId::from(TEE));
    assert_eq!(run.tz.as_deref(), Some("Europe/Paris"));
    assert!(!run.privacy.confirmed);
    assert_eq!(path.nodes.len(), 1);
    assert_eq!(path.nodes[0].id, run.turn);
    assert_eq!(path.images.len(), 1);
    assert_eq!(path.images[0].node, run.turn);
    assert_eq!(path.images[0].data, png(100));

    let item = id(1);
    device.event(IncognitoEvent::Delta {
        chat: run.chat,
        turn: run.turn,
        item,
        field: DeltaField::Text,
        text: "At thr".to_owned(),
    });
    let streamed = device.blocks();
    assert!(matches!(
        &streamed[..],
        [
            BlockContent::User { attachments, mine: true, .. },
            BlockContent::Assistant { .. },
        ] if attachments.len() == 1
    ));
    device.answer(&run, item, "At three.");
    assert_eq!(device.view().run, RunView::Idle);
    assert_eq!(device.blocks().len(), 2);
    assert!(device.outcomes().is_empty());

    device.send(&chat, "And tomorrow?").unwrap();
    let (path, next) = device.take_run();
    assert_eq!(path.nodes.len(), 3);
    assert_eq!(path.nodes[2].id, next.turn);
    assert_eq!(path.nodes[2].parent, Some(item));
    assert_eq!(path.images.len(), 1);
    assert!(next.cache == run.cache);
    // The title stays the first message's.
    assert_eq!(device.rows()[0].title, "High tide?");
}

/// The home's title replaces the device's own, whether it comes before or
/// after its turn's end, and brings no ended chat back.
#[test]
fn a_home_titles_a_chat() {
    for before in [true, false] {
        let mut device = Device::new(true);
        let chat = device.start();
        device.send(&chat, "Tide?").unwrap();
        let (_, run) = device.take_run();
        device.commit(&run, id(1), run.turn, reply("At three."));
        let titled = |title: &str| IncognitoEvent::Title {
            chat: run.chat,
            turn: run.turn,
            title: title.to_owned(),
        };
        if before {
            device.event(titled("High tide"));
        }
        device.finish(&run, IncognitoOutcome::Done);
        if !before {
            assert_eq!(device.view().title, "Tide?");
            device.event(titled("High tide"));
        }
        assert_eq!(device.view().title, "High tide");
        assert_eq!(device.view().run, RunView::Idle);
        assert_eq!(device.rows()[0].title, "High tide");

        device.act(Intent::EndIncognito { chat }).unwrap();
        device.event(titled("High tide"));
        assert!(device.rows().is_empty());
    }
}

/// A gated call pauses the turn with the home's receipt. The answer sends
/// the path again with it, and the run goes on.
#[test]
fn an_approval_sends_the_path_and_the_receipt() {
    for allow in [true, false] {
        let mut device = Device::new(true);
        let chat = device.start();
        device.send(&chat, "List them").unwrap();
        let (_, run) = device.take_run();
        let (call, receipt) = (id(1), id(9));
        device.commit(&run, call, run.turn, tool_call("c1", true));
        device.finish(&run, IncognitoOutcome::Approval { call, receipt });
        assert_eq!(device.view().run, RunView::WaitingApproval);
        assert!(device.send(&chat, "Meanwhile").is_err());
        assert_eq!(device.composer().text, "Meanwhile");

        let approve = Intent::Approve {
            chat: chat.clone(),
            call: call.to_string(),
            allow,
        };
        device.act(approve.clone()).unwrap();
        // Only the first answer counts.
        assert!(device.act(approve).is_err());
        let (path, request) = device.take_path();
        assert_eq!(path.nodes.len(), 2);
        let IncognitoRequest::Approve {
            run: again,
            call: called,
            receipt: received,
            allow: allowed,
            sig,
            ..
        } = request
        else {
            panic!("An approval");
        };
        assert!(again == run && sig.is_none());
        assert_eq!((called, received, allowed), (call, receipt, allow));

        let approval = Payload::Approval {
            call,
            allow,
            sig: None,
        };
        device.commit(&run, id(2), call, approval);
        let result = Payload::ToolResult {
            call: "c1".to_owned(),
            output: vec![Part::Text {
                text: "tides".to_owned(),
            }],
            is_error: !allow,
        };
        device.commit(&run, id(3), id(2), result);
        device.commit(&run, id(4), id(3), reply("Done"));
        device.finish(&run, IncognitoOutcome::Done);
        assert_eq!(device.view().run, RunView::Idle);
        assert!(device.outcomes().is_empty());
        assert_eq!(device.path(&chat).len(), 5);
    }
}

/// A chat on a cloud home has a browser once its run called it, for as long
/// as that run goes, and only that run's calls offer its view. A hand-over
/// shows as a plain call.
#[test]
fn a_run_has_a_browser_of_its_own() {
    /// Call `call` of the browser's `name`, and its result.
    fn browser(call: &str, name: &str) -> [Payload; 2] {
        let made = Payload::ToolCall {
            call: call.to_owned(),
            name: name.to_owned(),
            input: r#"{"task":"Sign in"}"#.to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        let result = Payload::ToolResult {
            call: call.to_owned(),
            output: Vec::new(),
            is_error: false,
        };
        [made, result]
    }

    for cloud in [true, false] {
        let mut device = match cloud {
            true => Device::new(true),
            false => Device::direct(),
        };
        let watches = |device: &mut Device| {
            let blocks = device.blocks().into_iter();
            let calls = blocks.filter_map(|block| match block {
                BlockContent::ToolCall { watch, .. } => Some(watch),
                _ => None,
            });
            (device.view().browser, calls.collect::<Vec<_>>())
        };
        // A computer that calls its models itself has no route in a TEE.
        let allows = Body::Privacy(Privacy::V1 {
            after: None,
            change: PrivacyChange::TeeOnly(false),
        });
        device.log.write(other_device(), allows);
        let chat = device.start();
        if let Some(asked) = device.composer().confirm {
            let confirm = Intent::ChooseModel {
                chat: chat.clone(),
                model: asked.model,
                seen: asked.seen,
                warning: ModelChoiceWarning::Confirmed,
            };
            device.act(confirm).unwrap();
        }
        device.send(&chat, "Look it up").unwrap();
        assert_eq!(watches(&mut device), (false, vec![]));

        let (_, run) = device.take_run();
        let [open, opened] = browser("c1", "browser_open");
        device.commit(&run, id(1), run.turn, open);
        device.commit(&run, id(2), id(1), opened);
        assert_eq!(watches(&mut device), (cloud, vec![cloud]));
        let [hand_over, done] = browser("c2", "browser_hand_over");
        device.commit(&run, id(3), id(2), hand_over);
        device.commit(&run, id(4), id(3), done);
        assert_eq!(watches(&mut device), (cloud, vec![cloud, cloud]));

        // It closes as a question ends the run, and the answer's run starts
        // with none.
        let (call, receipt) = (id(5), id(9));
        device.commit(&run, call, id(4), tool_call("c3", true));
        device.finish(&run, IncognitoOutcome::Approval { call, receipt });
        assert_eq!(watches(&mut device), (false, vec![false; 3]));
        let approve = Intent::Approve {
            chat,
            call: call.to_string(),
            allow: true,
        };
        device.act(approve).unwrap();
        device.take_path();
        let approval = Payload::Approval {
            call,
            allow: true,
            sig: None,
        };
        device.commit(&run, id(6), call, approval);
        assert_eq!(watches(&mut device), (false, vec![false; 3]));
        let [_, result] = browser("c3", "shell");
        device.commit(&run, id(7), id(6), result);
        let [again, _] = browser("c4", "browser_open");
        device.commit(&run, id(8), id(7), again);
        let watched = vec![false, false, false, cloud];
        assert_eq!(watches(&mut device), (cloud, watched));
        device.finish(&run, IncognitoOutcome::Done);
        assert_eq!(watches(&mut device), (false, vec![false; 4]));
    }
}

/// An answer to a call whose gate asks for the account's signature carries
/// one, for the answer given and that call alone.
#[test]
fn a_signed_approval_carries_its_signature() {
    for allow in [true, false] {
        let mut device = Device::new(true);
        let chat = device.start();
        device.send(&chat, "Mail it").unwrap();
        let (_, run) = device.take_run();
        let (call, receipt) = (id(1), id(9));
        let (name, input) = ("send_mail", r#"{"to":"a@example.com"}"#);
        let asked = Payload::ToolCall {
            call: "c1".to_owned(),
            name: name.to_owned(),
            input: input.to_owned(),
            gate: Some(Gate::SignedApproval),
            reason: None,
            preview: None,
        };
        device.commit(&run, call, run.turn, asked);
        device.finish(&run, IncognitoOutcome::Approval { call, receipt });
        assert!(device.blocks().iter().any(|block| matches!(
            block,
            BlockContent::Approval {
                state: ApprovalState::Asked { signed: true, .. },
                ..
            }
        )));
        let approve = Intent::Approve {
            chat,
            call: call.to_string(),
            allow,
        };
        device.act(approve).unwrap();
        let (_, request) = device.take_path();
        let IncognitoRequest::Approve { sig: Some(sig), .. } = request else {
            panic!("A signed approval");
        };
        let message = Request::approval_message(&call, allow, name, input);
        let keys = keys();
        assert_eq!(sig, keys.account.sign_raw(&message));
    }
}

/// A session that ends ends the turn it ran, wherever it stood, and sends
/// nothing again. The chat stays in memory, and its next message goes with
/// any call it left marked interrupted.
#[test]
fn a_lost_session_ends_its_turns() {
    // While the path goes.
    let mut device = Device::new(true);
    let chat = device.start();
    device.send(&chat, "Tide?").unwrap();
    assert_eq!(device.taken().len(), 1);
    device.disconnect();
    device.connect(true);
    assert!(device.taken().is_empty());
    assert_eq!(device.outcomes(), [interrupted()]);
    assert_eq!(device.path(&chat).len(), 1);

    // While a call runs.
    device.send(&chat, "Again").unwrap();
    let (path, run) = device.take_run();
    assert_eq!(path.nodes.len(), 2);
    device.commit(&run, id(1), run.turn, tool_call("c1", false));
    assert_eq!(device.view().run, RunView::Tool);
    device.disconnect();
    assert_eq!(device.view().run, RunView::Idle);
    device.connect(true);
    assert!(device.taken().is_empty());
    assert_eq!(device.outcomes(), [interrupted()]);
    let path = device.path(&chat);
    assert!(is_error_result(path.last().unwrap(), "c1"));
    // What the lost run still said changes nothing.
    device.commit(&run, id(2), id(1), reply("Late"));
    assert_eq!(device.path(&chat).len(), path.len());

    // While a call waits for the person.
    device.send(&chat, "Once more").unwrap();
    let (path, run) = device.take_run();
    let call = id(3);
    assert!(is_error_result(&path.nodes[3].payload, "c1"));
    device.commit(&run, call, run.turn, tool_call("c2", true));
    let receipt = id(9);
    device.finish(&run, IncognitoOutcome::Approval { call, receipt });
    device.disconnect();
    device.connect(true);
    assert!(device.taken().is_empty());
    let path = device.path(&chat);
    assert!(is_error_result(path.last().unwrap(), "c2"));
    let approve = Intent::Approve {
        chat: chat.clone(),
        call: call.to_string(),
        allow: true,
    };
    assert!(device.act(approve).is_err());
    assert!(device.taken().is_empty());
}

/// A message sent while its home sleeps wakes it, and goes once its session
/// says it still offers incognito chats.
#[test]
fn a_message_waits_for_its_home() {
    let mut device = Device::new(true);
    let chat = device.start();
    device.disconnect();
    let text = "Tide?".to_owned();
    let draft = Intent::SetIncognitoDraft {
        chat: chat.clone(),
        text,
    };
    device.act(draft).unwrap();
    let sends = Intent::SendIncognito { chat: chat.clone() };
    let effects = device.act(sends).unwrap();
    assert!(matches!(effects[..], [Effect::Ready { make: true, .. }]));
    assert_eq!(device.view().run, RunView::Queued);
    assert!(device.taken().is_empty());

    let effects = device.connect(true);
    assert!(effects.iter().any(|e| matches!(e, Effect::Incognito(_))));
    device.take_run();

    // A home that no longer offers it gets nothing, and the message returns.
    let chat = device.start();
    device.disconnect();
    device.send(&chat, "Tide?").unwrap();
    device.connect(false);
    assert!(device.taken().is_empty());
    assert_eq!(device.composer().text, "Tide?");
    let refused = failed(IncognitoRefusal::Unsupported);
    assert_eq!(device.outcomes(), [refused]);
}

/// A message sent as its home's session ended, before the home shows
/// another state, waits for the next session: the home isn't taken for one
/// that offers no incognito chats.
#[test]
fn a_message_waits_as_a_session_ends() {
    let mut device = Device::new(true);
    let chat = device.start();
    let online = device.state().home_views();
    let now = device.now;
    device.state().session_ended(home(), now);
    assert_eq!(device.state().home_views()[0].state, online[0].state);
    device.send(&chat, "Tide?").unwrap();
    assert_eq!(device.view().run, RunView::Queued);
    assert!(device.taken().is_empty());

    device.connect(true);
    let (path, _) = device.take_run();
    assert_eq!(path.nodes.len(), 1);
    assert!(device.outcomes().is_empty());
}

/// A session takes one path at a time, so the next chat's waits for it.
#[test]
fn chats_take_turns_to_send() {
    let mut device = Device::new(true);
    let first = device.start();
    device.send(&first, "First").unwrap();
    let second = device.start();
    device.send(&second, "Second").unwrap();

    let run_of = |request: &IncognitoRequest| match request {
        IncognitoRequest::Run { run, .. } => run.chat.to_string(),
        _ => panic!("A run"),
    };
    let piece = device.taken_one();
    device.take_piece(&piece);
    let [run, piece] = &device.taken()[..] else {
        panic!("A run, and the next path's piece");
    };
    assert_eq!(run_of(run), first);
    device.take_piece(piece);
    assert_eq!(run_of(&device.taken_one()), second);
    assert_eq!(device.rows().len(), 2);
}

/// A stop ends a turn: a message that never ran returns to the draft, a run
/// shows stopping until its home says it stopped, and a paused one ends.
#[test]
fn a_stop_ends_the_turn() {
    let mut device = Device::new(true);
    let chat = device.start();
    let stop = Intent::Stop { chat: chat.clone() };

    device.send(&chat, "Tide?").unwrap();
    device.taken();
    device.act(stop.clone()).unwrap();
    assert!(device.taken().is_empty());
    assert_eq!(device.composer().text, "Tide?");
    assert!(device.path(&chat).is_empty());

    device.send(&chat, "Tide?").unwrap();
    let (_, run) = device.take_run();
    device.act(stop.clone()).unwrap();
    assert_eq!(device.view().run, RunView::Stopping);
    let stops = IncognitoRequest::Stop {
        chat: run.chat,
        turn: run.turn,
    };
    assert!(device.taken_one() == stops);
    // Again, it sends nothing more.
    device.act(stop.clone()).unwrap();
    assert!(device.taken().is_empty());
    device.finish(&run, IncognitoOutcome::Stopped);
    assert_eq!(device.view().run, RunView::Idle);
    assert_eq!(device.outcomes(), [TurnOutcome::Stopped]);

    device.send(&chat, "List them").unwrap();
    let (_, run) = device.take_run();
    let (call, receipt) = (id(1), id(9));
    device.commit(&run, call, run.turn, tool_call("c1", true));
    device.finish(&run, IncognitoOutcome::Approval { call, receipt });
    device.act(stop).unwrap();
    assert_eq!(device.view().run, RunView::Idle);
    assert!(matches!(device.taken_one(), IncognitoRequest::Stop { .. }));
    let path = device.path(&chat);
    assert!(is_error_result(path.last().unwrap(), "c1"));
}

/// An end drops the chat at once and stops its run. What the home says of
/// it after changes nothing.
#[test]
fn an_end_drops_the_chat() {
    let mut device = Device::new(true);
    let chat = device.start();
    attach(&mut device, &chat, 100).unwrap();
    let image = device.composer().images[0].hash.clone();
    device.send(&chat, "Tide?").unwrap();
    let (_, run) = device.take_run();
    device.event(IncognitoEvent::Delta {
        chat: run.chat,
        turn: run.turn,
        item: id(1),
        field: DeltaField::Text,
        text: "At".to_owned(),
    });
    device.blocks();
    assert!(device.state().incognito.file(&image).is_some());

    let end = Intent::EndIncognito { chat: chat.clone() };
    device.act(end.clone()).unwrap();
    assert!(matches!(device.taken_one(), IncognitoRequest::Stop { .. }));
    let ended = |device: &mut Device| {
        assert!(device.rows().is_empty());
        assert_eq!(device.state().open, None);
        assert!(device.state().live.is_empty());
        assert!(device.state().turn_ends.is_empty());
        assert!(device.state().titles.is_empty());
        assert!(device.state().markdown.is_empty());
        assert!(device.state().incognito.file(&image).is_none());
    };
    ended(&mut device);
    device.answer(&run, id(1), "At three.");
    ended(&mut device);
    assert!(device.act(end).is_err());
}

/// A file that a tool gave is never looked for in the blob store: each view
/// names it as the chat's own, in a card as in a plain call.
#[test]
fn a_tool_gives_files_of_the_chat() {
    let mut device = Device::new(true);
    let chat = device.start();
    device.send(&chat, "Show me").unwrap();
    let (_, run) = device.take_run();
    let blob = BlobRef {
        hash: BlobHash::from_array([7; 32]),
        name: None,
        media_type: "image/png".to_owned(),
        size: 100,
        rest: Default::default(),
    };
    let calls = [
        (
            "show_pictures",
            r#"{"pictures":[{"url":"https://cdn.example/1.png"}]}"#,
            r#"{"shown":[1],"not_shown":[]}"#,
        ),
        (
            "show_products",
            r#"{"products":[{"name":"Mug","link":"https://shop.example/mug",
                "picture":"https://cdn.example/1.png"}]}"#,
            r#"{"shown":[1],"not_shown":[]}"#,
        ),
        (
            "show_places",
            r#"{"places":[{"name":"Court",
                "picture":"https://cdn.example/1.png"}]}"#,
            r#"{"shown":[1],"not_shown":[]}"#,
        ),
        ("read", r#"{"path":"a.png"}"#, "An image"),
    ];
    device.event(IncognitoEvent::Picture {
        chat: run.chat,
        turn: run.turn,
        hash: blob.hash,
        data: png(100),
    });
    let mut parent = run.turn;
    for (n, (name, input, said)) in (1..).step_by(2).zip(calls) {
        let call = format!("c{n}");
        let asked = Payload::ToolCall {
            call: call.clone(),
            name: name.to_owned(),
            input: input.to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        device.commit(&run, id(n), parent, asked);
        let text = said.to_owned();
        let output =
            vec![Part::Text { text }, Part::Blob { blob: blob.clone() }];
        let is_error = false;
        let result = Payload::ToolResult {
            call,
            output,
            is_error,
        };
        device.commit(&run, id(n + 1), id(n), result);
        parent = id(n + 1);
    }

    // The bytes that the home sent come from memory.
    let hash = blob.hash.to_string();
    let name = Image::name(&hash);
    let file = |device: &mut Device| device.state().incognito.file(&name);
    assert_eq!(*file(&mut device).unwrap(), png(100));

    let blocks = device.blocks();
    assert!(matches!(
        &blocks[1..],
        [
            BlockContent::Pictures { .. },
            BlockContent::Products { .. },
            BlockContent::Places { .. },
            BlockContent::ToolCall { .. },
        ]
    ));
    let shown = serde_json::to_string(&blocks).unwrap();
    assert_eq!(shown.matches(&hash).count(), calls.len());
    assert_eq!(shown.matches(&name).count(), calls.len());

    // The next path names them, and carries none. They go with the chat.
    device.finish(&run, IncognitoOutcome::Done);
    device.send(&chat, "Which is best?").unwrap();
    let (path, _) = device.take_run();
    assert_eq!(path.nodes.len(), 2 + 2 * calls.len());
    assert!(path.images.is_empty());
    device.act(Intent::EndIncognito { chat }).unwrap();
    assert!(file(&mut device).is_none());
}

/// Each refusal says its own sentence. One before any answer returns the
/// message and its images to the draft, before what was written since.
#[test]
fn a_refusal_keeps_the_draft() {
    let refusals = [
        IncognitoRefusal::Unsupported,
        IncognitoRefusal::TooLarge,
        IncognitoRefusal::Path,
        IncognitoRefusal::Attachment,
        IncognitoRefusal::Busy,
        IncognitoRefusal::Approval,
        IncognitoRefusal::Checking,
        IncognitoRefusal::Model,
        IncognitoRefusal::NoCredit,
        IncognitoRefusal::Turn,
        IncognitoRefusal::Unknown,
    ];
    for why in refusals {
        // Of the path.
        let mut device = Device::new(true);
        let chat = device.start();
        attach(&mut device, &chat, 100).unwrap();
        device.send(&chat, "Tide?").unwrap();
        let IncognitoRequest::Path { transfer, .. } = device.taken_one() else {
            panic!("A piece of a path");
        };
        let more = Intent::SetIncognitoDraft {
            chat: chat.clone(),
            text: "And".to_owned(),
        };
        device.act(more).unwrap();
        device.event(IncognitoEvent::PathRefused { transfer, why });
        assert_eq!(device.outcomes(), [failed(why)]);
        assert_eq!(device.composer().text, "Tide?\n\nAnd");
        assert_eq!(device.composer().images.len(), 1);
        assert!(device.path(&chat).is_empty());
        assert!(device.taken().is_empty());

        // Of the run, as it starts or as it fails.
        let refused = |run: &IncognitoRun| IncognitoEvent::Refused {
            chat: run.chat,
            turn: run.turn,
            why,
        };
        let failing = |run: &IncognitoRun| IncognitoEvent::Finished {
            chat: run.chat,
            turn: run.turn,
            outcome: IncognitoOutcome::Failed { why },
        };
        for ends in [&refused as &dyn Fn(&_) -> _, &failing] {
            device.send(&chat, "Tide?").unwrap();
            assert!(device.outcomes().is_empty());
            let (_, run) = device.take_run();
            device.event(ends(&run));
            assert_eq!(device.outcomes(), [failed(why)]);
            assert_eq!(device.composer().text, "Tide?");
            assert_eq!(device.view().run, RunView::Idle);
        }

        // After an answer, the message stays where it is.
        device.send(&chat, "Tide?").unwrap();
        let (_, run) = device.take_run();
        device.commit(&run, id(1), run.turn, tool_call("c1", false));
        device.event(failing(&run));
        assert_eq!(device.composer().text, "");
        assert_eq!(device.path(&chat).len(), 3);
    }
}

/// An event this version doesn't know is ignored. An outcome it doesn't
/// know ends the turn as interrupted, and a refusal it doesn't know says
/// that the home refused.
#[test]
fn takes_what_a_newer_home_says() {
    let mut device = Device::new(true);
    let chat = device.start();
    device.send(&chat, "Tide?").unwrap();
    let (_, run) = device.take_run();
    device.event(IncognitoEvent::Unknown);
    let parsed = serde_json::from_value::<IncognitoEvent>(
        serde_json::json!({ "kind": "later", "chat": run.chat }),
    );
    device.event(parsed.unwrap());
    assert_eq!(device.view().run, RunView::Thinking);

    device.commit(&run, id(1), run.turn, reply("At three."));
    device.finish(&run, IncognitoOutcome::Unknown);
    assert_eq!(device.outcomes(), [interrupted()]);
    assert_eq!(device.path(&chat).len(), 2);

    device.send(&chat, "Again").unwrap();
    let (_, run) = device.take_run();
    let why =
        serde_json::from_value::<IncognitoRefusal>("later".into()).unwrap();
    device.finish(&run, IncognitoOutcome::Failed { why });
    let message = "The home refused the incognito request.".to_owned();
    let refused = TurnOutcome::Failed { message };
    assert!(device.outcomes().contains(&refused));
}

/// A node that doesn't follow the path, or an approval of another call, ends
/// the turn and stops it at home.
#[test]
fn a_turn_that_does_not_fit_ends() {
    let mut device = Device::new(true);
    let chat = device.start();
    device.send(&chat, "Tide?").unwrap();
    let (_, run) = device.take_run();
    device.commit(&run, id(2), id(1), reply("From elsewhere"));
    assert!(matches!(device.taken_one(), IncognitoRequest::Stop { .. }));
    assert_eq!(device.outcomes(), [interrupted()]);
    assert_eq!(device.path(&chat).len(), 1);

    device.send(&chat, "Again").unwrap();
    let (_, run) = device.take_run();
    device.commit(&run, id(3), run.turn, tool_call("c1", false));
    let (call, receipt) = (id(3), id(9));
    device.finish(&run, IncognitoOutcome::Approval { call, receipt });
    assert!(matches!(device.taken_one(), IncognitoRequest::Stop { .. }));
    assert_eq!(device.view().run, RunView::Idle);
}

/// A path over the limit, both layers of base64 counted, is refused before
/// any of it goes, and the draft stays. One just under it goes in pieces.
#[test]
fn a_path_over_the_limit_stays() {
    let mut device = Device::new(true);
    let chat = device.start();
    // Nine sixteenths of the limit would fill it with no nodes at all.
    let most = MAX_INCOGNITO_PATH_LEN / 16 * 9;
    let alone = attach(&mut device, &chat, most + 1).unwrap_err();
    assert_eq!(alone.kind, ErrorKind::TooLarge);
    let half = most / 2;
    attach(&mut device, &chat, half).unwrap();
    attach(&mut device, &chat, half).unwrap();
    let refused = device.send(&chat, "Tide?").unwrap_err();
    let too_large = IncognitoRefusal::TooLarge.to_string();
    assert_eq!(refused.message, too_large);
    assert!(device.taken().is_empty());
    assert_eq!(device.composer().text, "Tide?");
    assert_eq!(device.composer().images.len(), 2);
    assert!(device.path(&chat).is_empty());
    assert_eq!(device.view().run, RunView::Idle);

    let image = device.composer().images[1].hash.clone();
    let remove = Intent::RemoveIncognitoImage {
        chat: chat.clone(),
        image,
    };
    device.act(remove).unwrap();
    attach(&mut device, &chat, half - (1 << 17)).unwrap();
    device.send(&chat, "Tide?").unwrap();
    let (path, _) = device.take_run();
    assert_eq!(path.images.len(), 2);
}

/// A model outside a TEE takes the person's confirmation in this chat, which
/// goes with its runs. The pick and the confirmation stay in the chat.
#[test]
fn a_model_outside_a_tee_is_confirmed() {
    let mut device = Device::direct();
    let chat = device.start();
    // An account that sends to TEEs alone refuses, and asks nothing.
    let refused = device.send(&chat, "Tide?").unwrap_err();
    assert_eq!(refused.message, TEE_ONLY_ROUTE_REFUSAL);
    assert_eq!(device.composer().confirm, None);
    let allows = Body::Privacy(Privacy::V1 {
        after: None,
        change: PrivacyChange::TeeOnly(false),
    });
    device.log.write(other_device(), allows);

    // The default asks before the first message.
    assert!(device.send(&chat, "Tide?").is_err());
    assert_eq!(device.composer().text, "Tide?");
    let asked = device.composer().confirm.expect("A warning");
    assert_eq!(asked.model, TEE);
    assert_eq!(asked.level, PrivacyLevelView::Unchecked);
    let confirm = |chat: &str, asked: &ConfirmModelView| Intent::ChooseModel {
        chat: chat.to_owned(),
        model: asked.model.clone(),
        seen: asked.seen.clone(),
        warning: ModelChoiceWarning::Confirmed,
    };
    device.act(confirm(&chat, &asked)).unwrap();
    assert_eq!(device.composer().confirm, None);
    device.send(&chat, "Tide?").unwrap();
    let (_, run) = device.take_run();
    assert_eq!(run.model, ModelId::from(TEE));
    assert!(run.privacy.confirmed);
    device.answer(&run, id(1), "At three.");

    // So does another model, as it is picked.
    let choices = device.view().model_choices;
    let choice = choices.iter().find(|choice| choice.model == ZDR).unwrap();
    assert!(choice.warns);
    let pick = |warning| Intent::ChooseModel {
        chat: chat.clone(),
        model: ZDR.to_owned(),
        seen: choice.seen.clone().unwrap(),
        warning,
    };
    assert!(device.act(pick(ModelChoiceWarning::None)).is_err());
    let suppress = ModelChoiceWarning::ConfirmedAndSuppress;
    device.act(pick(suppress)).unwrap();
    assert_eq!(device.composer().confirm, None);
    device.send(&chat, "And tomorrow?").unwrap();
    let (_, run) = device.take_run();
    assert_eq!(run.model, ModelId::from(ZDR));
    assert!(run.privacy.confirmed);

    // The next chat starts from the settings, and asks again. An answer to
    // the last chat's question doesn't count for it.
    let chat = device.start();
    assert_eq!(device.view().model.as_deref(), Some(TEE));
    assert!(device.state().privacy_restrictions().warn_on_switch);
    assert!(device.act(confirm(&chat, &asked)).is_err());
    assert!(device.composer().confirm.is_some());
    assert!(device.send(&chat, "Tide?").is_err());
    assert!(device.taken().is_empty());
}

/// An old home's status offers nothing, so no chat starts.
#[test]
fn an_old_home_offers_none() {
    let mut device = Device::new(false);
    assert!(!device.state().home_views()[0].incognito);
    let refused = device.act(Intent::StartIncognito).err().unwrap();
    let unsupported = IncognitoRefusal::Unsupported.to_string();
    assert_eq!(refused.message, unsupported);
    assert!(device.rows().is_empty());
    assert!(device.taken().is_empty());
}

/// A draft takes an image a device may draw, by its header, and no more
/// than a message does.
#[test]
fn a_draft_takes_images_alone() {
    let mut device = Device::new(true);
    let chat = device.start();
    let mut add = |media_type: &str, data: Vec<u8>| {
        let name = "a".to_owned();
        let state = device.state();
        state.attach_incognito(&chat, name, media_type, data)
    };
    assert!(add("application/pdf", png(0)).is_err());
    assert!(add("image/jpeg", png(0)).is_err());
    let apng = add("image/apng", png(0)).unwrap();
    assert_eq!(apng.media_type, "image/png");
    while add("image/png", png(0)).is_ok() {}
    let images = device.composer().images.len();
    assert_eq!(images, MAX_ATTACHMENTS);

    let ended = ChatId::from_rng(&mut SysRng::new());
    let refused = attach(&mut device, &ended.to_string(), 0);
    assert!(refused.is_err());
}
