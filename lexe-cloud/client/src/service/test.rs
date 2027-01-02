use std::{
    collections::HashMap,
    env, fs,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::Path,
    pin::Pin,
    process,
    sync::atomic::{AtomicUsize, Ordering},
    task::{Context, Poll, ready},
    time::Instant,
};

use axum::{Router, response::Html, routing::get};
use base64::{Engine, engine::general_purpose::STANDARD};
use lexe_cloud_browser::fake::{Arrival, FakeBrowser, Reaction, Site, node};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, DuplexStream, ReadBuf, duplex},
    net::TcpStream,
    sync::mpsc,
    time,
};

use super::*;
use crate::{
    browser::{DEFAULT_SESSION, MAX_FILE_NAME, MAX_SCROLL, text},
    port_forward::{self, STREAM_WINDOW},
};

const SHOP: &str = "https://shop.example.com/";
const NEXT: &str = "https://shop.example.com/next";

/// A service, on a fake browser, `browser`, or on a real one.
struct Rig<B = FakeBrowser> {
    browser: B,
    service: Arc<Service>,
}

impl Rig {
    /// A service on a fake browser that serves the shop and its next page.
    fn new() -> Self {
        let (browser, machine) = FakeBrowser::on_machine();
        browser.serve(SHOP, shop("Cart: empty"));
        browser.serve(NEXT, next());
        let (command, display) = ("test-browser".to_owned(), ":7".to_owned());
        let service = Arc::new(Service::on(machine, command, display));
        Self { browser, service }
    }
}

impl Rig<()> {
    /// The browser's command, and its display if not `:1`.
    const COMMAND_VAR: &str = "LEXE_CLOUD_BROWSER";
    const DISPLAY_VAR: &str = "LEXE_CLOUD_BROWSER_DISPLAY";

    /// A service on the real browser [`Self::COMMAND_VAR`] names, on this
    /// machine with `home` as its home, if it names one.
    fn real(home: &Path) -> Option<Self> {
        let command = env::var(Self::COMMAND_VAR).ok()?;
        let display = env::var(Self::DISPLAY_VAR);
        let display = display.unwrap_or_else(|_| ":1".to_owned());
        let machine = Arc::new(ThisMachine::new(home.to_owned()));
        let service = Arc::new(Service::on(machine, command, display));
        Some(Self {
            browser: (),
            service,
        })
    }
}

impl<B> Rig<B> {
    /// Takes `step` in `session`: its answer, or why it failed.
    async fn take<T: DeserializeOwned>(
        &self,
        session: &str,
        step: Step,
    ) -> Result<T, StepError> {
        let session = Session::new(session.as_bytes()).unwrap();
        let answer = self.service.take(session, step).await?;
        Ok(serde_json::from_value(answer).unwrap())
    }

    /// Opens `url` in `session`.
    async fn open(&self, session: &str, url: &str) -> Acted {
        let url = url.to_owned();
        self.take(session, Step::Open { url }).await.unwrap()
    }

    /// Reads the page in `session`'s tab, whole.
    async fn read(&self, session: &str) -> Read {
        let read = Step::Read(ReadStep::default());
        self.take(session, read).await.unwrap()
    }

    /// The reference, as `e3`, of the thing whose line starts as `thing`
    /// in the page in `session`'s tab.
    async fn reference(&self, session: &str, thing: &str) -> String {
        let read = self.read(session).await;
        let line = read.lines.iter().map(|line| line.text.trim());
        let line = line.into_iter().find(|line| line.starts_with(thing));
        let line = line.unwrap_or_else(|| panic!("No {thing}: {read:?}"));
        let (_, reference) = line.rsplit_once('[').unwrap();
        reference.trim_end_matches(']').to_owned()
    }
}

/// A shop's page: a heading, a button, a search field, a list of sizes,
/// and a line that says `cart`.
fn shop(cart: &str) -> Site {
    let mut search = node(4, "textbox", "Search", &[]);
    let editable = json!({ "value": "plaintext" });
    search["properties"] = json!([{ "name": "editable", "value": editable }]);
    let option = |id, name| {
        let mut option = node(id, "option", name, &[]);
        option["properties"] = json!([]);
        option
    };
    let mut sizes = node(5, "combobox", "Size", &[11, 12, 13]);
    sizes["value"] = json!({ "value": "Small" });
    let nodes = vec![
        node(1, "RootWebArea", "Shop", &[2, 3, 4, 5, 6, 7]),
        node(2, "heading", "Shop", &[20]),
        node(20, "StaticText", "Shop", &[]),
        node(3, "button", "Add to cart", &[]),
        search,
        sizes,
        option(11, "Small"),
        option(12, "Medium"),
        option(13, "Large"),
        node(6, "paragraph", "", &[21]),
        node(21, "StaticText", cart, &[]),
        node(7, "button", "Leave", &[]),
    ];
    Site {
        title: "Shop".to_owned(),
        nodes: Value::Array(nodes),
    }
}

fn next() -> Site {
    let nodes = vec![
        node(1, "RootWebArea", "Next", &[2]),
        node(2, "paragraph", "", &[3]),
        node(3, "StaticText", "More plushies.", &[]),
    ];
    Site {
        title: "Next".to_owned(),
        nodes: Value::Array(nodes),
    }
}

/// The lines `acted` shows as changed.
fn changed(acted: &Acted) -> Vec<&str> {
    match &acted.shown {
        Shown::Changed { lines, .. } =>
            lines.iter().map(|line| line.text.trim()).collect(),
        shown => panic!("Expected changed lines, not {shown:?}"),
    }
}

/// The title of the page `acted` shows.
fn title(acted: &Acted) -> &str {
    match &acted.shown {
        Shown::Page { page, .. } => &page.title,
        shown => panic!("Expected a page, not {shown:?}"),
    }
}

/// Each step the driver has, as the service takes it: a page opened, read,
/// acted on, gone from and back to.
#[tokio::test]
async fn steps_drive_the_browser() {
    let rig = Rig::new();
    let opened = rig.open("s", SHOP).await;
    let Shown::Page { page, new_tab } = &opened.shown else {
        panic!("{opened:?}");
    };
    assert_eq!((page.title.as_str(), page.url.as_str()), ("Shop", SHOP));
    assert_eq!(*new_tab, None);
    let read = rig.read("s").await;
    assert_eq!((read.total, read.next), (read.lines.len(), None));
    let numbers = read.lines.iter().map(|line| line.number);
    assert!(numbers.eq(1..=read.total));

    // A click, a field filled, an option chosen and a key pressed, each
    // with the lines it changed.
    let button = rig.reference("s", "button \"Add to cart\"").await;
    let added = shop("Cart: 1 item").nodes;
    rig.browser.on_click(3, vec![Reaction::Change(added)]);
    let click = Step::Click { reference: button };
    let clicked = rig.take::<Acted>("s", click).await.unwrap();
    assert_eq!(clicked.did.as_deref(), Some("button \"Add to cart\""));
    assert_eq!(changed(&clicked), ["Cart: 1 item"]);

    let search = rig.reference("s", "textbox \"Search\"").await;
    let fill = Step::Fill {
        reference: search,
        text: "plushies".to_owned(),
        enter: false,
    };
    let filled = rig.take::<Acted>("s", fill).await.unwrap();
    assert_eq!(filled.did.as_deref(), Some("textbox \"Search\""));

    let sizes = rig.reference("s", "combobox \"Size\"").await;
    let select = Step::Select {
        reference: sizes.clone(),
        option: "large".to_owned(),
    };
    let selected = rig.take::<Acted>("s", select).await.unwrap();
    let line = format!("combobox \"Size\" value=\"Large\" [{sizes}]");
    assert_eq!(changed(&selected), [line.as_str()]);

    let emptied = shop("Cart: empty").nodes;
    rig.browser.on_key("End", vec![Reaction::Change(emptied)]);
    let press = Step::Press {
        key: "end".to_owned(),
    };
    let pressed = rig.take::<Acted>("s", press).await.unwrap();
    assert!(changed(&pressed).contains(&"Cart: empty"), "{pressed:?}");
    let press = Step::Press {
        key: "Control+a".to_owned(),
    };
    let error = rig.take::<Acted>("s", press).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(error.msg.contains("Enter, Escape"), "{error}");

    // Another page, and back.
    assert_eq!(title(&rig.open("s", NEXT).await), "Next");
    let back = rig.take::<Acted>("s", Step::Back).await.unwrap();
    assert_eq!(title(&back), "Shop");
}

/// The steps beyond those lexe.bot's agent takes reach the browser, as the
/// driver's tests show them working.
#[tokio::test]
async fn the_hands_steps_drive_the_browser() {
    let rig = Rig::new();
    rig.open("s", SHOP).await;
    rig.open("s", NEXT).await;
    let back = rig.take::<Acted>("s", Step::Back).await.unwrap();
    assert_eq!(title(&back), "Shop");
    let forward = rig.take::<Acted>("s", Step::Forward).await.unwrap();
    assert_eq!(title(&forward), "Next");
    let reloaded = rig.take::<Acted>("s", Step::Reload).await.unwrap();
    assert_eq!(title(&reloaded), "Next");
    assert_eq!(rig.browser.sent("Page.reload").len(), 1);

    // The mouse, over the shop's things.
    rig.open("s", SHOP).await;
    let add = rig.reference("s", "button \"Add to cart\"").await;
    let leave = rig.reference("s", "button \"Leave\"").await;
    let hovered = shop("Cart: thinking of it").nodes;
    rig.browser.on_hover(3, vec![Reaction::Change(hovered)]);
    let hover = Step::Hover {
        reference: add.clone(),
    };
    let hovered = rig.take::<Acted>("s", hover).await.unwrap();
    assert!(changed(&hovered).contains(&"Cart: thinking of it"));
    let scroll = |dy| Step::Scroll {
        reference: None,
        dx: 0,
        dy,
    };
    rig.take::<Acted>("s", scroll(300)).await.unwrap();
    let far = rig.take::<Acted>("s", scroll(MAX_SCROLL + 1)).await;
    assert_eq!(far.unwrap_err().kind, ErrorKind::Failed);
    let drag = Step::Drag {
        from: add.clone(),
        to: leave,
    };
    rig.take::<Acted>("s", drag).await.unwrap();
    let kinds = rig.browser.sent("Input.dispatchMouseEvent");
    let kinds = kinds.iter().map(|event| event["params"]["type"].clone());
    let kinds = kinds.collect::<Vec<_>>();
    assert!(kinds.contains(&json!("mouseWheel")), "{kinds:?}");
    assert!(kinds.contains(&json!("mousePressed")), "{kinds:?}");
    let check = Step::Check {
        reference: add,
        checked: true,
    };
    let error = rig.take::<Acted>("s", check).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Refused);

    // A new tab, and a wait for its load.
    let url = Some(NEXT.to_owned());
    let opened = rig.take::<Acted>("s", Step::NewTab { url }).await.unwrap();
    let Shown::Page { page, new_tab } = &opened.shown else {
        panic!("No page: {opened:?}");
    };
    assert_eq!((page.title.as_str(), new_tab.is_some()), ("Next", true));
    let url = Some("file:///etc/hostname".to_owned());
    let error = rig.take::<Acted>("s", Step::NewTab { url }).await;
    assert_eq!(error.unwrap_err().kind, ErrorKind::Failed);
    let wait = |timeout_ms| Step::WaitForLoad { timeout_ms };
    let loaded = rig.take::<Acted>("s", wait(5_000)).await.unwrap();
    assert_eq!(title(&loaded), "Next");
    rig.browser.set_arrival(Arrival::Loading);
    let error = rig.take::<Acted>("s", wait(300)).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::TimedOut);
}

/// A downloaded file comes in chunks of [`MAX_CHUNK`] bytes, by its plain
/// name in the Downloads folder, without the browser.
#[tokio::test]
async fn a_download_comes_in_chunks() {
    let rig = Rig::new();
    let name = "report (1).pdf";
    let file = (0..MAX_CHUNK + 3).map(|n| n as u8).collect::<Vec<_>>();
    let path = format!("{DOWNLOADS}/{name}");
    rig.service
        .machine
        .write(path.as_ref(), &file)
        .await
        .unwrap();
    let download = |name: &str, from| Step::Download {
        name: name.to_owned(),
        from,
    };

    let (size, chunk) = (file.len() as u64, MAX_CHUNK as u64);
    let first = rig.take::<Chunk>("s", download(name, 0)).await.unwrap();
    assert_eq!((first.size, first.next), (size, Some(chunk)));
    let second = rig.take::<Chunk>("s", download(name, chunk)).await;
    let second = second.unwrap();
    assert_eq!((second.size, second.next), (size, None));
    let mut got = STANDARD.decode(first.data).unwrap();
    got.extend(STANDARD.decode(second.data).unwrap());
    assert!(got == file);
    let past = rig.take::<Chunk>("s", download(name, size + 1)).await;
    let past = past.unwrap();
    assert_eq!((past.data.as_str(), past.next), ("", None));

    let gone = rig.take::<Chunk>("s", download("gone.pdf", 0)).await;
    let msg = gone.unwrap_err().msg;
    assert_eq!(msg, "No file gone.pdf in the Downloads folder");
    for name in ["", "..", "../.profile", "a/b"] {
        let error = rig.take::<Chunk>("s", download(name, 0)).await;
        assert_eq!(error.unwrap_err().kind, ErrorKind::BadRequest, "{name:?}");
    }
    assert_eq!(rig.browser.starts(), 0);
}

/// The steps of [`the_hands_steps_drive_the_browser`] on a real browser, on
/// pages served here. Runs only where `LEXE_CLOUD_BROWSER` names a browser
/// ([`Rig::real`]).
#[tokio::test]
#[ignore]
async fn a_real_browser_takes_the_hands_steps() {
    let home = tempfile::tempdir().unwrap();
    let Some(rig) = Rig::real(home.path()) else {
        let var = Rig::COMMAND_VAR;
        println!("Skipped: {var} names no browser");
        return;
    };
    let site = serve_pages().await;
    let page = |path: &str| format!("{site}{path}");
    let s = "s";

    // Back, forward, and a reload, which loads the page anew.
    rig.open(s, &page("/one")).await;
    rig.open(s, &page("/two")).await;
    let back = rig.take::<Acted>(s, Step::Back).await.unwrap();
    assert_eq!(title(&back), "One");
    let forward = rig.take::<Acted>(s, Step::Forward).await.unwrap();
    assert_eq!(title(&forward), "Two");
    rig.open(s, &page("/count")).await;
    rig.take::<Acted>(s, Step::Reload).await.unwrap();
    let read = rig.read(s).await;
    let lines = read.lines.iter().map(|line| line.text.trim());
    has(&lines.collect::<Vec<_>>(), "Loaded 2 times");

    // A menu that shows while the mouse is over it.
    rig.open(s, &page("/hover")).await;
    let menu = rig.reference(s, "button \"Menu\"").await;
    let hover = Step::Hover { reference: menu };
    let hovered = rig.take::<Acted>(s, hover).await.unwrap();
    has(&changed(&hovered), "link \"Settings\"");

    // The page scrolled, then a box in it.
    rig.open(s, &page("/scroll")).await;
    let scroll = |reference, dy| Step::Scroll {
        reference,
        dx: 0,
        dy,
    };
    let scrolled = rig.take::<Acted>(s, scroll(None, 300)).await.unwrap();
    println!("Page scrolled: {:?}", changed(&scrolled));
    has(&changed(&scrolled), "Scrolled to ");
    let inside = rig.reference(s, "button \"In the box\"").await;
    let scrolled = rig.take::<Acted>(s, scroll(Some(inside), 200)).await;
    let scrolled = scrolled.unwrap();
    println!("Box scrolled: {:?}", changed(&scrolled));
    has(&changed(&scrolled), "Box at ");

    // A list whose items move with the pointer.
    rig.open(s, &page("/drag")).await;
    let from = rig.reference(s, "button \"Alpha\"").await;
    let to = rig.reference(s, "button \"Gamma\"").await;
    let dragged = rig.take::<Acted>(s, Step::Drag { from, to }).await;
    has(&changed(&dragged.unwrap()), "Dropped Alpha on Gamma");
    // An HTML drag-and-drop, which the same drag does.
    rig.open(s, &page("/native")).await;
    let from = rig.reference(s, "button \"Card\"").await;
    let to = rig.reference(s, "button \"Bin\"").await;
    let dragged = rig.take::<Acted>(s, Step::Drag { from, to }).await;
    has(&changed(&dragged.unwrap()), "Dropped Card");

    // A checkbox, a radio button, a switch, and a button, which isn't one.
    rig.open(s, &page("/check")).await;
    let check = |reference: &str, checked| Step::Check {
        reference: reference.to_owned(),
        checked,
    };
    let agree = rig.reference(s, "checkbox \"I agree\"").await;
    let checked = rig.take::<Acted>(s, check(&agree, true)).await.unwrap();
    has(&changed(&checked), "Agree true");
    let again = rig.take::<Acted>(s, check(&agree, true)).await.unwrap();
    assert!(
        matches!(&again.shown, Shown::Changed { lines, .. } if lines.is_empty())
    );
    let unchecked = rig.take::<Acted>(s, check(&agree, false)).await.unwrap();
    has(&changed(&unchecked), "Agree false");
    let large = rig.reference(s, "radio \"Large\"").await;
    rig.take::<Acted>(s, check(&large, true)).await.unwrap();
    let error = rig
        .take::<Acted>(s, check(&large, false))
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Refused);
    let dark = rig.reference(s, "switch \"Dark mode\"").await;
    let checked = rig.take::<Acted>(s, check(&dark, true)).await.unwrap();
    has(&changed(&checked), "switch \"Dark mode\" checked");
    let send = rig.reference(s, "button \"Send\"").await;
    let error = rig.take::<Acted>(s, check(&send, true)).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Refused);

    // New tabs, of a page and blank.
    let url = Some(page("/two"));
    let opened = rig.take::<Acted>(s, Step::NewTab { url }).await.unwrap();
    let Shown::Page { page: two, new_tab } = &opened.shown else {
        panic!("No page: {opened:?}");
    };
    assert_eq!((two.title.as_str(), new_tab.is_some()), ("Two", true));
    let blank = rig.take::<Acted>(s, Step::NewTab { url: None }).await;
    let Shown::Page {
        new_tab: Some(blank),
        ..
    } = blank.unwrap().shown
    else {
        panic!("No new tab");
    };

    // The blank tab closed, which the close's answer lists no more, though
    // the browser answers the close before the tab is gone.
    let numbers =
        |tabs: Tabs| tabs.tabs.iter().map(|tab| tab.number).collect::<Vec<_>>();
    let tabs = rig.take::<Tabs>(s, Step::Tabs).await.unwrap();
    let mut left = numbers(tabs);
    left.retain(|number| *number != blank);
    let closed = rig.take::<Tabs>(s, Step::Close { number: blank }).await;
    assert_eq!(numbers(closed.unwrap()), left);

    // A page that loads for longer than a click waits, then loads.
    rig.open(s, &page("/one")).await;
    let pending = rig.reference(s, "link \"Pending\"").await;
    let click = Step::Click { reference: pending };
    let clicked = rig.take::<Acted>(s, click).await.unwrap();
    let Shown::Page { page: loading, .. } = &clicked.shown else {
        panic!("No page: {clicked:?}");
    };
    assert_eq!((loading.title.as_str(), loading.loading), ("Pending", true));
    let wait = |timeout_ms| Step::WaitForLoad { timeout_ms };
    let error = rig.take::<Acted>(s, wait(1_000)).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::TimedOut);
    let loaded = rig.take::<Acted>(s, wait(20_000)).await.unwrap();
    let Shown::Page { page: loaded, .. } = &loaded.shown else {
        panic!("No page: {loaded:?}");
    };
    assert_eq!((loaded.title.as_str(), loaded.loading), ("Pending", false));
}

/// The steps of `raw-page` on a real browser, on pages served here. Runs
/// only where `LEXE_CLOUD_BROWSER` names a browser ([`Rig::real`]).
#[tokio::test]
#[ignore]
async fn a_real_browser_reads_the_page_as_it_is() {
    let home = tempfile::tempdir().unwrap();
    let Some(rig) = Rig::real(home.path()) else {
        let var = Rig::COMMAND_VAR;
        println!("Skipped: {var} names no browser");
        return;
    };
    let site = serve_pages().await;
    let s = "s";

    // Pictures of what shows and of the whole page, which is taller.
    rig.open(s, &format!("{site}/scroll")).await;
    let png = async |full| {
        let shot = Step::Screenshot { full };
        let shot = rig.take::<Screenshot>(s, shot).await.unwrap();
        let png = STANDARD.decode(shot.png).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        // The height, from the PNG's header.
        u32::from_be_bytes(png[20..24].try_into().unwrap())
    };
    let (shown, whole) = (png(false).await, png(true).await);
    println!("Heights: {shown} shown, {whole} whole");
    assert!(whole > shown + 2_000, "{shown} {whole}");

    // Scripts, as values, a promise, what has no JSON, and a throw.
    let eval = async |script: &str| {
        let script = script.to_owned();
        rig.take::<Evaluated>(s, Step::Eval { script }).await
    };
    let value = |script| async move { eval(script).await.unwrap().value };
    assert_eq!(value("document.title").await, json!("Scroll"));
    assert_eq!(value("({ a: [1, 'b'] })").await, json!({ "a": [1, "b"] }));
    let later = "new Promise(done => setTimeout(() => done(42), 200))";
    assert_eq!(value(later).await, json!(42));
    assert_eq!(value("0 / 0").await, json!("NaN"));
    assert_eq!(value("undefined").await, Value::Null);
    let error = eval("throw new Error('boom')").await.unwrap_err();
    assert!(
        error.msg.starts_with("The script threw: Error: boom"),
        "{error:?}"
    );

    // A selector that matches once the page adds it, and one that can't.
    rig.open(s, &format!("{site}/later")).await;
    let wait = |selector: &str, timeout_ms| Step::WaitForSelector {
        selector: selector.to_owned(),
        timeout_ms,
    };
    let error = rig.take::<Tab>(s, wait("#late", 300)).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::TimedOut);
    let tab = rig.take::<Tab>(s, wait("p#late", 15_000)).await.unwrap();
    assert_eq!(tab.title, "Later");
    let error = rig.take::<Tab>(s, wait("p[[", 1_000)).await.unwrap_err();
    assert_eq!(error.msg, "The browser can't read that selector.");
}

/// Uploads on a real browser, into a file field and through a button that
/// asks for a file, on a page served here, each file kept in the home until
/// the session's next. Runs only where `LEXE_CLOUD_BROWSER` names a browser
/// ([`Rig::real`]).
#[tokio::test]
#[ignore]
async fn a_real_browser_takes_uploads() {
    let home = tempfile::tempdir().unwrap();
    let Some(rig) = Rig::real(home.path()) else {
        let var = Rig::COMMAND_VAR;
        println!("Skipped: {var} names no browser");
        return;
    };
    let site = serve_pages().await;
    let s = "s";
    let upload = async |thing: &str, name: &str, file: &[u8]| {
        let upload = Step::Upload {
            reference: rig.reference(s, thing).await,
            name: name.to_owned(),
            data: STANDARD.encode(file),
        };
        rig.take::<Acted>(s, upload).await.unwrap()
    };
    let uploads = home.path().join(UPLOADS);

    rig.open(s, &format!("{site}/upload")).await;
    let photo = upload("button \"Photo", "photo.png", b"png").await;
    has(&changed(&photo), "Got photo.png of 3 bytes");
    let kept = uploads.join("1/photo.png");
    assert_eq!(fs::read(&kept).unwrap(), b"png");
    let notes = upload("button \"Choose\"", "notes.txt", b"notes").await;
    has(&changed(&notes), "Picked notes.txt");
    assert!(!uploads.join("1").exists());
    assert_eq!(fs::read(uploads.join("2/notes.txt")).unwrap(), b"notes");
}

/// A file a real browser downloaded from a page served here, over a chunk
/// long, copied out of the Downloads folder a chunk a step. Runs only where
/// `LEXE_CLOUD_BROWSER` names a browser ([`Rig::real`]).
#[tokio::test]
#[ignore]
async fn a_real_browser_gives_its_downloads() {
    let home = tempfile::tempdir().unwrap();
    let Some(rig) = Rig::real(home.path()) else {
        let var = Rig::COMMAND_VAR;
        println!("Skipped: {var} names no browser");
        return;
    };
    let site = serve_pages().await;
    let s = "s";

    let opened = rig.open(s, &format!("{site}/report")).await;
    let [download] = &opened.happened.downloads[..] else {
        panic!("No one download: {opened:?}");
    };
    assert!(matches!(download.saved, Saved::Done { .. }), "{download:?}");
    let name = download.path.rsplit('/').next().unwrap().to_owned();
    let (mut got, mut from) = (Vec::new(), Some(0));
    while let Some(at) = from {
        let step = Step::Download {
            name: name.clone(),
            from: at,
        };
        let chunk = rig.take::<Chunk>(s, step).await.unwrap();
        got.extend(STANDARD.decode(chunk.data).unwrap());
        from = chunk.next;
    }
    assert!(got == report(), "{} bytes", got.len());
}

/// The headers of [`report`], served as a file to save.
const ATTACHMENT: [(&str, &str); 1] =
    [("content-disposition", "attachment; filename=\"report.bin\"")];

/// A file a chunk and 5 bytes long.
fn report() -> Vec<u8> {
    (0..MAX_CHUNK + 5).map(|n| (n % 251) as u8).collect()
}

/// Fails unless one of `lines` starts as `start`.
fn has(lines: &[&str], start: &str) {
    let has = lines.iter().any(|line| line.starts_with(start));
    assert!(has, "No {start}: {lines:?}");
}

/// Serves the pages of [`a_real_browser_takes_the_hands_steps`],
/// [`a_real_browser_reads_the_page_as_it_is`],
/// [`a_real_browser_takes_uploads`] and
/// [`a_real_browser_gives_its_downloads`], and answers their site.
async fn serve_pages() -> String {
    let one = "<title>One</title><p><a href=/two>Two</a></p><p>\
               <a href=/pending>Pending</a></p>";
    let two = "<title>Two</title><p>The second page.</p>";
    let count = "<title>Count</title><p id=n></p><script>\
                 sessionStorage.n = Number(sessionStorage.n || 0) + 1; \
                 n.textContent = `Loaded ${sessionStorage.n} times`\
                 </script>";
    let hover = "<title>Hover</title><style>.menu a { display: none } \
                 .menu:hover a { display: block }</style><div class=menu>\
                 <button>Menu</button><a href=/two>Settings</a></div>";
    let scroll = "<title>Scroll</title><p id=at style=\"position: fixed; \
                  top: 0; right: 0\">Top</p><p id=inner>Box at top</p>\
                  <div style=\"height: 120px; overflow: auto\" onscroll=\"\
                  inner.textContent = 'Box at ' + this.scrollTop\">\
                  <button>In the box</button><div style=\"height: 1000px\">\
                  </div></div><div style=\"height: 3000px\"></div><script>\
                  onscroll = () => at.textContent = \
                  'Scrolled to ' + Math.round(scrollY)</script>";
    // Pressed on an item, the pointer drops it on the item it is let go
    // over.
    let drag = "<title>Drag</title><style>button { display: block; \
                margin: 20px }</style><p id=said>Still</p><button>Alpha\
                </button><button>Beta</button><button>Gamma</button>\
                <script>let held = null, moves = 0; \
                for (const item of document.querySelectorAll('button')) \
                item.onpointerdown = () => { held = item.textContent; \
                moves = 0 }; onpointermove = () => { if (held) moves++ }; \
                onpointerup = (up) => { if (held) said.textContent = \
                `Dropped ${held} on ${up.target.textContent} after \
                ${moves} moves`; held = null }</script>";
    let check = "<title>Check</title><p id=said>Quiet</p><label>\
                 <input type=checkbox onchange=\"said.textContent = \
                 'Agree ' + this.checked\">I agree</label><label>\
                 <input type=radio name=size checked>Small</label><label>\
                 <input type=radio name=size>Large</label><button \
                 role=switch aria-checked=false onclick=\"this.setAttribute(\
                 'aria-checked', this.getAttribute('aria-checked') == \
                 'false')\">Dark mode</button><button>Send</button>";
    // Its picture comes after a click's wait for the page has ended.
    let pending = "<title>Pending</title><img src=/picture alt=Picture>";
    let picture = || async {
        time::sleep(Duration::from_secs(20)).await;
        ""
    };
    // The browser's own drag-and-drop, of a card that carries its name.
    let native = "<title>Native</title><p id=said>Still</p><button \
                  draggable=true ondragstart=\"event.dataTransfer.setData(\
                  'text/plain', 'Card')\">Card</button><button ondragover=\
                  \"event.preventDefault()\" ondrop=\"said.textContent = \
                  'Dropped ' + event.dataTransfer.getData('text/plain')\">\
                  Bin</button>";
    // A line the page adds after 5 s, after `open`'s wait.
    let later = "<title>Later</title><script>setTimeout(() => { \
                 const late = document.createElement('p'); late.id = 'late'; \
                 late.textContent = 'Late'; document.body.append(late) }, \
                 5000)</script>";
    // A file field, and a button that asks for a file with a hidden one.
    let upload = "<title>Upload</title><p id=said>No file</p><label>Photo \
                  <input type=file onchange=\"said.textContent = 'Got ' + \
                  this.files[0].name + ' of ' + this.files[0].size + \
                  ' bytes'\"></label><button onclick=pick.click()>Choose\
                  </button><input id=pick type=file hidden onchange=\"\
                  said.textContent = 'Picked ' + this.files[0].name\">";
    let router = Router::new()
        .route("/later", get(Html(later)))
        .route("/upload", get(Html(upload)))
        .route("/native", get(Html(native)))
        .route("/one", get(Html(one)))
        .route("/two", get(Html(two)))
        .route("/count", get(Html(count)))
        .route("/hover", get(Html(hover)))
        .route("/scroll", get(Html(scroll)))
        .route("/drag", get(Html(drag)))
        .route("/check", get(Html(check)))
        .route("/pending", get(Html(pending)))
        .route("/picture", get(picture))
        .route("/report", get(|| async { (ATTACHMENT, report()) }));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let serving = async move { axum::serve(listener, router).await };
    LxTask::spawn_unlogged("site server", serving).detach();
    format!("http://{addr}")
}

/// The steps of `raw-page` reach the browser: a picture, a script, and a
/// wait for a selector.
#[tokio::test]
async fn raw_page_steps_reach_the_browser() {
    let rig = Rig::new();
    let shot = Step::Screenshot { full: false };
    let error = rig.take::<Screenshot>("s", shot.clone()).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Failed);
    rig.open("s", SHOP).await;
    let shown = rig.take::<Screenshot>("s", shot).await.unwrap();
    assert_eq!(shown.png, FakeBrowser::SCREENSHOT);
    let whole = Step::Screenshot { full: true };
    rig.take::<Screenshot>("s", whole).await.unwrap();
    let sent = rig.browser.sent("Page.captureScreenshot");
    assert_eq!(sent[1]["params"]["clip"]["height"], 16_384.0);

    // A script's result, and what one threw.
    let eval = |script: &str| Step::Eval {
        script: script.to_owned(),
    };
    let title = json!({ "type": "string", "value": "Shop" });
    rig.browser.on_eval(json!({ "result": title }));
    let evaluated = rig.take::<Evaluated>("s", eval("document.title")).await;
    assert_eq!(evaluated.unwrap().value, json!("Shop"));
    let exception = json!({ "type": "object", "description": "Error: boom" });
    let details = json!({ "text": "Uncaught", "exception": exception });
    rig.browser
        .on_eval(json!({ "result": {}, "exceptionDetails": details }));
    let error = rig
        .take::<Evaluated>("s", eval("boom()"))
        .await
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Failed);
    assert_eq!(error.msg, "The script threw: Error: boom");

    // A selector that matches at once, one that never does, and one the
    // browser can't read.
    let wait = |selector: &str, timeout_ms| Step::WaitForSelector {
        selector: selector.to_owned(),
        timeout_ms,
    };
    rig.browser.select("#cart");
    let tab = rig.take::<Tab>("s", wait("#cart", 5_000)).await.unwrap();
    assert_eq!((tab.title.as_str(), tab.url.as_str()), ("Shop", SHOP));
    let error = rig.take::<Tab>("s", wait("#none", 600)).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::TimedOut);
    let error = rig.take::<Tab>("s", wait("a[[", 5_000)).await.unwrap_err();
    assert_eq!(error.msg, "The browser can't read that selector.");
    let far = rig.take::<Tab>("s", wait("#cart", 50_001)).await;
    assert_eq!(far.unwrap_err().kind, ErrorKind::Failed);
}

/// Sessions have tabs of their own, which a session lists, switches to and
/// closes.
#[tokio::test]
async fn sessions_have_tabs_of_their_own() {
    let rig = Rig::new();
    rig.open("s", SHOP).await;
    rig.open("t", NEXT).await;
    let listed = rig.take::<Tabs>("s", Step::Tabs).await.unwrap();
    let tabs = listed
        .tabs
        .iter()
        .map(|tab| (tab.title.as_str(), tab.in_use));
    let tabs = tabs.collect::<Vec<_>>();
    assert_eq!(
        tabs,
        [
            ("Shop", Some(InUse::Here)),
            ("Next", Some(InUse::Elsewhere))
        ]
    );

    let next = listed.tabs[1].number;
    let switch = Step::Switch { number: next };
    let switched = rig.take::<Acted>("s", switch).await.unwrap();
    assert_eq!(title(&switched), "Next");
    let close = Step::Close {
        number: listed.tabs[0].number,
    };
    let left = rig.take::<Tabs>("s", close).await.unwrap();
    let left = left.tabs.iter().map(|tab| (tab.title.as_str(), tab.in_use));
    assert_eq!(left.collect::<Vec<_>>(), [("Next", Some(InUse::Here))]);
}

/// A session's page is named, its title and address, without a read, once
/// the session has a tab.
#[tokio::test]
async fn a_page_is_named_unread() {
    let rig = Rig::new();
    let error = rig.take::<Tab>("s", Step::Page).await.unwrap_err();
    assert_eq!(
        (error.kind, error.msg.as_str()),
        (ErrorKind::Failed, NO_TAB)
    );

    rig.open("s", SHOP).await;
    rig.open("t", NEXT).await;
    let tab = rig.take::<Tab>("s", Step::Page).await.unwrap();
    assert_eq!((tab.title.as_str(), tab.url.as_str()), ("Shop", SHOP));
    assert_eq!(tab.in_use, Some(InUse::Here));
    let tab = rig.take::<Tab>("t", Step::Page).await.unwrap();
    assert_eq!(tab.title, "Next");
}

/// A wait reads the page until a line holds its text, and answers those
/// lines, or times out.
#[tokio::test]
async fn waits_find_a_text_that_comes() {
    let rig = Rig::new();
    rig.open("s", SHOP).await;
    let wait = Step::WaitForText {
        text: "1 ITEM".to_owned(),
        timeout_ms: 5_000,
    };
    let came = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        rig.browser.serve(SHOP, shop("Cart: 1 item"));
    };
    let (found, ()) = tokio::join!(rig.take::<Read>("s", wait), came);
    let found = found.unwrap();
    assert_eq!(found.lines.len(), 1, "{found:?}");
    assert!(found.lines[0].text.ends_with("Cart: 1 item"), "{found:?}");

    let began = Instant::now();
    let wait = Step::WaitForText {
        text: "nowhere".to_owned(),
        timeout_ms: 600,
    };
    let error = rig.take::<Read>("s", wait).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::TimedOut);
    assert!(began.elapsed() >= Duration::from_millis(500));
}

/// A wait is bounded in time and in the text it looks for.
#[tokio::test]
async fn waits_are_bounded() {
    let rig = Rig::new();
    rig.open("s", SHOP).await;
    let too_long = Step::WaitForText {
        text: "Cart".to_owned(),
        timeout_ms: u32::try_from(MAX_WAIT.as_millis()).unwrap() + 1,
    };
    let error = rig.take::<Read>("s", too_long).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Failed);
    let too_much = Step::WaitForText {
        text: "a".repeat(MAX_WAIT_TEXT + 1),
        timeout_ms: 1_000,
    };
    let error = rig.take::<Read>("s", too_much).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Failed);
}

/// A wait ends at its timeout, a read under way included: here, those that
/// wait for the browser while another session's click holds it.
#[tokio::test]
async fn waits_end_at_their_timeout() {
    let rig = Rig::new();
    rig.open("s", SHOP).await;
    rig.open("t", NEXT).await;
    let reference = rig.reference("s", "button \"Add to cart\"").await;
    rig.browser.hold_presses();
    let service = rig.service.clone();
    let session = Session::new(b"s").unwrap();
    let click = async move {
        let _ = service.take(session, Step::Click { reference }).await;
    };
    LxTask::spawn("held click", click).detach();
    time::sleep(Duration::from_millis(100)).await;

    let ends_in_time = async |wait| {
        let started = Instant::now();
        let error = rig.take::<Value>("t", wait).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::TimedOut, "{error:?}");
        assert!(started.elapsed() < Duration::from_secs(1));
    };
    let text = "More".to_owned();
    ends_in_time(Step::WaitForText {
        text,
        timeout_ms: 300,
    })
    .await;
    ends_in_time(Step::WaitForLoad { timeout_ms: 300 }).await;
    let selector = "p".to_owned();
    ends_in_time(Step::WaitForSelector {
        selector,
        timeout_ms: 300,
    })
    .await;
}

/// What happened over a wait's reads names the first dialogs and counts
/// the rest.
#[test]
fn what_happened_adds_up() {
    let dialogs = |n: usize| {
        let dialog = Dialog {
            kind: "alert".to_owned(),
            message: "Hi".to_owned(),
            accepted: true,
        };
        vec![dialog; n]
    };
    let mut seen = Happened {
        dialogs: dialogs(4),
        ..Happened::default()
    };
    let then = Happened {
        dialogs: dialogs(3),
        more_dialogs: 2,
        refused_downloads: 1,
        ..Happened::default()
    };
    add(&mut seen, then);
    assert_eq!(seen.dialogs.len(), MAX_DIALOGS);
    assert_eq!((seen.more_dialogs, seen.refused_downloads), (4, 1));
}

/// A refusal carries the page's words it was refused over, and what they
/// are.
#[tokio::test]
async fn refusals_carry_the_pages_words() {
    let rig = Rig::new();
    rig.open("s", SHOP).await;
    let button = rig.reference("s", "button \"Add to cart\"").await;
    let fill = Step::Fill {
        reference: button,
        text: "Hi".to_owned(),
        enter: false,
    };
    let refused = rig.take::<Acted>("s", fill).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Refused);
    let words = Words {
        named: Named::Thing,
        text: "button \"Add to cart\"".to_owned(),
    };
    assert_eq!(refused.words, Some(words));

    let sizes = rig.reference("s", "combobox \"Size\"").await;
    let select = Step::Select {
        reference: sizes,
        option: "Huge".to_owned(),
    };
    let refused = rig.take::<Acted>("s", select).await.unwrap_err();
    let words = refused.words.unwrap();
    assert_eq!(words.named, Named::Options);
    assert_eq!(words.text, "Small\nMedium\nLarge");

    // A step that isn't a page's: no address but the web's, and no tab
    // before one is opened.
    let file = Step::Open {
        url: "file:///etc/passwd".to_owned(),
    };
    let error = rig.take::<Acted>("s", file).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Failed);
    let read = Step::Read(ReadStep::default());
    let error = rig.take::<Read>("t", read).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Failed);
    // In the CLI's words, not lexe.bot's agent's.
    assert!(
        error.msg.starts_with("This session has no tab"),
        "{error:?}"
    );
    assert!(error.msg.contains("`tab switch`"), "{error:?}");
}

/// The dialogs and downloads a step set off come back with its answer.
#[tokio::test]
async fn dialogs_and_downloads_are_seen() {
    let rig = Rig::new();
    rig.open("s", SHOP).await;
    let download = Reaction::Download("report.pdf".to_owned());
    rig.browser.on_click(3, vec![download]);
    let dialog = Reaction::Dialog("confirm".to_owned(), "Leave?".to_owned());
    rig.browser.on_click(7, vec![dialog]);

    let button = rig.reference("s", "button \"Add to cart\"").await;
    let click = Step::Click { reference: button };
    let clicked = rig.take::<Acted>("s", click).await.unwrap();
    let [download] = clicked.happened.downloads.as_slice() else {
        panic!("{clicked:?}");
    };
    assert_eq!(download.name, "report.pdf");
    let path = format!("{}/report.pdf", FakeBrowser::DOWNLOADS);
    assert_eq!(download.path, path);
    assert!(matches!(download.saved, Saved::Done { .. }), "{download:?}");

    let leave = rig.reference("s", "button \"Leave\"").await;
    let click = Step::Click { reference: leave };
    let clicked = rig.take::<Acted>("s", click).await.unwrap();
    let [dialog] = clicked.happened.dialogs.as_slice() else {
        panic!("{clicked:?}");
    };
    assert_eq!(
        (dialog.kind.as_str(), dialog.message.as_str()),
        ("confirm", "Leave?")
    );
}

/// A read answers the lines asked for, as many as fit, and where to read
/// on from.
#[tokio::test]
async fn reads_are_bounded() {
    let rig = Rig::new();
    rig.open("s", SHOP).await;
    let (driver, machine) = (&rig.service.driver, &*rig.service.machine);
    let session = Some(Session::new(b"s").unwrap());
    let (loaded, _) = driver.read(machine, session, &mut |_| ()).await.unwrap();
    let all = loaded.text.view(page::View::Full);
    let read = |step: ReadStep, max: usize| {
        let happened = driver::Happened::default();
        read_lines(&loaded, happened, &step, max)
    };

    // As many as fit, at least one, and from where the last stopped.
    let first = read(ReadStep::default(), all[0].len() + 1).unwrap();
    assert_eq!((first.lines.len(), first.next), (1, Some(2)));
    let one = read(ReadStep::default(), 1).unwrap();
    assert_eq!(one.lines, first.lines);
    let from = ReadStep {
        from: first.next,
        ..ReadStep::default()
    };
    let rest = read(from, MAX_READ_BYTES).unwrap();
    assert_eq!(rest.lines[0].number, 2);
    assert_eq!(rest.lines.len(), all.len() - 1);
    assert_eq!((rest.total, rest.next), (all.len(), None));
    for from in [0, all.len() + 1] {
        let past = ReadStep {
            from: Some(from),
            ..ReadStep::default()
        };
        read(past, MAX_READ_BYTES).unwrap_err();
    }

    // What holds a text, and what's under a thing.
    let find = ReadStep {
        find: Some("CART".to_owned()),
        ..ReadStep::default()
    };
    let found = read(find, MAX_READ_BYTES).unwrap();
    // A found line starts with its number, so the CLI prints it as it is.
    let first = &found.lines[0];
    let rest = first.text.strip_prefix(&first.number.to_string());
    let numbered = |rest: &str| rest.starts_with([':', ' ']);
    assert!(rest.is_some_and(numbered), "{first:?}");
    let printed = text::read(&found, text::Lines::Alone);
    assert_eq!(printed.lines().next(), Some(first.text.as_str()));
    let found = found.lines.iter().map(|line| line.text.as_str());
    assert!(found.clone().any(|line| line.contains("Cart: empty")));
    assert!(found.clone().any(|line| line.contains("Add to cart")));
    let button = rig.reference("s", "button \"Add to cart\"").await;
    let within = ReadStep {
        within: Some(button.clone()),
        ..ReadStep::default()
    };
    let thing = read(within, MAX_READ_BYTES).unwrap();
    let [line] = thing.lines.as_slice() else {
        panic!("{thing:?}");
    };
    assert!(line.text.ends_with(&format!("[{button}]")), "{line:?}");
    let both = ReadStep {
        find: Some("cart".to_owned()),
        within: Some(button),
        ..ReadStep::default()
    };
    read(both, MAX_READ_BYTES).unwrap_err();
}

/// A thing's lines are its own and those indented under it, found by its
/// reference at a line's end before one inside a line.
#[test]
fn within_takes_a_things_lines() {
    let lines = [
        "# Shop",
        "list [e1]",
        "  link \"A\" [e2]",
        "    In [e3] a run",
        "  link \"B\"",
        "    [B](https://b.example.com/)[e3]",
        "after",
    ];
    let lines = lines.map(str::to_owned).to_vec();
    let numbered = |at: &[usize]| {
        at.iter()
            .map(|at| (*at, lines[at - 1].clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        within(lines.clone(), "e1").unwrap(),
        numbered(&[2, 3, 4, 5, 6])
    );
    assert_eq!(within(lines.clone(), "e2").unwrap(), numbered(&[3, 4]));
    assert_eq!(within(lines.clone(), "e3").unwrap(), numbered(&[6]));
    within(lines, "e4").unwrap_err();
}

/// A step is stopped at its bound, and answered with why.
#[tokio::test]
async fn steps_are_bounded_in_time() {
    let rig = Rig::new();
    rig.open("s", SHOP).await;
    let button = rig.reference("s", "button \"Add to cart\"").await;
    rig.browser.hold_presses();
    let request = Request {
        v: PROTOCOL_VERSION,
        session: "s".to_owned(),
        step: Step::Click { reference: button },
    };
    let json = serde_json::to_vec(&request).unwrap();
    let started = Instant::now();
    let bound = Duration::from_millis(300);
    let (kind, answer) = rig.service.step(json, bound).await;
    assert!(started.elapsed() < bound * 3);
    assert_eq!(kind, "click");
    let Answer::Reply(Reply::Error(error)) = answer else {
        panic!("expected an error");
    };
    assert_eq!(error.kind, ErrorKind::Failed);
    assert!(error.msg.contains("longer than"), "{error}");

    // Cut in the middle of the driver's call, it left the driver to serve
    // the session's next step and another's, and to keep their tabs.
    rig.read("s").await;
    rig.open("t", NEXT).await;
    let tabs = format!("{DIR}/tabs.json");
    let tabs = rig.service.machine.read(tabs.as_ref(), None).await;
    serde_json::from_slice::<Value>(&tabs.unwrap().data).unwrap();
}

/// A reply too long is refused whole, never cut, and its length is its
/// JSON's.
#[test]
fn long_replies_are_refused_whole() {
    let reply = Reply::Ok(json!("a".repeat(100)));
    let (kept, len) = fitted(reply.clone(), 200);
    assert_eq!(kept, reply);
    assert_eq!(len, serde_json::to_vec(&reply).unwrap().len());
    let (refused, len) = fitted(reply, 50);
    let Reply::Error(error) = &refused else {
        panic!("expected an error");
    };
    assert_eq!(error.kind, ErrorKind::TooLarge);
    assert_eq!(len, serde_json::to_vec(&refused).unwrap().len());
}

/// Serves `rig`'s service within `limits`, at the address it answers.
async fn serving(rig: &Rig, limits: Limits) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let serve = serve_with(listener, rig.service.clone(), limits);
    LxTask::spawn("browser service", serve).detach();
    addr
}

/// A connection to `addr` that sent a request of `len` bytes' length, and
/// no more.
async fn stalling(addr: SocketAddr, len: usize) -> TcpStream {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let len = u32::try_from(len).unwrap();
    stream.write_all(&len.to_be_bytes()).await.unwrap();
    stream
}

/// A connection to `addr` that sent a ping.
async fn pinging(addr: SocketAddr) -> TcpStream {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let ping = Request {
        v: PROTOCOL_VERSION,
        session: DEFAULT_SESSION.to_owned(),
        step: Step::Ping,
    };
    browser::send(&mut stream, &ping, MAX_REQUEST)
        .await
        .unwrap();
    stream
}

/// Sends `request` as one frame to a fresh service on `rig`, and reads its
/// reply.
async fn call(rig: &Rig, request: &Value) -> Reply {
    let addr = serving(rig, Limits::SERVICE).await;
    let mut stream = TcpStream::connect(addr).await.unwrap();
    browser::send(&mut stream, request, MAX_REQUEST)
        .await
        .unwrap();
    let reply = browser::recv::<Reply>(&mut stream, MAX_REPLY).await;
    // One request per connection.
    let next = browser::recv::<Reply>(&mut stream, MAX_REPLY).await;
    assert!(next.unwrap().is_none());
    reply.unwrap().unwrap()
}

fn error_kind(reply: Reply) -> ErrorKind {
    match reply {
        Reply::Error(e) => e.kind,
        Reply::Ok(ok) => panic!("expected an error, got {ok}"),
    }
}

/// Over a connection, a ping answers the service's version, and a step the
/// browser's page.
#[tokio::test]
async fn connections_answer_steps() {
    let rig = Rig::new();
    let ping = json!({ "v": 1, "session": "s", "step": { "kind": "ping" } });
    let Reply::Ok(ok) = call(&rig, &ping).await else {
        panic!("expected ok");
    };
    let pong = serde_json::from_value::<Pong>(ok).unwrap();
    assert_eq!(pong.version, env!("CARGO_PKG_VERSION"));
    // A ping starts no browser.
    assert_eq!(rig.browser.starts(), 0);

    let step = json!({ "kind": "open", "url": SHOP });
    let open = json!({ "v": 1, "session": "s", "step": step });
    let Reply::Ok(ok) = call(&rig, &open).await else {
        panic!("expected ok");
    };
    let acted = serde_json::from_value::<Acted>(ok).unwrap();
    assert_eq!(title(&acted), "Shop");
}

/// Requests the service can't take are answered with an error that says
/// why.
#[tokio::test]
async fn refused_requests_say_why() {
    let rig = Rig::new();
    let newer = json!({ "v": 2, "step": { "kind": "ping", "x": [] } });
    assert_eq!(
        error_kind(call(&rig, &newer).await),
        ErrorKind::UnknownVersion
    );
    let unknown =
        json!({ "v": 1, "session": "s", "step": { "kind": "teleport" } });
    assert_eq!(
        error_kind(call(&rig, &unknown).await),
        ErrorKind::UnknownStep
    );
    let long = "a".repeat(browser::MAX_SESSION_NAME + 1);
    let long = json!({ "v": 1, "session": long, "step": { "kind": "ping" } });
    assert_eq!(error_kind(call(&rig, &long).await), ErrorKind::BadRequest);
    let malformed = json!({ "v": 1, "step": "ping" });
    assert_eq!(
        error_kind(call(&rig, &malformed).await),
        ErrorKind::BadRequest
    );
    let no_version = json!({ "session": "s" });
    assert_eq!(
        error_kind(call(&rig, &no_version).await),
        ErrorKind::BadRequest
    );
}

/// A request that opens as a web page's would, so that a page in the
/// container cannot speak to the service, is answered with an error frame:
/// its first bytes read as a length past the bound.
#[tokio::test]
async fn web_requests_are_refused() {
    let rig = Rig::new();
    let addr = serving(&rig, Limits::SERVICE).await;

    // Each HTTP method a page sends, `GET` opening a WebSocket's handshake
    // too, then TLS's first record, as an `https:` fetch opens.
    let openings = [
        b"GET ",
        b"HEAD",
        b"POST",
        b"PUT ",
        b"DELE",
        b"OPTI",
        b"PATC",
        b"\x16\x03\x01\x02",
    ];
    for opening in openings {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        // No more than the service reads, which a close would reset.
        stream.write_all(opening).await.unwrap();
        let reply = browser::recv::<Reply>(&mut stream, MAX_REPLY).await;
        let kind = error_kind(reply.unwrap().unwrap());
        assert_eq!(kind, ErrorKind::BadRequest, "{opening:?}");
    }
}

/// Connections past the bound wait, unread, for one being served to end.
/// Those that send only a length hold the bound and no more, and a ping
/// behind them is answered once they time out.
#[tokio::test]
async fn stalled_connections_wait_their_turn() {
    const CONNECTIONS: usize = 4;
    const TIMEOUT: Duration = Duration::from_millis(300);
    let rig = Rig::new();
    let limits = Limits {
        connections: CONNECTIONS,
        request: TIMEOUT,
        upload: TIMEOUT,
        ..Limits::SERVICE
    };
    let addr = serving(&rig, limits).await;

    // Twice the bound, each declaring the longest request, then a ping.
    let started = Instant::now();
    let mut stalled = Vec::new();
    for _ in 0..2 * CONNECTIONS {
        stalled.push(stalling(addr, MAX_REQUEST).await);
    }
    let mut pinger = pinging(addr).await;

    // The first `CONNECTIONS` time out together. Had the rest been read
    // as they came, they would too; they time out a turn later.
    for (i, stream) in stalled.iter_mut().enumerate() {
        let reply = browser::recv::<Reply>(stream, MAX_REPLY).await;
        assert_eq!(error_kind(reply.unwrap().unwrap()), ErrorKind::BadRequest);
        let turns = if i < CONNECTIONS { 1 } else { 2 };
        assert!(started.elapsed() >= turns * TIMEOUT, "{i}");
    }
    let reply = browser::recv::<Reply>(&mut pinger, MAX_REPLY).await;
    assert!(matches!(reply.unwrap(), Some(Reply::Ok(_))));
    assert!(started.elapsed() >= 2 * TIMEOUT);
}

/// Frames past the bytes the service holds wait for their share: a ping
/// behind two stalled requests that hold it all is answered once they time
/// out.
#[tokio::test]
async fn frames_wait_for_their_share() {
    const TIMEOUT: Duration = Duration::from_millis(300);
    let rig = Rig::new();
    let limits = Limits {
        held: 2 * MAX_QUICK_REQUEST,
        request: TIMEOUT,
        upload: TIMEOUT,
        ..Limits::SERVICE
    };
    let addr = serving(&rig, limits).await;

    let started = Instant::now();
    let mut stalled = Vec::new();
    for _ in 0..2 {
        stalled.push(stalling(addr, MAX_QUICK_REQUEST).await);
    }
    // Once they hold their shares.
    time::sleep(TIMEOUT / 3).await;
    let mut pinger = pinging(addr).await;
    let reply = browser::recv::<Reply>(&mut pinger, MAX_REPLY).await;
    assert!(matches!(reply.unwrap(), Some(Reply::Ok(_))));
    assert!(started.elapsed() >= TIMEOUT);
    for stream in &mut stalled {
        let reply = browser::recv::<Reply>(stream, MAX_REPLY).await;
        assert_eq!(error_kind(reply.unwrap().unwrap()), ErrorKind::BadRequest);
    }
}

/// An upload's file goes into the page from a folder of its own, kept
/// until the session's next upload or its tab's close, or past the most
/// kept, and gone at once if the page didn't take it.
#[tokio::test]
async fn uploads_are_kept_a_while() {
    let rig = Rig::new();
    rig.browser.on_click(3, vec![Reaction::Chooser]);
    let (add, leave) = ("button \"Add to cart\"", "button \"Leave\"");
    let upload = async |session: &str, thing: &str| {
        let reference = rig.reference(session, thing).await;
        let name = "photo.png".to_owned();
        let data = STANDARD.encode(session);
        let upload = Step::Upload {
            reference,
            name,
            data,
        };
        rig.take::<Acted>(session, upload).await
    };
    let folder = |number: u64| format!("{UPLOADS}/{number}");

    // The file, whole, where the page takes it from.
    rig.open("s", SHOP).await;
    upload("s", add).await.unwrap();
    let path = format!("{}/photo.png", folder(1));
    assert_eq!(rig.browser.files(), [[format!("/home/agent/{path}")]]);
    let file = rig.service.machine.read(Path::new(&path), None).await;
    assert_eq!(file.unwrap().data, b"s");
    assert!(rig.browser.removed().is_empty());

    // One the page didn't take goes, and the session's last stays; the
    // next takes its place.
    upload("s", leave).await.unwrap_err();
    assert_eq!(rig.browser.removed(), [folder(2)]);
    upload("s", add).await.unwrap();
    assert_eq!(rig.browser.removed(), [folder(2), folder(1)]);

    // Its tab's close, though the browser closed with it, its last.
    let page = rig.take::<Tab>("s", Step::Page).await.unwrap();
    let close = Step::Close {
        number: page.number,
    };
    let closed = rig.take::<Tabs>("s", close).await.unwrap_err();
    assert_eq!(closed.msg, Driver::LAST_TAB);
    assert_eq!(rig.browser.removed(), [folder(2), folder(1), folder(3)]);

    // The oldest past the most kept, one for each tab.
    for n in 0..=MAX_UPLOADS {
        let session = format!("s{n}");
        rig.open(&session, SHOP).await;
        upload(&session, add).await.unwrap();
    }
    assert_eq!(rig.browser.removed().last(), Some(&folder(4)));
}

/// An upload cut short at its step's bound leaves its file kept, to go
/// with the session's next.
#[tokio::test]
async fn a_cut_upload_stays_kept() {
    let rig = Rig::new();
    rig.open("s", SHOP).await;
    let reference = rig.reference("s", "button \"Add to cart\"").await;
    rig.browser.hold_presses();
    let upload = Step::Upload {
        reference,
        name: "photo.png".to_owned(),
        data: STANDARD.encode("png"),
    };
    let request = Request {
        v: PROTOCOL_VERSION,
        session: "s".to_owned(),
        step: upload,
    };
    let json = serde_json::to_vec(&request).unwrap();
    let (_, answer) = rig.service.step(json, Duration::from_millis(300)).await;
    let Answer::Reply(reply) = answer else {
        panic!("expected a reply");
    };
    assert_eq!(error_kind(reply), ErrorKind::Failed);
    let uploads = rig.service.uploads.lock().await;
    let kept = uploads
        .kept
        .iter()
        .map(|upload| (upload.folder, upload.tab));
    assert_eq!(kept.collect::<Vec<_>>(), [(1, None)]);
}

/// The service takes an upload's file only by a name of its own, as
/// base64, of [`MAX_UPLOAD`] bytes at most, before it reaches the
/// container.
#[tokio::test]
async fn uploads_are_checked() {
    let rig = Rig::new();
    let upload = |name: &str, data: &str| {
        let step = json!({
            "kind": "upload",
            "reference": "e1",
            "name": name,
            "data": data,
        });
        json!({ "v": 1, "session": "s", "step": step })
    };
    let refused =
        async |name: &str, data: &str| match call(&rig, &upload(name, data))
            .await
        {
            Reply::Error(e) if e.kind == ErrorKind::BadRequest => e.msg,
            reply => panic!("{name:?}: {reply:?}"),
        };

    let (long, wide) = ("a".repeat(MAX_FILE_NAME + 1), "é".repeat(101));
    let names = ["", ".", "..", "a/b", "/etc/passwd", "../a", "a\0b"];
    for name in names.into_iter().chain([long.as_str(), wide.as_str()]) {
        let msg = refused(name, "cG5n").await;
        assert!(msg.starts_with("A file's name"), "{name:?}: {msg}");
    }
    browser::check_file_name(&"a".repeat(MAX_FILE_NAME)).unwrap();
    let msg = refused("photo.png", "not base64").await;
    assert_eq!(msg, "The file isn't base64");
    let over = STANDARD.encode(vec![0; MAX_UPLOAD + 1]);
    let msg = refused("photo.png", &over).await;
    assert!(msg.starts_with("A file is"), "{msg}");
    assert_eq!(rig.browser.starts(), 0);
}

/// The service's start removes the files of its last run's uploads.
#[tokio::test]
async fn a_start_removes_the_last_uploads() {
    let (fake, machine) = FakeBrowser::on_machine();
    let (command, display) = ("test-browser".to_owned(), ":7".to_owned());
    let service = Service::on(machine, command, display);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    LxTask::spawn("browser service", serve(listener, service)).detach();
    let mut pinger = pinging(addr).await;
    let reply = browser::recv::<Reply>(&mut pinger, MAX_REPLY).await;
    assert!(matches!(reply.unwrap(), Some(Reply::Ok(_))));
    assert_eq!(fake.removed(), [UPLOADS]);
}

// --- Port-forwards --- //

/// The bytes the in-memory stream in the sealed stream's place holds each
/// way, as the sealed stream's own.
const STREAM_BUF: usize = 64 << 10;

/// What the service logs of a request: its kind and how it ended.
type Logged = Option<(&'static str, &'static str)>;

/// `rig`'s service answering a request on `stream`, as it answers one from
/// hostd: what it logs, once the request ends.
fn answering(
    rig: &Rig,
    stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
) -> LxTask<Logged> {
    let service = rig.service.clone();
    let held = Arc::new(Semaphore::new(MAX_HELD >> 10));
    let answered =
        async move { answer(stream, &service, &held, Limits::SERVICE).await };
    LxTask::spawn("the service's end", answered)
}

/// A connection to `rig`'s service over an in-memory stream, in the sealed
/// stream's place: the client's end, and what the service logs once the
/// request ends.
fn connected(rig: &Rig) -> (DuplexStream, LxTask<Logged>) {
    let (client, service_end) = duplex(STREAM_BUF);
    (client, answering(rig, service_end))
}

/// Asks the service on `stream` to forward `ports`: its reply.
async fn ask_forward(stream: &mut DuplexStream, ports: &[u16]) -> Reply {
    let request = Request {
        v: PROTOCOL_VERSION,
        session: DEFAULT_SESSION.to_owned(),
        step: Step::PortForward {
            ports: ports.to_vec(),
        },
    };
    browser::call(stream, &request).await.unwrap().unwrap()
}

/// A forward running on `rig`'s service.
struct Forwarding {
    /// What the CLI's end said.
    said: Arc<std::sync::Mutex<Vec<String>>>,
    /// The CLI's end: how it ended.
    cli: LxTask<anyhow::Result<()>>,
    /// The service's end: what it logs once the forward ends.
    service: LxTask<Logged>,
}

impl Forwarding {
    /// A forward of `ports`, whose CLI's end reaches port `p` at
    /// `127.0.0.1:q`, for each `(p, q)` of `servers`, as a server on the Mac.
    async fn start(rig: &Rig, ports: &[u16], servers: &[(u16, u16)]) -> Self {
        let servers = servers.iter().copied().collect::<HashMap<_, _>>();
        let dial = move |port| {
            let server = servers.get(&port).copied();
            async move {
                let server = (Ipv4Addr::LOCALHOST, server?);
                TcpStream::connect(server).await.ok()
            }
        };
        let (stream, service) = connected(rig);
        Self::over(stream, service, ports, dial).await
    }

    /// A forward of `ports` on the service whose end of `stream` is
    /// `service`, its CLI's end reaching a port as `dial` does.
    async fn over<D, F, S>(
        mut stream: DuplexStream,
        service: LxTask<Logged>,
        ports: &[u16],
        dial: D,
    ) -> Self
    where
        D: Fn(u16) -> F + Send + 'static,
        F: Future<Output = Option<S>> + Send,
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        port_forward::start(&mut stream, ports).await.unwrap();
        let said = Arc::<std::sync::Mutex<Vec<String>>>::default();
        let saying = said.clone();
        let ports = ports.to_vec();
        let serve = async move {
            let say =
                &mut |line: &str| saying.lock().unwrap().push(line.to_owned());
            port_forward::serve_with(stream, &ports, dial, say).await
        };
        let cli = LxTask::spawn("the CLI's end", serve);
        Self { said, cli, service }
    }

    fn said(&self) -> Vec<String> {
        self.said.lock().unwrap().clone()
    }
}

/// A server on `127.0.0.1`, as a dev server on the Mac, serving each
/// connection with `serve`: its port.
async fn mac_server<F>(serve: impl Fn(TcpStream) -> F + Send + 'static) -> u16
where
    F: Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let serving = async move {
        loop {
            let (socket, _) = listener.accept().await.unwrap();
            LxTask::spawn("a Mac connection", serve(socket)).detach();
        }
    };
    LxTask::spawn("a Mac server", serving).detach();
    port
}

/// Sends back what a connection sends, then its end.
async fn echo(mut socket: TcpStream) {
    let (mut reader, mut writer) = socket.split();
    let _ = tokio::io::copy(&mut reader, &mut writer).await;
    let _ = writer.shutdown().await;
}

/// A port nothing listens on, on either loopback, as far as one can tell.
///
/// It lies below the ports a kernel gives a socket that names none (from
/// 32768 on Linux, 49152 on macOS), so that no other socket of these tests
/// gets it before its own test listens on it. And it is tried by
/// connecting, never by binding: a bound socket lives on in a child that
/// another test forks, until the child execs, and holds its port meanwhile.
fn free_port() -> u16 {
    const FIRST: u16 = 10_000;
    const PORTS: usize = 20_000;
    static NEXT: AtomicUsize = AtomicUsize::new(0);

    // Each process starts elsewhere, so that two runs at once seldom meet.
    let start = process::id() as usize * 101;
    loop {
        let next = start + NEXT.fetch_add(1, Ordering::Relaxed);
        let port = FIRST + u16::try_from(next % PORTS).unwrap();
        let listens =
            |ip: IpAddr| std::net::TcpStream::connect((ip, port)).is_ok();
        if !listens(Ipv4Addr::LOCALHOST.into())
            && !listens(Ipv6Addr::LOCALHOST.into())
        {
            return port;
        }
    }
}

/// A connection from a page in the desktop to `port` on its loopback.
async fn page(port: u16) -> TcpStream {
    TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap()
}

/// Sends `bytes` on `socket`, and reads them back.
async fn echoed(socket: &mut TcpStream, bytes: &[u8]) {
    socket.write_all(bytes).await.unwrap();
    let mut back = vec![0; bytes.len()];
    socket.read_exact(&mut back).await.unwrap();
    assert_eq!(back, bytes);
}

/// A forward carries a connection's bytes both ways, on `127.0.0.1` and on
/// `::1`, and each way's end as it comes: a connection closed one way stays
/// open the other.
#[tokio::test]
async fn a_forward_carries_bytes_both_ways() {
    let rig = Rig::new();
    let (answering, greeting) = (free_port(), free_port());
    // Answers once its client is done: all it sent, after its end.
    let answerer = mac_server(|mut socket| async move {
        let mut sent = Vec::new();
        socket.read_to_end(&mut sent).await.unwrap();
        socket.write_all(&sent).await.unwrap();
        socket.shutdown().await.unwrap();
    })
    .await;
    // Says hello and ends its way, then hears its client out.
    let (heard_tx, mut heard) = mpsc::unbounded_channel();
    let greeter = mac_server(move |mut socket| {
        let heard_tx = heard_tx.clone();
        async move {
            socket.write_all(b"hello").await.unwrap();
            socket.shutdown().await.unwrap();
            let mut sent = Vec::new();
            socket.read_to_end(&mut sent).await.unwrap();
            heard_tx.send(sent).unwrap();
        }
    })
    .await;
    let servers = [(answering, answerer), (greeting, greeter)];
    let _forward =
        Forwarding::start(&rig, &[answering, greeting], &servers).await;

    let mut loopbacks = vec![IpAddr::from(Ipv4Addr::LOCALHOST)];
    if std::net::TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).is_ok() {
        loopbacks.push(IpAddr::from(Ipv6Addr::LOCALHOST));
    }
    let sent = (0..=u8::MAX).cycle().take(1 << 20).collect::<Vec<_>>();
    for ip in loopbacks {
        let mut socket = TcpStream::connect((ip, answering)).await.unwrap();
        socket.write_all(&sent).await.unwrap();
        socket.shutdown().await.unwrap();
        let mut back = Vec::new();
        socket.read_to_end(&mut back).await.unwrap();
        assert!(back == sent, "{ip}");

        let mut socket = TcpStream::connect((ip, greeting)).await.unwrap();
        let mut hello = Vec::new();
        socket.read_to_end(&mut hello).await.unwrap();
        assert_eq!(hello, b"hello", "{ip}");
        socket.write_all(b"and you").await.unwrap();
        socket.shutdown().await.unwrap();
        assert_eq!(heard.recv().await.unwrap(), b"and you", "{ip}");
    }
}

/// A connection whose reader on the Mac stalls holds no more of the
/// forward than its stream's window, while another goes on. Once the reader
/// reads, every byte comes, in order.
#[tokio::test]
async fn a_stalled_reader_holds_no_more_than_its_window() {
    const MAC_BUF: usize = 16 << 10;
    const SENT: usize = 8 << 20;
    let rig = Rig::new();
    let port = free_port();
    // The Mac's ends of the forward's connections, in memory, so that no
    // socket's buffers hide what the forward holds.
    let (macs_tx, mut macs) = mpsc::unbounded_channel();
    let dial = move |_| {
        let (ours, theirs) = duplex(MAC_BUF);
        macs_tx.send(theirs).unwrap();
        async move { Some(ours) }
    };
    // What the service sends the CLI, counted.
    let (stream, service_end) = duplex(STREAM_BUF);
    let crossed = Arc::new(AtomicUsize::new(0));
    let counted = Counted {
        inner: service_end,
        written: crossed.clone(),
    };
    let service = answering(&rig, counted);
    let _forward = Forwarding::over(stream, service, &[port], dial).await;

    // A page sends 8 MiB to a server on the Mac that reads none of it, until
    // what crosses to the CLI stops.
    let sent = (0..=u8::MAX).cycle().take(SENT).collect::<Vec<_>>();
    let mut stalled_page = page(port).await;
    let mut stalled = macs.recv().await.unwrap();
    let sending = sent.clone();
    let sending = LxTask::spawn("the stalled page", async move {
        stalled_page.write_all(&sending).await.unwrap();
    });
    let mut held = 0;
    loop {
        time::sleep(Duration::from_millis(200)).await;
        let now = crossed.load(Ordering::Relaxed);
        if now == held && now > 0 {
            break;
        }
        held = now;
    }
    // The stream's window, what the Mac's end of the connection holds, and
    // HTTP/2's framing.
    let window = usize::try_from(STREAM_WINDOW).unwrap();
    let bound = window + MAC_BUF + (4 << 10);
    assert!((window..=bound).contains(&held), "{held} over {bound}");

    // Another connection goes on meanwhile.
    let mut other_page = page(port).await;
    let mut other = macs.recv().await.unwrap();
    let other_sent = vec![7; 4 << 20];
    let writing = async {
        other_page.write_all(&other_sent).await.unwrap();
        other_page.shutdown().await.unwrap();
    };
    let mut got = Vec::new();
    let reading = other.read_to_end(&mut got);
    let ((), read) = tokio::join!(writing, reading);
    read.unwrap();
    assert!(got == other_sent);

    // The reader reads.
    let mut got = vec![0; SENT];
    stalled.read_exact(&mut got).await.unwrap();
    assert!(got == sent);
    sending.await.unwrap();
}

/// A stream that counts the bytes written to it.
struct Counted<S> {
    inner: S,
    written: Arc<AtomicUsize>,
}

impl<S: AsyncRead + Unpin> AsyncRead for Counted<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Counted<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = ready!(Pin::new(&mut self.inner).poll_write(cx, buf))?;
        self.written.fetch_add(written, Ordering::Relaxed);
        Poll::Ready(Ok(written))
    }

    fn poll_flush(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// Nothing listening on a port on the Mac closes that connection alone,
/// which the CLI says once, until a connection reaches the port.
#[tokio::test]
async fn nothing_listening_closes_that_connection_alone() {
    let rig = Rig::new();
    let (served, unserved, nobody) = (free_port(), free_port(), free_port());
    let echoer = mac_server(echo).await;
    let servers = [(served, echoer), (unserved, nobody)];
    let forward = Forwarding::start(&rig, &[served, unserved], &servers).await;
    let mut kept = page(served).await;
    echoed(&mut kept, b"a").await;

    // Closed, with no byte, each time.
    let unreached = async || {
        let mut closed = page(unserved).await;
        let mut read = Vec::new();
        closed.read_to_end(&mut read).await.unwrap();
        assert!(read.is_empty());
    };
    unreached().await;
    unreached().await;
    let nothing = format!("Nothing listens on localhost:{unserved} here.");
    assert_eq!(forward.said(), [nothing.as_str()]);
    echoed(&mut kept, b"b").await;

    // Said again once a server came and went.
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, nobody)).await;
    let server = server.unwrap();
    let mut reached = page(unserved).await;
    reached.write_all(b"c").await.unwrap();
    let (mut accepted, _) = server.accept().await.unwrap();
    let mut byte = [0];
    accepted.read_exact(&mut byte).await.unwrap();
    drop((server, accepted, reached));
    unreached().await;
    assert_eq!(forward.said(), [nothing.as_str(), nothing.as_str()]);
}

/// A forward is refused whole, listening on none of its ports, if it names
/// none, more than 8, one below 1024, one twice, or one the desktop can't
/// listen on; or if 4 run already, whoever asked, until one ends.
#[tokio::test]
async fn forwards_are_refused_whole() {
    let rig = Rig::new();
    let free = free_port();
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let taken_port = taken.local_addr().unwrap().port();
    let nine = (0..9).map(|_| free_port()).collect::<Vec<_>>();
    let refused = [
        vec![],
        nine,
        vec![free, 1023],
        vec![free, free],
        vec![free, taken_port],
    ];
    for ports in refused {
        let (mut stream, logged) = connected(&rig);
        let reply = ask_forward(&mut stream, &ports).await;
        assert_eq!(error_kind(reply), ErrorKind::Refused, "{ports:?}");
        assert_eq!(logged.await.unwrap(), Some(("port_forward", "refused")));
        let connected = TcpStream::connect((Ipv4Addr::LOCALHOST, free)).await;
        connected.unwrap_err();
    }
    drop(taken);

    let mut running = Vec::new();
    for _ in 0..MAX_FORWARDS {
        let (mut stream, logged) = connected(&rig);
        let reply = ask_forward(&mut stream, &[free_port()]).await;
        assert!(matches!(reply, Reply::Ok(_)), "{reply:?}");
        running.push((stream, logged));
    }
    let (mut stream, logged) = connected(&rig);
    let reply = ask_forward(&mut stream, &[free]).await;
    assert_eq!(error_kind(reply), ErrorKind::Refused);
    assert_eq!(logged.await.unwrap(), Some(("port_forward", "refused")));

    let (stream, logged) = running.pop().unwrap();
    drop(stream);
    assert_eq!(logged.await.unwrap(), Some(("port_forward", "ok")));
    let (mut stream, _logged) = connected(&rig);
    let reply = ask_forward(&mut stream, &[free]).await;
    assert!(matches!(reply, Reply::Ok(_)), "{reply:?}");
}

/// The 33rd connection at once waits, unaccepted, until one of the 32
/// before it ends.
#[tokio::test]
async fn the_33rd_connection_waits() {
    let rig = Rig::new();
    let port = free_port();
    let echoer = mac_server(echo).await;
    let _forward = Forwarding::start(&rig, &[port], &[(port, echoer)]).await;
    let mut carried = Vec::new();
    for _ in 0..port_forward::MAX_CONNECTIONS {
        let mut socket = page(port).await;
        echoed(&mut socket, b"a").await;
        carried.push(socket);
    }

    let mut waiting = page(port).await;
    waiting.write_all(b"b").await.unwrap();
    let mut byte = [0];
    let read = waiting.read_exact(&mut byte);
    time::timeout(Duration::from_millis(300), read)
        .await
        .unwrap_err();
    drop(carried.pop());
    waiting.read_exact(&mut byte).await.unwrap();
    assert_eq!(&byte, b"b");
}

/// Once the stream ends, as at the CLI's Ctrl-C, the forward's listeners
/// and its connections close.
#[tokio::test]
async fn the_listeners_go_with_the_stream() {
    let rig = Rig::new();
    let port = free_port();
    let echoer = mac_server(echo).await;
    let forward = Forwarding::start(&rig, &[port], &[(port, echoer)]).await;
    let mut carried = page(port).await;
    echoed(&mut carried, b"a").await;

    forward.cli.abort();
    let logged = forward.service.await.unwrap();
    assert_eq!(logged, Some(("port_forward", "ok")));
    let mut rest = Vec::new();
    let read = carried.read_to_end(&mut rest).await;
    assert!(read.is_err() || rest.is_empty(), "{read:?}");
    TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap_err();
}

/// Steps answer while a forward runs, idle and busy alike.
#[tokio::test]
async fn steps_answer_while_a_forward_runs() {
    let rig = Rig::new();
    let addr = serving(&rig, Limits::SERVICE).await;
    let ping = async || {
        let mut pinger = pinging(addr).await;
        let reply = browser::recv::<Reply>(&mut pinger, MAX_REPLY).await;
        assert!(matches!(reply.unwrap(), Some(Reply::Ok(_))));
    };
    let port = free_port();
    let echoer = mac_server(echo).await;
    let _forward = Forwarding::start(&rig, &[port], &[(port, echoer)]).await;
    ping().await;

    // 8 MiB through the forward, with a ping after the first.
    let (mut reader, mut writer) = page(port).await.into_split();
    let writing = LxTask::spawn("a busy page", async move {
        let chunk = vec![7; 1 << 20];
        for _ in 0..8 {
            writer.write_all(&chunk).await.unwrap();
        }
        writer.shutdown().await.unwrap();
    });
    let mut first = vec![0; 1 << 20];
    reader.read_exact(&mut first).await.unwrap();
    ping().await;
    let mut rest = Vec::new();
    reader.read_to_end(&mut rest).await.unwrap();
    assert_eq!(first.len() + rest.len(), 8 << 20);
    writing.await.unwrap();
}

/// The service logs a forward by its kind and how it ended, never a port:
/// refused, or ended once it carried a connection.
#[tokio::test]
async fn no_log_line_of_a_forward_carries_a_port() {
    let rig = Rig::new();
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let taken_port = taken.local_addr().unwrap().port();
    let (mut stream, logged) = connected(&rig);
    let Reply::Error(error) = ask_forward(&mut stream, &[taken_port]).await
    else {
        panic!("expected a refusal");
    };
    // The reply names it, for the CLI.
    assert!(error.msg.contains(&taken_port.to_string()), "{error}");
    let refused = logged.await.unwrap().unwrap();

    let free = free_port();
    let echoer = mac_server(echo).await;
    let forward = Forwarding::start(&rig, &[free], &[(free, echoer)]).await;
    echoed(&mut page(free).await, b"a").await;
    forward.cli.abort();
    let ended = forward.service.await.unwrap().unwrap();

    assert_eq!(refused, ("port_forward", "refused"));
    assert_eq!(ended, ("port_forward", "ok"));
    for (kind, outcome) in [refused, ended] {
        let line = format!("{kind}: {outcome}");
        assert!(!line.contains(&taken_port.to_string()), "{line}");
        assert!(!line.contains(&free.to_string()), "{line}");
    }
}
