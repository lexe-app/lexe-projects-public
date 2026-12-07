use std::{collections::BTreeSet, env, path::Path, time::Duration};

use axum::{Router, response::Html, routing::get};
use lexe_bot_agent::{
    computer::{local::LocalComputer, remote::RemoteComputer, server},
    test_utils::MemoryComputer,
};
use lexe_bot_core::session::ComputerState;
use lexe_byte_array::ByteArray;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::*;
use crate::browser::{
    cdp::Command,
    driver::Config,
    fake::{FakeBrowser, Site},
    test::node,
};

const URL: &str = "https://example.com/";
const HELP: &str = "https://example.com/help";

/// A driver of a fake browser in which chat 1 shows [`URL`].
struct Rig {
    browser: FakeBrowser,
    computer: Arc<MemoryComputer>,
    driver: Arc<Driver>,
}

impl Rig {
    async fn new() -> Self {
        let (browser, computer) = FakeBrowser::on_computer();
        browser.serve(URL, page("Example"));
        browser.serve(HELP, page("Help"));
        let driver = Arc::new(Driver::new(Config {
            command: "test-browser".to_owned(),
            display: ":7".to_owned(),
            max_read: Config::MAX_READ,
        }));
        let rig = Self {
            browser,
            computer,
            driver,
        };
        let url = Url::parse(URL).unwrap();
        let computer = &*rig.computer;
        let say = &mut |_: &str| ();
        let opened = rig.driver.open(computer, chat(1), &url, say).await;
        opened.unwrap();
        rig
    }

    /// What device `client` is answered for chat 1's picture.
    async fn frame(
        &self,
        client: ClientId,
        after: Option<u64>,
        width: u32,
    ) -> BrowserFrameOutcome {
        let computer = self.computer.clone() as Arc<dyn Computer>;
        let root = chat(1);
        self.driver
            .frame(computer, client, root, after, width)
            .await
    }

    /// Chat 1's picture for `client`, which must come.
    async fn picture(&self, client: ClientId, after: Option<u64>) -> Framed {
        match self.frame(client, after, 640).await {
            BrowserFrameOutcome::Frame {
                seq, data, view, ..
            } => Framed { seq, data, view },
            _ => panic!("No picture"),
        }
    }

    /// Chat 1's tab, by its target.
    fn tab(&self) -> String {
        let state = self.driver.live.lock();
        state.tabs[&chat(1)].0.clone()
    }
}

struct Framed {
    seq: u64,
    data: Vec<u8>,
    view: BrowserViewState,
}

#[tokio::test(start_paused = true)]
async fn a_view_shows_the_tab_and_its_changes() {
    let rig = Rig::new().await;
    let tab = rig.tab();

    let BrowserFrameOutcome::Frame {
        seq,
        data,
        width,
        height,
        view,
    } = rig.frame(1, None, 320).await
    else {
        panic!("No picture");
    };
    assert_eq!((width, height), FakeBrowser::VIEWPORT);
    assert_eq!(jpeg_size(&data), (320, 200));
    let state = |control, waiting| {
        BrowserViewState::new(Some("example.com"), "Example", control, waiting)
    };
    assert_eq!(view, state(BrowserControlState::None, false));
    // In a session of its own, as wide as asked, with the tab in front.
    let started = rig.browser.sent("Page.startScreencast");
    assert_eq!(started[0]["sessionId"], format!("s-{tab}~2"));
    assert_eq!(started[0]["params"]["maxWidth"], 320);
    let fronted = rig.browser.sent("Target.activateTarget");
    assert_eq!(fronted.last().unwrap()["params"]["targetId"], json!(tab));

    // Nothing new comes: `same`, once the wait is over.
    let asked = Instant::now();
    let same = rig.frame(1, Some(seq), 320).await;
    assert_eq!(
        same,
        BrowserFrameOutcome::Same {
            view: state(BrowserControlState::None, false),
        }
    );
    assert!(asked.elapsed() >= Live::WAIT);

    // A paint brings the next, no sooner than a device may have it.
    let asked = Instant::now();
    let painting = async {
        rig.browser.paint(tab.as_str());
    };
    let (next, ()) = tokio::join!(rig.picture(1, Some(seq)), painting);
    assert!(next.seq > seq);
    assert!(asked.elapsed() < Duration::from_secs(1));
    rig.browser.paint(tab.as_str());
    let asked = Instant::now();
    let third = rig.picture(1, Some(next.seq)).await;
    assert!(third.seq > next.seq);
    assert!(asked.elapsed() >= Live::GAP);

    // Another device has the newest picture at once.
    let other = rig.picture(2, None).await;
    assert_eq!(other.seq, third.seq);
    assert_eq!(other.data, third.data);
}

#[tokio::test(start_paused = true)]
async fn a_view_stops_soon_after_the_last_ask() {
    let rig = Rig::new().await;
    let tab = rig.tab();
    rig.picture(1, None).await;

    time::sleep(Live::LINGER + Stream::TICK * 2).await;
    let detached = rig.browser.sent("Target.detachFromTarget");
    let session = format!("s-{tab}~2");
    assert_eq!(detached[0]["params"]["sessionId"], session);
    assert!(rig.driver.live.lock().views.is_empty());

    // The next ask starts it again.
    rig.picture(1, None).await;
    let started = rig.browser.sent("Page.startScreencast");
    assert_eq!(started.last().unwrap()["sessionId"], format!("s-{tab}~3"));

    // A stream that stopped leaves nothing behind, however often it starts.
    for _ in 0..3 {
        time::sleep(Live::LINGER + Stream::TICK * 2).await;
        rig.picture(1, None).await;
    }
    time::sleep(Live::LINGER + Stream::TICK * 2).await;
    let cdp = rig.driver.live.lock().cdp().unwrap();
    assert_eq!(cdp.frames_listened(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_frame_too_large_lowers_its_quality_then_its_width() {
    let rig = Rig::new().await;
    rig.browser.make_heavy();

    let framed = rig.picture(1, None).await;
    assert!(framed.data.len() <= BrowserFrameOutcome::MAX_FRAME_LEN);
    assert_eq!(jpeg_size(&framed.data).0, 480);
    let started = rig.browser.sent("Page.startScreencast");
    let sizes = started.iter().map(|command| {
        let params = &command["params"];
        (params["quality"].clone(), params["maxWidth"].clone())
    });
    let sizes = sizes.collect::<Vec<_>>();
    let expected = [(70, 640), (50, 640), (30, 640), (15, 640), (15, 480)];
    let expected =
        expected.map(|(quality, width)| (json!(quality), json!(width)));
    assert_eq!(sizes, expected);
}

#[tokio::test(start_paused = true)]
async fn a_first_ask_starts_the_browser_and_restores_the_tab() {
    let rig = Rig::new().await;
    rig.browser.die();

    let framed = rig.picture(1, None).await;
    assert_eq!(rig.browser.starts(), 2);
    assert_eq!(framed.view.host.as_deref(), Some("example.com"));
    assert_eq!(framed.view.title, "Example");

    // A chat without a page has no view.
    let computer = rig.computer.clone() as Arc<dyn Computer>;
    let closed = BrowserFrameOutcome::Closed {
        why: Live::NO_PAGE.to_owned(),
    };
    for root in [None, chat(2)] {
        let computer = computer.clone();
        let frame = rig.driver.frame(computer, 1, root, None, 640).await;
        assert_eq!(frame, closed);
    }
}

#[tokio::test(start_paused = true)]
async fn asks_keep_the_browser_open() {
    let rig = Rig::new().await;
    let mut after = None;
    let asking = Instant::now();
    while asking.elapsed() < Driver::IDLE + Duration::from_secs(60) {
        if let BrowserFrameOutcome::Frame { seq, .. } =
            rig.frame(1, after, 640).await
        {
            after = Some(seq);
        }
    }
    assert_eq!(rig.browser.closes(), 0);

    time::sleep(Driver::IDLE + Duration::from_secs(60)).await;
    assert_eq!(rig.browser.closes(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_second_ask_replaces_the_first() {
    let rig = Rig::new().await;
    let first = rig.picture(1, None).await;

    let asked = Instant::now();
    let replaced = async {
        let replaced = rig.frame(1, Some(first.seq), 640).await;
        (replaced, asked.elapsed())
    };
    let replacing = async {
        time::sleep(Duration::from_secs(1)).await;
        rig.frame(1, Some(first.seq), 640).await
    };
    let ((replaced, took), _) = tokio::join!(replaced, replacing);
    assert!(matches!(replaced, BrowserFrameOutcome::Same { .. }));
    assert!(took < Live::WAIT);
}

#[tokio::test(start_paused = true)]
async fn an_ask_while_a_call_holds_the_browser_is_answered() {
    let rig = Rig::new().await;
    // As a call that waits on a slow page holds it.
    let held = rig.driver.state.clone().lock_owned().await;
    let asked = Instant::now();
    let framed = rig.picture(1, None).await;
    assert!(asked.elapsed() < Duration::from_secs(1));
    assert_eq!(framed.view.title, "Example");
    drop(held);
}

/// The live view of a real browser, on pages served here: what devices are
/// shown, and what a person's input does. Runs only where `LEXEBOT_BROWSER`
/// names a browser ([`Config::from_env`]), and prints what it measured.
#[tokio::test]
#[ignore]
async fn a_real_browser_is_seen_and_handled() {
    if env::var(Config::COMMAND_VAR).is_err() {
        let var = Config::COMMAND_VAR;
        println!("Skipped: {var} names no browser");
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let real = Real::new(home.path()).await;
    let second = Duration::from_secs(1);

    // A page that changes shows as it does, 5 pictures a second at most.
    real.open(1, "/clock").await;
    let seen = real.watch(1, 1, 640, 3 * second).await;
    Real::summary("clock", &seen);
    assert!(seen.len() >= 5, "{}", seen.len());
    assert!(seen.len() <= 17, "{}", seen.len());
    assert!(seen.iter().all(|seen| seen.size.0 <= 640));

    // A still page brings a picture as it loads, then none.
    real.open(1, "/still").await;
    let seen = real.watch(1, 1, 640, 12 * second).await;
    Real::summary("still", &seen);
    assert!(seen.last().unwrap().len == 0, "No `same`");

    // The stream stops soon after the last ask.
    time::sleep(Live::LINGER + 2 * Stream::TICK).await;
    assert!(real.driver.live.lock().views.is_empty());

    // An ask while a call waits for a slow page is answered.
    let asking = async {
        time::sleep(second / 2).await;
        let asked = Instant::now();
        let seen = real.watch(1, 1, 640, Duration::ZERO).await;
        (seen, asked.elapsed())
    };
    let ((seen, took), ()) = tokio::join!(asking, real.open(1, "/slow"));
    println!("ask during a call: answered in {took:?}");
    assert!(seen[0].len > 0, "{seen:?}");
    assert!(took < 2 * second, "{took:?}");

    // A page of noise stays within the bound, at the widest asked.
    real.open(1, "/noise").await;
    let seen = real.watch(1, 1, 1600, 5 * second).await;
    Real::summary("noise", &seen);
    let framed = seen.iter().filter(|seen| seen.len > 0);
    let max_len = BrowserFrameOutcome::MAX_FRAME_LEN;
    assert!(framed.clone().all(|seen| seen.len <= max_len));
    assert!(framed.clone().count() >= 3, "{seen:?}");

    // Two chats watched at once: each stream brings its tab to the front.
    real.open(1, "/clock").await;
    real.open(2, "/clock").await;
    let (one, two) = tokio::join!(
        real.watch(1, 1, 640, 4 * second),
        real.watch(2, 2, 640, 4 * second),
    );
    Real::summary("two tabs, chat 1", &one);
    Real::summary("two tabs, chat 2", &two);

    // The same, with chat 3's tab in a window of its own.
    let cdp = real.driver.live.lock().cdp().unwrap();
    let url = format!("{}/clock?window", real.site);
    let window = CreateWindow {
        url,
        new_window: true,
    };
    cdp.call(None, &window).await.unwrap();
    let say = &mut |_: &str| ();
    let computer = &*real.computer;
    let tabs = real.driver.tabs(computer, chat(3), say).await.unwrap();
    let tab = tabs.iter().find(|tab| tab.url.contains("window")).unwrap();
    let number = tab.number;
    real.driver
        .switch(computer, chat(3), number, say)
        .await
        .unwrap();
    let (one, three) = tokio::join!(
        real.watch(1, 1, 640, 4 * second),
        real.watch(3, 3, 640, 4 * second),
    );
    Real::summary("two windows, chat 1", &one);
    Real::summary("two windows, chat 3", &three);
}

/// Chat `n`, by its root.
fn chat(n: u8) -> Chat {
    Some(NodeId::from_array([n; 16]))
}

/// A page titled `title` with a button, "Buy", and a link, "Help".
fn page(title: &str) -> Site {
    let nodes = vec![
        node(1, "RootWebArea", title, &[2, 3]),
        node(2, "button", "Buy", &[]),
        node(3, "link", "Help", &[]),
    ];
    Site {
        title: title.to_owned(),
        nodes: Value::Array(nodes),
    }
}

fn jpeg_size(jpeg: &[u8]) -> (u32, u32) {
    let reader = ImageReader::with_format(Cursor::new(jpeg), ImageFormat::Jpeg);
    reader.into_dimensions().unwrap()
}

/// A driver of a real browser, on a computer here, with [`Real::site`].
struct Real {
    driver: Arc<Driver>,
    computer: Arc<dyn Computer>,
    site: String,
}

/// A picture a device was shown, or `same` (`len` 0).
#[derive(Debug)]
struct Seen {
    len: usize,
    size: (u32, u32),
    viewport: (u32, u32),
    title: String,
    at: Duration,
}

/// `Target.createTarget`, of a tab in a window of its own.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateWindow {
    url: String,
    new_window: bool,
}

impl Command for CreateWindow {
    const METHOD: &'static str = "Target.createTarget";
    type Returns = target::Created;
}

impl Real {
    /// A real browser's driver, on a computer whose home is `home`.
    async fn new(home: &Path) -> Self {
        let site = Self::serve().await;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let local = LocalComputer::new(home.to_owned());
        tokio::spawn(server::serve(listener, Arc::new(local)));
        let computer = RemoteComputer::new(addr, ComputerState::Ready);
        Self {
            driver: Arc::new(Driver::new(Config::from_env())),
            computer: Arc::new(computer),
            site,
        }
    }

    /// Serves the test's pages, and answers their site.
    async fn serve() -> String {
        let clock = "<title>Clock</title><p id=t></p><script>\
                     setInterval(() => t.textContent = Date.now(), 50)\
                     </script>";
        let still = "<title>Still</title><p>Still.</p>";
        let noise = "<title>Noise</title><style>body { margin: 0 }</style>\
                     <canvas id=c></canvas><script>\
                     c.width = innerWidth; c.height = innerHeight; \
                     const x = c.getContext('2d'); function draw() { \
                     const d = x.createImageData(c.width, c.height); \
                     const u = new Uint32Array(d.data.buffer); \
                     for (let i = 0; i < u.length; i++) \
                     u[i] = (Math.random() * 0x1000000) | 0xff000000; \
                     x.putImageData(d, 0, 0); requestAnimationFrame(draw) } \
                     draw()</script>";
        let router = Router::new()
            .route("/clock", get(Html(clock)))
            .route("/still", get(Html(still)))
            .route("/noise", get(Html(noise)))
            .route(
                "/slow",
                get(|| async {
                    time::sleep(Duration::from_secs(3)).await;
                    Html("<title>Slow</title><p>Slow.</p>")
                }),
            );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        format!("http://{addr}")
    }

    /// Opens `path` of the site in chat `n`'s tab.
    async fn open(&self, n: u8, path: &str) {
        let url = Url::parse(&format!("{}{path}", self.site)).unwrap();
        let computer = &*self.computer;
        let say = &mut |_: &str| ();
        self.driver
            .open(computer, chat(n), &url, say)
            .await
            .unwrap();
    }

    /// Asks for chat `n`'s pictures as device `client` for `length`, and
    /// at least once, each once it has the last.
    async fn watch(
        &self,
        client: ClientId,
        n: u8,
        width: u32,
        length: Duration,
    ) -> Vec<Seen> {
        let start = Instant::now();
        let mut after = None;
        let mut seen = Vec::new();
        loop {
            let computer = self.computer.clone();
            let frame =
                self.driver.frame(computer, client, chat(n), after, width);
            let one = match frame.await {
                BrowserFrameOutcome::Frame {
                    seq,
                    data,
                    width,
                    height,
                    view,
                } => {
                    after = Some(seq);
                    Seen {
                        len: data.len(),
                        size: jpeg_size(&data),
                        viewport: (width, height),
                        title: view.title,
                        at: start.elapsed(),
                    }
                }
                BrowserFrameOutcome::Same { view } => Seen {
                    len: 0,
                    size: (0, 0),
                    viewport: (0, 0),
                    title: view.title,
                    at: start.elapsed(),
                },
                outcome => panic!("{outcome:?}"),
            };
            seen.push(one);
            if start.elapsed() >= length {
                return seen;
            }
        }
    }

    /// Prints what a device was shown.
    fn summary(what: &str, seen: &[Seen]) {
        let framed = seen.iter().filter(|seen| seen.len > 0);
        let count = framed.clone().count();
        let lens = framed.clone().map(|seen| seen.len);
        let (least, most) = (lens.clone().min(), lens.max());
        let sizes = framed.clone().map(|seen| seen.size);
        let sizes = sizes.collect::<BTreeSet<_>>();
        let viewports = framed.map(|seen| seen.viewport);
        let viewports = viewports.collect::<BTreeSet<_>>();
        let titles = seen.iter().map(|seen| seen.title.as_str());
        let titles = titles.collect::<BTreeSet<_>>();
        let secs = seen.last().map(|seen| seen.at).unwrap_or_default();
        let same = seen.len() - count;
        println!(
            "{what}: {count} pictures and {same} same in {secs:?}, of \
             {least:?}..{most:?} bytes, sized {sizes:?}, viewports \
             {viewports:?}, titled {titles:?}"
        );
    }
}
