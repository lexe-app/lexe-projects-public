//! A cloud home's live view: it asks for each frame in the home's session,
//! once open, and shows those that pass the pictures' check, until the home
//! closes it or never answers. It pauses once nothing happens in it, and
//! asks nothing while hidden, but keeps control. Control moves as the home
//! answers the view's own take, and the person's input goes in batches,
//! only while the view holds control.

use std::pin::pin;

use futures_util::future;
use lexe_bot_core::session::{
    BrowserControlOutcome, BrowserControlState, BrowserFrameOutcome,
    BrowserInput, BrowserViewState, KeyAct, PointerAct, PointerButton, Run,
    RunState,
};

use super::*;
use crate::live_view::{
    LiveButton, LiveControl, LiveInput, LiveKeyAct, LivePointerAct, LiveView,
    LiveViewEvent, LiveViewState,
};

/// A JPEG's header alone, of a picture `side` pixels square: all that the
/// pictures' check reads.
pub(super) fn jpeg(side: u16) -> Vec<u8> {
    let [s1, s0] = side.to_be_bytes();
    let frame = [8, s1, s0, s1, s0, 3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0];
    [&[0xFF, 0xD8, 0xFF, 0xC0, 0, 17][..], &frame].concat()
}

/// The tab, as the home shows it, titled `title` with `control`.
fn tab(title: &str, control: BrowserControlState) -> BrowserViewState {
    BrowserViewState::new(Some("shop.example"), title, control, false)
}

/// Frame `seq` of a viewport `width` CSS pixels wide, with `control`.
fn frame(
    seq: u64,
    data: Vec<u8>,
    width: u32,
    control: BrowserControlState,
) -> BrowserFrameOutcome {
    BrowserFrameOutcome::Frame {
        seq,
        data,
        width,
        height: 800,
        view: tab("Sign in", control),
    }
}

/// The view's state, as it shows `tab("Sign in", control)`.
fn shown(control: LiveControl) -> LiveViewState {
    LiveViewState {
        host: Some("shop.example".to_owned()),
        title: "Sign in".to_owned(),
        control,
        waiting: false,
    }
}

/// Asserts that `event` is a frame whose tab shows `control`.
fn shows(event: LiveViewEvent, control: LiveControl) {
    let LiveViewEvent::Frame { view, .. } = event else {
        panic!("A frame: {event:?}");
    };
    assert_eq!(view, shown(control));
}

/// A view of a new chat's tab on the cloud home, online; what the home's
/// sessions received, and are to send.
struct Opened {
    /// Kept for as long as the view.
    _client: Client,
    view: LiveView,
    chat: ChatId,
    received: Arc<Mutex<Vec<ToHome>>>,
    sends: Arc<Mutex<Vec<ToClient>>>,
}

impl Opened {
    async fn new() -> Self {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        let chat = a_chat(&client, &platform, &mut watch, home).await;
        let (received, sends) = lexebot_heard(&platform, &client, home);
        watch.until("online", online(home)).await;
        let view = client.live_view(&chat.to_string(), 800).unwrap();
        Self {
            _client: client,
            view,
            chat,
            received,
            sends,
        }
    }

    /// Has the home report the chat's run as `state`.
    fn run(&self, state: RunState) {
        let chat = self.chat;
        let run = Run {
            chat,
            state,
            error: None,
        };
        self.sends.lock().unwrap().push(ToClient::Run(run));
    }

    /// The asks for frames received: each one's request and `after`.
    fn asks(&self) -> Vec<(u64, Option<u64>)> {
        let received = self.received.lock().unwrap();
        let asks = received.iter().filter_map(|message| match message {
            ToHome::BrowserFrame { request, after, .. } =>
                Some((*request, *after)),
            _ => None,
        });
        asks.collect()
    }

    /// Waits for ask number `n` from 1; returns its request and `after`.
    async fn asked(&self, n: usize) -> (u64, Option<u64>) {
        poll_until("an ask", async || self.asks().len() >= n).await;
        self.asks()[n - 1]
    }

    /// Answers ask number `n` with `outcome`, once it comes.
    async fn answer(&self, n: usize, outcome: BrowserFrameOutcome) {
        let (request, _) = self.asked(n).await;
        let answer = ToClient::BrowserFrame { request, outcome };
        self.sends.lock().unwrap().push(answer);
    }

    /// What the view shows next while the home answers as `home` does.
    async fn next_while(
        &self,
        home: impl Future<Output = ()>,
    ) -> LiveViewEvent {
        let next = tokio::time::timeout(WAIT, self.view.next());
        let (event, ()) = future::join(next, home).await;
        event.expect("An event")
    }

    fn controls(&self) -> Vec<(u64, bool)> {
        helpers::controls(&self.received)
    }

    /// Has a task take the view's events, as a UI does, until it closes.
    fn watch(&self) -> tokio::task::JoinHandle<()> {
        let view = self.view.clone();
        tokio::spawn(async move {
            while !matches!(view.next().await, LiveViewEvent::Closed { .. }) {}
        })
    }

    /// Changes control as `take` says, the home answering `outcome`.
    async fn control(
        &self,
        take: bool,
        outcome: BrowserControlOutcome,
    ) -> Result<(), ErrorView> {
        let n = self.controls().len() + 1;
        let answer = async {
            poll_until("a change of control", async || {
                self.controls().len() >= n
            })
            .await;
            let (request, asked) = self.controls()[n - 1];
            assert_eq!(asked, take);
            let answer = ToClient::BrowserControl { request, outcome };
            self.sends.lock().unwrap().push(answer);
        };
        let changed = async {
            match take {
                true => self.view.take_control().await,
                false => self.view.give_back().await,
            }
        };
        future::join(changed, answer).await.0
    }

    /// The input received, by message.
    fn inputs(&self) -> Vec<Vec<BrowserInput>> {
        let received = self.received.lock().unwrap();
        let inputs = received.iter().filter_map(|message| match message {
            ToHome::BrowserInput { events, .. } => Some(events.clone()),
            _ => None,
        });
        inputs.collect()
    }

    /// Has the home answer each ask `same` a moment after it comes, as a
    /// still page's would, with `control`, until the task is aborted.
    fn answer_same(
        &self,
        control: BrowserControlState,
    ) -> tokio::task::JoinHandle<()> {
        let (received, sends) = (self.received.clone(), self.sends.clone());
        tokio::spawn(async move {
            let mut answered = BTreeSet::new();
            loop {
                tokio::time::sleep(Duration::from_millis(50)).await;
                let asks = received.lock().unwrap().clone();
                for message in asks {
                    let ToHome::BrowserFrame { request, .. } = message else {
                        continue;
                    };
                    if answered.insert(request) {
                        let view = tab("Sign in", control);
                        let outcome = BrowserFrameOutcome::Same { view };
                        let answer =
                            ToClient::BrowserFrame { request, outcome };
                        sends.lock().unwrap().push(answer);
                    }
                }
            }
        })
    }

    /// What the view shows next, within a while, if it does `act` while ask
    /// number `n` is in flight, and the home's answer to the ask comes
    /// before the view looks again, as it may.
    async fn answered_after(
        &self,
        n: usize,
        act: impl FnOnce(),
        outcome: BrowserFrameOutcome,
    ) -> Option<LiveViewEvent> {
        let mut next = pin!(self.view.next());
        tokio::select! {
            event = &mut next => panic!("An event before the ask: {event:?}"),
            _ = self.asked(n) => (),
        }
        act();
        self.answer(n, outcome).await;
        let sent = async || self.sends.lock().unwrap().is_empty();
        poll_until("the answer sent", sent).await;
        // Time for the client to take the answer.
        tokio::time::sleep(Duration::from_millis(300)).await;
        tokio::time::timeout(Duration::from_millis(300), next)
            .await
            .ok()
    }

    /// Asserts that no ask, change of control or input goes for a while.
    async fn quiet(&self) {
        let heard = self.received.lock().unwrap().len();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let received = self.received.lock().unwrap();
        let later = received[heard..].iter().filter(|message| {
            matches!(
                message,
                ToHome::BrowserFrame { .. }
                    | ToHome::BrowserControl { .. }
                    | ToHome::BrowserInput { .. }
            )
        });
        assert_eq!(later.count(), 0, "{:?}", &received[heard..]);
    }
}

/// A pointer event of `act` at `x`, `y`, as the UI and the session say it.
fn pointer(act: LivePointerAct, x: i32, y: i32) -> (LiveInput, BrowserInput) {
    let wire = match act {
        LivePointerAct::Move => PointerAct::Move,
        LivePointerAct::Down => PointerAct::Down,
        LivePointerAct::Up => PointerAct::Up,
    };
    let clicks = u8::from(act != LivePointerAct::Move);
    let live = LiveInput::Pointer {
        act,
        x,
        y,
        button: LiveButton::Left,
        clicks,
    };
    let sent = BrowserInput::Pointer {
        act: wire,
        x,
        y,
        button: PointerButton::Left,
        clicks,
    };
    (live, sent)
}

/// The view asks for frames once its home's session is open, at the width
/// it was opened at, each naming the last frame. It shows a frame, and a
/// change the home says with no newer frame, then closes as the home says,
/// asking no more. An answer to another request changes nothing.
#[tokio::test(start_paused = true)]
async fn shows_frames_until_closed() {
    let o = Opened::new().await;
    o.run(RunState::Thinking);
    let first = frame(7, jpeg(640), 1280, BrowserControlState::None);
    let event = o
        .next_while(async {
            let (request, after) = o.asked(1).await;
            assert_eq!(after, None);
            let stale = ToClient::BrowserFrame {
                request: request + 100,
                outcome: BrowserFrameOutcome::Closed {
                    why: "Not this ask's".to_owned(),
                },
            };
            o.sends.lock().unwrap().push(stale);
            o.answer(1, first).await;
        })
        .await;
    let expected = LiveViewEvent::Frame {
        data: jpeg(640),
        width: 1280,
        height: 800,
        view: shown(LiveControl::None),
    };
    assert_eq!(event, expected);
    let widths = o.received.lock().unwrap().iter().find_map(|m| match m {
        ToHome::BrowserFrame { max_width, .. } => Some(*max_width),
        _ => None,
    });
    assert_eq!(widths, Some(800));

    let retitled = tab("Signed in", BrowserControlState::None);
    let same = BrowserFrameOutcome::Same { view: retitled };
    let event = o.next_while(o.answer(2, same)).await;
    let view = LiveViewState {
        title: "Signed in".to_owned(),
        ..shown(LiveControl::None)
    };
    assert_eq!(event, LiveViewEvent::State { view });
    assert_eq!(o.asked(2).await.1, Some(7));

    let why = "The browser closed this chat's tab.".to_owned();
    let closed = BrowserFrameOutcome::Closed { why: why.clone() };
    let event = o.next_while(o.answer(3, closed)).await;
    assert_eq!(event, LiveViewEvent::Closed { why: why.clone() });
    assert_eq!(o.view.next().await, LiveViewEvent::Closed { why });
    o.quiet().await;
}

/// A home that never answers an ask, as one too old to know it, closes
/// the view.
#[tokio::test(start_paused = true)]
async fn closes_unanswered() {
    let o = Opened::new().await;
    let event = o.next_while(async {}).await;
    let LiveViewEvent::Closed { why } = event else {
        panic!("Closed: {event:?}");
    };
    assert!(why.contains("didn't answer"), "{why}");
}

/// A frame that fails the pictures' check is passed over, its `seq` taken,
/// and the next shown; the third such in a row closes the view. One fails
/// for its bytes or its viewport.
#[tokio::test(start_paused = true)]
async fn passes_over_frames_that_fail_the_check() {
    let o = Opened::new().await;
    o.run(RunState::Thinking);
    let none = BrowserControlState::None;
    let png = b"\x89PNG\r\n\x1a\n".to_vec();
    let event = o
        .next_while(async {
            o.answer(1, frame(1, png, 1280, none)).await;
            o.answer(2, frame(2, jpeg(640), 1280, none)).await;
        })
        .await;
    assert!(matches!(event, LiveViewEvent::Frame { .. }), "{event:?}");
    assert_eq!(o.asked(2).await.1, Some(1));

    let mut long = jpeg(640);
    long.resize(BrowserFrameOutcome::MAX_FRAME_LEN + 1, 0);
    let event = o
        .next_while(async {
            o.answer(3, frame(3, long, 1280, none)).await;
            o.answer(4, frame(4, jpeg(640), 0, none)).await;
            o.answer(5, frame(5, jpeg(4096), 1280, none)).await;
        })
        .await;
    let LiveViewEvent::Closed { why } = event else {
        panic!("Closed: {event:?}");
    };
    assert!(why.contains("can't show"), "{why}");
}

/// With no run going and nothing done in it, a view pauses, giving back
/// control, and asks nothing until it goes on. A run going keeps it on.
#[tokio::test(start_paused = true)]
async fn pauses_until_it_goes_on() {
    let o = Opened::new().await;
    o.run(RunState::Thinking);
    assert_eq!(o.control(true, BrowserControlOutcome::Done).await, Ok(()));
    let home = o.answer_same(BrowserControlState::Mine);
    let paused = async {
        loop {
            if o.view.next().await == LiveViewEvent::Paused {
                return;
            }
        }
    };
    let kept_on = tokio::time::timeout(Duration::from_millis(1_500), paused);
    assert!(kept_on.await.is_err(), "Paused while a run went");

    o.run(RunState::Idle);
    let started = tokio::time::Instant::now();
    let mut last = None;
    loop {
        let event = o.next_while(async {}).await;
        if event == LiveViewEvent::Paused {
            break;
        }
        last = Some(event);
    }
    assert!(started.elapsed() >= Duration::from_millis(900));
    // The view says it let go of control before it says it paused.
    let view = shown(LiveControl::None);
    assert_eq!(last, Some(LiveViewEvent::State { view }));
    poll_until("control given back", async || {
        o.controls().last().is_some_and(|(_, take)| !take)
    })
    .await;
    let watching = o.watch();
    o.quiet().await;

    let asked = o.asks().len();
    o.view.go_on();
    o.asked(asked + 1).await;
    watching.abort();
    home.abort();
}

/// A hidden view stops asking at once, but keeps control; shown again, it
/// asks again.
#[tokio::test(start_paused = true)]
async fn asks_nothing_while_hidden() {
    let o = Opened::new().await;
    o.run(RunState::Thinking);
    assert_eq!(o.control(true, BrowserControlOutcome::Done).await, Ok(()));
    let watching = o.watch();
    o.asked(1).await;

    o.view.set_hidden(true);
    o.quiet().await;
    assert_eq!(o.controls().len(), 1);

    let asked = o.asks().len();
    o.view.set_hidden(false);
    o.asked(asked + 1).await;
    watching.abort();
}

/// Shown again, a view that kept control while hidden says who holds it as
/// the home's next answer does: still this device, whose input goes, or
/// nobody, as the home ended control meanwhile, and then no input goes.
#[tokio::test(start_paused = true)]
async fn shown_again_it_says_who_holds_control() {
    let o = Opened::new().await;
    o.run(RunState::Thinking);
    let mine = |seq| frame(seq, jpeg(640), 1280, BrowserControlState::Mine);
    let none = |seq| frame(seq, jpeg(640), 1280, BrowserControlState::None);
    let down = pointer(LivePointerAct::Down, 1, 1);
    assert_eq!(o.control(true, BrowserControlOutcome::Done).await, Ok(()));
    let event = o.next_while(async {}).await;
    assert!(matches!(event, LiveViewEvent::State { .. }), "{event:?}");
    shows(o.next_while(o.answer(1, mine(1))).await, LiveControl::Mine);

    o.view.set_hidden(true);
    o.quiet().await;
    o.view.set_hidden(false);
    shows(o.next_while(o.answer(2, mine(2))).await, LiveControl::Mine);
    o.view.input(vec![down.0.clone()]);
    poll_until("the input", async || o.inputs().len() == 1).await;

    o.view.set_hidden(true);
    o.view.set_hidden(false);
    shows(o.next_while(o.answer(3, none(3))).await, LiveControl::None);
    o.view.input(vec![down.0]);
    o.quiet().await;
    assert_eq!(o.inputs(), [vec![down.1]]);
    assert_eq!(o.controls().len(), 1);
}

/// Hidden, a view forgets its ask in flight at once, so the frame that
/// answers it is dropped and none shows while hidden. Closed, likewise, it
/// says only that it closed.
#[tokio::test(start_paused = true)]
async fn drops_the_answer_asked_before_hidden_or_closed() {
    let o = Opened::new().await;
    o.run(RunState::Thinking);
    let none = |seq| frame(seq, jpeg(640), 1280, BrowserControlState::None);

    let hide = || o.view.set_hidden(true);
    assert_eq!(o.answered_after(1, hide, none(1)).await, None);

    o.view.set_hidden(false);
    let closed = o.answered_after(2, || o.view.close(), none(2)).await;
    let why = "Closed.".to_owned();
    assert_eq!(closed, Some(LiveViewEvent::Closed { why }));
}

/// A view holds control only by a take of its own, in force from its ask,
/// as a frame may say so before the take's answer comes. A home that says
/// this device holds control otherwise, to a view that only watches or
/// one that gave control back, isn't believed, and no input goes.
#[tokio::test(start_paused = true)]
async fn holds_control_only_by_its_own_take() {
    let o = Opened::new().await;
    o.run(RunState::Thinking);
    let mine = |seq| frame(seq, jpeg(640), 1280, BrowserControlState::Mine);
    let down = pointer(LivePointerAct::Down, 1, 1);

    shows(o.next_while(o.answer(1, mine(1))).await, LiveControl::None);
    o.view.input(vec![down.0.clone()]);
    o.quiet().await;

    let taken = async {
        assert_eq!(o.view.take_control().await, Ok(()));
    };
    let home = async {
        poll_until("a take", async || o.controls().len() == 1).await;
        let event = o.next_while(o.answer(2, mine(2))).await;
        shows(event, LiveControl::Mine);
        o.view.input(vec![down.0.clone()]);
        poll_until("the input", async || o.inputs().len() == 1).await;
        let (request, _) = o.controls()[0];
        let outcome = BrowserControlOutcome::Done;
        let answer = ToClient::BrowserControl { request, outcome };
        o.sends.lock().unwrap().push(answer);
    };
    future::join(taken, home).await;
    assert_eq!(o.inputs(), [vec![down.1]]);

    assert_eq!(o.control(false, BrowserControlOutcome::Done).await, Ok(()));
    let view = shown(LiveControl::None);
    assert_eq!(o.next_while(async {}).await, LiveViewEvent::State { view });
    shows(o.next_while(o.answer(3, mine(3))).await, LiveControl::None);
    o.view.input(vec![down.0]);
    o.quiet().await;
}

/// Control is taken and given back as the home answers, and a refusal
/// fails with the home's words. A take answered in a way the view doesn't
/// know fails and is given back. Another device's taking it shows, and
/// stops the input. Once the last clone of a view in control is dropped,
/// control goes back.
#[tokio::test(start_paused = true)]
async fn control_moves_as_the_home_answers() {
    let o = Opened::new().await;
    o.run(RunState::Thinking);
    let why = "Another device took control a moment ago.".to_owned();
    let refused = BrowserControlOutcome::Refused { why: why.clone() };
    let failed = o.control(true, refused).await.unwrap_err();
    assert_eq!(failed.message, why);
    let unsure = o.control(true, BrowserControlOutcome::Unknown).await;
    assert!(unsure.is_err());
    poll_until("control given back", async || o.controls().len() == 3).await;
    let takes = o.controls().into_iter().map(|(_, take)| take);
    assert_eq!(takes.collect::<Vec<_>>(), [true, true, false]);

    assert_eq!(o.control(true, BrowserControlOutcome::Done).await, Ok(()));
    let mine = LiveViewState {
        host: None,
        title: String::new(),
        control: LiveControl::Mine,
        waiting: false,
    };
    let event = o.next_while(async {}).await;
    assert_eq!(event, LiveViewEvent::State { view: mine });

    let other = frame(1, jpeg(640), 1280, BrowserControlState::Other);
    let event = o.next_while(o.answer(1, other)).await;
    let LiveViewEvent::Frame { view, .. } = event else {
        panic!("A frame: {event:?}");
    };
    assert_eq!(view, shown(LiveControl::Other));
    o.view.input(vec![pointer(LivePointerAct::Down, 1, 1).0]);
    o.quiet().await;

    let unknown = BrowserControlOutcome::Unknown;
    assert!(o.control(false, unknown).await.is_err());
    assert_eq!(o.control(true, BrowserControlOutcome::Done).await, Ok(()));
    let controls = o.controls().len();
    let Opened { view, received, .. } = o;
    drop(view);
    let given = async || helpers::controls(&received).len() > controls;
    poll_until("control given back", given).await;
    assert!(!helpers::controls(&received)[controls].1);
}

/// In control, input goes in order, at once and then at most a message per
/// 50 ms: each run of moves as its last, and the wheel's turns in a row as
/// one, the rest whole, at most 64 events a message. Watching, it goes
/// nowhere.
#[tokio::test(start_paused = true)]
async fn input_goes_in_batches_in_control() {
    let o = Opened::new().await;
    o.run(RunState::Thinking);
    o.view.input(vec![pointer(LivePointerAct::Down, 1, 1).0]);
    o.quiet().await;
    assert_eq!(o.control(true, BrowserControlOutcome::Done).await, Ok(()));

    let moves = [3, 4, 5].map(|x| pointer(LivePointerAct::Move, x, x));
    o.view
        .input(moves.iter().map(|(live, _)| live.clone()).collect());
    let down = pointer(LivePointerAct::Down, 5, 5);
    let up = pointer(LivePointerAct::Up, 5, 5);
    let wheel = |dy| LiveInput::Wheel {
        x: 5,
        y: 5,
        dx: 0,
        dy,
    };
    let key = LiveInput::Key {
        act: LiveKeyAct::Down,
        key: "Enter".to_owned(),
        code: "Enter".to_owned(),
        ctrl: false,
        shift: false,
        alt: false,
        meta: false,
    };
    let text = "é".repeat(BrowserInput::MAX_TEXT_CHARS + 1);
    let later = [
        down.0.clone(),
        moves[0].0.clone(),
        moves[1].0.clone(),
        up.0.clone(),
        wheel(10),
        wheel(15),
        key,
        LiveInput::Text { text: text.clone() },
    ];
    o.view.input(later.to_vec());
    let presses = (0..70).flat_map(|_| [down.0.clone(), up.0.clone()]);
    o.view.input(presses.collect());

    poll_until("the input", async || {
        o.inputs().iter().map(Vec::len).sum::<usize>() >= 1 + 7 + 140
    })
    .await;
    let inputs = o.inputs();
    assert_eq!(inputs[0], [moves[2].1.clone()]);
    let pieces = ["é".repeat(BrowserInput::MAX_TEXT_CHARS), "é".to_owned()]
        .map(|text| BrowserInput::Text { text });
    let expected = [
        down.1.clone(),
        moves[1].1.clone(),
        up.1.clone(),
        BrowserInput::Wheel {
            x: 5,
            y: 5,
            dx: 0,
            dy: 25,
        },
        BrowserInput::Key {
            act: KeyAct::Down,
            key: "Enter".to_owned(),
            code: "Enter".to_owned(),
            ctrl: false,
            shift: false,
            alt: false,
            meta: false,
        },
    ]
    .into_iter()
    .chain(pieces)
    .chain((0..70).flat_map(|_| [down.1.clone(), up.1.clone()]))
    .collect::<Vec<_>>();
    assert_eq!(inputs[1..].concat(), expected);
    assert!(inputs.iter().all(|i| i.len() <= BrowserInput::MAX_EVENTS));
    assert_eq!(inputs.len(), 4, "{:?}", inputs.iter().map(Vec::len));
    let debug = format!("{:?}", later.iter().collect::<Vec<_>>());
    assert!(!debug.contains("Enter") && !debug.contains('é'), "{debug}");
}

mod helpers {
    use super::*;

    /// The changes of control `received` holds: each one's request, and
    /// whether it takes control.
    pub(super) fn controls(received: &Mutex<Vec<ToHome>>) -> Vec<(u64, bool)> {
        let received = received.lock().unwrap();
        let controls = received.iter().filter_map(|message| match message {
            ToHome::BrowserControl { request, take, .. } =>
                Some((*request, *take)),
            _ => None,
        });
        controls.collect()
    }
}
