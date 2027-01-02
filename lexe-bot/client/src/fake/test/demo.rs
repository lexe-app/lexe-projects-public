//! Two steps, with a word still streaming across the boundary.

use futures_util::FutureExt;
use lexe_bot_core::session::{BrowserControlState, BrowserViewState};
use tokio::time::{self, sleep};

use super::{desktop::NoVnc, *};
use crate::{
    fake::demo::{DemoAction, DemoState, DemoUpdates, Phase, Source, Story},
    live_view::{LiveView, LiveViewEvent},
    rfb::Decoder,
    tape::{
        ChatIndex, DesktopFormat, DesktopIndex, Entry, Index, Picture,
        PictureHead, PicturesIndex, Record as Event, Role, Step, StepParts,
        TapedBody, read::Reader, write::Writer,
    },
};

const SCREEN: &[u8] = include_bytes!("../../../tests/rfb/first_frame.rfb");

fn file(index: Index, entries: Vec<(u32, Event)>) -> Vec<u8> {
    let mut writer = Writer::new(&index).unwrap();
    for (at_ms, record) in entries {
        writer.push(&Entry { at_ms, record }).unwrap();
    }
    writer.finish()
}

fn story(slug: &str, files: &mut BTreeMap<String, Vec<u8>>) -> Story {
    let story = Story {
        slug: slug.into(),
        title: slug.into(),
        chat: "chat".into(),
    };
    let index = ChatIndex {
        slug: slug.into(),
        title: slug.into(),
        recorded_ms: 10_000,
        played_ms: 10_000,
        desktop: DesktopFormat {
            pixel_format: [0; 16],
            encodings: vec![],
        },
        steps: vec![
            StepParts {
                desktop: vec!["first".into()],
                pictures: Some("pictures".into()),
            },
            StepParts {
                desktop: vec!["later".into(), "second".into()],
                pictures: None,
            },
        ],
    };
    let chat = ChatId::from_array([1; 16]);
    let home = HomeId::from_array([2; 16]);
    let re = RecordRef {
        writer: WriterId::from_array([3; 16]),
        n: 44,
    };
    let user = NodeId::from_array([if slug == "two" { 6 } else { 4 }; 16]);
    let item = NodeId::from_array([if slug == "two" { 7 } else { 5 }; 16]);
    let body = |n, body| {
        Event::Body(TapedBody {
            role: Role::Home,
            id: RecordRef {
                writer: home.into(),
                n,
            },
            body,
        })
    };
    let delta = |text: &str| {
        Event::Message(ToClient::Delta {
            chat,
            item,
            field: DeltaField::Text,
            text: text.into(),
        })
    };
    let run = |state| {
        Event::Message(ToClient::Run(Run {
            chat,
            state,
            error: None,
        }))
    };
    let request = Request::NewChat {
        chat,
        text: "Hello".into(),
        attachments: vec![],
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    };
    let first = Event::Body(TapedBody {
        role: Role::Device,
        id: re,
        body: Body::Request {
            home,
            chat: None,
            request,
            run: None,
            trial: None,
        },
    });
    let node = Node {
        chat,
        id: user,
        at: 123,
        parent: None,
        re: None,
        harness: None,
        payload: Payload::User {
            text: "Hello".into(),
            attachments: vec![],
            author: re.writer,
            from: Some(re),
            tz: None,
        },
    };
    let reply = Node {
        chat,
        id: item,
        at: 456,
        parent: Some(user),
        re: None,
        harness: None,
        payload: Payload::Assistant {
            text: "Morning!".into(),
            reasoning: None,
            usage: None,
            model: ModelId::from(script::MODEL),
        },
    };
    let entries = vec![
        (0, Event::Step(Step { index: 1 })),
        (100, first),
        (
            200,
            body(
                1,
                Body::Chat {
                    chat,
                    home,
                    title: "Original".into(),
                    model: None,
                    effort: None,
                    level: None,
                    re: None,
                },
            ),
        ),
        (1000, body(2, Body::Node(node))),
        (1000, run(RunState::Thinking)),
        (1500, delta("Mor")),
        (3000, delta("ni")),
        (4400, delta("ng")),
        (5000, Event::Step(Step { index: 2 })),
        (7500, delta("!")),
        (8000, body(3, Body::Node(reply))),
        (8050, Event::Message(ToClient::Item { chat, node: item })),
        (8100, run(RunState::Idle)),
        (
            8200,
            body(
                4,
                Body::Ack {
                    re,
                    outcome: Outcome::Done,
                    cut: false,
                },
            ),
        ),
    ];
    files.insert(format!("{slug}/chat"), file(Index::Chat(index), entries));

    let greeting = Decoder::turns(SCREEN)[3];
    let rfb = |bytes: &[u8]| Event::Rfb(bytes.to_vec());
    let mut desktop = |name, connection, step, entries| {
        let index = Index::Desktop(DesktopIndex { connection, step });
        files.insert(format!("{slug}/{name}"), file(index, entries));
    };
    desktop(
        "first",
        1,
        1,
        vec![
            (0, rfb(&SCREEN[..7])),
            (10, rfb(&SCREEN[7..greeting])),
            (2000, rfb(&SCREEN[greeting..])),
        ],
    );
    // RFB Bell on the continuing connection, two on the new one.
    desktop("later", 1, 2, vec![(5100, rfb(&[2]))]);
    desktop(
        "second",
        2,
        2,
        vec![(5000, rfb(SCREEN)), (5100, rfb(&[2, 2]))],
    );

    let picture = |seq: u64| {
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode(&[0, 0, 0], 1, 1, image::ExtendedColorType::Rgb8)
            .unwrap();
        Event::Picture(Picture {
            jpeg,
            head: PictureHead {
                seq,
                width: 320,
                height: 200,
                view: BrowserViewState::new(
                    None,
                    &seq.to_string(),
                    BrowserControlState::None,
                    false,
                ),
            },
        })
    };
    files.insert(
        format!("{slug}/pictures"),
        file(
            Index::Pictures(PicturesIndex { step: 1 }),
            vec![(100, picture(1)), (200, picture(2)), (600, picture(3))],
        ),
    );
    story
}

async fn start(
    files: BTreeMap<String, Vec<u8>>,
    stories: Vec<Story>,
) -> (Client, Ui) {
    play(Source::Memory(files), stories).await
}

async fn play(source: Source, stories: Vec<Story>) -> (Client, Ui) {
    let platform = Arc::new(NativePlatform::new(Handle::current()));
    let client = Client::demo_from(platform, source, stories);
    let mut ui = Ui::new(&client);
    ui.until("demo chat", |m| m.chat.is_some()).await;
    (client, ui)
}

async fn open() -> (Client, Ui) {
    let mut files = BTreeMap::new();
    let one = story("one", &mut files);
    start(files, vec![one]).await
}

fn streaming(m: &Mirror, text: &str) -> bool {
    has(
        m,
        |block| matches!(block, BlockContent::Assistant { markdown, streaming: true, .. } if serde_json::to_string(markdown).unwrap().contains(text)),
    )
}

#[tokio::test(start_paused = true)]
async fn pauses_and_reopens_mid_word() {
    let (client, mut ui) = open().await;
    let id = ui.mirror.chat.as_ref().unwrap().id.clone();
    sleep(Duration::from_millis(950)).await;
    ui.drain();
    assert!(!has(&ui.mirror, |b| matches!(b, BlockContent::User { .. })));
    ui.until("my node", |m| {
        has(m, |b| matches!(b, BlockContent::User { mine: true, .. }))
    })
    .await;
    ui.until("first piece", |m| streaming(m, "Mor")).await;
    client.demo(DemoAction::Pause);
    sleep(Duration::from_secs(61)).await;
    ui.drain();
    assert!(!ui.mirror.chat.as_ref().unwrap().model_quiet);
    assert!(!streaming(&ui.mirror, "Morni"));
    client.dispatch(Intent::OpenChat { chat: None });
    ui.until("closed", |m| m.chat.is_none()).await;
    client.dispatch(Intent::OpenChat { chat: Some(id) });
    ui.until("replayed", |m| streaming(m, "Mor")).await;
    client.demo(DemoAction::Resume);
    sleep(Duration::from_millis(1200)).await;
    ui.drain();
    assert!(!streaming(&ui.mirror, "Morni"));
    ui.until("resumed", |m| streaming(m, "Morni")).await;
    ui.until("finished", |m| has(m, |b| finished_with(b, "Morning!")))
        .await;
    assert!(ui.errors.is_empty());
}

#[tokio::test(start_paused = true)]
async fn skips_to_a_new_connection() {
    let (client, mut ui) = open().await;
    let home = &ui.mirror.chat.as_ref().unwrap().home;
    let mut screen = NoVnc {
        view: client.desktop_view(home),
        held: vec![],
    };
    screen.greet().await;
    client.demo(DemoAction::Pause);
    client.demo(DemoAction::Skip);
    ui.until("skipped", |m| streaming(m, "Morning")).await;
    screen.greet().await;
    let frame = &SCREEN[Decoder::turns(SCREEN)[3]..];
    assert_eq!(screen.read(frame.len()).await, frame);
    client.demo(DemoAction::Resume);
    assert_eq!(screen.read(2).await, [2, 2]);
    screen.view.close();
}

#[tokio::test(start_paused = true)]
async fn continues_across_steps_and_ignores_input() {
    let (client, ui) = open().await;
    let home = &ui.mirror.chat.as_ref().unwrap().home;
    let mut screen = NoVnc {
        view: client.desktop_view(home),
        held: vec![],
    };
    screen.greet().await;
    screen.view.send(&[5, 1, 0, 2, 0, 3]);
    screen.view.send(&[4, 1, 0, 0, 0, 0, 0, 65]);
    assert!(
        timeout(Duration::from_secs(1), screen.read(1))
            .await
            .is_err()
    );
    let frame = &SCREEN[Decoder::turns(SCREEN)[3]..];
    assert_eq!(screen.read(frame.len()).await, frame);
    assert_eq!(screen.read(1).await, [2]);
    screen.view.close();
}

async fn frame(view: &LiveView) -> String {
    loop {
        match view.next().await {
            LiveViewEvent::Frame { view, .. } => return view.title,
            LiveViewEvent::State { .. } => (),
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test(start_paused = true)]
async fn asks_for_the_latest_picture_then_waits() {
    let (client, ui) = open().await;
    let id = &ui.mirror.chat.as_ref().unwrap().id;
    sleep(Duration::from_millis(250)).await;
    let view = client.live_view(id, 320).unwrap();
    assert_eq!(frame(&view).await, "2");
    let start = Instant::now();
    assert_eq!(frame(&view).await, "3");
    assert!(start.elapsed() >= Duration::from_millis(340));
    view.close();
}

#[tokio::test(start_paused = true)]
async fn next_finishes_and_an_extra_message_gets_no_script() {
    let mut files = BTreeMap::new();
    let first = story("one", &mut files);
    let second = story("two", &mut files);
    let (client, mut ui) = start(files, vec![first, second]).await;
    ui.until("started", |m| streaming(m, "Mor")).await;
    client.demo(DemoAction::Next);
    ui.until("second story", |m| {
        m.chat.as_ref().is_some_and(|c| c.title == "two")
    })
    .await;
    assert_eq!(
        ui.mirror
            .chats
            .iter()
            .find(|c| c.title == "one")
            .unwrap()
            .run,
        RunView::Idle
    );
    let chat = ui.mirror.chat.as_ref().unwrap().id.clone();
    ui.until("second reply", |m| has(m, |b| finished_with(b, "Morning!")))
        .await;
    client.dispatch(Intent::Send {
        chat: Some(chat),
        text: "quick".into(),
        model: None,
        effort: None,
        names_effort: false,
        attachments: vec![],
        bot: None,
    });
    sleep(Duration::from_secs(20)).await;
    ui.drain();
    assert!(has(
        &ui.mirror,
        |b| matches!(b, BlockContent::PendingSend { text, .. } if text == "quick")
    ));
}

#[tokio::test(start_paused = true)]
async fn refuses_missing_truncated_and_newer_tapes() {
    let mut files = BTreeMap::new();
    let stories =
        ["missing", "short", "newer", "ok"].map(|slug| story(slug, &mut files));
    files.remove("missing/chat");
    files.get_mut("short/chat").unwrap().pop();
    files.get_mut("newer/chat").unwrap()[5] = 2;
    let (_client, mut ui) = start(files, stories.into()).await;
    ui.until("good story", |m| streaming(m, "Mor")).await;
    assert_eq!(ui.mirror.chat.unwrap().title, "ok");
    assert_eq!(
        ui.mirror
            .chats
            .iter()
            .filter(|c| c.title.contains("can't play"))
            .count(),
        3
    );
}

#[cfg(feature = "tape")]
#[tokio::test(start_paused = true)]
async fn pause_repeats_the_thinking_run_before_quiet() {
    use crate::client::Tapped;

    let (client, mut ui) = open().await;
    ui.until("first piece", |m| streaming(m, "Mor")).await;
    let mut tap = client.tap().unwrap();
    client.demo(DemoAction::Pause);
    // The first pulse is immediate. Each following one must arrive before
    // the client would show a warning, even with the tape clock stopped.
    for _ in 0..5 {
        let wait = Duration::from_millis(AccountState::MODEL_QUIET_MS);
        let tapped = timeout(wait, tap.next()).await.unwrap().unwrap();
        assert!(matches!(
            tapped,
            Tapped::Message(ToClient::Run(Run {
                state: RunState::Thinking,
                ..
            }))
        ));
    }
}

#[tokio::test(start_paused = true)]
async fn refuses_a_story_with_a_missing_part() {
    let mut files = BTreeMap::new();
    let stories = ["one", "two"].map(|slug| story(slug, &mut files));
    files.remove("one/first");
    let (_client, mut ui) = start(files, stories.into()).await;
    ui.until("second story", |m| streaming(m, "Mor")).await;
    assert_eq!(ui.mirror.chat.unwrap().title, "two");
    assert!(
        ui.mirror
            .chats
            .iter()
            .any(|c| c.title == "one (can't play)")
    );
}

fn rewrite(
    files: &mut BTreeMap<String, Vec<u8>>,
    edit: impl FnOnce(&mut ChatIndex, &mut Vec<(u32, Event)>),
) {
    let (index, reader) = Reader::open(&files["one/chat"]).unwrap();
    let Index::Chat(mut index) = index else {
        unreachable!()
    };
    let mut entries = reader
        .map(|e| {
            let e = e.unwrap();
            (e.at_ms, e.record)
        })
        .collect::<Vec<_>>();

    edit(&mut index, &mut entries);
    entries.sort_by_key(|(at, _)| *at);
    files.insert("one/chat".into(), file(Index::Chat(index), entries));
}

fn chunk(connection: u8, step: u8) -> [u8; 10] {
    // An RFB ServerCutText names both the connection and the step.
    [3, 0, 0, 0, 0, 0, 0, 2, connection, step]
}

async fn extended(last: u8, viewers: u8) -> (Client, Ui) {
    let (files, one) = steps(last, viewers);
    start(files, vec![one]).await
}

fn steps(last: u8, viewers: u8) -> (BTreeMap<String, Vec<u8>>, Story) {
    let mut files = BTreeMap::new();
    let one = story("one", &mut files);
    let mut parts = Vec::new();
    for step in 3..=last {
        let at = 3000 + u32::from(step) * 1000;
        let mut desktop = Vec::new();
        for connection in 1..=step {
            let name = format!("desktop-{connection}-{step}");
            // Fetching an unused connection would fail the story.
            if connection <= viewers {
                let part = Index::Desktop(DesktopIndex { connection, step });
                let mut bytes = Vec::new();
                if connection == step {
                    bytes.extend(SCREEN);
                }
                bytes.extend(chunk(connection, step));
                files.insert(
                    format!("one/{name}"),
                    file(part, vec![(at, Event::Rfb(bytes))]),
                );
            }
            desktop.push(name);
        }
        parts.push((at, step, desktop));
    }
    rewrite(&mut files, |index, entries| {
        for (at, step, desktop) in parts {
            entries.push((at, Event::Step(Step { index: step })));
            index.steps.push(StepParts {
                desktop,
                pictures: None,
            });
        }
    });
    (files, one)
}

/// A background tab can miss several timers. Each open connection still
/// needs every byte, including parts the player hadn't prefetched yet.
#[tokio::test(start_paused = true)]
async fn delayed_wake_catches_up_both_connections() {
    let (client, ui) = extended(5, 2).await;
    let screens = two_viewers(&client, &ui).await;

    // From the bells at 5100 ms to 8300 ms in a single wake.
    tokio::time::advance(Duration::from_millis(3200)).await;
    for (connection, mut screen) in (1..).zip(screens) {
        let expected = (3..=5)
            .flat_map(|step| chunk(connection, step))
            .collect::<Vec<_>>();
        let read =
            timeout(Duration::from_secs(1), screen.read(expected.len())).await;
        assert_eq!(read.expect("All three parts"), expected);
        screen.view.close();
    }
}

#[tokio::test(start_paused = true)]
async fn skip_uses_the_time_at_the_command() {
    let (client, ui) = extended(3, 3).await;
    // Queue Skip after crossing 5 s but before the player gets a turn.
    tokio::join!(
        biased;
        time::advance(Duration::from_millis(5500)),
        async { client.demo(DemoAction::Skip) },
    );
    client.demo(DemoAction::Pause);
    let home = &ui.mirror.chat.as_ref().unwrap().home;
    let mut screen = NoVnc {
        view: client.desktop_view(home),
        held: vec![],
    };
    screen.greet().await;
    let frame = &SCREEN[Decoder::turns(SCREEN)[3]..];
    assert_eq!(screen.read(frame.len()).await, frame);
    let bytes = timeout(Duration::from_millis(100), screen.read(10)).await;
    assert_eq!(bytes.unwrap(), chunk(3, 3));
}

#[tokio::test(start_paused = true)]
async fn each_skip_reopens_after_one_second() {
    let (client, ui) = extended(5, 5).await;
    let home = &ui.mirror.chat.as_ref().unwrap().home;
    let mut screen = NoVnc {
        view: client.desktop_view(home),
        held: vec![],
    };
    screen.greet().await;
    client.demo(DemoAction::Pause);
    for step in 2..=5 {
        let start = Instant::now();
        client.demo(DemoAction::Skip);
        screen.greet().await;
        let elapsed = start.elapsed().as_millis();
        assert!((1000..=1002).contains(&elapsed), "{elapsed} ms");
        let frame = &SCREEN[Decoder::turns(SCREEN)[3]..];
        assert_eq!(screen.read(frame.len()).await, frame);
        if step > 2 {
            assert_eq!(screen.read(10).await, chunk(step, step));
        }
    }
}

async fn missing_continuation(ms: u64) -> (Client, Ui) {
    let mut files = BTreeMap::new();
    let one = story("one", &mut files);
    files.remove("one/later");
    let source = Source::Delayed {
        files,
        path: "one/later".into(),
        delay: Duration::from_millis(ms),
    };
    play(source, vec![one]).await
}

#[tokio::test(start_paused = true)]
async fn skip_drops_a_late_failure_on_the_old_connection() {
    let (client, mut ui) = missing_continuation(4000).await;
    ui.until("first piece", |m| streaming(m, "Mor")).await;
    client.demo(DemoAction::Pause);
    client.demo(DemoAction::Skip);
    sleep(Duration::from_secs(4)).await;
    ui.drain();
    assert_eq!(ui.mirror.chat.as_ref().unwrap().title, "one");
    assert!(streaming(&ui.mirror, "Morning"));
    client.demo(DemoAction::Resume);
    ui.until("complete", |m| has(m, |b| finished_with(b, "Morning!")))
        .await;
}

#[tokio::test(start_paused = true)]
async fn failed_prefetch_matters_when_its_step_plays() {
    let (_client, mut ui) = missing_continuation(4000).await;
    sleep(Duration::from_millis(4500)).await;
    ui.drain();
    assert_eq!(ui.mirror.chat.as_ref().unwrap().title, "one");
    ui.until("failed", |m| {
        m.chats.iter().any(|c| c.title.contains("can't play"))
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn skip_flushes_a_finished_item_before_its_node() {
    let mut files = BTreeMap::new();
    let one = story("one", &mut files);
    rewrite(&mut files, |_, entries| {
        for (at, event) in entries {
            match event {
                Event::Message(ToClient::Delta { text, .. }) if text == "!" =>
                    *at = 4600,
                Event::Message(ToClient::Item { .. }) => *at = 4700,
                _ => (),
            }
        }
    });
    let (client, mut ui) = start(files, vec![one]).await;
    ui.until("first piece", |m| streaming(m, "Mor")).await;
    client.demo(DemoAction::Pause);
    client.demo(DemoAction::Skip);
    sleep(Duration::from_millis(100)).await;
    ui.drain();
    assert!(streaming(&ui.mirror, "Morning!"));
}

async fn closed(view: &LiveView) {
    loop {
        match view.next().await {
            LiveViewEvent::Closed { why } => {
                assert_eq!(why, "This story has ended");
                return;
            }
            LiveViewEvent::State { .. } => (),
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test(start_paused = true)]
async fn next_closes_parked_and_later_picture_asks() {
    let (client, ui) = open().await;
    let id = &ui.mirror.chat.as_ref().unwrap().id;
    client.demo(DemoAction::Pause);
    let view = client.live_view(id, 320).unwrap();
    let next = async {
        sleep(Duration::from_millis(50)).await;
        client.demo(DemoAction::Next);
    };
    let wait = Duration::from_millis(200);
    let (result, ()) = tokio::join!(timeout(wait, closed(&view)), next);
    result.unwrap();
    let later = client.live_view(id, 320).unwrap();
    timeout(wait, closed(&later)).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn failure_closes_a_parked_picture_ask() {
    let (client, ui) = missing_continuation(5050).await;
    let id = &ui.mirror.chat.as_ref().unwrap().id;
    sleep(Duration::from_millis(5010)).await;
    let view = client.live_view(id, 320).unwrap();
    timeout(Duration::from_millis(200), closed(&view))
        .await
        .unwrap();
}

#[tokio::test(start_paused = true)]
async fn use_here_starts_playback_after_a_busy_lease() {
    let dir = tempfile::tempdir().unwrap();
    let open =
        || NativePlatform::open(Handle::current(), dir.path(), None).unwrap();
    let first = open();
    let held = first.lease().await.unwrap().unwrap();
    let mut files = BTreeMap::new();
    let one = story("one", &mut files);
    let client =
        Client::demo_from(Arc::new(open()), Source::Memory(files), vec![one]);
    let mut ui = Ui::new(&client);
    ui.until("busy", |m| {
        matches!(m.session, Some(SessionView::OpenElsewhere { .. }))
    })
    .await;
    sleep(Duration::from_secs(12)).await;
    drop(held);
    client.dispatch(Intent::UseHere);
    ui.until("first piece", |m| streaming(m, "Mor")).await;
    ui.until("complete", |m| has(m, |b| finished_with(b, "Morning!")))
        .await;
    assert!(ui.errors.is_empty());
}

async fn two_viewers(client: &Client, ui: &Ui) -> Vec<NoVnc> {
    let home = &ui.mirror.chat.as_ref().unwrap().home;
    let mut screens = Vec::new();
    for bells in 1..=2 {
        let mut screen = NoVnc {
            view: client.desktop_view(home),
            held: vec![],
        };
        screen.greet().await;
        let frame = &SCREEN[Decoder::turns(SCREEN)[3]..];
        assert_eq!(screen.read(frame.len()).await, frame);
        assert_eq!(screen.read(bells).await, vec![2; bells]);
        screens.push(screen);
    }

    screens
}

async fn missing_second_viewer_part() -> (Client, Ui, Vec<NoVnc>) {
    let (mut files, one) = steps(3, 2);
    let path = "one/desktop-2-3".to_owned();
    files.remove(&path);
    let source = Source::Delayed {
        files,
        path,
        delay: Duration::from_millis(400),
    };
    let (client, ui) = play(source, vec![one]).await;
    let screens = two_viewers(&client, &ui).await;
    (client, ui, screens)
}

#[tokio::test(start_paused = true)]
async fn missing_part_fails_a_still_open_viewer() {
    let (_client, mut ui, _screens) = missing_second_viewer_part().await;
    sleep(Duration::from_millis(1100)).await;
    ui.drain();
    assert_eq!(ui.mirror.chat.as_ref().unwrap().title, "one (can't play)");
}

#[tokio::test(start_paused = true)]
async fn closed_viewer_leaves_the_other_connection_playing() {
    let (_client, mut ui, mut screens) = missing_second_viewer_part().await;
    screens.pop().unwrap().view.close();
    sleep(Duration::from_millis(1100)).await;
    ui.drain();
    assert_eq!(ui.mirror.chat.as_ref().unwrap().title, "one");
    assert_eq!(screens[0].read(10).await, chunk(1, 3));
    ui.until("complete", |m| has(m, |b| finished_with(b, "Morning!")))
        .await;
}

#[tokio::test(start_paused = true)]
async fn skip_requires_the_new_connection_before_a_viewer_joins() {
    let mut files = BTreeMap::new();
    let one = story("one", &mut files);
    files.remove("one/second");
    let (client, mut ui) = start(files, vec![one]).await;
    client.demo(DemoAction::Pause);
    client.demo(DemoAction::Skip);
    sleep(Duration::from_millis(100)).await;
    ui.drain();
    assert_eq!(ui.mirror.chat.as_ref().unwrap().title, "one (can't play)");
}

async fn next_story(delay: Duration, missing: bool) -> (Client, Ui) {
    let mut files = BTreeMap::new();
    let stories = ["one", "two"].map(|slug| story(slug, &mut files));
    if missing {
        files.remove("two/chat");
    }
    let source = Source::Delayed {
        files,
        path: "two/chat".into(),
        delay,
    };
    let (client, ui) = play(source, stories.into()).await;
    client.demo(DemoAction::Next);
    sleep(Duration::from_millis(50)).await;
    (client, ui)
}

fn incoming_view(client: &Client, ui: &Ui) -> LiveView {
    let second = ui.mirror.chats.iter().find(|c| c.title == "two").unwrap();
    client.dispatch(Intent::OpenChat {
        chat: Some(second.id.clone()),
    });
    client.live_view(&second.id, 320).unwrap()
}

#[tokio::test(start_paused = true)]
async fn incoming_story_answers_an_ask_during_its_fetch() {
    let (client, ui) = next_story(Duration::from_millis(200), false).await;
    let view = incoming_view(&client, &ui);
    let first = timeout(Duration::from_millis(400), frame(&view)).await;
    assert_eq!(first.unwrap(), "1");
}

#[tokio::test(start_paused = true)]
async fn slow_incoming_story_keeps_the_view_open() {
    let (client, ui) = next_story(Duration::from_secs(2), false).await;
    let view = incoming_view(&client, &ui);
    let event = timeout(Duration::from_millis(400), view.next()).await;
    assert!(matches!(event.unwrap(), LiveViewEvent::State { .. }));
    let first = timeout(Duration::from_secs(2), frame(&view)).await;
    assert_eq!(first.unwrap(), "1");
}

#[tokio::test(start_paused = true)]
async fn failed_chat_closes_queued_and_later_asks() {
    let (client, ui) = next_story(Duration::from_millis(200), true).await;
    let view = incoming_view(&client, &ui);
    let start = Instant::now();
    let wait = Duration::from_millis(250);
    timeout(wait, closed(&view)).await.unwrap();
    assert!(start.elapsed() >= Duration::from_millis(140));
    let later = incoming_view(&client, &ui);
    timeout(wait, closed(&later)).await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn closed_story_answers_during_the_next_fetch() {
    let (client, mut ui) = next_story(Duration::from_secs(40), false).await;
    let first = ui.mirror.chat.as_ref().unwrap().id.clone();
    let view = client.live_view(&first, 320).unwrap();
    timeout(Duration::from_millis(200), closed(&view))
        .await
        .unwrap();

    // A control sent during the same fetch still reaches the next tape.
    client.demo(DemoAction::Pause);
    ui.until("second", |m| {
        m.chat.as_ref().is_some_and(|c| c.title == "two")
    })
    .await;
    sleep(Duration::from_secs(3)).await;
    ui.drain();
    assert!(!has(&ui.mirror, |b| matches!(b, BlockContent::User { .. })));
    client.demo(DemoAction::Resume);
    ui.until("first piece", |m| streaming(m, "Mor")).await;
}

fn selected(source: Source, stories: Vec<Story>, index: usize) -> Client {
    let platform = Arc::new(NativePlatform::new(Handle::current()));
    Client::demo_from_at(platform, source, stories, index)
}

async fn state(
    updates: &mut DemoUpdates,
    index: usize,
    phase: Phase,
) -> DemoState {
    let state = timeout(Duration::from_secs(60), updates.next())
        .await
        .unwrap()
        .unwrap();
    assert_eq!((state.index, state.phase), (index, phase));
    state
}

#[tokio::test(start_paused = true)]
async fn starts_at_the_selected_story_in_manifest_order() {
    let mut files = BTreeMap::new();
    let stories = ["one", "two", "three"].map(|slug| story(slug, &mut files));
    // Loading the first story would mark it unavailable.
    files.remove("one/chat");
    let client = selected(Source::Memory(files), stories.into(), 1);
    let mut updates = client.subscribe_demo().unwrap();
    let initial = state(&mut updates, 1, Phase::Loading).await;
    let playing = state(&mut updates, 1, Phase::Playing).await;
    let mut ui = Ui::new(&client);
    ui.until("selected chat", |m| streaming(m, "Mor")).await;
    let ids = ["one", "two", "three"].map(|title| {
        ui.mirror
            .chats
            .iter()
            .find(|c| c.title == title)
            .unwrap()
            .id
            .clone()
    });
    assert_eq!(initial.chats, ids);
    assert_eq!(ui.mirror.chat.as_ref().unwrap().id, ids[1]);
    assert_eq!(
        serde_json::to_value(playing).unwrap(),
        json!({"chats": ids, "index": 1, "phase": "playing"})
    );

    client.dispatch(Intent::OpenChat {
        chat: Some(ids[0].clone()),
    });
    ui.until("other chat", |m| {
        m.chat.as_ref().is_some_and(|c| c.id == ids[0])
    })
    .await;
    assert!(ui.mirror.blocks.is_empty());
    client.demo_control(&ids[0], DemoAction::Next);
    client.demo_control(&ids[1], DemoAction::Pause);
    let paused = state(&mut updates, 1, Phase::Paused).await;
    let mut late = client.subscribe_demo().unwrap();
    assert_eq!(late.next().await, Some(paused));
    drop(late);
    client.demo_control(&ids[1], DemoAction::Resume);
    state(&mut updates, 1, Phase::Playing).await;
    state(&mut updates, 1, Phase::Ended).await;
    ui.drain();
    assert_eq!(ui.mirror.chat.unwrap().id, ids[0]);
}

#[tokio::test(start_paused = true)]
async fn rapid_controls_cannot_skip_the_incoming_story() {
    let mut files = BTreeMap::new();
    let stories = ["one", "two", "three"].map(|slug| story(slug, &mut files));
    let source = Source::Delayed {
        files,
        path: "two/chat".into(),
        delay: Duration::from_secs(5),
    };
    let client = selected(source, stories.into(), 3);
    let mut updates = client.subscribe_demo().unwrap();
    let ids = state(&mut updates, 0, Phase::Loading).await.chats;
    state(&mut updates, 0, Phase::Playing).await;
    for _ in 0..10 {
        client.demo_control(&ids[0], DemoAction::Pause);
        client.demo_control(&ids[0], DemoAction::Resume);
    }
    client.demo_control(&ids[0], DemoAction::Pause);
    state(&mut updates, 0, Phase::Paused).await;
    for _ in 0..10 {
        client.demo_control(&ids[0], DemoAction::Next);
        client.demo_control(&ids[0], DemoAction::Resume);
    }
    state(&mut updates, 1, Phase::Loading).await;
    client.demo_control(&ids[0], DemoAction::Pause);
    client.demo_control(&ids[1], DemoAction::Next);
    state(&mut updates, 1, Phase::Playing).await;
    client.demo_control(&ids[0], DemoAction::Next);
    let mut ui = Ui::new(&client);
    ui.until("second reply", |m| streaming(m, "Mor")).await;
    assert_eq!(ui.mirror.chat.as_ref().unwrap().id, ids[1]);
    state(&mut updates, 1, Phase::Ended).await;
    client.demo_control(&ids[1], DemoAction::Next);
    state(&mut updates, 2, Phase::Playing).await;
}

#[tokio::test(start_paused = true)]
async fn final_next_keeps_the_reply_and_last_picture() {
    let mut files = BTreeMap::new();
    let one = story("one", &mut files);
    rewrite(&mut files, |index, entries| {
        index.steps.truncate(1);
        entries.retain(|(_, event)| {
            !matches!(event, Event::Step(Step { index: 2 }))
        });
    });
    let (client, mut ui) = start(files, vec![one]).await;
    let mut updates = client.subscribe_demo().unwrap();
    let id = &ui.mirror.chat.as_ref().unwrap().id;
    state(&mut updates, 0, Phase::Playing).await;
    client.demo_control(id, DemoAction::Next);
    client.demo_control(id, DemoAction::Pause);
    state(&mut updates, 0, Phase::Paused).await;
    client.demo_control(id, DemoAction::Resume);
    state(&mut updates, 0, Phase::Playing).await;
    state(&mut updates, 0, Phase::Ended).await;
    for action in [DemoAction::Pause, DemoAction::Resume, DemoAction::Next] {
        client.demo_control(id, action);
    }
    let view = client.live_view(id, 320).unwrap();
    assert_eq!(
        timeout(Duration::from_secs(5), frame(&view)).await.unwrap(),
        "3"
    );
    drop(view);
    assert!(updates.next().now_or_never().is_none());
    ui.drain();
    assert!(has(&ui.mirror, |b| finished_with(b, "Morning!")));
    drop(client);
    assert_eq!(updates.next().now_or_never(), Some(None));
}

#[tokio::test(start_paused = true)]
async fn unavailable_stories_advance_then_fail_at_the_last_index() {
    let mut files = BTreeMap::new();
    let stories = ["one", "two"].map(|slug| story(slug, &mut files));
    files.remove("one/chat");
    files.remove("two/later");
    let source = Source::Delayed {
        files,
        path: "two/later".into(),
        delay: Duration::from_secs(15),
    };
    let client = selected(source, stories.into(), 0);
    let mut updates = client.subscribe_demo().unwrap();
    let ids = state(&mut updates, 0, Phase::Loading).await.chats;
    let playing = state(&mut updates, 1, Phase::Playing).await;
    assert_eq!(playing.chats, ids);
    // The missing part answers after the clock reaches the end.
    state(&mut updates, 1, Phase::Loading).await;
    state(&mut updates, 1, Phase::Failed).await;
    let mut ui = Ui::new(&client);
    ui.until("both unavailable", |m| {
        m.chats
            .iter()
            .filter(|c| c.title.contains("can't play"))
            .count()
            == 2
    })
    .await;
    assert_eq!(ui.mirror.chat.unwrap().id, ids[1]);
}

#[tokio::test(start_paused = true)]
async fn empty_and_loading_subscriptions_release_the_client() {
    let empty = selected(Source::Memory(BTreeMap::new()), vec![], 1);
    let mut updates = empty.subscribe_demo().unwrap();
    let snapshot = state(&mut updates, 0, Phase::Empty).await;
    assert!(snapshot.chats.is_empty());
    empty.demo_control("", DemoAction::Next);
    drop(empty);
    assert_eq!(updates.next().now_or_never(), Some(None));

    let mut files = BTreeMap::new();
    let one = story("one", &mut files);
    let source = Source::Delayed {
        files,
        path: "one/chat".into(),
        delay: Duration::from_secs(300),
    };
    let dir = tempfile::tempdir().unwrap();
    let open =
        || NativePlatform::open(Handle::current(), dir.path(), None).unwrap();
    let client = Client::demo_from(Arc::new(open()), source, vec![one]);
    let mut ui = Ui::new(&client);
    ui.until("seeded", |m| !m.chats.is_empty()).await;
    let mut updates = client.subscribe_demo().unwrap();
    state(&mut updates, 0, Phase::Loading).await;
    drop(client);
    assert_eq!(updates.next().now_or_never(), Some(None));

    let other = Client::demo_from(
        Arc::new(open()),
        Source::Memory(BTreeMap::new()),
        vec![],
    );
    let mut ui = Ui::new(&other);
    ui.until("lease decision", |m| {
        let busy = matches!(m.session, Some(SessionView::OpenElsewhere { .. }));
        ready(m) || busy
    })
    .await;
    if !ready(&ui.mirror) {
        other.dispatch(Intent::UseHere);
        ui.until("lease taken", ready).await;
    }
}

#[tokio::test(start_paused = true)]
async fn missing_chat_leaves_a_failed_snapshot_only_in_the_demo() {
    let ordinary = client(Scenario::SignedIn);
    assert!(ordinary.subscribe_demo().is_none());
    ordinary.demo_control("unknown", DemoAction::Next);

    let missing = Story {
        slug: "missing".into(),
        title: "Missing".into(),
        chat: "chat".into(),
    };
    let client = selected(Source::Memory(BTreeMap::new()), vec![missing], 0);
    let mut updates = client.subscribe_demo().unwrap();
    let initial = state(&mut updates, 0, Phase::Loading).await;
    let failed = state(&mut updates, 0, Phase::Failed).await;
    assert_eq!(initial.chats, failed.chats);
    drop(updates);
    client.demo_control(&failed.chats[0], DemoAction::Resume);
    assert_eq!(client.subscribe_demo().unwrap().next().await, Some(failed));
}
