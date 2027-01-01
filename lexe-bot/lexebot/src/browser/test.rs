//! The browser tools against a fake browser, and a real one if named.

use std::{
    env, fs, os::unix::fs::symlink, path::Path, process, time::Duration,
};

use axum::{
    Router,
    http::{HeaderMap, header},
    response::Html,
    routing::get,
};
use lexe_bot_agent::{
    computer::{
        Computer, ExitStatus, local::LocalComputer, remote::RemoteComputer,
        server,
    },
    test_utils::{ExecOutput, MemoryComputer, RecordingSink, SinkEvent},
};
use lexe_bot_core::{
    ids::NodeId,
    session::{ComputerState, DeltaField},
};
use lexe_byte_array::ByteArray;
use lexe_cloud_browser::fake::{Arrival, FakeBrowser, Site, node};
use tokio::{net::TcpListener, time};

use super::*;
use crate::browser::computer::fake_browser;

pub(super) const URL: &str = "https://example.com/quokkas";
/// The most bytes of a page a read takes, in the tests of that bound.
const MAX_READ: usize = 8 * 1024;

/// The tools, which share a driver, and their computer's fake browser,
/// whose element 4 is a password field on any page.
fn tools() -> (BrowserOpen, BrowserRead, FakeBrowser, Arc<MemoryComputer>) {
    tools_reading(4 << 20)
}

/// [`tools`], whose reads take at most `max_read` bytes of a page.
fn tools_reading(
    max_read: usize,
) -> (BrowserOpen, BrowserRead, FakeBrowser, Arc<MemoryComputer>) {
    let (browser, computer) = fake_browser();
    browser.set_password(4);
    let driver = Arc::new(Driver::new(Config {
        max_read,
        ..helpers::config("test-browser".to_owned(), ":7".to_owned())
    }));
    let driven = Driven::Home(driver);
    let (open, read) = (BrowserOpen(driven.clone()), BrowserRead(driven));
    (open, read, browser, computer)
}

/// A page titled "Quokkas": its heading, a paragraph for each of `lines`,
/// and a password field, element 4.
fn page(lines: &[&str]) -> Site {
    let paragraphs = (0..lines.len()).map(|i| 10 + i).collect::<Vec<_>>();
    let mut children = vec![2];
    children.extend(&paragraphs);
    children.push(4);
    let mut nodes = vec![
        node(1, "RootWebArea", "Quokkas", &children),
        node(2, "heading", "Quokkas", &[3]),
        node(3, "StaticText", "Quokkas", &[]),
        node(4, "textbox", "Password", &[]),
    ];
    nodes[1]["properties"] =
        json!([{ "name": "level", "value": { "value": 1 } }]);
    nodes[3]["value"] = json!({ "value": FakeBrowser::PASSWORD });
    for (paragraph, line) in paragraphs.iter().zip(lines) {
        nodes.push(node(*paragraph, "paragraph", "", &[paragraph + 100]));
        nodes.push(node(paragraph + 100, "StaticText", line, &[]));
    }
    Site {
        title: "Quokkas".to_owned(),
        nodes: Value::Array(nodes),
    }
}

/// Serves at [`URL`] a page of frames, each a paragraph of one of `texts`,
/// whose `iframe`s are named "Frame 0" and on.
fn serve_frames(browser: &FakeBrowser, texts: &[&str]) {
    let iframes = (20..20 + texts.len()).collect::<Vec<_>>();
    let mut nodes = vec![node(1, "RootWebArea", "Frames", &iframes)];
    for (index, (iframe, text)) in iframes.iter().zip(texts).enumerate() {
        let name = format!("Frame {index}");
        nodes.push(node(*iframe, "Iframe", &name, &[]));
        let tree = json!([
            node(1, "RootWebArea", "", &[2]),
            node(2, "paragraph", "", &[3]),
            node(3, "StaticText", text, &[]),
        ]);
        browser.serve_frame(URL, *iframe as i64, tree);
    }
    let site = Site {
        title: "Frames".to_owned(),
        nodes: Value::Array(nodes),
    };
    browser.serve(URL, site);
}

/// What `tool` answers for `input`, its JSON or why it failed, and what it
/// showed as it ran.
async fn run(
    tool: &dyn Tool,
    computer: &dyn Computer,
    input: Value,
) -> (Result<Value, String>, String) {
    run_in(None, tool, computer, input).await
}

/// [`run`], in `chat`.
pub(super) async fn run_in(
    chat: Option<NodeId>,
    tool: &dyn Tool,
    computer: &dyn Computer,
    input: Value,
) -> (Result<Value, String>, String) {
    run_bound(chat, None, tool, computer, input).await
}

/// [`run_in`], of a call whose approval bound `bound`, if anything.
pub(super) async fn run_bound(
    chat: Option<NodeId>,
    bound: Option<Value>,
    tool: &dyn Tool,
    computer: &dyn Computer,
    input: Value,
) -> (Result<Value, String>, String) {
    let mut sink = RecordingSink::default();
    let item = NodeId::from_array([1; 16]);
    let cx = ToolContext::new(computer, &mut sink, item).with_chat(chat);
    let mut cx = match bound {
        Some(bound) => cx.with_bound(bound),
        None => cx,
    };
    let answer = match tool.run(input, &mut cx).await {
        Ok(output) => Ok(serde_json::from_str(&output).unwrap()),
        Err(ToolError::Failed(why)) => Err(why),
        Err(error) => panic!("{error}"),
    };
    drop(cx);
    let shown = sink.events.iter().filter_map(|event| match event {
        SinkEvent::Delta(_, DeltaField::ToolOutput, text) =>
            Some(text.as_str()),
        _ => None,
    });
    (answer, shown.collect())
}

/// `browser_hand_over` ends the turn with the chat's page in front, in a
/// turn the user attends or one nobody does, and fails in a chat without
/// one and for a task out of bounds.
#[tokio::test]
async fn hand_over_needs_a_page() {
    let (open, _, browser, computer) = tools();
    browser.serve(URL, page(&["They smile."]));
    let hand_over = BrowserHandOver(open.0.clone());
    assert!(hand_over.ends_turn());
    let chat = Some(NodeId::from_array([1; 16]));
    let run = async |input: Value, unattended: bool| {
        let mut sink = RecordingSink::default();
        let item = NodeId::from_array([1; 16]);
        let cx = ToolContext::new(&*computer, &mut sink, item);
        let mut cx = cx.with_chat(chat).with_unattended(unattended);
        match hand_over.run(input, &mut cx).await {
            Ok(answer) => Ok(answer),
            Err(ToolError::Failed(why)) => Err(why),
            Err(error) => panic!("{error}"),
        }
    };
    let task = json!({ "task": "Sign in to example.com" });

    let no_page = Err(BrowserHandOver::NO_PAGE.to_owned());
    assert_eq!(run(task.clone(), false).await, no_page);

    let opened = run_in(chat, &open, &*computer, json!({ "url": URL })).await;
    opened.0.unwrap();
    let fronted = browser.sent("Target.activateTarget").len();
    let handed = Ok(BrowserHandOver::HANDED_OVER.to_owned());
    assert_eq!(run(task.clone(), false).await, handed);
    assert!(browser.sent("Target.activateTarget").len() > fronted);

    assert_eq!(run(task, true).await, handed);
    let long = json!({ "task": "a".repeat(HandOver::MAX_TASK_CHARS + 1) });
    let too_long = "The task has 81 characters, and may have at most 80.";
    assert_eq!(run(long, false).await, Err(too_long.to_owned()));
    let missing = "Give `task`: What the user should do, as plain text of at \
                   most 80 characters, as \"Sign in to example.com\".";
    assert_eq!(run(json!({}), false).await, Err(missing.to_owned()));
}

/// `browser_open` answers the page's address, title and top, framed, and
/// shows what it does: that it opens the page, and that it starts the
/// browser the first time.
#[tokio::test]
async fn open_answers_the_page_and_its_top() {
    let (open, _, browser, computer) = tools();
    browser.serve(URL, page(&["They smile."]));

    let (answer, shown) = run(&open, &*computer, json!({ "url": URL })).await;
    let text = "# Quokkas\nThey smile.\ntextbox \"Password\" password [e1]";
    let expected = json!({
        "url": { "untrusted": URL },
        "title": { "untrusted": "Quokkas" },
        "text": { "untrusted": text },
        "lines": "1-3 of 3",
    });
    assert_eq!(answer.unwrap(), expected);
    assert_eq!(shown, format!("Opening {URL}\nStarting the browser\n"));

    let (_, shown) = run(&open, &*computer, json!({ "url": URL })).await;
    assert_eq!(shown, format!("Opening {URL}\n"));
    assert_eq!(browser.starts(), 1);
}

/// `browser_read` reads the page from a line, finds lines from a line, and
/// reads what one can act on.
#[tokio::test]
async fn read_reads_on_finds_and_narrows() {
    let (open, reader, browser, computer) = tools();
    assert_eq!(reader.pages_read(&json!({})), 1);
    let lines = [
        "They smile.",
        "They live on Rottnest.",
        "Rottnest is small.",
    ];
    browser.serve(URL, page(&lines));
    run(&open, &*computer, json!({ "url": URL }))
        .await
        .0
        .unwrap();
    let read = |input| run(&reader, &*computer, input);

    let answer = read(json!({ "from": 4.0 })).await.0.unwrap();
    let text = "Rottnest is small.\ntextbox \"Password\" password [e1]";
    assert_eq!(answer["text"]["untrusted"], text);
    assert_eq!(answer["lines"], "4-5 of 5");
    assert!(answer.get("more").is_none());
    let past = read(json!({ "from": 6 })).await.0;
    assert_eq!(past.unwrap_err(), "The page's text has 5 lines");

    let answer = read(json!({ "find": "ROTTNEST" })).await.0.unwrap();
    let found = "3 (Quokkas): They live on Rottnest.\n\
                 4 (Quokkas): Rottnest is small.";
    assert_eq!(answer["text"]["untrusted"], found);
    assert_eq!(answer["found"], "2 of the page's 5 lines");
    let answer = read(json!({ "find": "rottnest", "from": 4 })).await;
    assert_eq!(answer.0.unwrap()["found"], "1 of the page's 5 lines");
    let answer = read(json!({ "find": "wombat" })).await.0.unwrap();
    assert_eq!(answer["found"], "None of the page's 5 lines");
    assert!(answer.get("text").is_none());

    let answer = read(json!({ "view": "actions" })).await.0.unwrap();
    let actions = "# Quokkas\ntextbox \"Password\" password [e1]";
    assert_eq!(answer["text"]["untrusted"], actions);
}

/// A page longer than a call's answer comes a part at a time, each with at
/// most [`web::MAX_READ_BYTES`] of its lines, and saying where the next
/// starts; `browser_open` answers only its top.
#[tokio::test]
async fn a_long_page_is_cut_within_the_bound() {
    let (open, read, browser, computer) = tools();
    let line = "Quokkas smile \"a lot\". ".repeat(4);
    let lines = vec![line.as_str(); 3000];
    browser.serve(URL, page(&lines));

    let input = json!({ "url": URL });
    let top = run(&open, &*computer, input).await.0.unwrap();
    let top_text = top["text"]["untrusted"].as_str().unwrap();
    let escaped = serde_json::to_string(top_text).unwrap().len();
    assert!(escaped <= helpers::TOP_BYTES, "{escaped}");

    let mut from = 1;
    let mut parts = 0;
    while from <= 3002 {
        let input = json!({ "from": from });
        let (answer, _) = run(&read, &*computer, input).await;
        let answer = answer.unwrap();
        let text = answer["text"]["untrusted"].as_str().unwrap();
        let escaped = serde_json::to_string(text).unwrap().len();
        assert!(escaped <= web::MAX_READ_BYTES, "{escaped}");
        let lines = answer["lines"].as_str().unwrap();
        let (shown, total) = lines.split_once(" of ").unwrap();
        assert_eq!(total, "3002");
        let (first, last) = shown.split_once('-').unwrap();
        assert_eq!(first, from.to_string());
        from = last.parse::<usize>().unwrap() + 1;
        let more = answer.get("more").and_then(Value::as_str);
        let next = format!("Use browser_read with from={from} to read on.");
        assert_eq!(more, (from <= 3002).then_some(next.as_str()));
        parts += 1;
    }
    assert!(parts > 2, "{parts}");
}

/// Only an http or https address opens, and the browser isn't started for
/// any other.
#[tokio::test]
async fn only_a_web_address_opens() {
    let (open, _, browser, computer) = tools();
    for url in ["file:///etc/passwd", "javascript:alert(1)", "example.com"] {
        let (answer, _) = run(&open, &*computer, json!({ "url": url })).await;
        let why = "browser_open opens only http and https addresses";
        assert_eq!(answer.unwrap_err(), why, "{url}");
    }
    assert_eq!(browser.starts(), 0);
    assert!(computer.execs().is_empty());
}

/// A PDF and a browser that can't start each say so, in words, as a
/// failure. A download's address answers the file it saved.
#[tokio::test]
async fn what_isnt_a_page_says_so() {
    let (open, _, browser, computer) = tools();
    browser.serve_pdf(URL);
    browser.serve_download("https://example.com/report");

    let (answer, _) = run(&open, &*computer, json!({ "url": URL })).await;
    let why = answer.unwrap_err();
    assert!(why.starts_with("The page is a PDF"), "{why}");
    let input = json!({ "url": "https://example.com/report" });
    let (answer, _) = run(&open, &*computer, input).await;
    let file = format!("{}/report.pdf", FakeBrowser::DOWNLOADS);
    let download = json!({
        "file": { "untrusted": file },
        "saved": "Done: 1234 bytes",
    });
    assert_eq!(answer.unwrap(), json!({ "downloads": [download] }));

    let (open, _, _, computer) = tools();
    computer.on_exec(|_| ExecOutput {
        stdout: Vec::new(),
        stderr: Vec::new(),
        status: ExitStatus::Code(127),
    });
    let (answer, shown) = run(&open, &*computer, json!({ "url": URL })).await;
    let why = "The browser, test-browser, isn't installed on this computer";
    assert_eq!(answer.unwrap_err(), why);
    assert_eq!(shown, format!("Opening {URL}\nStarting the browser\n"));
}

/// A password field's value never shows, even where the page's tree holds
/// it.
#[tokio::test]
async fn a_passwords_value_never_shows() {
    let (open, read, browser, computer) = tools();
    browser.serve(URL, page(&["Sign in."]));

    let (opened, _) = run(&open, &*computer, json!({ "url": URL })).await;
    let (read, _) = run(&read, &*computer, json!({})).await;
    for answer in [opened.unwrap(), read.unwrap()] {
        let text = answer.to_string();
        assert!(!text.contains(FakeBrowser::PASSWORD), "{text}");
        assert!(text.contains("textbox \\\"Password\\\" password [e1]"));
    }
}

/// A password field stays hidden once the page makes it plain, as its
/// "Show password" does.
#[tokio::test]
async fn a_password_made_plain_stays_hidden() {
    let (open, read, browser, computer) = tools();
    browser.serve(URL, page(&["Sign in."]));
    let input = json!({ "url": URL });
    run(&open, &*computer, input).await.0.unwrap();

    browser.show_password(4);
    let text = run(&read, &*computer, json!({})).await.0.unwrap();
    let text = text.to_string();
    assert!(!text.contains(FakeBrowser::PASSWORD), "{text}");
    assert!(text.contains("textbox \\\"Password\\\" password [e1]"));
}

/// The frames that come after the read's bound is spent each show as a line
/// that says so, under their `iframe`.
#[tokio::test]
async fn frames_past_the_bound_together_are_left_out() {
    let (open, _, browser, computer) = tools_reading(MAX_READ);
    let text = "Quokkas smile. ".repeat(200);
    serve_frames(&browser, &[&text, &text, &text]);

    let input = json!({ "url": URL });
    let answer = run(&open, &*computer, input).await.0.unwrap();
    let lines = answer["text"]["untrusted"].as_str().unwrap();
    for index in [0, 1] {
        let frame = format!("frame \"Frame {index}\"\n  Quokkas smile.");
        assert!(lines.contains(&frame), "{lines}");
    }
    let left_out = "frame \"Frame 2\"\n  This frame is too large to read.";
    assert!(lines.ends_with(left_out), "{lines}");
}

/// A frame alone past the read's bound, which ends the browser's
/// connection, shows as a line that says so.
#[tokio::test]
async fn a_frame_past_the_bound_alone_is_left_out() {
    let (open, _, browser, computer) = tools_reading(MAX_READ);
    serve_frames(&browser, &[&"Quokkas smile. ".repeat(700)]);

    let input = json!({ "url": URL });
    let answer = run(&open, &*computer, input).await.0.unwrap();
    let left_out = "frame \"Frame 0\"\n  This frame is too large to read.";
    assert_eq!(answer["text"]["untrusted"], left_out);
}

/// A frame past the read's bound that ends the browser's connection leaves
/// the frames after it unread, each a line that says so, and the next call
/// connects again.
#[tokio::test]
async fn frames_after_a_lost_connection_say_so() {
    let (open, read, browser, computer) = tools_reading(MAX_READ);
    serve_frames(&browser, &[&"Quokkas smile. ".repeat(700), "Quokkas."]);

    let input = json!({ "url": URL });
    let answer = run(&open, &*computer, input).await.0.unwrap();
    let lines = "frame \"Frame 0\"\n  This frame is too large to read.\n\
                 frame \"Frame 1\"\n  This frame could not be read.";
    assert_eq!(answer["text"]["untrusted"], lines);

    // The browser runs on, and says where in its `DevToolsActivePort`.
    let port_file = FakeBrowser::port_file(browser.port().unwrap());
    let path = Path::new(helpers::DIR).join("browser/DevToolsActivePort");
    computer.write(&path, port_file.as_bytes()).await.unwrap();
    let answer = run(&read, &*computer, json!({})).await.0.unwrap();
    assert_eq!(answer["text"]["untrusted"], lines);
    assert_eq!(browser.starts(), 1);
}

/// A page whose main frame alone is past the read's bound isn't read.
#[tokio::test]
async fn a_page_past_the_bound_fails() {
    let (open, _, browser, computer) = tools_reading(MAX_READ);
    browser.serve(URL, page(&[&"Quokkas smile. ".repeat(700)]));

    let input = json!({ "url": URL });
    let error = run(&open, &*computer, input).await.0.unwrap_err();
    assert!(error.starts_with("The page is too large"), "{error}");
}

/// A read just after the browser started again waits for the page of the
/// tab it restored to load.
#[tokio::test(start_paused = true)]
async fn a_restored_tab_is_read_once_its_page_loads() {
    let (read, browser, computer) = restored(Arrival::Loading).await;
    let loads = browser.clone();
    tokio::spawn(async move {
        time::sleep(Duration::from_secs(5)).await;
        loads.finish_loading();
    });

    let answer = run(&read, &*computer, json!({})).await.0.unwrap();
    assert_eq!(answer["title"]["untrusted"], "Quokkas", "{answer}");
    assert!(answer.get("loading").is_none(), "{answer}");
}

/// A restored tab whose page hasn't begun goes to it again.
#[tokio::test]
async fn a_restored_tab_not_begun_goes_to_its_page() {
    let (read, browser, computer) = restored(Arrival::NotBegun).await;

    let answer = run(&read, &*computer, json!({})).await.0.unwrap();
    assert_eq!(answer["title"]["untrusted"], "Quokkas", "{answer}");
    let methods = browser.methods();
    let navigated = methods.iter().filter(|m| *m == "Page.navigate");
    assert_eq!(navigated.count(), 2);
}

/// A restored tab whose page never comes says that it is still loading,
/// not that the page shows no text.
#[tokio::test(start_paused = true)]
async fn a_restored_page_that_never_comes_says_so() {
    let (read, browser, computer) = restored(Arrival::NotBegun).await;
    browser.stall(URL);

    let answer = run(&read, &*computer, json!({})).await.0.unwrap();
    let loading = "The page was still loading after 15 seconds. Read it \
                   again for more, or open it again with browser_open.";
    let expected = json!({
        "url": { "untrusted": URL },
        "title": { "untrusted": URL },
        "loading": loading,
    });
    assert_eq!(answer, expected);
}

/// The read tool, once `browser_open` has opened a page at [`URL`] and the
/// browser was killed, as by the computer's sleep. Its next start restores
/// the tab, with its page at `arrival`.
async fn restored(
    arrival: Arrival,
) -> (BrowserRead, FakeBrowser, Arc<MemoryComputer>) {
    let (open, read, browser, computer) = tools();
    browser.serve(URL, page(&["They smile."]));
    run(&open, &*computer, json!({ "url": URL }))
        .await
        .0
        .unwrap();
    browser.die();
    browser.set_arrival(arrival);
    (read, browser, computer)
}

/// A forget of a deleted chat's tab that keeps failing holds up no other,
/// and stays owed.
#[tokio::test(start_paused = true)]
async fn a_forget_that_keeps_failing_holds_up_no_other() {
    let (browser, computer) = fake_browser();
    browser.serve(URL, page(&[]));
    let config = helpers::config("test-browser".to_owned(), ":7".to_owned());
    let driver = Driver::new(config);
    let machine = AsMachine::new(computer);
    let url = Url::parse(URL).unwrap();
    let stuck = Session::new(&[1]).unwrap();
    let freed = Session::new(&[2]).unwrap();
    for session in [stuck, freed] {
        let say = &mut |_: &str| ();
        driver
            .open(&machine, Some(session), &url, say)
            .await
            .unwrap();
    }

    let forget = |session| match session == stuck {
        true =>
            future::ready(Err(DriverError::Failed("Stuck".to_owned()))).boxed(),
        false => driver.forget(&machine, Some(session)).boxed(),
    };
    let mut forgetting = Forgetting {
        owed: HashSet::from([stuck, freed]),
        ..Forgetting::default()
    };
    for _ in 0..2 {
        assert!(!forgetting.forget(forget).await);
        assert!(forgetting.owed == HashSet::from([stuck]));
        assert!(forgetting.forgotten == HashSet::from([freed]));
    }
    for (session, tab) in [(stuck, true), (freed, false)] {
        let say = &mut |_: &str| ();
        let has_tab = driver.has_tab(&machine, Some(session), say).await;
        assert_eq!(has_tab.unwrap(), tab);
    }
}

/// A press that pays waiting for its answer keeps the browser open past
/// the idle after its asking, by one use at its end less the idle, and
/// holds nothing past its end; nor once answered. One read late, as after
/// the home's start, uses the browser at once, and one past its end never.
#[tokio::test(start_paused = true)]
async fn a_waiting_press_that_pays_keeps_the_browser_open() {
    let (idle, max_age) = (helpers::IDLE, BrowserAct::MAX_AGE);
    let second = Duration::from_secs(1);
    let session = Session::new(&[1]).unwrap();
    let call = NodeId::from_array([1; 16]);
    let ms = |duration: Duration| duration.as_millis() as u64;

    // Waiting.
    let (driver, machine, browser) = opened(session).await;
    let closed = || !browser.sent("Browser.close").is_empty();
    let asked = Instant::now();
    let mut keeping = Keeping::default();
    keeping.read(vec![(call, session, 0)], asked, 0);
    assert!(keeping.due(asked).is_empty());
    assert_eq!(keeping.next(asked), Some(asked + max_age - idle));
    time::sleep_until(asked + max_age - idle).await;
    let now = Instant::now();
    assert_eq!(keeping.due(now), [session]);
    let say = &mut |_: &str| ();
    driver.has_tab(&machine, Some(session), say).await.unwrap();
    assert_eq!(keeping.next(now), Some(asked + max_age));
    time::sleep_until(asked + max_age - second).await;
    assert!(!closed());
    time::sleep_until(asked + max_age + second).await;
    assert!(closed());
    let now = Instant::now();
    assert!(keeping.due(now).is_empty());
    assert_eq!(keeping.next(now), None);

    // Answered a minute after its asking.
    let (_driver, _machine, browser) = opened(session).await;
    let closed = || !browser.sent("Browser.close").is_empty();
    let asked = Instant::now();
    let mut keeping = Keeping::default();
    keeping.read(vec![(call, session, 0)], asked, 0);
    time::sleep(Duration::from_secs(60)).await;
    keeping.read(Vec::new(), Instant::now(), 60_000);
    assert_eq!(keeping.next(Instant::now()), None);
    time::sleep_until(asked + idle + second).await;
    assert!(closed());

    // Read late, and past its end.
    let now = Instant::now();
    let mut keeping = Keeping::default();
    keeping.read(vec![(call, session, 0)], now, ms(max_age - idle + second));
    assert_eq!(keeping.due(now), [session]);
    assert_eq!(keeping.next(now), Some(now + idle - second));
    let mut keeping = Keeping::default();
    keeping.read(vec![(call, session, 0)], now, ms(max_age));
    assert!(keeping.due(now).is_empty());
    assert_eq!(keeping.next(now), None);
}

/// A driver of a fake browser, with `session`'s tab open at [`URL`].
async fn opened(
    session: Session,
) -> (Driver, AsMachine<Arc<MemoryComputer>>, FakeBrowser) {
    let (browser, computer) = fake_browser();
    browser.serve(URL, page(&[]));
    let config = helpers::config("test-browser".to_owned(), ":7".to_owned());
    let driver = Driver::new(config);
    let machine = AsMachine::new(computer);
    let url = Url::parse(URL).unwrap();
    let say = &mut |_: &str| ();
    driver
        .open(&machine, Some(session), &url, say)
        .await
        .unwrap();
    (driver, machine, browser)
}

/// Both tools only read, so neither waits for approval in any mode.
#[test]
fn neither_tool_asks() {
    let (open, read, _, _) = tools();
    for tool in [&open as &dyn Tool, &read] {
        for mode in [Mode::Ask, Mode::Auto, Mode::Unknown] {
            assert_eq!(tool.gate(mode, &json!({ "url": URL })), None);
        }
    }
}

/// The tools on a real browser, through the tool server as on a cloud home.
/// `LEXEBOT_BROWSER` names the browser's command, and
/// `LEXEBOT_BROWSER_DISPLAY` its display ([`Browser::from_env`]). The test
/// reads pages served here, then kills the browser and drops the driver, as
/// the computer's sleep does, and renames the computer in the browser's
/// lock. A new driver's read at once starts the browser again, with the
/// chat's tab, whose page it waits for, and its cookies.
#[tokio::test]
#[ignore]
async fn a_real_browser_opens_and_reads() {
    if env::var(Browser::COMMAND_VAR).is_err() {
        let var = Browser::COMMAND_VAR;
        println!("Skipped: {var} names no browser");
        return;
    }
    let site = serve_pages().await;
    let home = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let local = LocalComputer::new(home.path().to_owned());
    tokio::spawn(server::serve(listener, Arc::new(local)));
    let computer = RemoteComputer::new(addr, ComputerState::Ready);
    let Browser { driver, .. } = Browser::from_env();
    let driven = Driven::Home(driver);
    let (opener, reader) = (BrowserOpen(driven.clone()), BrowserRead(driven));
    let open = |path: &str| {
        let input = json!({ "url": format!("{site}{path}") });
        run(&opener, &computer, input)
    };
    let read = |input| run(&reader, &computer, input);
    let text = |answer: &Value| {
        let text = answer["text"]["untrusted"].as_str();
        text.unwrap_or_default().to_owned()
    };

    // A long page: its top, a find, and the rest from where the top ends.
    let (top, shown) = open("/article").await;
    let top = top.unwrap();
    assert!(shown.ends_with("Starting the browser\n"), "{shown}");
    assert_eq!(top["title"]["untrusted"], "Quokkas");
    let lines = top["lines"].as_str().unwrap();
    let (top_lines, total) = lines.split_once(" of ").unwrap();
    let (_, last) = top_lines.split_once('-').unwrap();
    let next = last.parse::<usize>().unwrap() + 1;
    let found = read(json!({ "find": "NEEDLE" })).await.0.unwrap();
    let one = format!("1 of the page's {total} lines");
    assert_eq!(found["found"], one, "{found}");
    assert!(text(&found).contains("The needle: quokkas smile."));
    let (rest, shown) = read(json!({ "from": next })).await;
    let rest = rest.unwrap();
    assert_eq!(rest["lines"], format!("{next}-{total} of {total}"));
    assert!(shown.is_empty(), "{shown}");

    // A page that its JavaScript writes, which `read_page` reads as empty.
    let app = open("/app").await.0.unwrap();
    assert!(text(&app).contains("# Written by JavaScript"), "{app}");
    assert!(text(&app).contains("button \"Go\" [e"), "{app}");

    // A sign-in page, with a frame of its own site and one of another.
    let signin = open("/signin").await.0.unwrap();
    let signin = text(&signin);
    assert!(signin.contains("A frame of this site."), "{signin}");
    assert!(signin.contains("A frame of another site."), "{signin}");
    assert!(signin.contains("textbox \"Password\" password"), "{signin}");
    assert!(!signin.contains(FakeBrowser::PASSWORD), "{signin}");
    assert!(signin.contains("button \"Show password\""), "{signin}");

    // A download's address answers the file it saved.
    let download = open("/download").await.0.unwrap();
    let saved = &download["downloads"][0]["saved"];
    assert_eq!(saved, "Done: 5 bytes", "{download}");

    // The browser keeps its tabs and cookies on disk within half a minute.
    time::sleep(Duration::from_secs(35)).await;
    // By then the page has made its password field plain.
    let shown = read(json!({ "find": "Password" })).await.0.unwrap();
    assert!(text(&shown).contains("textbox \"Password\" password"));
    assert!(
        !shown.to_string().contains(FakeBrowser::PASSWORD),
        "{shown}"
    );
    // A slow page, which the browser fetches again as it restores its tab.
    let slow = open("/slow").await.0.unwrap();
    assert_eq!(slow["title"]["untrusted"], "Slow", "{slow}");
    // It keeps its tabs on disk some seconds after they change.
    let url = format!("{site}/slow");
    let profile = home.path().join(helpers::DIR).join("browser");
    until_saved(&profile, &url).await;
    let lock = profile.join("SingletonLock");
    let pid = holder(&lock);
    let killed = process::Command::new("kill").args(["-9", &pid]).status();
    assert!(killed.unwrap().success());
    fs::remove_file(&lock).unwrap();
    symlink(format!("desktop-{pid}"), &lock).unwrap();

    // `lexebot` died with it, and a new driver gives the chat its tab back.
    drop((opener, reader));
    let Browser { driver, .. } = Browser::from_env();
    let driven = Driven::Home(driver);
    let (opener, reader) = (BrowserOpen(driven.clone()), BrowserRead(driven));
    let open = |path: &str| {
        let input = json!({ "url": format!("{site}{path}") });
        run(&opener, &computer, input)
    };
    let read = |input| run(&reader, &computer, input);
    let (restored, shown) = read(json!({})).await;
    assert!(shown.ends_with("Starting the browser\n"), "{shown}");
    let restored = restored.unwrap();
    assert_eq!(restored["url"]["untrusted"], url, "{restored}");
    assert!(text(&restored).contains("# Slow quokkas"), "{restored}");
    let whoami = open("/whoami").await.0.unwrap();
    assert!(text(&whoami).contains("Signed in as quokka"), "{whoami}");

    let pid = holder(&lock);
    let _ = process::Command::new("kill").arg(&pid).status();
}

/// Waits, a minute at most, until the browser of `profile` has saved its
/// session with a tab at `url`, so that its next start restores the tab.
async fn until_saved(profile: &Path, url: &str) {
    let sessions = profile.join("Default/Sessions");
    let holds = |data: &[u8]| {
        data.windows(url.len()).any(|bytes| bytes == url.as_bytes())
    };
    for _ in 0..300 {
        let files = fs::read_dir(&sessions).into_iter().flatten().flatten();
        let mut files = files.filter_map(|file| fs::read(file.path()).ok());
        if files.any(|data| holds(&data)) {
            return;
        }
        time::sleep(Duration::from_millis(200)).await;
    }
    panic!("The browser didn't save its session");
}

/// Serves the real browser's pages, at the address it answers.
async fn serve_pages() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    // The same server, as another site, whose frame another process shows.
    let other = format!("http://localhost:{port}");
    let mut article = "<title>Quokkas</title><h1>Quokkas</h1>".to_owned();
    // Longer than `browser_open`'s top, with the needle past it.
    for i in 1..=1000 {
        article += &match i {
            900 => "<p>The needle: quokkas smile.</p>".to_owned(),
            i => format!("<p>Paragraph {i}, of quokkas and islands.</p>"),
        };
    }
    let app = "<title>App</title><div id=app></div><script>\
               document.getElementById('app').innerHTML = \
               '<h1>Written by JavaScript</h1><button>Go</button>'</script>";
    let signin = format!(
        "<title>Sign in</title><h1>Sign in</h1><form id=form>\
         <label>Email <input type=email name=email></label>\
         <label>Password <input type=password name=password value={}>\
         </label><button>Sign in</button></form>\
         <button id=show onclick=\"form.password.type = 'text'\">\
         Show password</button>\
         <script>setTimeout(() => show.click(), 10000)</script>\
         <iframe src=/near></iframe><iframe src={other}/far></iframe>",
        FakeBrowser::PASSWORD,
    );
    let cookie = [(header::SET_COOKIE, "user=quokka; Max-Age=3600")];
    let attachment = [(header::CONTENT_DISPOSITION, "attachment")];
    let router = Router::new()
        .route("/article", get(Html(article)))
        .route("/app", get(Html(app)))
        .route("/signin", get((cookie, Html(signin))))
        .route("/near", get(Html("<p>A frame of this site.</p>")))
        .route("/far", get(Html("<p>A frame of another site.</p>")))
        .route("/download", get((attachment, "notes")))
        .route(
            "/slow",
            get(|| async {
                time::sleep(Duration::from_secs(3)).await;
                let page = "<title>Slow</title><h1>Slow quokkas</h1>";
                ([(header::CACHE_CONTROL, "no-store")], Html(page))
            }),
        )
        .route(
            "/whoami",
            get(|headers: HeaderMap| async move {
                let cookie = headers.get(header::COOKIE);
                let cookie = cookie.and_then(|c| c.to_str().ok());
                match cookie.is_some_and(|c| c.contains("user=quokka")) {
                    true => Html("<p>Signed in as quokka</p>"),
                    false => Html("<p>Signed out</p>"),
                }
            }),
        );
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://127.0.0.1:{port}")
}

/// The process that `lock`, the profile's, names as its holder.
fn holder(lock: &Path) -> String {
    let target = fs::read_link(lock).unwrap();
    let target = target.to_str().unwrap();
    target.rsplit_once('-').unwrap().1.to_owned()
}
