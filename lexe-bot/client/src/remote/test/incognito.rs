//! Incognito chats through the real client, its stores and a fake home: what
//! the home gets, and that nothing of a chat reaches anything else.

use futures_util::future;
use lexe_bot_core::{
    enclave::{EnclaveCheck, Enclaves},
    log::{BlobRef, Part},
    session::{
        BrowserControlOutcome, BrowserControlState, BrowserFrameOutcome,
        BrowserInput, BrowserViewState, IncognitoEvent, IncognitoOutcome,
        IncognitoPath, IncognitoRequest, IncognitoRun,
    },
};
use rusqlite::types::Value as Sql;

use super::{live_view::jpeg, *};
use crate::{
    incognito::{INTERRUPTED, Image},
    intent::ModelChoiceWarning,
    live_view::{LiveInput, LiveView, LiveViewEvent},
    verification::EnclaveChecks,
    view::{AttachmentView, ExportParts, SearchView},
};

/// What is private in a chat, each to be found nowhere but there.
const DRAFT: &str = "unsent-private-words";
const TEXT: &str = "typed-private-words";
const IMAGE: &str = "image-private-bytes";
const INPUT: &str = "input-private-words";
const OUTPUT: &str = "output-private-words";
const REPLY: &str = "reply-private-words";
const TITLE: &str = "title-private-words";
const PICTURE: &str = "picture-private-bytes";
const HOST: &str = "host-private.example";
const PAGE: &str = "page-private-words";
const FRAME: &str = "frame-private-bytes";

/// Rows of the platform's databases, each with its table's name.
type Rows = Vec<(String, Vec<Sql>)>;

/// A device whose home offers incognito chats, with a saved chat open.
struct Device {
    client: Client,
    platform: Arc<TestPlatform>,
    watch: Watch,
    home: HomeId,
    saved: ChatId,
    /// What the home's sessions received, and are to send.
    received: Arc<Mutex<Vec<ToHome>>>,
    sends: Arc<Mutex<Vec<ToClient>>>,
}

impl Device {
    async fn open(incognito: bool) -> Self {
        let (client, platform, mut watch) = signed_up_with_credit().await;
        let home = cloud_home(&platform).await;
        let (saved, _, _) =
            an_answered_chat(&client, &platform, &mut watch, home).await;
        let mut device = Self {
            client,
            platform,
            watch,
            home,
            saved,
            received: Arc::default(),
            sends: Arc::default(),
        };
        device.home_up(incognito, true).await;
        device
    }

    /// Brings the home up, which takes each piece of a path as it comes if it
    /// `takes` them.
    async fn home_up(&mut self, incognito: bool, takes: bool) {
        let mut greeting = FakeLexebot::greeting();
        if let ToClient::Status {
            incognito: offers,
            enclaves,
            ..
        } = &mut greeting[0]
        {
            *offers = incognito;
            *enclaves = Some(Enclaves {
                models: EnclaveCheck::Checking,
                search: None,
            });
        }
        lexebot_greets(&self.platform, &self.client, self.home, greeting);
        {
            let mut servers = self.platform.servers();
            let lexebot = servers.lexebots.get_mut(&self.home).unwrap();
            if takes {
                lexebot.answer = Some(Arc::new(takes_piece));
            }
            self.received = lexebot.received.clone();
            self.sends = lexebot.sends.clone();
        }
        let id = self.home.to_string();
        let ready = move |w: &Watch| {
            let home = w.homes.iter().find(|home| home.id == id);
            home.is_some_and(|home| {
                home.incognito == incognito
                    && matches!(home.state, HomeState::Online { .. })
            })
        };
        self.watch.until("the home online", ready).await;
    }

    /// Ends the home's session, as the home falls asleep.
    async fn home_down(&mut self) {
        {
            let mut servers = self.platform.servers();
            servers.lexebots.remove(&self.home);
            servers.asleep = true;
        }
        let asleep = state_is(self.home, HomeState::Asleep);
        self.watch.until("the home asleep", asleep).await;
    }

    /// Starts an incognito chat, which opens, and returns its id.
    async fn start(&mut self) -> String {
        self.client.dispatch(Intent::StartIncognito);
        let opened = |w: &Watch| {
            let chat = w.chat.as_ref();
            chat.is_some_and(|chat| chat.incognito.is_some())
        };
        self.watch.until("an incognito chat", opened).await;
        self.watch.chat.as_ref().unwrap().id.clone()
    }

    fn write(&self, chat: &str, text: &str) {
        self.client.dispatch(Intent::SetIncognitoDraft {
            chat: chat.to_owned(),
            text: text.to_owned(),
        });
    }

    /// Confirms the model that the open chat asks about, if it asks.
    fn confirm(&self, chat: &str) {
        let asked = self.client.inner().read(|state| {
            let account = state.session.account().unwrap();
            account.state.chat_view()?.incognito?.confirm
        });
        if let Some(asked) = asked {
            self.client.dispatch(Intent::ChooseModel {
                chat: chat.to_owned(),
                model: asked.model,
                seen: asked.seen,
                warning: ModelChoiceWarning::ConfirmedAndSuppress,
            });
        }
    }

    fn send(&self, chat: &str, text: &str) {
        self.confirm(chat);
        self.write(chat, text);
        self.client.dispatch(Intent::SendIncognito {
            chat: chat.to_owned(),
        });
    }

    /// The private requests the home received since it came up.
    fn requests(&self) -> Vec<IncognitoRequest> {
        let received = self.received.lock().unwrap();
        let requests = received.iter().filter_map(|message| match message {
            ToHome::Incognito { request } => Some(request.clone()),
            _ => None,
        });
        requests.collect()
    }

    /// Waits for the private request `n` that isn't a piece, from 0.
    async fn request(&self, n: usize) -> IncognitoRequest {
        let found = || {
            let requests = self.requests().into_iter();
            requests
                .filter(|r| !matches!(r, IncognitoRequest::Path { .. }))
                .nth(n)
        };
        poll_until("a private request", async || found().is_some()).await;
        found().unwrap()
    }

    /// Waits for the home's run `n`, as [`Self::request`] counts.
    async fn run(&self, n: usize) -> IncognitoRun {
        match self.request(n).await {
            IncognitoRequest::Run { run, .. } => run,
            _ => panic!("A run"),
        }
    }

    fn event(&self, event: IncognitoEvent) {
        let message = ToClient::Incognito { event };
        self.sends.lock().unwrap().push(message);
    }

    /// The home commits `payload` after `parent` in `run`'s turn.
    fn commit(
        &self,
        run: &IncognitoRun,
        parent: NodeId,
        payload: Payload,
    ) -> NodeId {
        let id = NodeId::from_rng(&mut SysRng::new());
        let node = Node {
            id,
            chat: run.chat,
            parent: Some(parent),
            at: self.platform.now_ms(),
            re: None,
            payload,
            harness: None,
        };
        let (chat, turn) = (run.chat, run.turn);
        self.event(IncognitoEvent::Node { chat, turn, node });
        id
    }

    fn finish(&self, run: &IncognitoRun, outcome: IncognitoOutcome) {
        let (chat, turn) = (run.chat, run.turn);
        self.event(IncognitoEvent::Finished {
            chat,
            turn,
            outcome,
        });
    }

    /// Has `run` call its browser after `parent`, and waits until the open
    /// chat shows that it has one.
    async fn browse(&mut self, run: &IncognitoRun, parent: NodeId) -> NodeId {
        let call = Payload::ToolCall {
            call: "b1".to_owned(),
            name: "browser_open".to_owned(),
            input: json!({ "url": format!("https://{HOST}/") }).to_string(),
            gate: None,
            reason: None,
            preview: None,
        };
        let call = self.commit(run, parent, call);
        self.watch
            .until("the browser", |w| offers_view(w) == [true; 2])
            .await;
        call
    }

    /// The live view's requests received, each with the chat it names.
    fn view_requests(&self) -> Vec<(u64, ChatId)> {
        let received = self.received.lock().unwrap();
        let requests = received.iter().filter_map(|message| match message {
            ToHome::BrowserFrame { request, chat, .. }
            | ToHome::BrowserControl { request, chat, .. } =>
                Some((*request, *chat)),
            _ => None,
        });
        requests.collect()
    }

    /// Waits for the live view's request `n`, from 0, and returns its number.
    async fn view_request(&self, n: usize) -> u64 {
        let asked = async || self.view_requests().len() > n;
        poll_until("a live view's request", asked).await;
        self.view_requests()[n].0
    }

    fn answer_frame(&self, request: u64, outcome: BrowserFrameOutcome) {
        let answer = ToClient::BrowserFrame { request, outcome };
        self.sends.lock().unwrap().push(answer);
    }

    /// Has the home answer the live view's request `n` with [`page`], which
    /// `view` shows.
    async fn draws(&self, view: &LiveView, n: usize) {
        let answer = async {
            let request = self.view_request(n).await;
            self.answer_frame(request, page(n as u64));
        };
        let shown = tokio::time::timeout(WAIT, view.next());
        let (shown, ()) = future::join(shown, answer).await;
        let Ok(LiveViewEvent::Frame { data, view, .. }) = shown else {
            panic!("A frame: {shown:?}");
        };
        assert!(holds(&data, FRAME));
        assert_eq!(view.host.as_deref(), Some(HOST));
        assert_eq!(view.title, PAGE);
    }

    /// Waits until the open chat's turn is at `run`, as the client has it: the
    /// last view sent may be from before the turn began.
    async fn until_run(&mut self, run: RunView) {
        let open = || {
            self.client.inner().read(|state| {
                let account = state.session.account()?;
                account.state.chat_view().map(|chat| chat.run)
            })
        };
        let what = format!("{run:?}");
        poll_until(&what, async || open() == Some(run)).await;
        self.watch.apply_sent();
    }

    /// Every row that the device keeps.
    async fn rows(&self) -> Rows {
        self.platform.native.rows().await
    }

    /// Waits for the client to have read, sent and kept all there is, so that
    /// only what comes next changes what it keeps.
    async fn settle(&mut self) {
        let account = Writer::of(&self.client).account;
        let platform = self.platform.clone();
        poll_until("a settled device", async || {
            // The client keeps these in tasks of their own: when its check of
            // the home's key deposit ended, the home's report of its
            // checkers, and the credit.
            let (checked, report) = self.client.inner().read(|state| {
                let state = &state.session.account().unwrap().state;
                let checked = state.deposit_check.working.is_none();
                (checked, state.verification.enclaves.clone())
            });
            let load =
                async |key: &str| platform.load(key.to_owned()).await.unwrap();
            let kept = load(EnclaveChecks::KEY).await;
            let reported =
                kept.and_then(|kept| EnclaveChecks::kept(&kept)) == report;
            if !checked || !reported || load(Ctx::CREDIT).await.is_none() {
                return false;
            }

            let logged = platform.servers().logs[&account].len();
            let rows = platform.native.rows().await;
            let kept = rows.iter().filter(|(table, _)| table == "replica");
            let sent = !rows.iter().any(|(_, row)| is_outbox(row));
            kept.count() == logged && sent
        })
        .await;
    }

    /// Renames the saved chat, and waits until the log has it: what the
    /// client was to write or send before, it did by then.
    async fn pass(&mut self) {
        let account = Writer::of(&self.client).account;
        let logged = self.platform.servers().logs[&account].len();
        self.client.dispatch(Intent::Rename {
            chat: self.saved.to_string(),
            title: "Renamed".to_owned(),
        });
        log_holds(&self.platform, account, logged + 1).await;
        self.settle().await;
    }

    /// Checks that nothing of a chat with `ids` is in any row, in any value
    /// ever stored, or in what the servers and the home's other messages got.
    async fn holds_nothing(&self, ids: &[String]) {
        let words = [
            DRAFT, TEXT, IMAGE, INPUT, OUTPUT, REPLY, TITLE, PICTURE, HOST,
            PAGE, FRAME,
        ];
        let secrets = words
            .into_iter()
            .chain(ids.iter().map(String::as_str))
            .collect::<Vec<_>>();
        let clear = |what: &str, bytes: &[u8]| {
            for secret in &secrets {
                assert!(!holds(bytes, secret), "{secret} in {what}");
            }
        };
        for (table, row) in self.rows().await {
            for value in row {
                match value {
                    Sql::Text(text) => clear(&table, text.as_bytes()),
                    Sql::Blob(bytes) => clear(&table, &bytes),
                    _ => (),
                }
            }
        }
        for value in &*self.platform.written.lock().unwrap() {
            clear("a stored value", value);
        }
        for message in &*self.received.lock().unwrap() {
            let mut message = message.clone();
            match &mut message {
                ToHome::Incognito { .. } => continue,
                // An ask names its chat, and nothing else of it.
                ToHome::BrowserFrame { chat, .. } =>
                    *chat = ChatId::from_rng(&mut SysRng::new()),
                _ => (),
            }
            let json = serde_json::to_vec(&message).unwrap();
            clear("another message", &json);
        }
        let servers = self.platform.servers();
        for url in &servers.urls {
            clear("a URL", url.as_bytes());
        }
        for body in &servers.bodies {
            clear("a request", body);
        }
    }
}

/// The home's answer to each piece of a path: it has it.
fn takes_piece(message: &ToHome) -> Option<ToClient> {
    let ToHome::Incognito {
        request:
            IncognitoRequest::Path {
                transfer,
                offset,
                data,
                ..
            },
    } = message
    else {
        return None;
    };
    let event = IncognitoEvent::PathTaken {
        transfer: *transfer,
        taken: offset + data.len(),
    };
    Some(ToClient::Incognito { event })
}

/// Frame `seq` of a page of the agent's.
fn page(seq: u64) -> BrowserFrameOutcome {
    let control = BrowserControlState::None;
    BrowserFrameOutcome::Frame {
        seq,
        data: [&jpeg(640)[..], FRAME.as_bytes()].concat(),
        width: 1280,
        height: 800,
        view: BrowserViewState::new(Some(HOST), PAGE, control, false),
    }
}

/// Whether the open chat, if any, offers the view of its browser, on its
/// header and on a call.
fn offers_view(w: &Watch) -> [bool; 2] {
    let Some(chat) = &w.chat else {
        return [false; 2];
    };
    let watched = w.blocks.iter().any(|block| {
        matches!(block.content, BlockContent::ToolCall { watch: true, .. })
    });
    [chat.browser, watched]
}

fn is_outbox(row: &[Sql]) -> bool {
    matches!(&row[0], Sql::Text(key) if key.starts_with("outbox/"))
}

/// The paths that `requests` carry, in order.
fn paths(requests: &[IncognitoRequest]) -> Vec<IncognitoPath> {
    let mut paths = Vec::new();
    let mut path = Vec::new();
    for request in requests {
        if let IncognitoRequest::Path {
            offset, data, last, ..
        } = request
        {
            path.truncate(*offset);
            path.extend_from_slice(data);
            if *last {
                paths.push(serde_json::from_slice(&path).unwrap());
            }
        }
    }
    paths
}

/// A PNG of 1 by 1 pixels as its header says, with [`IMAGE`] in it.
fn png(len: usize) -> Vec<u8> {
    let mut png =
        b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01".to_vec();
    png.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    png.extend(b"\0\0\0\0IDAT\0\0\0\0");
    png.extend(IMAGE.as_bytes());
    png.resize(len.max(png.len()), 0);
    png
}

fn reply(text: &str) -> Payload {
    Payload::Assistant {
        text: text.to_owned(),
        reasoning: None,
        model: ModelId::from("kimi-k3"),
        usage: None,
    }
}

fn says_interrupted(w: &Watch) -> bool {
    w.blocks.iter().any(|block| {
        matches!(
            &block.content,
            BlockContent::TurnEnd {
                outcome: TurnOutcome::Failed { message },
                ..
            } if message == INTERRUPTED
        )
    })
}

/// A chat's whole life leaves every store as it was, and reaches only its
/// home: a draft, an image, a stream, a gated call with its approval, the
/// view of its browser, a stop and the end.
#[tokio::test(start_paused = true)]
async fn nothing_of_a_chat_is_kept() {
    let mut device = Device::open(true).await;
    device.settle().await;
    #[cfg(feature = "tape")]
    let mut tap = device.client.tap().unwrap();
    let before = device.rows().await;
    let logs = device.platform.servers().logs.clone();
    let blobs = device.platform.servers().blobs.len();

    let chat = device.start().await;
    let name = "tide.png".to_owned();
    let image = device
        .client
        .attach_incognito(&chat, name, "image/png", png(0))
        .unwrap();
    device.send(&chat, TEXT);
    let run = device.run(0).await;
    device.write(&chat, DRAFT);
    device.event(IncognitoEvent::Delta {
        chat: run.chat,
        turn: run.turn,
        item: NodeId::from_rng(&mut SysRng::new()),
        field: DeltaField::Text,
        text: REPLY.to_owned(),
    });
    let streams = |w: &Watch| {
        let blocks = w.blocks.iter();
        let mut blocks = blocks.map(|block| &block.content);
        blocks.any(|block| matches!(block, BlockContent::Assistant { .. }))
    };
    device.watch.until("the stream", streams).await;

    let said = device.commit(&run, run.turn, reply(REPLY));
    let tool_call = Payload::ToolCall {
        call: "c1".to_owned(),
        name: "shell".to_owned(),
        input: json!({ "command": INPUT }).to_string(),
        gate: Some(Gate::SignedApproval),
        reason: None,
        preview: None,
    };
    let call = device.commit(&run, said, tool_call);
    let receipt = NodeId::from_rng(&mut SysRng::new());
    device.finish(&run, IncognitoOutcome::Approval { call, receipt });
    device.until_run(RunView::WaitingApproval).await;
    device.client.dispatch(Intent::Approve {
        chat: chat.clone(),
        call: call.to_string(),
        allow: true,
    });
    let IncognitoRequest::Approve {
        receipt: received,
        allow: true,
        sig: Some(sig),
        ..
    } = device.request(1).await
    else {
        panic!("A signed approval");
    };
    assert_eq!(received, receipt);
    let approval = Payload::Approval {
        call,
        allow: true,
        sig: None,
    };
    let approval = device.commit(&run, call, approval);
    let picture = BlobRef {
        hash: BlobHash::from_array([7; 32]),
        name: None,
        media_type: "image/png".to_owned(),
        size: PICTURE.len() as u64,
        rest: Default::default(),
    };
    let result = Payload::ToolResult {
        call: "c1".to_owned(),
        output: vec![
            Part::Text {
                text: OUTPUT.to_owned(),
            },
            Part::Blob {
                blob: picture.clone(),
            },
        ],
        is_error: false,
    };
    device.event(IncognitoEvent::Picture {
        chat: run.chat,
        turn: run.turn,
        hash: picture.hash,
        data: PICTURE.into(),
    });
    let result = device.commit(&run, approval, result);
    device.until_run(RunView::Thinking).await;
    let browsed = device.browse(&run, result).await;
    let view = device.client.live_view(&chat, 800).unwrap();
    device.draws(&view, 0).await;
    device.draws(&view, 1).await;
    device.client.dispatch(Intent::Stop { chat: chat.clone() });
    assert!(matches!(
        device.request(2).await,
        IncognitoRequest::Stop { .. }
    ));
    device.finish(&run, IncognitoOutcome::Stopped);
    device.until_run(RunView::Idle).await;
    assert!(matches!(view.next().await, LiveViewEvent::Closed { .. }));
    let paths = paths(&device.requests());
    assert_eq!(paths.len(), 2);
    assert!(holds(&paths[0].images[0].data, IMAGE));

    // The client shows the image and the picture from memory until the chat
    // ends.
    let shown = device.client.attached_picture(image.clone()).await;
    assert_eq!(shown, Ok(png(0)));
    let drawn = Image::name(picture.hash);
    let shown = device.client.download(drawn.clone()).await;
    assert_eq!(shown, Ok(PICTURE.into()));
    device
        .client
        .dispatch(Intent::EndIncognito { chat: chat.clone() });
    let ended = |w: &Watch| {
        w.chat.is_none() && w.chats.iter().all(|chat| !chat.incognito)
    };
    device.watch.until("the end", ended).await;
    assert!(device.client.attached_picture(image.clone()).await.is_err());
    assert!(device.client.download(drawn).await.is_err());

    assert_eq!(device.rows().await, before);
    assert_eq!(device.platform.servers().logs, logs);
    assert_eq!(device.platform.servers().blobs.len(), blobs);
    #[cfg(feature = "tape")]
    assert!(tap.next().now_or_never().is_none());

    device.pass().await;
    let nodes = [run.turn, said, call, receipt, approval, result, browsed];
    let mut ids = nodes.map(|id| id.to_string()).to_vec();
    ids.extend([chat, image.hash]);
    ids.extend([picture.hash.to_string(), sig.to_string()]);
    device.holds_nothing(&ids).await;
}

/// The view of a run's browser closes as the run ends, however it ends. It
/// shows no frame that comes later, and the client asks for none, offers no
/// view and opens none.
#[tokio::test(start_paused = true)]
async fn a_runs_browser_closes_with_it() {
    #[derive(Copy, Clone, Debug, PartialEq)]
    enum Ending {
        Done,
        Approval,
        End,
        LostSession,
        Lock,
        SignOut,
    }
    let endings = [
        Ending::Done,
        Ending::Approval,
        Ending::End,
        Ending::LostSession,
        Ending::Lock,
        Ending::SignOut,
    ];
    for ending in endings {
        let mut device = Device::open(true).await;
        let chat = device.start().await;
        device.send(&chat, TEXT);
        let run = device.run(0).await;
        assert!(device.client.live_view(&chat, 800).is_err());
        let call = device.browse(&run, run.turn).await;
        let view = device.client.live_view(&chat, 800).unwrap();
        device.draws(&view, 0).await;

        // The run ends with an ask in flight.
        let asking = view.clone();
        let next = tokio::spawn(async move { asking.next().await });
        let asked = device.view_request(1).await;
        match ending {
            Ending::Done => device.finish(&run, IncognitoOutcome::Done),
            Ending::Approval => {
                let result = Payload::ToolResult {
                    call: "b1".to_owned(),
                    output: Vec::new(),
                    is_error: false,
                };
                let result = device.commit(&run, call, result);
                let gated = Payload::ToolCall {
                    call: "c1".to_owned(),
                    name: "shell".to_owned(),
                    input: json!({ "command": INPUT }).to_string(),
                    gate: Some(Gate::Approval),
                    reason: None,
                    preview: None,
                };
                let call = device.commit(&run, result, gated);
                let receipt = NodeId::from_rng(&mut SysRng::new());
                let outcome = IncognitoOutcome::Approval { call, receipt };
                device.finish(&run, outcome);
            }
            Ending::End => {
                let chat = chat.clone();
                device.client.dispatch(Intent::EndIncognito { chat });
            }
            Ending::LostSession => device.home_down().await,
            Ending::Lock => device.client.dispatch(Intent::Lock),
            Ending::SignOut => device.client.dispatch(Intent::SignOut),
        }
        let closed = tokio::time::timeout(WAIT, next).await.unwrap().unwrap();
        let LiveViewEvent::Closed { why } = &closed else {
            panic!("{ending:?}: {closed:?}");
        };
        assert!(why.contains("run ended"), "{ending:?}: {why}");

        // A late frame changes nothing.
        if matches!(ending, Ending::Done | Ending::Approval | Ending::End) {
            device.answer_frame(asked, page(8));
        }
        assert_eq!(view.next().await, closed);
        assert!(view.take_control().await.is_err());
        assert!(device.client.live_view(&chat, 800).is_err());
        let offers_none = |w: &Watch| offers_view(w) == [false; 2];
        let what = format!("end of the view: {ending:?}");
        device.watch.until(&what, offers_none).await;

        let asks = match ending {
            Ending::LostSession => {
                device.home_up(true, true).await;
                0
            }
            Ending::Lock => {
                let locked = |w: &Watch| {
                    matches!(w.session, Some(SessionView::Locked { .. }))
                };
                device.watch.until("locked", locked).await;
                unlock(&device.client);
                device.watch.until("unlocked", Watch::ready).await;
                2
            }
            Ending::SignOut => {
                device.watch.until("signed out", signed_out(true)).await;
                assert_eq!(device.view_requests().len(), 2);
                continue;
            }
            Ending::Done | Ending::Approval | Ending::End => 2,
        };
        device.pass().await;
        assert!(device.client.live_view(&chat, 800).is_err());
        assert_eq!(device.view_requests().len(), asks, "{ending:?}");
        let ids = [chat, run.turn.to_string(), call.to_string()];
        device.holds_nothing(&ids).await;
    }
}

/// The person may take a run's browser, whose home hears their input. The
/// run's end drops what they typed since, and needs no give-back.
#[tokio::test(start_paused = true)]
async fn the_person_takes_a_runs_browser() {
    let mut device = Device::open(true).await;
    let chat = device.start().await;
    device.send(&chat, TEXT);
    let run = device.run(0).await;
    device.browse(&run, run.turn).await;
    let view = device.client.live_view(&chat, 800).unwrap();
    let answer = async {
        let request = device.view_request(0).await;
        let outcome = BrowserControlOutcome::Done;
        let answer = ToClient::BrowserControl { request, outcome };
        device.sends.lock().unwrap().push(answer);
    };
    let (taken, ()) = future::join(view.take_control(), answer).await;
    assert_eq!(taken, Ok(()));

    let type_in = |text: &str| {
        view.input(vec![LiveInput::Text {
            text: text.to_owned(),
        }]);
    };
    let typed = || {
        let received = device.received.lock().unwrap();
        let typed = received.iter().filter_map(|message| match message {
            ToHome::BrowserInput { chat, events } => {
                assert_eq!(*chat, run.chat);
                Some(events.clone())
            }
            _ => None,
        });
        typed.flatten().collect::<Vec<_>>()
    };
    type_in("tides");
    poll_until("the input", async || !typed().is_empty()).await;
    device.finish(&run, IncognitoOutcome::Done);
    let closed = tokio::time::timeout(WAIT, async {
        while !matches!(view.next().await, LiveViewEvent::Closed { .. }) {}
    });
    closed.await.expect("The view closes");

    let requests = device.view_requests().len();
    type_in("later");
    assert!(view.take_control().await.is_err());
    drop(view);
    let sent = [BrowserInput::Text {
        text: "tides".to_owned(),
    }];
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(typed(), sent);
    assert_eq!(device.view_requests().len(), requests);
}

/// The view of a run's browser opens on the chat's own device alone.
#[tokio::test(start_paused = true)]
async fn another_device_sees_no_browser() {
    let mut device = Device::open(true).await;
    let chat = device.start().await;
    device.send(&chat, TEXT);
    let run = device.run(0).await;
    device.browse(&run, run.turn).await;
    let view = device.client.live_view(&chat, 800).unwrap();
    device.draws(&view, 0).await;

    let account = Writer::of(&device.client).account;
    let (other, mut watch) = sign_in_elsewhere(&device.platform, account).await;
    let saved = device.saved.to_string();
    watch
        .until("the saved chat", |w| w.chats.iter().any(|c| c.id == saved))
        .await;
    let home = device.home;
    watch.until("the home", online(home)).await;
    assert!(other.live_view(&chat, 800).is_err());
    other.dispatch(Intent::OpenChat {
        chat: Some(chat.clone()),
    });
    other.dispatch(Intent::OpenChat { chat: Some(saved) });
    watch
        .until("the saved chat open", |w| w.chat.is_some())
        .await;
    assert_eq!(offers_view(&watch), [false; 2]);
    assert!(watch.chats.iter().all(|c| !c.incognito));
    assert_eq!(device.view_requests().len(), 1);
    assert_eq!(device.view_requests()[0].1, run.chat);
}

/// What reads, exports, shares or reports saved chats refuses an incognito
/// one, called directly too, and sends and keeps nothing of it.
#[tokio::test(start_paused = true)]
async fn nothing_else_reaches_a_chat() {
    let mut device = Device::open(true).await;
    let chat = device.start().await;
    device.send(&chat, TEXT);
    let run = device.run(0).await;
    let said = device.commit(&run, run.turn, reply(REPLY));
    device.finish(&run, IncognitoOutcome::Done);
    device.event(IncognitoEvent::Title {
        chat: run.chat,
        turn: run.turn,
        title: TITLE.to_owned(),
    });
    let titled =
        |w: &Watch| w.chat.as_ref().is_some_and(|chat| chat.title == TITLE);
    device.watch.until("the home's title", titled).await;
    device.until_run(RunView::Idle).await;
    device.settle().await;
    let before = device.rows().await;
    let urls = device.platform.servers().urls.len();

    let client = device.client.clone();
    let parts = ExportParts {
        details: true,
        instructions: true,
        thinking: true,
        tools: true,
    };
    assert!(client.export_chat(&chat, parts).is_err());
    let note = String::new();
    assert!(client.report_reply(said.to_string(), note).await.is_err());
    let text = "Feedback".to_owned();
    let sent = client.send_feedback(text, Vec::new(), Some(chat.clone()));
    assert!(sent.await.is_err());

    // A tool's file that the home didn't send isn't asked for.
    let file = Image::name(BlobHash::from_array([7; 32]));
    assert!(client.download(file).await.is_err());

    // Each intent of a saved chat's answers with an error.
    let (id, node) = (|| chat.clone(), || said.to_string());
    let words = || TEXT.to_owned();
    let intents = [
        Intent::Send {
            chat: Some(id()),
            text: words(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        },
        Intent::Continue { chat: id() },
        Intent::Rewind {
            chat: id(),
            node: run.turn.to_string(),
        },
        Intent::Edit {
            chat: id(),
            node: run.turn.to_string(),
            text: words(),
        },
        Intent::Regenerate {
            chat: id(),
            node: node(),
        },
        Intent::ShowBranch {
            chat: id(),
            node: node(),
        },
        Intent::Fork {
            chat: id(),
            node: Some(node()),
        },
        Intent::Rename {
            chat: id(),
            title: words(),
        },
        Intent::SetModel {
            chat: id(),
            model: "glm-5.3".to_owned(),
        },
        Intent::SetBot {
            chat: id(),
            name: Some(words()),
            color: None,
            shape: None,
            pin: None,
        },
        Intent::EndBot { chat: id() },
        Intent::Delete { chat: id() },
        Intent::AlwaysAllow {
            chat: id(),
            call: node(),
        },
        Intent::SelectModel {
            chat: id(),
            model: "glm-5.3".to_owned(),
            seen: String::new(),
        },
        Intent::ReviewSnapshot {
            chat: id(),
            through: node(),
        },
    ];
    device.watch.apply_sent();
    for intent in intents {
        let what = format!("an error for {intent:?}");
        let errors = device.watch.errors.len();
        client.dispatch(intent);
        device
            .watch
            .until(&what, |w| w.errors.len() == errors + 1)
            .await;
    }
    let servers = || device.platform.servers();
    assert!(servers().reports.is_empty());
    assert!(servers().feedback.is_empty());
    let urls = servers().urls.split_off(urls);
    let writes = ["/log/append", "/blobs", "/report", "/feedback"];
    for url in &urls {
        assert!(!writes.iter().any(|path| url.contains(path)), "{url}");
    }
    assert_eq!(device.rows().await, before);

    // A search finds the saved chat alone.
    for (query, found) in [(TEXT, 0), (REPLY, 0), (TITLE, 0), ("Hi", 1)] {
        let query = query.to_owned();
        client.dispatch(Intent::Search { query });
        let search = || {
            client.inner().read(|state| {
                let account = state.session.account().unwrap();
                let chats = account.state.chat_summaries();
                account.state.search_view(&chats)
            })
        };
        let hits = || match search() {
            SearchView::Hits { hits, .. } => Some(hits),
            _ => None,
        };
        poll_until("the hits", async || hits().is_some()).await;
        let hits = hits().unwrap();
        assert_eq!(hits.len(), found);
    }

    // Another device of the account knows nothing of it.
    let account = Writer::of(&client).account;
    let (other, mut watch) = sign_in_elsewhere(&device.platform, account).await;
    let saved = device.saved.to_string();
    watch
        .until("the saved chat", |w| w.chats.iter().any(|c| c.id == saved))
        .await;
    assert!(watch.chats.iter().all(|c| c.id == saved));
    assert!(other.export_chat(&chat, parts).is_err());
    other.dispatch(Intent::SendIncognito { chat: chat.clone() });
    watch.until("an error", |w| !w.errors.is_empty()).await;
    drop(other);

    device.pass().await;
    let ids = [chat, run.turn.to_string(), said.to_string()];
    device.holds_nothing(&ids).await;
}

/// A session lost while a run goes, or while its path does, ends the turn
/// with the notice. The chat stays in memory, the next session gets nothing
/// of it by itself, and the next message goes with the history.
#[tokio::test(start_paused = true)]
async fn a_lost_session_sends_nothing_again() {
    for mid_path in [false, true] {
        let mut device = Device::open(true).await;
        let chat = device.start().await;
        device.send(&chat, "Before");
        let run = device.run(0).await;
        device.commit(&run, run.turn, reply("Answered"));
        device.finish(&run, IncognitoOutcome::Done);
        device.until_run(RunView::Idle).await;

        if mid_path {
            // The home leaves each piece unanswered.
            device.home_down().await;
            device.home_up(true, false).await;
        }
        device.send(&chat, TEXT);
        match mid_path {
            true =>
                poll_until("a piece", async || !device.requests().is_empty())
                    .await,
            false => drop(device.run(1).await),
        }
        let rows = device.rows().await;
        device.home_down().await;
        device.watch.until("the notice", says_interrupted).await;
        device.until_run(RunView::Idle).await;
        let messages = [(true, "Before".to_owned()), (true, TEXT.to_owned())];
        assert_eq!(device.watch.messages(), messages);
        let outbox =
            |rows: &Rows| rows.iter().filter(|(_, r)| is_outbox(r)).count();
        assert_eq!(outbox(&device.rows().await), outbox(&rows));

        device.home_up(true, true).await;
        assert!(says_interrupted(&device.watch));
        device.send(&chat, "After");
        device.run(0).await;
        // The first path the new session gets is the next message's.
        let sent = paths(&device.requests());
        assert_eq!(sent.len(), 1);
        let texts = sent[0].nodes.iter().filter_map(|n| match &n.payload {
            Payload::User { text, .. } => Some(text.as_str()),
            _ => None,
        });
        assert_eq!(texts.collect::<Vec<_>>(), ["Before", TEXT, "After"]);
    }
}

/// A lock ends a chat, at rest or with its run going, and the unlock brings
/// nothing of it back. Its home hears nothing of either from the client.
#[tokio::test(start_paused = true)]
async fn a_chat_goes_with_a_lock() {
    for running in [false, true] {
        let mut device = Device::open(true).await;
        let chat = device.start().await;
        let attach = |client: &Client, name: &str| {
            let (name, data) = (name.to_owned(), png(0));
            client
                .attach_incognito(&chat, name, "image/png", data)
                .unwrap()
        };
        let sent = attach(&device.client, "sent.png");
        device.send(&chat, TEXT);
        let run = device.run(0).await;
        let said = device.commit(&run, run.turn, reply(REPLY));
        let answered = |w: &Watch| {
            let mut blocks = w.blocks.iter();
            blocks.any(|block| block.key == said.to_string())
        };
        device.watch.until("the answer", answered).await;
        if !running {
            device.finish(&run, IncognitoOutcome::Done);
            device.until_run(RunView::Idle).await;
        }
        device.write(&chat, DRAFT);
        let drafted = attach(&device.client, "drafted.png");
        for image in [&sent, &drafted] {
            let shown = device.client.attached_picture(image.clone()).await;
            assert_eq!(shown, Ok(png(0)));
        }
        device.settle().await;
        let requests = device.requests().len();

        device.client.dispatch(Intent::Lock);
        let locked = |w: &Watch| {
            matches!(w.session, Some(SessionView::Locked { error: None, .. }))
        };
        device.watch.until("locked", locked).await;
        unlock(&device.client);
        device.watch.until("unlocked", Watch::ready).await;
        let id = device.home.to_string();
        let offered = |w: &Watch| {
            w.homes.iter().any(|home| home.id == id && home.incognito)
        };
        device.watch.until("the home's offer", offered).await;

        assert!(device.watch.chats.iter().all(|c| !c.incognito));
        let intents = [
            Intent::SendIncognito { chat: chat.clone() },
            Intent::EndIncognito { chat: chat.clone() },
        ];
        for intent in intents {
            let what = format!("an error for {intent:?}");
            let errors = device.watch.errors.len();
            device.client.dispatch(intent);
            device
                .watch
                .until(&what, |w| w.errors.len() == errors + 1)
                .await;
        }
        for image in [&sent, &drafted] {
            let client = &device.client;
            assert!(client.attached_picture(image.clone()).await.is_err());
            assert!(client.download(image.hash.clone()).await.is_err());
        }

        device.pass().await;
        assert_eq!(device.requests().len(), requests);
        let ids = [chat, run.turn.to_string(), said.to_string()];
        device.holds_nothing(&ids).await;
    }
}

/// A client that starts again and one that signs out each have no incognito
/// chat, and nothing brings one back.
#[tokio::test(start_paused = true)]
async fn a_chat_goes_with_its_client() {
    let mut device = Device::open(true).await;
    let chat = device.start().await;
    device.send(&chat, TEXT);
    let run = device.run(0).await;
    device.commit(&run, run.turn, reply(REPLY));
    device.finish(&run, IncognitoOutcome::Done);
    device.until_run(RunView::Idle).await;
    device.write(&chat, DRAFT);

    let Device {
        client,
        platform,
        watch,
        saved,
        ..
    } = device;
    let (client, mut watch) = restarted(client, watch, &platform).await;
    let saved = saved.to_string();
    let shows = |w: &Watch| w.chats.iter().any(|c| c.id == saved);
    watch.until("the saved chat", shows).await;
    assert!(watch.chats.iter().all(|c| !c.incognito));
    client.dispatch(Intent::SendIncognito { chat: chat.clone() });
    watch.until("an error", |w| !w.errors.is_empty()).await;

    // Start another, and sign out of it.
    let id = watch.homes[0].id.clone();
    let offered = move |w: &Watch| {
        w.homes.iter().any(|home| home.id == id && home.incognito)
    };
    watch.until("the home's offer", offered).await;
    client.dispatch(Intent::StartIncognito);
    let listed = |w: &Watch| w.chats.iter().any(|c| c.incognito);
    watch.until("an incognito chat", listed).await;
    client.dispatch(Intent::SignOut);
    watch.until("signed out", signed_out(true)).await;
    let holds_account = client
        .inner()
        .read(|state| state.session.account().is_some());
    assert!(!holds_account);
    for (_, row) in platform.native.rows().await {
        for value in row {
            if let Sql::Blob(bytes) = value {
                assert!(!holds(&bytes, TEXT) && !holds(&bytes, DRAFT));
            }
        }
    }
}

/// A home that says nothing of incognito chats, as an old one, offers none
/// and gets no private message, and its saved chats go on as ever.
#[tokio::test(start_paused = true)]
async fn an_old_home_gets_nothing_private() {
    let mut device = Device::open(false).await;
    assert!(device.watch.homes.iter().all(|home| !home.incognito));
    device.client.dispatch(Intent::StartIncognito);
    device
        .watch
        .until("an error", |w| !w.errors.is_empty())
        .await;
    assert!(device.watch.chats.iter().all(|chat| !chat.incognito));

    let account = Writer::of(&device.client).account;
    let logged = device.platform.servers().logs[&account].len();
    device.client.dispatch(Intent::Send {
        chat: Some(device.saved.to_string()),
        text: "Saved".to_owned(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: Vec::new(),
        bot: None,
    });
    log_holds(&device.platform, account, logged + 1).await;
    let typing = Intent::Typing {
        chat: Some(device.saved.to_string()),
    };
    device.client.dispatch(typing);
    poll_until("typing", async || {
        !device.received.lock().unwrap().is_empty()
    })
    .await;
    assert!(device.requests().is_empty());
}

/// A path over a transfer's limit is refused before any piece of it goes, in
/// the spec's words, and the draft stays with its images.
#[tokio::test(start_paused = true)]
async fn a_path_too_large_is_never_sent() {
    let mut device = Device::open(true).await;
    let chat = device.start().await;
    let attach = |len: usize| -> Result<AttachmentView, ErrorView> {
        let name = "tide.png".to_owned();
        let data = png(len);
        device
            .client
            .attach_incognito(&chat, name, "image/png", data)
    };
    attach(5 << 20).unwrap();
    attach(5 << 20).unwrap();
    device.send(&chat, TEXT);
    let refused = |w: &Watch| {
        let mut errors = w.errors.iter();
        errors.any(|error| error.kind == ErrorKind::TooLarge)
    };
    device.watch.until("the refusal", refused).await;
    let draft = |w: &Watch| {
        let chat = w.chat.as_ref().and_then(|chat| chat.incognito.as_ref());
        chat.is_some_and(|c| c.text == TEXT && c.images.len() == 2)
    };
    device.watch.until("the draft", draft).await;

    // With one image fewer it goes, as the first the home gets.
    let view = device.watch.chat.as_ref().unwrap().incognito.as_ref();
    let image = view.unwrap().images[0].hash.clone();
    device.client.dispatch(Intent::RemoveIncognitoImage {
        chat: chat.clone(),
        image,
    });
    device.client.dispatch(Intent::SendIncognito { chat });
    device.run(0).await;
    let sent = paths(&device.requests());
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].images.len(), 1);
}
