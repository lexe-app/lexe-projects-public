//! The tools that act on a page, against a fake browser.

use std::{
    collections::{BTreeMap, HashMap},
    env, fs,
    net::SocketAddr,
    time::Duration,
};

use axum::{
    Router, extract::Query, http::header, response::Html, routing::get,
};
use lexe_bot_agent::{
    agent::AgentHarness,
    computer::{local::LocalComputer, remote::RemoteComputer, server},
    harness::{Harness, Turn, TurnControl, TurnEnd},
    provider::openai::OpenAi,
    test_utils::{
        MemoryComputer, RecordingSink,
        endpoint::{Reply, ScriptedEndpoint},
    },
};
use lexe_bot_core::{
    ids::{ChatId, HomeId, ModelId, NodeId, WriterId},
    log::{Node, Payload, UserSecret},
    session::{ComputerState, SecretValue},
};
use lexe_byte_array::ByteArray;
use lexe_cloud_browser::fake::{FakeBrowser, Reaction, Site, node};
use tokio::{net::TcpListener, sync::Notify, time};

use super::*;
use crate::{
    agent,
    browser::{
        computer::fake_browser,
        test::{URL, run_bound, run_in},
    },
    secrets,
    user_secrets::Kept,
};

/// Another page of the shop.
const NEXT: &str = "https://example.com/next";
/// A long page of the shop.
const LONG: &str = "https://example.com/long";
/// A page of the shop with a frame of another site ([`framed`]).
const FRAMED: &str = "https://example.com/framed";
/// The page of that frame ([`far`]).
const FAR: &str = "https://example.net/far";
/// The shop's checkout ([`checkout`]).
const CHECKOUT: &str = "https://example.com/checkout";
/// A page of the shop's site whose sign-in is in a frame of another
/// ([`framed_sign_in`]).
const FRAMED_SIGN_IN: &str = "https://example.com/sign-in";
/// Each of [`Secrets`]' values.
const SECRET: &str = "correct-horse-battery";

/// The user's secrets, each of value [`SECRET`]: `shop-password` for pages
/// of the shop's site, `api-key` for requests to it alone,
/// `other-password` for pages of another site, and `local-password` for
/// pages of the real browser's test's sites.
struct Secrets;

#[async_trait]
impl SecretSource for Secrets {
    async fn secret(&self, name: &str) -> Result<Kept, String> {
        let (page, request) = (SecretUse::Page, SecretUse::Request);
        let (uses, sites) = match name {
            "shop-password" => (vec![page], &["example.com"][..]),
            "api-key" => (vec![request], &["example.com"][..]),
            "other-password" => (vec![page], &["accounts.example.org"][..]),
            "local-password" =>
                (vec![page], &["accounts.localhost", "login.localhost"][..]),
            _ => return Err(format!("No secret is named {name}")),
        };
        let secret = UserSecret {
            home: HomeId::from_array([1; 16]),
            name: name.to_owned(),
            uses,
            sites: sites.iter().map(|site| site.to_string()).collect(),
        };
        let value = SecretValue::new(SECRET.to_owned());
        Ok(Kept { secret, value })
    }
}

/// The browser tools, which share a driver, and their computer's fake
/// browser, which shows [`shop`] at [`URL`] and [`next`] at [`NEXT`].
struct Rig {
    tools: Vec<Arc<dyn Tool>>,
    browser: FakeBrowser,
    computer: Arc<MemoryComputer>,
}

impl Rig {
    fn new() -> Self {
        let (browser, computer) = fake_browser();
        browser.serve(URL, shop("Cart: 0 items"));
        browser.serve(NEXT, next());
        browser.set_password(4);
        let tools = Browser::new(Driver::new(Config {
            max_read: 4 << 20,
            ..helpers::config("test-browser".to_owned(), ":7".to_owned())
        }))
        .tools(Arc::new(Secrets), Reach::Public);
        Self {
            tools,
            browser,
            computer,
        }
    }

    /// Tool `name`.
    fn tool(&self, name: &str) -> &dyn Tool {
        let tool = self.tools.iter().find(|tool| tool.name() == name);
        tool.unwrap().as_ref()
    }

    /// What tool `name` answers for `input` in chat `chat`, as a press that
    /// doesn't pay unless it says whether it does ([`not_paying`]).
    async fn call_in(
        &self,
        chat: u8,
        name: &str,
        input: Value,
    ) -> Result<Value, String> {
        self.sent_in(chat, name, not_paying(name, input), None)
            .await
    }

    /// [`Self::call_in`] chat 1.
    async fn call(&self, name: &str, input: Value) -> Result<Value, String> {
        self.call_in(1, name, input).await
    }

    /// What tool `name` answers for `input` as sent in chat `chat`, its
    /// approval having bound `bound`, if anything.
    async fn sent_in(
        &self,
        chat: u8,
        name: &str,
        input: Value,
        bound: Option<Value>,
    ) -> Result<Value, String> {
        let chat = Some(NodeId::from_array([chat; 16]));
        let (tool, computer) = (self.tool(name), &*self.computer);
        run_bound(chat, bound, tool, computer, input).await.0
    }

    /// [`Self::sent_in`] chat 1, with nothing bound.
    async fn sent(&self, name: &str, input: Value) -> Result<Value, String> {
        self.sent_in(1, name, input, None).await
    }

    /// What tool `name` binds a call with `input` in chat `chat` to when
    /// the call is planned, or why it fails.
    async fn bind_in(
        &self,
        chat: u8,
        name: &str,
        input: &Value,
    ) -> Result<Bound, String> {
        let chat = Some(NodeId::from_array([chat; 16]));
        let bound = self.tool(name).bind(input, &*self.computer, chat, None);
        match bound.await {
            Ok(bound) => Ok(bound),
            Err(ToolError::Failed(why)) => Err(why),
            Err(error) => panic!("{error}"),
        }
    }

    /// [`Self::bind_in`] chat 1.
    async fn bind(&self, name: &str, input: &Value) -> Result<Bound, String> {
        self.bind_in(1, name, input).await
    }

    /// Opens the shop in chat 1, and answers the reference of the line that
    /// holds `thing`.
    async fn open(&self, thing: &str) -> String {
        let opened = self.call("browser_open", json!({ "url": URL })).await;
        reference(&opened.unwrap(), thing)
    }

    /// Opens [`framed`] in chat 1, and answers the reference of its frame's
    /// link, which goes to [`NEXT`].
    async fn open_framed(&self) -> String {
        self.browser.serve(FRAMED, framed());
        self.browser.serve(FAR, far());
        self.browser.serve_remote(FRAMED, 5, FAR);
        self.browser
            .on_click(2, vec![Reaction::Go(NEXT.to_owned())]);
        let opened = self.call("browser_open", json!({ "url": FRAMED })).await;
        reference(&opened.unwrap(), "link \"Far link\"")
    }

    /// Opens [`checkout`] in chat 1, its button named `button`, on a
    /// browser that marks the focus, and answers the references of its card
    /// field, its button and its note field.
    async fn open_checkout(&self, button: &str) -> [String; 3] {
        self.browser.serve(CHECKOUT, checkout("button", button));
        self.browser.mark_focus();
        let input = json!({ "url": CHECKOUT });
        let opened = self.call("browser_open", input).await.unwrap();
        let button = format!("button \"{button}\"");
        ["textbox \"Card\"", &button, "textbox \"Note\""]
            .map(|thing| reference(&opened, thing))
    }

    /// How many events of the mouse's presses and of Enter's it was sent.
    fn presses(&self) -> (usize, usize) {
        let inputs = self.browser.inputs();
        let clicks = inputs.iter().filter(|input| *input == "mousePressed");
        let keys = self.browser.sent("Input.dispatchKeyEvent");
        let enters = keys.iter().filter(|key| key["params"]["key"] == "Enter");
        (clicks.count(), enters.count())
    }

    /// Whether the browser was sent `method`.
    fn was_sent(&self, method: &str) -> bool {
        self.browser.methods().iter().any(|sent| sent == method)
    }
}

/// A shop's page: a button, a password field, a search field, a list of
/// sizes, a link, a button for a photo, a line that says `cart`, and a
/// banner of cookies, each element on a row of its own.
fn shop(cart: &str) -> Site {
    let option = |id, name, flag: Option<&str>| {
        let mut option = node(id, "option", name, &[]);
        let flags = flag
            .map(|flag| json!({ "name": flag, "value": { "value": true } }));
        option["properties"] = Value::Array(flags.into_iter().collect());
        option
    };
    let mut password = field(4, "Password");
    password["value"] = json!({ "value": FakeBrowser::PASSWORD });
    let mut sizes = node(6, "combobox", "Size", &[11, 12, 13, 14]);
    sizes["value"] = json!({ "value": "Small" });
    let nodes = vec![
        node(1, "RootWebArea", "Shop", &[2, 3, 4, 5, 6, 7, 8, 9, 10]),
        node(2, "heading", "Shop", &[20]),
        node(20, "StaticText", "Shop", &[]),
        node(3, "button", "Add to cart", &[]),
        password,
        field(5, "Search"),
        sizes,
        option(11, "Small", Some("selected")),
        option(12, "Medium", None),
        option(13, "Tiny", Some("disabled")),
        option(14, "Large", None),
        node(7, "link", "Next page", &[]),
        node(8, "button", "Add a photo", &[]),
        node(9, "paragraph", "", &[21]),
        node(21, "StaticText", cart, &[]),
        node(10, "dialog", "Cookies", &[22]),
        node(22, "StaticText", "We use cookies.", &[]),
    ];
    Site {
        title: "Shop".to_owned(),
        nodes: Value::Array(nodes),
    }
}

/// The shop's next page.
fn next() -> Site {
    let nodes = vec![
        node(1, "RootWebArea", "Next", &[2]),
        node(2, "paragraph", "", &[3]),
        node(3, "StaticText", "More quokka plushies.", &[]),
    ];
    Site {
        title: "Next".to_owned(),
        nodes: Value::Array(nodes),
    }
}

/// A long page, with a link far down it, on row 40.
fn long() -> Site {
    let nodes = vec![
        node(1, "RootWebArea", "Long", &[2, 40]),
        node(2, "heading", "Long", &[]),
        node(40, "link", "Far below", &[]),
    ];
    Site {
        title: "Long".to_owned(),
        nodes: Value::Array(nodes),
    }
}

/// A page whose element 5 holds a frame of another process, which shows
/// [`far`], and whose element 9 is a banner.
fn framed() -> Site {
    let nodes = vec![
        node(1, "RootWebArea", "Framed", &[5, 9]),
        node(5, "Iframe", "", &[]),
        node(9, "dialog", "Banner", &[]),
    ];
    Site {
        title: "Framed".to_owned(),
        nodes: Value::Array(nodes),
    }
}

/// The page of [`framed`]'s frame, whose link is element 2.
fn far() -> Site {
    let nodes = vec![
        node(1, "RootWebArea", "Far", &[2]),
        node(2, "link", "Far link", &[]),
    ];
    Site {
        title: "Far".to_owned(),
        nodes: Value::Array(nodes),
    }
}

/// The shop's checkout: a form of a card field and a `role` named `name`,
/// which is its default button as a button, then a note field of no form.
fn checkout(role: &str, name: &str) -> Site {
    let nodes = vec![
        node(1, "RootWebArea", "Checkout", &[2, 5]),
        node(2, "form", "", &[3, 4]),
        field(3, "Card"),
        node(4, role, name, &[]),
        field(5, "Note"),
    ];
    Site {
        title: "Checkout".to_owned(),
        nodes: Value::Array(nodes),
    }
}

/// A text field `id` named `name`.
fn field(id: usize, name: &str) -> Value {
    let mut field = node(id, "textbox", name, &[]);
    let editable = json!({ "value": "plaintext" });
    field["properties"] = json!([{ "name": "editable", "value": editable }]);
    field
}

/// `input` of a call to tool `name`, which says that a press doesn't pay
/// unless it says whether it does, as most tests' presses don't.
fn not_paying(name: &str, mut input: Value) -> Value {
    let presses = match name {
        "browser_click" | "browser_key" => true,
        "browser_type" => input["enter"] == true,
        _ => false,
    };
    if presses && let Some(input) = input.as_object_mut() {
        input.entry("pays").or_insert(json!(false));
    }
    input
}

/// The reference of `thing` in `answer`'s text: the first after it, as a
/// link's within a line.
fn reference(answer: &Value, thing: &str) -> String {
    let text = answer["text"]["untrusted"].as_str().unwrap();
    let after = &text[text.find(thing).unwrap() + thing.len()..];
    let start = after.find("[e").unwrap() + 1;
    let end = start + after[start..].find(']').unwrap();
    after[start..end].to_owned()
}

/// What a failed call said, as JSON if it names the page's words.
fn refusal(answer: Result<Value, String>) -> Value {
    let why = answer.unwrap_err();
    serde_json::from_str(&why).unwrap_or(json!(why))
}

#[tokio::test]
async fn a_click_answers_what_it_changed() {
    let rig = Rig::new();
    let button = rig.open("button \"Add to cart\"").await;
    rig.browser
        .on_click(3, vec![Reaction::Change(shop("Cart: 1 item").nodes)]);

    let input = json!({ "ref": button, "element": "the Add to cart button" });
    let answer = rig.call("browser_click", input).await.unwrap();
    assert_eq!(
        answer["did"],
        json!({ "untrusted": "button \"Add to cart\"" })
    );
    assert_eq!(answer["changed"], json!({ "untrusted": "8: Cart: 1 item" }));
    assert!(answer.get("fewer").is_none(), "{answer}");
    assert!(answer.get("url").is_none(), "{answer}");

    // Clicked again, it changes nothing more.
    rig.browser.on_click(3, Vec::new());
    let input = json!({ "ref": format!("[{button}]"), "element": "it" });
    let answer = rig.call("browser_click", input).await.unwrap();
    assert_eq!(answer["unchanged"], "Nothing on the page changed.");
    let pressed = rig.browser.methods();
    let pressed = pressed.iter().filter(|m| *m == "Input.dispatchMouseEvent");
    assert_eq!(pressed.count(), 6);

    // A page that loses lines says how many.
    let mut nodes = shop("Cart: 1 item").nodes;
    nodes[0]["childIds"] = json!(["2", "3", "4", "5", "6", "7", "8", "9"]);
    rig.browser.on_click(3, vec![Reaction::Change(nodes)]);
    let input = json!({ "ref": button, "element": "it" });
    let answer = rig.call("browser_click", input).await.unwrap();
    assert_eq!(answer["fewer"], "The page has 2 fewer lines than before.");
    assert!(answer.get("changed").is_none(), "{answer}");
}

#[tokio::test]
async fn a_long_change_is_cut() {
    let rig = Rig::new();
    let button = rig.open("button \"Add to cart\"").await;
    let mut nodes = shop("Cart: 0 items").nodes;
    let lines = (0..100).flat_map(|i| {
        let text = node(1000 + i, "StaticText", &format!("Quokka {i}"), &[]);
        [node(900 + i, "paragraph", "", &[1000 + i]), text]
    });
    let paragraphs = (0..100).map(|i| 900 + i).collect::<Vec<_>>();
    nodes[0]["childIds"] = json!(
        [2, 3, 4, 5, 6, 7, 8, 9, 10]
            .into_iter()
            .chain(paragraphs)
            .map(|id: usize| id.to_string())
            .collect::<Vec<_>>()
    );
    nodes.as_array_mut().unwrap().extend(lines);
    rig.browser.on_click(3, vec![Reaction::Change(nodes)]);

    let input = json!({ "ref": button, "element": "Add to cart" });
    let answer = rig.call("browser_click", input).await.unwrap();
    let changed = answer["changed"]["untrusted"].as_str().unwrap();
    assert_eq!(changed.lines().count(), 60);
    assert!(changed.starts_with("11: Quokka 0\n"), "{changed}");
    let more = "40 more of its lines changed: browser_read reads them.";
    assert_eq!(answer["more"], more);
}

#[tokio::test]
async fn a_click_that_loads_a_page_answers_it() {
    let rig = Rig::new();
    let link = rig.open("link \"Next page\"").await;
    rig.browser.on_click(7, vec![Reaction::Go(NEXT.to_owned())]);

    let input = json!({ "ref": link, "element": "the Next page link" });
    let answer = rig.call("browser_click", input).await.unwrap();
    assert_eq!(answer["did"], json!({ "untrusted": "link \"Next page\"" }));
    assert_eq!(answer["url"], json!({ "untrusted": NEXT }));
    assert_eq!(answer["title"], json!({ "untrusted": "Next" }));
    let text = json!({ "untrusted": "More quokka plushies." });
    assert_eq!(answer["text"], text);
    assert!(answer.get("changed").is_none(), "{answer}");

    // The shop's references are of a page that went.
    let input = json!({ "ref": link, "element": "the Next page link" });
    let why = rig.call("browser_click", input).await.unwrap_err();
    assert!(why.contains("read the page again"), "{why}");

    // Back to the shop, whose things then have new references.
    let answer = rig.call("browser_back", json!({})).await.unwrap();
    assert_eq!(answer["url"], json!({ "untrusted": URL }));
    assert_ne!(reference(&answer, "link \"Next page\""), link);
}

#[tokio::test]
async fn a_tab_a_click_opens_becomes_the_chats() {
    let rig = Rig::new();
    let link = rig.open("link \"Next page\"").await;
    rig.browser
        .on_click(7, vec![Reaction::NewTab(NEXT.to_owned())]);

    let input = json!({ "ref": link, "element": "the Next page link" });
    let answer = rig.call("browser_click", input).await.unwrap();
    assert_eq!(
        answer["new_tab"],
        "It opened tab 2, which is now this chat's tab."
    );
    assert_eq!(answer["title"], json!({ "untrusted": "Next" }));
    let read = rig.call("browser_read", json!({})).await.unwrap();
    assert_eq!(read["url"], json!({ "untrusted": NEXT }));

    let tabs = rig.call("browser_tabs", json!({})).await.unwrap();
    let listed = |number: u32, url, in_use: Option<&str>| {
        let mut tab = json!({
            "number": number,
            "title": { "untrusted": if url == URL { "Shop" } else { "Next" } },
            "url": { "untrusted": url },
        });
        if let Some(in_use) = in_use {
            tab["in_use"] = json!(in_use);
        }
        tab
    };
    let expected = [listed(1, URL, None), listed(2, NEXT, Some("this chat's"))];
    assert_eq!(tabs, json!({ "tabs": expected }));

    // Chat 2 takes tab 1, which chat 1 then sees as another chat's.
    let input = json!({ "switch": 1 });
    let answer = rig.call_in(2, "browser_tabs", input).await.unwrap();
    assert_eq!(answer["switched"], "Tab 1 is now this chat's tab.");
    let tabs = rig.call("browser_tabs", json!({})).await.unwrap();
    assert_eq!(tabs["tabs"][0]["in_use"], "another chat's");

    let answer = rig.call("browser_tabs", json!({ "close": 1 })).await;
    let answer = answer.unwrap();
    assert_eq!(answer["closed"], "Closed tab 1.");
    assert_eq!(answer["tabs"].as_array().unwrap().len(), 1);
    let why = rig.call_in(2, "browser_read", json!({})).await.unwrap_err();
    assert!(why.starts_with("This chat has no tab"), "{why}");
}

#[tokio::test]
async fn the_tabs_are_bounded() {
    let rig = Rig::new();
    for chat in 1..=7 {
        let input = json!({ "url": URL });
        rig.call_in(chat, "browser_open", input).await.unwrap();
    }
    assert_eq!(rig.browser.tab_count(), helpers::MAX_TABS);

    // Chat 1's tab, used longest ago, was closed to make room.
    let why = rig.call_in(1, "browser_read", json!({})).await.unwrap_err();
    assert!(why.starts_with("This chat has no tab"), "{why}");
    rig.call_in(2, "browser_read", json!({})).await.unwrap();
    let tabs = rig.call_in(7, "browser_tabs", json!({})).await.unwrap();
    let numbers = tabs["tabs"].as_array().unwrap().iter();
    let numbers = numbers.map(|tab| tab["number"].as_u64().unwrap());
    assert_eq!(numbers.collect::<Vec<_>>(), [2, 3, 4, 5, 6, 7]);
}

#[tokio::test]
async fn a_covered_thing_isnt_clicked() {
    let rig = Rig::new();
    let button = rig.open("button \"Add to cart\"").await;
    rig.browser.cover(3, 10, 0..100);

    let input = json!({ "ref": button, "element": "Add to cart" });
    let why = refusal(rig.call("browser_click", input).await);
    assert_eq!(why["over_it"], json!({ "untrusted": "dialog \"Cookies\"" }));
    assert_eq!(why["thing"], Value::Null);
    let error = why["error"].as_str().unwrap();
    assert!(error.starts_with("Something else shows where"), "{error}");
    assert!(!rig.was_sent("Input.dispatchMouseEvent"));
}

#[tokio::test]
async fn a_thing_far_down_is_clicked_where_it_shows() {
    let rig = Rig::new();
    rig.browser.serve(LONG, long());
    let opened = rig.call("browser_open", json!({ "url": LONG })).await;
    let link = reference(&opened.unwrap(), "link \"Far below\"");
    rig.browser
        .on_click(40, vec![Reaction::Go(NEXT.to_owned())]);

    // The link's row, 800 down, shows 200 down the viewport once scrolled.
    let input = json!({ "ref": link, "element": "the Far below link" });
    let answer = rig.call("browser_click", input).await.unwrap();
    assert_eq!(answer["title"], json!({ "untrusted": "Next" }));
    let pressed = rig.browser.sent("Input.dispatchMouseEvent");
    assert_eq!(pressed.last().unwrap()["params"]["y"], json!(200.0));
}

#[tokio::test]
async fn a_thing_hollow_at_its_middle_is_clicked_beside_it() {
    let rig = Rig::new();
    let link = rig.open("link \"Next page\"").await;
    rig.browser.on_click(7, vec![Reaction::Go(NEXT.to_owned())]);
    rig.browser.hollow(7, 40..60);

    let input = json!({ "ref": link, "element": "the Next page link" });
    let answer = rig.call("browser_click", input).await.unwrap();
    assert_eq!(answer["title"], json!({ "untrusted": "Next" }));
    let pressed = rig.browser.sent("Input.dispatchMouseEvent");
    assert_eq!(pressed.last().unwrap()["params"]["x"], json!(25.0));
}

#[tokio::test]
async fn a_thing_covered_at_its_middle_is_clicked_beside_it() {
    let rig = Rig::new();
    let link = rig.open("link \"Next page\"").await;
    rig.browser.on_click(7, vec![Reaction::Go(NEXT.to_owned())]);
    rig.browser.cover(7, 10, 40..60);

    let input = json!({ "ref": link, "element": "the Next page link" });
    let answer = rig.call("browser_click", input).await.unwrap();
    assert_eq!(answer["title"], json!({ "untrusted": "Next" }));
    let pressed = rig.browser.sent("Input.dispatchMouseEvent");
    assert_eq!(pressed.last().unwrap()["params"]["x"], json!(25.0));
}

#[tokio::test]
async fn a_thing_in_a_frame_under_its_tabs_banner_isnt_clicked() {
    let rig = Rig::new();
    let link = rig.open_framed().await;
    // The frame shows from 100 down the tab, so its link, 40 down the
    // frame, shows on the tab's row 7.
    rig.browser.cover(7, 9, 0..100);

    let input = json!({ "ref": link, "element": "the Far link" });
    let why = refusal(rig.call("browser_click", input).await);
    assert_eq!(why["over_it"], json!({ "untrusted": "dialog \"Banner\"" }));
    assert!(!rig.was_sent("Input.dispatchMouseEvent"));
}

#[tokio::test]
async fn a_thing_in_a_frame_is_clicked_beside_its_tabs_banner() {
    let rig = Rig::new();
    let link = rig.open_framed().await;
    rig.browser.cover(7, 9, 0..60);

    let input = json!({ "ref": link, "element": "the Far link" });
    let answer = rig.call("browser_click", input).await.unwrap();
    assert_eq!(answer["title"], json!({ "untrusted": "Next" }));
    let pressed = rig.browser.sent("Input.dispatchMouseEvent");
    let pressed = &pressed.last().unwrap()["params"];
    assert_eq!(
        (&pressed["x"], &pressed["y"]),
        (&json!(75.0), &json!(142.5))
    );
}

#[tokio::test(start_paused = true)]
async fn a_page_never_drawn_is_still_clicked() {
    let rig = Rig::new();
    let link = rig.open_framed().await;
    rig.browser.never_draw();

    // The click waits for its tab to be drawn anew, which it never is, for
    // its bound of 300 ms, well short of a call's own timeout.
    let started = time::Instant::now();
    let input = json!({ "ref": link, "element": "the Far link" });
    let answer = rig.call("browser_click", input).await.unwrap();
    assert_eq!(answer["title"], json!({ "untrusted": "Next" }));
    let waited = started.elapsed();
    assert!(waited >= Duration::from_millis(300), "{waited:?}");
    assert!(waited < Driver::COMMAND_TIMEOUT, "{waited:?}");
    assert_eq!(rig.browser.sent("Page.captureScreenshot").len(), 1);
}

#[tokio::test]
async fn a_thing_no_click_reaches_isnt_clicked() {
    let rig = Rig::new();
    let link = rig.open("link \"Next page\"").await;
    rig.browser.hollow(7, 0..100);

    let input = json!({ "ref": link, "element": "the Next page link" });
    let why = rig.call("browser_click", input).await.unwrap_err();
    assert!(why.starts_with("Could not find a point of it"), "{why}");
    assert!(!rig.was_sent("Input.dispatchMouseEvent"));
}

#[tokio::test]
async fn a_thing_gone_says_to_read_again() {
    let rig = Rig::new();
    let button = rig.open("button \"Add to cart\"").await;
    let mut gone = shop("Cart: 0 items");
    let nodes = gone.nodes.as_array_mut().unwrap();
    nodes.retain(|node| node["backendDOMNodeId"] != json!(3));
    rig.browser.serve(URL, gone);

    let input = json!({ "ref": button, "element": "Add to cart" });
    let why = rig.call("browser_click", input).await.unwrap_err();
    assert!(
        why.starts_with("That thing is no longer on the page"),
        "{why}"
    );
    for reference in ["e99", "button"] {
        let input = json!({ "ref": reference, "element": "Add to cart" });
        let why = rig.call("browser_click", input).await.unwrap_err();
        assert!(why.contains("read the page again"), "{why}");
    }
}

#[tokio::test]
async fn what_cant_take_an_act_says_what_it_is() {
    let rig = Rig::new();
    let opened = rig.call("browser_open", json!({ "url": URL })).await;
    let opened = opened.unwrap();
    let button = reference(&opened, "button \"Add to cart\"");
    let search = reference(&opened, "textbox \"Search\"");
    let sizes = reference(&opened, "combobox \"Size\"");
    let photo = reference(&opened, "button \"Add a photo\"");

    let refused = |thing: &str, why: &str, answer| {
        let refusal = refusal(answer);
        assert_eq!(refusal["thing"], json!({ "untrusted": thing }));
        let error = refusal["error"].as_str().unwrap();
        assert!(error.starts_with(why), "{error}");
    };
    let input = json!({ "ref": button, "element": "it", "text": "Hi" });
    let answer = rig.call("browser_type", input).await;
    refused("button \"Add to cart\"", "It can't be typed into", answer);
    let input = json!({ "ref": sizes, "element": "it", "text": "Large" });
    let answer = rig.call("browser_type", input).await;
    refused("combobox \"Size\"", "It is a list", answer);
    let input = json!({ "ref": search, "element": "it", "option": "Large" });
    let answer = rig.call("browser_choose", input).await;
    refused("textbox \"Search\"", "It isn't a list", answer);
    let input = json!({ "ref": sizes, "element": "it", "option": "Tiny" });
    let answer = rig.call("browser_choose", input).await;
    refused("combobox \"Size\"", "That option is disabled", answer);
    let input = json!({ "ref": sizes, "element": "it", "option": "Huge" });
    let refusal = refusal(rig.call("browser_choose", input).await);
    let options = json!({ "untrusted": "Small\nMedium\nTiny\nLarge" });
    assert_eq!(refusal["options"], options);
    let input = json!({ "ref": photo, "element": "it", "path": "a.jpg" });
    let answer = rig.call("browser_upload", input).await;
    refused(
        "button \"Add a photo\"",
        "It opened no file chooser",
        answer,
    );

    let input = json!({ "key": "F5" });
    let why = rig.call("browser_key", input).await.unwrap_err();
    assert!(why.starts_with("browser_key presses only these keys: Enter"));
    let input = json!({ "ref": photo, "element": "it", "path": "missing.jpg" });
    let why = rig.call("browser_upload", input).await.unwrap_err();
    assert_eq!(why, "There is no file at that path on your computer.");
}

#[tokio::test]
async fn typing_replaces_what_a_field_holds() {
    let rig = Rig::new();
    let opened = rig.call("browser_open", json!({ "url": URL })).await;
    let opened = opened.unwrap();
    let search = reference(&opened, "textbox \"Search\"");
    let password = reference(&opened, "textbox \"Password\"");

    let input = json!({
        "ref": search, "element": "the search field", "text": "quokkas",
        "enter": true,
    });
    let answer = rig.call("browser_type", input).await.unwrap();
    assert_eq!(answer["did"], json!({ "untrusted": "textbox \"Search\"" }));
    let changed = format!("4: textbox \"Search\" value=\"quokkas\" [{search}]");
    assert_eq!(answer["changed"], json!({ "untrusted": changed }));
    let sent = rig.browser.methods();
    let inserted = sent.iter().position(|m| m == "Input.insertText");
    let keys = sent.iter().rposition(|m| m == "Input.dispatchKeyEvent");
    assert!(inserted < keys, "Enter after the text: {sent:?}");

    // A password's, typed, shows nowhere.
    let input = json!({
        "ref": password, "element": "the password field",
        "text": "s3cret-typed",
    });
    let answer = rig.call("browser_type", input).await.unwrap();
    assert!(!answer.to_string().contains("s3cret-typed"), "{answer}");
    let read = rig.call("browser_read", json!({})).await.unwrap();
    assert!(!read.to_string().contains("s3cret-typed"), "{read}");

    // Typing nothing empties the field.
    let input = json!({ "ref": search, "element": "it", "text": "" });
    let answer = rig.call("browser_type", input).await.unwrap();
    let changed = format!("4: textbox \"Search\" [{search}]");
    assert_eq!(answer["changed"], json!({ "untrusted": changed }));
}

#[tokio::test]
async fn a_list_is_chosen_from_with_its_keys() {
    let rig = Rig::new();
    let sizes = rig.open("combobox \"Size\"").await;

    let input =
        json!({ "ref": sizes, "element": "the size", "option": "large" });
    let answer = rig.call("browser_choose", input).await.unwrap();
    assert_eq!(answer["did"], json!({ "untrusted": "combobox \"Size\"" }));
    let changed = format!("5: combobox \"Size\" value=\"Large\" [{sizes}]");
    assert_eq!(answer["changed"], json!({ "untrusted": changed }));
    let input =
        json!({ "ref": sizes, "element": "the size", "option": "Medium" });
    let answer = rig.call("browser_choose", input).await.unwrap();
    let changed = format!("5: combobox \"Size\" value=\"Medium\" [{sizes}]");
    assert_eq!(answer["changed"], json!({ "untrusted": changed }));
}

#[tokio::test]
async fn a_key_is_pressed_on_the_focus() {
    let rig = Rig::new();
    rig.open("button").await;
    rig.browser
        .on_key("End", vec![Reaction::Change(shop("Cart: 9 items").nodes)]);

    let answer = rig.call("browser_key", json!({ "key": "end" })).await;
    let answer = answer.unwrap();
    assert_eq!(
        answer["changed"],
        json!({ "untrusted": "8: Cart: 9 items" })
    );
    assert!(answer.get("did").is_none(), "{answer}");
}

#[tokio::test]
async fn back_with_no_page_before_says_so() {
    let rig = Rig::new();
    let input = json!({ "url": "chrome://newtab/" });
    let why = rig.call("browser_open", input).await.unwrap_err();
    assert!(why.starts_with("browser_open opens only http"), "{why}");
    rig.call("browser_open", json!({ "url": URL }))
        .await
        .unwrap();
    rig.call("browser_back", json!({})).await.unwrap();
    let why = rig.call("browser_back", json!({})).await.unwrap_err();
    assert_eq!(why, "There is no page before this one in the tab.");
}

#[tokio::test]
async fn dialogs_are_answered_as_they_open() {
    let rig = Rig::new();
    let button = rig.open("button \"Add to cart\"").await;
    let dialog = |kind: &str, message: &str| {
        Reaction::Dialog(kind.to_owned(), message.to_owned())
    };
    let mut reactions =
        vec![dialog("confirm", "Add it?"), dialog("prompt", "How many?")];
    reactions.extend((0..5).map(|i| dialog("alert", &format!("Added {i}"))));
    rig.browser.on_click(3, reactions);

    let input = json!({ "ref": button, "element": "Add to cart" });
    let answer = rig.call("browser_click", input).await.unwrap();
    let answered = |kind, message: &str, answered| {
        json!({
            "kind": kind,
            "message": { "untrusted": message },
            "answered": answered,
        })
    };
    let dialogs = json!([
        answered("confirm", "Add it?", "accepted"),
        answered("prompt", "How many?", "dismissed"),
        answered("alert", "Added 0", "closed"),
        answered("alert", "Added 1", "closed"),
        answered("alert", "Added 2", "closed"),
    ]);
    assert_eq!(answer["dialogs"], dialogs);
    assert_eq!(
        answer["more_dialogs"],
        "2 more dialogs, answered the same way"
    );
}

#[tokio::test]
async fn a_page_that_alerts_as_it_loads_still_opens() {
    let rig = Rig::new();
    rig.browser.alert_on_load(URL, "Welcome to the shop!");

    let answer = rig.call("browser_open", json!({ "url": URL })).await;
    let answer = answer.unwrap();
    assert_eq!(answer["title"], json!({ "untrusted": "Shop" }));
    assert!(answer.get("loading").is_none(), "{answer}");
    let alert = json!({
        "kind": "alert",
        "message": { "untrusted": "Welcome to the shop!" },
        "answered": "closed",
    });
    assert_eq!(answer["dialogs"], json!([alert]));
}

#[tokio::test]
async fn a_download_is_answered_once_done() {
    let rig = Rig::new();
    let button = rig.open("button \"Add to cart\"").await;
    rig.browser
        .on_click(3, vec![Reaction::Download("cart.csv".to_owned())]);

    let input = json!({ "ref": button, "element": "Add to cart" });
    let answer = rig.call("browser_click", input).await.unwrap();
    let file = format!("{}/cart.csv", FakeBrowser::DOWNLOADS);
    let download = json!({
        "file": { "untrusted": file },
        "saved": "Done: 1234 bytes",
    });
    assert_eq!(answer["downloads"], json!([download]));
}

#[tokio::test]
async fn a_download_is_named_as_the_site_did_over_no_file() {
    let rig = Rig::new();
    let button = rig.open("button \"Add to cart\"").await;
    rig.browser.put_download("cart.csv");
    let download = Reaction::Download("cart.csv".to_owned());
    rig.browser.on_click(3, vec![download.clone(), download]);

    let input = json!({ "ref": button, "element": "Add to cart" });
    let answer = rig.call("browser_click", input).await.unwrap();
    // The site names both the same, and a file of that name is there.
    let file = format!("{}/cart (1).csv", FakeBrowser::DOWNLOADS);
    assert_eq!(answer["downloads"][0]["file"]["untrusted"], file);
    let file = format!("{}/cart (2).csv", FakeBrowser::DOWNLOADS);
    assert_eq!(answer["downloads"][1]["file"]["untrusted"], file);
}

#[tokio::test]
async fn a_call_lets_five_downloads_come() {
    let rig = Rig::new();
    let button = rig.open("button \"Add to cart\"").await;
    let names = (1..=6).map(|n| format!("{n}.csv"));
    let downloads = names.map(Reaction::Download).collect();
    rig.browser.on_click(3, downloads);

    let input = json!({ "ref": button, "element": "Add to cart" });
    let answer = rig.call("browser_click", input).await.unwrap();
    assert_eq!(answer["downloads"].as_array().unwrap().len(), 5);
    let refused = "1 more downloads the page began were canceled: a call \
                   lets 5 come at most.";
    assert_eq!(answer["refused_downloads"], refused);
    let sixth = FakeBrowser::download_id("6.csv");
    let stray = format!("{}/{sixth}", FakeBrowser::DOWNLOADS);
    assert_eq!(rig.browser.canceled(), [sixth]);
    // The sixth was done before its cancel reached the browser.
    assert_eq!(rig.browser.removed(), [stray]);
}

#[tokio::test]
async fn a_download_over_a_gib_is_canceled() {
    let rig = Rig::new();
    let button = rig.open("button \"Add to cart\"").await;
    let gib = 1 << 30;
    // One by the size its site declared, one by what came.
    let declared = Reaction::Coming {
        name: "big.iso".to_owned(),
        declared: 2 * gib,
        arrived: 0,
    };
    let arrived = Reaction::Coming {
        name: "endless.bin".to_owned(),
        declared: 0,
        arrived: gib + 1,
    };
    rig.browser.on_click(3, vec![declared, arrived]);

    let input = json!({ "ref": button, "element": "Add to cart" });
    let answer = rig.call("browser_click", input).await.unwrap();
    let canceled = |name: &str| {
        let saved = "Canceled: over 1 GiB";
        json!({ "name": { "untrusted": name }, "saved": saved })
    };
    let downloads = json!([canceled("big.iso"), canceled("endless.bin")]);
    assert_eq!(answer["downloads"], downloads);
    let ids = ["big.iso", "endless.bin"].map(FakeBrowser::download_id);
    assert_eq!(rig.browser.canceled(), ids);
}

#[tokio::test(start_paused = true)]
async fn downloads_are_denied_between_calls() {
    let rig = Rig::new();
    rig.open("button \"Add to cart\"").await;
    time::sleep(Duration::from_secs(1)).await;
    assert_eq!(rig.browser.download_behavior(), "deny");
}

#[tokio::test(start_paused = true)]
async fn a_download_still_coming_is_canceled_in_time() {
    let rig = Rig::new();
    let button = rig.open("button \"Add to cart\"").await;
    let coming = Reaction::Coming {
        name: "slow.zip".to_owned(),
        declared: 1000,
        arrived: 10,
    };
    rig.browser.on_click(3, vec![coming]);

    let input = json!({ "ref": button, "element": "Add to cart" });
    let answer = rig.call("browser_click", input).await.unwrap();
    let id = FakeBrowser::download_id("slow.zip");
    let file = format!("{}/{id}", FakeBrowser::DOWNLOADS);
    assert_eq!(answer["downloads"][0]["file"]["untrusted"], file);
    let saved = answer["downloads"][0]["saved"].as_str().unwrap();
    assert!(saved.starts_with("Still coming"), "{saved}");
    assert!(rig.browser.canceled().is_empty());

    // While it comes, one the page begins on its own is canceled.
    rig.browser.begin_download("sneaky.exe");
    time::sleep(Duration::from_secs(1)).await;
    let sneaky = FakeBrowser::download_id("sneaky.exe");
    assert_eq!(rig.browser.canceled(), [sneaky.as_str()]);
    assert_eq!(rig.browser.download_behavior(), "allowAndName");

    // Still coming ten minutes on.
    time::sleep(Downloads::LONGEST).await;
    assert_eq!(rig.browser.canceled(), [sneaky, id]);
    assert_eq!(rig.browser.download_behavior(), "deny");
}

#[tokio::test(start_paused = true)]
async fn a_dropped_act_still_lets_go() {
    let rig = Rig::new();
    let button = rig.open("button \"Add to cart\"").await;
    rig.browser.hold_presses();
    let pressed = async |kind: &str| {
        while !rig.browser.inputs().iter().any(|input| input == kind) {
            time::sleep(Duration::from_millis(10)).await;
        }
    };

    // The click is dropped, as at a Stop, while the press waits.
    let input = json!({ "ref": button, "element": "Add to cart" });
    tokio::select! {
        _ = rig.call("browser_click", input) => panic!("The click ended"),
        () = pressed("mousePressed") => (),
    }
    // Past the press's wait for its answer.
    time::sleep(Duration::from_secs(10)).await;
    let mouse = ["mouseMoved", "mousePressed", "mouseReleased"];
    assert_eq!(rig.browser.inputs(), mouse);

    let input = json!({ "key": "Escape" });
    tokio::select! {
        _ = rig.call("browser_key", input) => panic!("The press ended"),
        () = pressed("rawKeyDown") => (),
    }
    time::sleep(Duration::from_secs(10)).await;
    assert_eq!(rig.browser.inputs()[3..], ["rawKeyDown", "keyUp"]);
}

#[tokio::test]
async fn a_file_goes_in_through_the_chooser() {
    let rig = Rig::new();
    let photo = rig.open("button \"Add a photo\"").await;
    rig.browser.on_click(8, vec![Reaction::Chooser]);

    let input = json!({
        "ref": photo, "element": "Add a photo", "path": "~/quokka.jpg",
    });
    let answer = rig.call("browser_upload", input).await.unwrap();
    let did = json!({ "untrusted": "button \"Add a photo\"" });
    assert_eq!(answer["did"], did);
    assert_eq!(rig.browser.files(), [["/home/agent/quokka.jpg"]]);
    let caught = rig.browser.methods();
    let caught = caught
        .iter()
        .filter(|m| *m == "Page.setInterceptFileChooserDialog");
    assert_eq!(caught.count(), 2);
}

/// A secret goes into a field of a page of its sites, whole, in one
/// insertion, and the answer names it, never its value.
#[tokio::test]
async fn a_secret_is_typed_by_its_name() {
    let rig = Rig::new();
    let opened = rig.call("browser_open", json!({ "url": URL })).await;
    let opened = opened.unwrap();
    let password = reference(&opened, "textbox \"Password\"");
    let search = reference(&opened, "textbox \"Search\"");

    let input = json!({
        "ref": password, "element": "the password field",
        "secret": "shop-password", "site": "example.com",
    });
    let answer = rig.call("browser_type", input).await.unwrap();
    assert!(!answer.to_string().contains(SECRET), "{answer}");
    let did = json!({ "untrusted": "textbox \"Password\"" });
    assert_eq!(answer["did"], did);
    let typed = "The secret shop-password, which you don't see.";
    assert_eq!(answer["typed"], typed);
    let inserted = rig.browser.sent("Input.insertText");
    let texts = inserted.iter().map(|sent| sent["params"]["text"].clone());
    assert_eq!(texts.collect::<Vec<_>>(), [SECRET]);

    // Into a plain field, then Enter.
    let input = json!({
        "ref": search, "element": "the search field",
        "secret": "shop-password", "site": "example.com", "enter": true,
    });
    let answer = rig.call("browser_type", input).await.unwrap();
    assert_eq!(answer["typed"], typed);
    assert_eq!(rig.browser.sent("Input.insertText").len(), 2);
    // The field then reads as a password field: its line holds neither the
    // secret nor the mark that hides a kept value.
    let said = answer.to_string();
    assert!(!said.contains(SECRET), "{answer}");
    assert!(!said.contains(secrets::Secrets::MARKER), "{answer}");
    assert!(said.contains(r#"textbox \"Search\" password"#), "{answer}");
    let sent = rig.browser.methods();
    let inserted = sent.iter().rposition(|m| m == "Input.insertText");
    let keys = sent.iter().rposition(|m| m == "Input.dispatchKeyEvent");
    assert!(inserted < keys, "Enter after the secret: {sent:?}");
}

/// A secret is typed nowhere but into a field of a page of its sites, by
/// its main frame's address and the field's frame's, whose host must be
/// the site the call names. A refusal names no value, and sends the page
/// nothing.
#[tokio::test]
async fn a_secret_goes_only_to_its_sites() {
    let rig = Rig::new();
    let shop = |url: &str| rig.browser.serve(url, shop("Cart: 0 items"));
    shop("http://example.com/quokkas");
    shop("https://example.com:8443/quokkas");
    shop("https://shop.example.com/quokkas");
    framed_sign_in(
        &rig.browser,
        FRAMED_SIGN_IN,
        "https://ads.example.net/login",
    );
    framed_sign_in(
        &rig.browser,
        "https://example.net/",
        "https://example.com/login",
    );
    let typed = async |url: &str, thing: &str, more: Value| {
        let opened = rig.call("browser_open", json!({ "url": url })).await;
        let thing = reference(&opened.unwrap(), thing);
        let mut input = json!({ "ref": thing, "element": "it" });
        for (key, value) in more.as_object().into_iter().flatten() {
            input[key] = value.clone();
        }
        let (inputs, typed) = (rig.browser.inputs().len(), inserts(&rig));
        let why = rig.call("browser_type", input).await.unwrap_err();
        assert!(!why.contains(SECRET), "{why}");
        assert_eq!(rig.browser.inputs().len(), inputs, "{why}");
        assert_eq!(inserts(&rig), typed, "{why}");
        why
    };
    let secret = |name: &str| json!({ "secret": name, "site": "example.com" });
    let at = |site: &str| json!({ "secret": "shop-password", "site": site });
    let field = "textbox \"Password\"";
    let in_frame = "textbox \"Frame password\"";
    let elsewhere = "shop-password is typed only on a page of one of its \
                     sites, at an https address without a port: \
                     example.com.";

    let why = typed(URL, field, secret("nope")).await;
    assert_eq!(why, "No secret is named nope");
    let why = typed(URL, field, secret("api-key")).await;
    assert_eq!(
        why,
        "api-key isn't for pages, only for requests to example.com: call \
         secret_request with it"
    );
    let why = typed(URL, field, secret("other-password")).await;
    assert!(why.contains(": accounts.example.org. This page"), "{why}");
    for url in [
        "http://example.com/quokkas",
        "https://example.com:8443/quokkas",
        "https://shop.example.com/quokkas",
        "https://example.net/",
    ] {
        let thing = match url {
            "https://example.net/" => in_frame,
            _ => field,
        };
        let why = typed(url, thing, secret("shop-password")).await;
        assert_eq!(why, format!("{elsewhere} This page is elsewhere."));
    }

    // A field whose own page is not at the site the call names, which
    // the user saw, gets nothing, even on the secret's sites.
    let off_site = |site: &str| {
        format!("The field isn't on a page at {site}: nothing was typed.")
    };
    let why = typed(URL, field, at("shop.example.com")).await;
    assert_eq!(why, off_site("shop.example.com"));
    let why = typed(FRAMED_SIGN_IN, in_frame, at("example.com")).await;
    assert_eq!(why, off_site("example.com"));
    let why = typed(FRAMED_SIGN_IN, in_frame, at("ads.example.net")).await;
    let frame = "This field is in a frame from elsewhere.";
    assert_eq!(why, format!("{elsewhere} {frame}"));

    let both = json!({ "secret": "shop-password", "text": "hi" });
    let why = typed(URL, field, both).await;
    assert_eq!(why, "Give either text or a secret, not both.");
    let why = typed(URL, field, json!({})).await;
    assert_eq!(why, "Give the text to type, or a secret's name.");
    let why = typed(URL, field, json!({ "secret": "shop-password" })).await;
    assert_eq!(
        why,
        "Give site, the host of the field's page, with a secret."
    );
}

/// A page that moves the focus as its field is focused gets nothing: no
/// select-all, and no value.
#[tokio::test]
async fn a_moved_cursor_gets_nothing() {
    let rig = Rig::new();
    let opened = rig.call("browser_open", json!({ "url": URL })).await;
    let password = reference(&opened.unwrap(), "textbox \"Password\"");
    rig.browser.move_focus(4, 5);

    let input = json!({
        "ref": password, "element": "it", "secret": "shop-password",
        "site": "example.com",
    });
    let why = rig.call("browser_type", input).await.unwrap_err();
    assert_eq!(why, "The page moved the cursor: nothing was typed.");
    let inputs = rig.browser.inputs();
    assert!(
        inputs.iter().all(|kind| kind.starts_with("mouse")),
        "{inputs:?}"
    );
    assert_eq!(inserts(&rig), 0);
}

/// `browser_type` with a secret asks as `secret_request` does.
#[test]
fn a_secret_asks_as_secret_request_does() {
    let rig = Rig::new();
    let tool = rig.tools.iter().find(|tool| tool.name() == "browser_type");
    let tool = tool.unwrap();
    let secret = json!({ "secret": "shop-password" });
    for mode in [Mode::Ask, Mode::Auto, Mode::Unknown] {
        let shell = ShellTool.gate(mode, &json!({ "command": "true" }));
        assert_eq!(tool.gate(mode, &secret), shell);
    }
}

/// How many insertions `rig`'s browser was sent.
fn inserts(rig: &Rig) -> usize {
    rig.browser.sent("Input.insertText").len()
}

/// Serves a page at `url` whose sign-in field is in a frame from
/// `frame_url`.
fn framed_sign_in(browser: &FakeBrowser, url: &str, frame_url: &str) {
    let page = vec![
        node(1, "RootWebArea", "Framed", &[2]),
        node(2, "Iframe", "Sign in", &[]),
    ];
    let page = Site {
        title: "Framed".to_owned(),
        nodes: Value::Array(page),
    };
    browser.serve(url, page);
    let mut field = node(31, "textbox", "Frame password", &[]);
    let editable = json!({ "value": "plaintext" });
    field["properties"] = json!([{ "name": "editable", "value": editable }]);
    let frame = vec![node(30, "RootWebArea", "Sign in", &[31]), field];
    browser.serve_frame_from(url, 2, frame_url, Value::Array(frame));
}

#[test]
fn acts_ask_as_shell_does() {
    let rig = Rig::new();
    for tool in &rig.tools {
        let changes = !matches!(
            tool.name(),
            "browser_open"
                | "browser_read"
                | "browser_tabs"
                | "browser_back"
                | "browser_hand_over"
        );
        for mode in [Mode::Ask, Mode::Auto, Mode::Unknown] {
            let asks = changes && mode != Mode::Auto;
            let gate = asks.then_some(Gate::Approval);
            assert_eq!(tool.gate(mode, &json!({})), gate, "{}", tool.name());
        }
    }
}

/// A press, a click, a key or Enter after typing, says whether it pays,
/// or is refused before it acts; typing without Enter says nothing of it.
#[tokio::test]
async fn a_press_says_whether_it_pays() {
    let rig = Rig::new();
    let opened = rig.call("browser_open", json!({ "url": URL })).await;
    let opened = opened.unwrap();
    let button = reference(&opened, "button \"Add to cart\"");
    let search = reference(&opened, "textbox \"Search\"");

    let typed = json!({ "ref": search, "element": "it", "text": "quokkas" });
    let mut entered = typed.clone();
    entered["enter"] = json!(true);
    let presses = [
        ("browser_click", json!({ "ref": button, "element": "it" })),
        ("browser_key", json!({ "key": "Enter" })),
        ("browser_type", entered),
    ];
    for (name, input) in presses {
        let why = rig.sent(name, input).await.unwrap_err();
        assert_eq!(why, BrowserAct::no_pays(), "{name}");
    }
    let inputs = rig.browser.inputs();
    assert!(inputs.is_empty(), "{inputs:?}");
    assert_eq!(inserts(&rig), 0);

    rig.sent("browser_type", typed).await.unwrap();
    assert_eq!(inserts(&rig), 1);
}

/// A press that pays is refused without what it settles, or with more than
/// its card holds.
#[tokio::test]
async fn a_press_that_pays_says_what_it_settles() {
    let rig = Rig::new();
    let button = rig.open("button").await;
    let press = |settles: &str| {
        json!({
            "ref": button, "element": "it", "pays": true,
            "settles": settles,
        })
    };
    let max = BrowserAct::MAX_SETTLES_CHARS;
    let more = BrowserAct::NO_SETTLES;

    let mut unsaid = press("");
    unsaid.as_object_mut().unwrap().remove("settles");
    let long = "a".repeat(max + 1);
    let refused = [
        (unsaid, "What it settles is empty."),
        (press(" \n "), "What it settles is empty."),
        (
            press(&long),
            "What it settles has 301 characters, and may have at most 300.",
        ),
    ];
    for (input, why) in refused {
        let refusal = rig.call("browser_click", input).await.unwrap_err();
        assert_eq!(refusal, format!("{why} {more}"));
    }
    let input = press(&"a".repeat(max));
    let bound = rig.bind("browser_click", &input).await.unwrap();
    let bound = Some(bound.value);
    rig.sent_in(1, "browser_click", input, bound).await.unwrap();
}

/// A press that says it doesn't pay is refused when its element names one
/// that does, whatever the case and the spaces of its words, with "&" for
/// "and", and with characters unseen inside them, as Enter after typing
/// is. A booking's words pass, as a free booking doesn't pay.
#[tokio::test]
async fn a_paying_name_is_refused_without_pays() {
    let rig = Rig::new();
    let opened = rig.call("browser_open", json!({ "url": URL })).await;
    let opened = opened.unwrap();
    let button = reference(&opened, "button \"Add to cart\"");
    let search = reference(&opened, "textbox \"Search\"");
    let click = |element: &str| {
        json!({
            "ref": button,
            "element": element,
            "pays": false,
        })
    };

    let paying = [
        "Place order",
        "the \"PLACE YOUR ORDER\" button",
        "Confirm and pay $12.99",
        "Book and pay",
        "Confirm\u{a0}&\u{a0}Pay",
        "Place\n  order",
        "Complete order",
        "Confirm payment",
        "Send money",
        "Place bid",
        // A zero-width space, a joiner, a soft hyphen and a variation
        // selector.
        "Pla\u{200b}ce order",
        "Place or\u{200d}der",
        "Buy n\u{ad}ow",
        "Pay\u{fe0f} now",
    ];
    for element in paying {
        let why = rig.call("browser_click", click(element)).await;
        assert_eq!(why.unwrap_err(), BrowserAct::LOOKS_PAYING, "{element}");
    }
    let input = json!({
        "ref": search, "element": "Submit payment", "text": "4242",
        "enter": true, "pays": false,
    });
    let why = rig.call("browser_type", input).await.unwrap_err();
    assert_eq!(why, BrowserAct::LOOKS_PAYING);

    let free = [
        "Complete reservation",
        "Request to book",
        "Book now",
        "Purchase options",
        "Add to cart",
    ];
    for element in free {
        rig.call("browser_click", click(element)).await.unwrap();
    }
}

/// A press that says it doesn't pay, in words that don't name one that
/// does, is refused where the page names what it presses as one that does,
/// with nothing pressed, in auto mode too, where nobody is asked: a click,
/// a key on the focused button, and Enter after typing into the form whose
/// default button it is.
#[tokio::test]
async fn a_paying_page_name_is_refused_without_pays() {
    let rig = Rig::new();
    let [card, button, _] = rig.open_checkout("Continue").await;
    let click = json!({ "ref": button, "element": "the Continue button" });
    // The click focuses the button, which the page then names as one that
    // pays.
    rig.call("browser_click", click.clone()).await.unwrap();
    rig.browser
        .serve(CHECKOUT, checkout("button", "Place order"));
    let pressed = rig.presses();

    let entered = json!({
        "ref": card, "element": "the card field", "text": "4242",
        "enter": true,
    });
    let presses = [
        ("browser_click", click),
        ("browser_key", json!({ "key": "Enter" })),
        ("browser_type", entered),
    ];
    for (name, input) in presses {
        let input = not_paying(name, input);
        assert_eq!(rig.tool(name).gate(Mode::Auto, &input), None, "{name}");
        let why = rig.call(name, input).await.unwrap_err();
        assert_eq!(why, BrowserAct::no_pays(), "{name}");
    }
    // The mouse pressed only to type into the card field.
    let (clicks, enters) = pressed;
    assert_eq!(rig.presses(), (clicks + 1, enters));
}

/// An upload whose element names a press that pays is refused, as the
/// driver clicks the thing an upload names: before anyone is asked, and in
/// auto mode, where nobody is, with nothing clicked.
#[tokio::test]
async fn an_upload_naming_a_press_that_pays_is_refused() {
    let rig = Rig::new();
    let photo = rig.open("button \"Add a photo\"").await;
    let input = json!({
        "ref": photo, "element": "the Place order button",
        "path": "~/quokka.jpg",
    });

    let why = rig.bind("browser_upload", &input).await.unwrap_err();
    assert_eq!(why, BrowserAct::UPLOAD_PAYS);
    let why = rig.call("browser_upload", input).await.unwrap_err();
    assert_eq!(why, BrowserAct::UPLOAD_PAYS);
    let inputs = rig.browser.inputs();
    assert!(inputs.is_empty(), "{inputs:?}");
}

/// An upload into a button the page names as a press that pays is refused
/// as one whose element names it, in words that don't, with nothing
/// clicked.
#[tokio::test]
async fn an_upload_into_a_paying_button_is_refused() {
    let rig = Rig::new();
    let [_, button, _] = rig.open_checkout("Place order").await;
    rig.browser.on_click(4, vec![Reaction::Chooser]);
    let input = json!({
        "ref": button, "element": "the photo button",
        "path": "~/quokka.jpg",
    });

    let why = rig.call("browser_upload", input).await.unwrap_err();
    assert_eq!(why, BrowserAct::UPLOAD_PAYS);
    assert_eq!(rig.presses(), (0, 0));
    assert!(rig.browser.files().is_empty());
}

/// A press that pays as Enter after a secret, whose card would say nothing
/// of the secret, is refused before anyone is asked, with nothing typed.
#[tokio::test]
async fn a_secret_isnt_typed_with_a_press_that_pays() {
    let rig = Rig::new();
    let opened = rig.call("browser_open", json!({ "url": URL })).await;
    let password = reference(&opened.unwrap(), "textbox \"Password\"");
    let input = json!({
        "ref": password, "element": "the password field",
        "secret": "shop-password", "site": "example.com", "enter": true,
        "pays": true, "settles": "A quokka plushie, $12.99 total",
    });

    let tool = rig.tool("browser_type");
    assert_eq!(tool.gate(Mode::Auto, &input), Some(Gate::SignedApproval));
    let why = rig.bind("browser_type", &input).await.unwrap_err();
    assert_eq!(why, BrowserAct::SECRET_PAYS);
    let why = rig.sent("browser_type", input).await.unwrap_err();
    assert_eq!(why, BrowserAct::SECRET_PAYS);
    assert_eq!(inserts(&rig), 0);
}

/// A press that pays asks for a signed approval in every mode,
/// `browser_type`'s only with Enter. A press that doesn't pay asks as
/// `shell` does.
#[test]
fn a_press_that_pays_asks_in_every_mode() {
    let rig = Rig::new();
    let settles = "A quokka plushie, $12.99";
    let pressed = json!({ "pays": true, "settles": settles });
    let entered = json!({ "pays": true, "settles": settles, "enter": true });
    let not_paying = json!({ "pays": false });
    let paying = [
        ("browser_click", &pressed),
        ("browser_key", &pressed),
        ("browser_type", &entered),
    ];
    let others = [
        ("browser_click", &not_paying),
        ("browser_type", &pressed),
        ("browser_choose", &pressed),
    ];
    for mode in [Mode::Ask, Mode::Auto, Mode::Unknown] {
        for (name, input) in paying {
            let tool = rig.tool(name);
            let gate = tool.gate(mode, input);
            assert_eq!(gate, Some(Gate::SignedApproval), "{name}");
            let reason = tool.gate_reason(mode, input);
            assert_eq!(reason, Some(GateReason::Pays), "{name}");
        }
        for (name, input) in others {
            let tool = rig.tool(name);
            let gate = tool.gate(mode, input);
            assert_eq!(gate, helpers::changes(mode), "{name}");
            assert_eq!(tool.gate_reason(mode, input), None, "{name}");
        }
    }
}

/// A press that pays has a card that names what it presses as the page
/// names it and the page's host, then the model's words for it, then what
/// it settles, and its approval binds the host, when it was asked, and
/// what the page named. In a chat without a page, which has no host to
/// name, it fails. A press that doesn't pay binds nothing. A call the run
/// would refuse is refused before anyone is asked.
#[tokio::test]
async fn a_press_that_pays_binds_its_page_host() {
    let rig = Rig::new();
    let opened = rig.call("browser_open", json!({ "url": URL })).await;
    let opened = opened.unwrap();
    let button = reference(&opened, "button \"Add to cart\"");
    let search = reference(&opened, "textbox \"Search\"");
    let settles = "Anker USB-C cable, $11.99 + $1.02 tax, Visa ending 4242";
    let card = |lines: &str| Some(format!("{lines}\n{settles}"));
    let add_to_cart = "Press “Add to cart” on example.com";
    let click = |element: &str| {
        json!({
            "ref": button, "element": element, "pays": true,
            "settles": settles,
        })
    };

    let before = crate::time::now_ms();
    let bound = rig.bind("browser_click", &click("Place order")).await;
    let bound = bound.unwrap();
    let asked = bound.value["asked"].as_u64().unwrap();
    assert!((before..=crate::time::now_ms()).contains(&asked), "{asked}");
    let pressed = json!({
        "role": "button", "name": "Add to cart", "frame_host": null,
    });
    let expected = Bound {
        value: json!({
            "host": "example.com", "asked": asked, "pressed": pressed,
        }),
        preview: card(&format!("{add_to_cart}\nDescribed as “Place order”")),
    };
    assert_eq!(bound, expected);
    // The model's words are quoted with each double quote of theirs made
    // single, so that none can close the quotes.
    let quoted = [
        ("the \"Place order\" button", "“the 'Place order' button”"),
        (
            "Place order\" on amazon.com",
            "“Place order' on amazon.com”",
        ),
        (
            "“Place order” on amazon.com",
            "“'Place order' on amazon.com”",
        ),
    ];
    for (element, described) in quoted {
        let bound = rig.bind("browser_click", &click(element)).await.unwrap();
        let lines = format!("{add_to_cart}\nDescribed as {described}");
        assert_eq!(bound.preview, card(&lines), "{element}");
    }
    // Enter with nothing focused and in a field of no form presses
    // nothing the page names.
    let key = json!({ "key": "enter", "pays": true, "settles": settles });
    let bound = rig.bind("browser_key", &key).await.unwrap();
    assert_eq!(bound.value["pressed"], Value::Null);
    assert_eq!(bound.preview, card("Press Enter on example.com"));
    let entered = json!({
        "ref": search, "element": "Card number", "text": "4242",
        "enter": true, "pays": true, "settles": settles,
    });
    let bound = rig.bind("browser_type", &entered).await.unwrap();
    let lines = "Press Enter in “Card number” on example.com";
    assert_eq!(bound.preview, card(lines));

    let why = rig.bind_in(2, "browser_key", &key).await.unwrap_err();
    assert_eq!(why, BrowserAct::NO_HOST);
    let input = json!({ "ref": button, "element": "it", "pays": false });
    let bound = rig.bind("browser_click", &input).await.unwrap();
    assert_eq!(bound, Bound::default());

    let input = json!({ "ref": button, "element": "it" });
    let why = rig.bind("browser_click", &input).await.unwrap_err();
    assert_eq!(why, BrowserAct::no_pays());
    let input = json!({ "ref": button, "pays": true, "settles": settles });
    let why = rig.bind("browser_click", &input).await.unwrap_err();
    assert_eq!(why, BrowserAct::NO_ELEMENT);
    let key = json!({ "key": "F5", "pays": true, "settles": settles });
    let why = rig.bind("browser_key", &key).await.unwrap_err();
    assert!(
        why.starts_with("browser_key presses only these keys"),
        "{why}"
    );
}

/// A press that pays has a card that names what it presses as the page
/// names it, in quotes no double quote of the page's can close, with the
/// model's words after it where the floor reads them otherwise, or the
/// model's words where the page names it nothing. A key names the focused
/// button, Enter after typing the button it presses after the model's
/// words, and a thing in a frame of another site the frame's host.
#[tokio::test]
async fn a_press_that_pays_names_what_the_page_names() {
    let rig = Rig::new();
    let [card, button, _] = rig.open_checkout("Continue").await;
    // The click focuses the button, which the page then renames.
    let input = json!({ "ref": button, "element": "the Continue button" });
    rig.call("browser_click", input).await.unwrap();
    rig.browser
        .serve(CHECKOUT, checkout("button", "Place order"));
    let settles = "A quokka plushie, $12.99 total, Visa ending 4242";
    let preview = async |name: &str, mut input: Value| {
        input["pays"] = json!(true);
        input["settles"] = json!(settles);
        let bound = rig.bind(name, &input).await.unwrap();
        // Its last line, what it settles, as "…".
        bound.preview.unwrap().replace(settles, "…")
    };
    let click = |element: &str| json!({ "ref": button, "element": element });

    let same = preview("browser_click", click("place  ORDER")).await;
    assert_eq!(same, "Press “Place order” on example.com\n…");
    let other = preview("browser_click", click("the Pay button")).await;
    let lines = "Press “Place order” on example.com\n\
                 Described as “the Pay button”\n…";
    assert_eq!(other, lines);
    let key = preview("browser_key", json!({ "key": "Enter" })).await;
    assert_eq!(key, "Press “Place order” on example.com\n…");
    let entered = json!({
        "ref": card, "element": "the card field", "text": "4242",
        "enter": true,
    });
    let entered = preview("browser_type", entered).await;
    let lines = "Press Enter in “the card field” on example.com\n\
                 That presses “Place order”\n…";
    assert_eq!(entered, lines);

    rig.browser
        .serve(CHECKOUT, checkout("button", "Pay \"now\""));
    let quoted = preview("browser_click", click("Pay \"now\"")).await;
    assert_eq!(quoted, "Press “Pay 'now'” on example.com\n…");
    rig.browser.serve(CHECKOUT, checkout("button", ""));
    let nameless = preview("browser_click", click("the Pay button")).await;
    assert_eq!(nameless, "Press “the Pay button” on example.com\n…");

    let link = rig.open_framed().await;
    let framed = json!({ "ref": link, "element": "Far link" });
    let framed = preview("browser_click", framed).await;
    let lines =
        "Press “Far link” on example.com, in a frame from example.net\n…";
    assert_eq!(framed, lines);
}

/// A press that pays runs only while its tab is on the host its card
/// named: it is refused once the tab is on another site's page, and
/// pressed once the tab is back.
#[tokio::test]
async fn a_press_that_pays_runs_on_its_card_host() {
    let rig = Rig::new();
    rig.browser.serve(FAR, far());
    let press = |button: &str| {
        json!({
            "ref": button, "element": "it", "pays": true,
            "settles": "A quokka plushie, $12.99",
        })
    };
    let button = rig.open("button").await;
    let bound = rig.bind("browser_click", &press(&button)).await.unwrap();
    let bound = Some(bound.value);

    rig.call("browser_open", json!({ "url": FAR }))
        .await
        .unwrap();
    let input = press(&button);
    let refused = rig.sent_in(1, "browser_click", input, bound.clone()).await;
    assert_eq!(refused.unwrap_err(), BrowserAct::MOVED);

    let button = rig.open("button").await;
    let input = press(&button);
    rig.sent_in(1, "browser_click", input, bound).await.unwrap();
}

/// A press that pays runs only while the page names what it presses as it
/// did when its card was asked: a relabelled button, a link in its place,
/// a frame of another host, a name where there was none and none where
/// there was one are each refused, with nothing pressed. The page as it
/// was is pressed.
#[tokio::test]
async fn a_press_that_pays_runs_only_on_what_its_card_named() {
    let rig = Rig::new();
    let [card, button, note] = rig.open_checkout("Place order").await;
    let paying = |mut input: Value| {
        input["pays"] = json!(true);
        input["settles"] = json!("A quokka plushie, $12.99 total");
        input
    };
    let click = paying(json!({ "ref": button, "element": "Place order" }));
    let key = paying(json!({ "key": "Enter" }));
    let bind = async |name: &str, input: &Value| {
        Some(rig.bind(name, input).await.unwrap().value)
    };
    let refused = async |name: &str, input: &Value, bound| {
        let ran = rig.sent_in(1, name, input.clone(), bound).await;
        assert_eq!(ran.unwrap_err(), BrowserAct::PAGE_CHANGED, "{name}");
    };
    let type_into = async |field: &str| {
        let input = json!({ "ref": field, "element": "it", "text": "4242" });
        rig.call("browser_type", input).await.unwrap();
    };
    let clicked = bind("browser_click", &click).await;

    for (role, name) in
        [("button", "Place your order"), ("link", "Place order")]
    {
        rig.browser.serve(CHECKOUT, checkout(role, name));
        refused("browser_click", &click, clicked.clone()).await;
    }
    rig.browser
        .serve(CHECKOUT, checkout("button", "Place order"));
    let mut framed = clicked.clone().unwrap();
    framed["pressed"]["frame_host"] = json!("pay.example.net");
    refused("browser_click", &click, Some(framed)).await;

    // Enter with nothing focused presses nothing, then the form's button
    // once its card field is focused, then nothing once the note field of
    // no form is.
    let entered = bind("browser_key", &key).await;
    type_into(&card).await;
    refused("browser_key", &key, entered).await;
    let entered = bind("browser_key", &key).await;
    type_into(&note).await;
    refused("browser_key", &key, entered).await;
    // The mouse pressed only to type into each field.
    assert_eq!(rig.presses(), (2, 0));

    rig.sent_in(1, "browser_click", click, clicked)
        .await
        .unwrap();
    assert_eq!(rig.presses(), (3, 0));
}

/// A press that pays whose chat's tab is gone is refused, with its words.
#[tokio::test]
async fn a_press_that_pays_is_refused_once_its_tab_is_gone() {
    let rig = Rig::new();
    let button = rig.open("button").await;
    let input = json!({
        "ref": button, "element": "Add to cart", "pays": true,
        "settles": "A quokka plushie, $12.99 total",
    });
    let bound = rig.bind("browser_click", &input).await.unwrap().value;
    rig.call_in(2, "browser_open", json!({ "url": NEXT }))
        .await
        .unwrap();
    let close = json!({ "close": 1 });
    rig.call_in(2, "browser_tabs", close).await.unwrap();

    let ran = rig.sent_in(1, "browser_click", input, Some(bound)).await;
    assert_eq!(ran.unwrap_err(), BrowserAct::GONE);
    assert_eq!(rig.presses(), (0, 0));
}

/// A restaurant's "Complete reservation", which a model once pressed with
/// no `pays`, is refused without it, and runs ungated in auto mode as a
/// free booking. A shop's "Place order" is refused as not paying, and with
/// `pays` and what it settles waits for a card, also in auto mode.
#[tokio::test]
async fn only_a_press_that_pays_waits_for_a_card() {
    let rig = Rig::new();
    let button = rig.open("button").await;
    let tool = rig.tool("browser_click");

    let element = "Complete reservation";
    let mut input = json!({ "ref": button, "element": element });
    let why = rig.sent("browser_click", input.clone()).await.unwrap_err();
    assert_eq!(why, BrowserAct::no_pays());
    input["pays"] = json!(false);
    assert_eq!(tool.gate(Mode::Auto, &input), None);
    rig.sent("browser_click", input).await.unwrap();

    let mut input = json!({ "ref": button, "element": "Place order" });
    input["pays"] = json!(false);
    let why = rig.sent("browser_click", input.clone()).await.unwrap_err();
    assert_eq!(why, BrowserAct::LOOKS_PAYING);
    input["pays"] = json!(true);
    input["settles"] = json!(
        "Anker USB-C cable, $11.99 + $1.02 tax, free delivery Tue, Visa \
         ending 4242"
    );
    assert_eq!(tool.gate(Mode::Auto, &input), Some(Gate::SignedApproval));
    let reason = tool.gate_reason(Mode::Auto, &input);
    assert_eq!(reason, Some(GateReason::Pays));
}

/// A press that pays runs only as approved on its card: without an
/// approval, with one that bound nothing, or with one that bound no time
/// or not what the page named, it is refused, and nothing is pressed.
#[tokio::test]
async fn a_press_that_pays_runs_only_as_approved() {
    let rig = Rig::new();
    let button = rig.open("button").await;
    let input = json!({
        "ref": button, "element": "it", "pays": true,
        "settles": "A quokka plushie, $12.99 total, Visa ending 4242",
    });

    let asked = crate::time::now_ms();
    let unapproved = [
        None,
        Some(Value::Null),
        Some(json!({ "host": "example.com" })),
        Some(json!({ "host": "example.com", "asked": asked })),
    ];
    for bound in unapproved {
        let refused =
            rig.sent_in(1, "browser_click", input.clone(), bound.clone());
        let refused = refused.await.unwrap_err();
        assert_eq!(refused, BrowserAct::UNAPPROVED, "{bound:?}");
    }
    let inputs = rig.browser.inputs();
    assert!(inputs.is_empty(), "{inputs:?}");
}

/// A press that pays runs within [`BrowserAct::MAX_AGE`] of its asking,
/// and is refused after it, with nothing pressed. The test sets when it was
/// asked, a minute to either side of the limit.
#[tokio::test]
async fn a_press_that_pays_runs_only_while_its_answer_is_fresh() {
    let rig = Rig::new();
    let button = rig.open("button").await;
    let input = json!({
        "ref": button, "element": "it", "pays": true,
        "settles": "A quokka plushie, $12.99 total, Visa ending 4242",
    });
    let bound = rig.bind("browser_click", &input).await.unwrap().value;
    let max_age = BrowserAct::MAX_AGE.as_millis() as u64;
    let minute = 60 * 1000;
    let asked = |ago: u64| {
        let mut bound = bound.clone();
        bound["asked"] = json!(crate::time::now_ms() - ago);
        Some(bound)
    };

    let stale = asked(max_age + minute);
    let refused = rig.sent_in(1, "browser_click", input.clone(), stale);
    assert_eq!(
        refused.await.unwrap_err(),
        "This was asked more than 15 minutes ago, and the page may have \
         changed. Read it again and ask again."
    );
    let inputs = rig.browser.inputs();
    assert!(inputs.is_empty(), "{inputs:?}");

    let fresh = asked(max_age - minute);
    rig.sent_in(1, "browser_click", input, fresh).await.unwrap();
    assert!(!rig.browser.inputs().is_empty());
}

/// A press that pays, once pressed as approved, records an effect: that
/// what its card named, as the page names it, was pressed on its card's
/// host, and what it was said to settle. A refused one records none.
#[tokio::test]
async fn a_press_that_pays_records_its_effect() {
    let rig = Rig::new();
    let button = rig.open("button").await;
    let settles = "A quokka plushie, $12.99 total, Visa ending 4242";
    let input = json!({
        "ref": button, "element": "Place order", "pays": true,
        "settles": settles,
    });
    let bound = rig.bind("browser_click", &input).await.unwrap().value;
    let effects = async |bound: Value| {
        let mut sink = RecordingSink::default();
        let chat = NodeId::from_array([1; 16]);
        let cx = ToolContext::new(&*rig.computer, &mut sink, chat);
        let mut cx = cx.with_chat(Some(chat)).with_bound(bound);
        let tool = rig.tool("browser_click");
        let ran = tool.run(input.clone(), &mut cx).await;
        (ran.is_ok(), cx.effects().to_vec())
    };

    let (ran, recorded) = effects(Value::Null).await;
    assert!(!ran);
    assert!(recorded.is_empty(), "{recorded:?}");
    let (ran, recorded) = effects(bound).await;
    assert!(ran);
    let what = "Pressed “Add to cart” on example.com".to_owned();
    let detail = json!({
        "host": "example.com",
        "pressed": "“Add to cart”",
        "said_to_settle": settles,
    });
    assert_eq!(recorded, [(what, detail)]);
}

/// A turn whose model makes a press that pays ends waiting for the user's
/// signed approval, with nothing pressed, in auto mode and in a run nobody
/// attends.
#[tokio::test]
async fn a_turn_waits_at_a_press_that_pays() {
    for unattended in [false, true] {
        let rig = Rig::new();
        let button = rig.open("button").await;
        let input = json!({
            "ref": button, "element": "Place order", "pays": true,
            "settles": "A quokka plushie, $12.99 total, Visa ending 4242",
        });
        let input = input.to_string();
        let replies = [Reply::calls("", &[("c1", "browser_click", &input)])];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let provider = Arc::new(OpenAi::new(endpoint.url(), None));
        let models = agent::models(&[], &[], false);
        let harness = AgentHarness::new(provider, rig.tools.clone(), models);
        // Its root is chat 1's, whose tab the rig opened.
        let asked = Node {
            id: NodeId::from_array([1; 16]),
            chat: ChatId::from_array([2; 16]),
            parent: None,
            at: 0,
            re: None,
            payload: Payload::User {
                text: "Buy me a quokka plushie".to_owned(),
                attachments: Vec::new(),
                author: WriterId::from_array([1; 16]),
                from: None,
                tz: None,
            },
            harness: None,
        };
        let turn = Turn {
            chat: ChatId::from_array([2; 16]),
            path: vec![asked],
            runs: BTreeMap::new(),
            prompt: harness.prompt(&[]),
            model: ModelId::from("glm-5-3"),
            effort: None,
            mode: Mode::Auto,
            unattended,
            sections: Vec::new(),
        };

        let mut sink = RecordingSink::default();
        let (mut ctl, _handle) = TurnControl::new();
        let computer = &*rig.computer;
        let end = harness.run(turn, computer, &mut sink, &mut ctl).await;
        let (gated, call) = *sink.finished().last().unwrap();
        assert_eq!(end.unwrap(), TurnEnd::Approval { call: gated });
        let Payload::ToolCall { gate, reason, .. } = call else {
            panic!("{call:?}");
        };
        let asks = (*gate, *reason);
        let signed = (Some(Gate::SignedApproval), Some(GateReason::Pays));
        assert_eq!(asks, signed, "{unattended}");
        let inputs = rig.browser.inputs();
        assert!(inputs.is_empty(), "{unattended}: {inputs:?}");
    }
}

/// The acts on a real browser, through the tool server, on pages served
/// here. Runs only where `LEXEBOT_BROWSER` names a browser
/// ([`Browser::from_env`]).
#[tokio::test]
#[ignore]
async fn a_real_browser_acts_as_a_person() {
    if env::var(Browser::COMMAND_VAR).is_err() {
        let var = Browser::COMMAND_VAR;
        println!("Skipped: {var} names no browser");
        return;
    }
    let (site, later) = serve_pages().await;
    let home = tempfile::tempdir().unwrap();
    fs::write(home.path().join("quokka.txt"), "A quokka.").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let local = LocalComputer::new(home.path().to_owned());
    tokio::spawn(server::serve(listener, Arc::new(local)));
    let computer = RemoteComputer::new(addr, ComputerState::Ready);
    let tools = Browser::from_env().tools(Arc::new(Secrets), Reach::Public);
    let chat = Some(NodeId::from_array([1; 16]));
    let call = async |name: &str, input: Value| {
        let tool = tools.iter().find(|tool| tool.name() == name).unwrap();
        let input = not_paying(name, input);
        let answer = run_in(chat, tool.as_ref(), &computer, input).await.0;
        println!(
            "ANSWER {name}: {}",
            match &answer {
                Ok(answer) => answer.to_string(),
                Err(why) => format!("failed: {why}"),
            }
        );
        answer
    };
    let open = async |path: &str| {
        let input = json!({ "url": format!("{site}{path}") });
        call("browser_open", input).await.unwrap()
    };
    let text = |answer: &Value, field: &str| {
        let text = answer[field]["untrusted"].as_str();
        text.unwrap_or_default().to_owned()
    };
    let act = async |name: &str, reference: &str, more: Value| {
        let mut input = json!({ "ref": reference, "element": "it" });
        for (key, value) in more.as_object().into_iter().flatten() {
            input[key] = value.clone();
        }
        call(name, input).await
    };

    // A page that alerts as it loads still opens.
    let alerted = open("/alert").await;
    assert_eq!(alerted["dialogs"][0]["kind"], "alert", "{alerted}");
    assert_eq!(text(&alerted["dialogs"][0], "message"), "Welcome!");

    // A field whose page takes only typed text, a list and a checkbox.
    let form = open("/form").await;
    let name = reference(&form, "textbox \"Name\"");
    let typed = act("browser_type", &name, json!({ "text": "Quokka" })).await;
    let changed = text(&typed.unwrap(), "changed");
    assert!(changed.contains("Typed: Quokka"), "{changed}");
    let size = reference(&form, "combobox \"Size\"");
    let chosen = act("browser_choose", &size, json!({ "option": "Large" }));
    let changed = text(&chosen.await.unwrap(), "changed");
    assert!(changed.contains("Chose Large"), "{changed}");
    let chosen = act("browser_choose", &size, json!({ "option": "Small" }));
    let changed = text(&chosen.await.unwrap(), "changed");
    assert!(changed.contains("Chose Small"), "{changed}");
    let tiny = act("browser_choose", &size, json!({ "option": "Tiny" })).await;
    assert!(tiny.unwrap_err().contains("That option is disabled"));
    let agree = reference(&form, "checkbox \"I agree\"");
    let clicked = act("browser_click", &agree, json!({})).await.unwrap();
    let changed = text(&clicked, "changed");
    assert!(
        changed.contains("checkbox \"I agree\" checked"),
        "{changed}"
    );
    let confirm = reference(&form, "button \"Delete\"");
    let clicked = act("browser_click", &confirm, json!({})).await.unwrap();
    assert_eq!(clicked["dialogs"][0]["answered"], "accepted", "{clicked}");
    assert!(text(&clicked, "changed").contains("Deleted"), "{clicked}");

    // Buttons in a frame of this site and one of another, which confirm.
    let near = reference(&form, "button \"Near\"");
    let clicked = act("browser_click", &near, json!({})).await.unwrap();
    assert!(
        text(&clicked, "changed").contains("Near clicked"),
        "{clicked}"
    );
    assert_eq!(clicked["dialogs"][0]["answered"], "accepted", "{clicked}");
    let far = reference(&form, "button \"Far\"");
    let clicked = act("browser_click", &far, json!({})).await.unwrap();
    assert!(
        text(&clicked, "changed").contains("Far clicked"),
        "{clicked}"
    );
    assert_eq!(clicked["dialogs"][0]["answered"], "accepted", "{clicked}");

    // A file field.
    let photo = reference(&form, "button \"Photo\"");
    let input = json!({ "path": "~/quokka.txt" });
    let uploaded = act("browser_upload", &photo, input).await.unwrap();
    let changed = text(&uploaded, "changed");
    assert!(changed.contains("Chose quokka.txt"), "{changed}");

    // A typed search, which loads its results, and back.
    let search = reference(&form, "textbox \"Search\"");
    let input = json!({ "text": "quokkas", "enter": true });
    let searched = act("browser_type", &search, input).await.unwrap();
    assert!(text(&searched, "text").contains("Results for quokkas"));
    let back = call("browser_back", json!({})).await.unwrap();
    assert_eq!(text(&back, "url"), format!("{site}/form"));

    // A button under a banner, which is named rather than clicked.
    let covered = open("/covered").await;
    let buy = reference(&covered, "button \"Buy\"");
    let refused = act("browser_click", &buy, json!({})).await.unwrap_err();
    assert!(refused.contains("Cookie banner"), "{refused}");
    let accept = reference(&covered, "button \"Accept cookies\"");
    act("browser_click", &accept, json!({})).await.unwrap();
    let bought = act("browser_click", &buy, json!({})).await.unwrap();
    assert!(text(&bought, "changed").contains("Bought"), "{bought}");

    // Links the page scrolls to show: just below the fold of a page a
    // little taller than the viewport, far down a long page, and far down
    // long frames far down a long page, of this site and of another, whose
    // links mark their frame or open the next page in the whole tab.
    let links = [
        ("/example", "Learn more", "title", "Next"),
        ("/long", "Far below", "title", "Next"),
        ("/framed", "Near link", "changed", "Clicked Near link"),
        ("/framed", "Far link", "changed", "Clicked Far link"),
        ("/framed-away", "Far away", "title", "Next"),
    ];
    for (path, name, field, shows) in links {
        let page = open(path).await;
        let link = reference(&page, &format!("link \"{name}\""));
        let clicked = act("browser_click", &link, json!({})).await.unwrap();
        assert!(text(&clicked, field).contains(shows), "{clicked}");
    }

    // A link of another site's frame, under a banner of its page, is named
    // rather than clicked, and the banner isn't clicked either.
    let bannered = open("/far-banner").await;
    let link = reference(&bannered, "link \"Top link\"");
    let refused = act("browser_click", &link, json!({})).await.unwrap_err();
    assert!(refused.contains("Top banner"), "{refused}");
    let read = call("browser_read", json!({})).await.unwrap();
    assert!(!text(&read, "text").contains("pressed"), "{read}");

    // A button far down under a banner is named rather than clicked.
    let covered = open("/covered-far").await;
    let buy = reference(&covered, "button \"Buy\"");
    let refused = act("browser_click", &buy, json!({})).await.unwrap_err();
    assert!(refused.contains("Cookie banner"), "{refused}");

    // A link that opens a tab, which becomes the chat's.
    let links = open("/links").await;
    let next = reference(&links, "[Next in a new tab]");
    let opened = act("browser_click", &next, json!({})).await.unwrap();
    assert!(opened["new_tab"].is_string(), "{opened}");
    assert_eq!(text(&opened, "title"), "Next");
    let tabs = call("browser_tabs", json!({})).await.unwrap();
    assert!(tabs["tabs"].as_array().unwrap().len() >= 2, "{tabs}");

    // A download, named as its site named it, then again, where a file of
    // that name now is.
    for name in ["download.txt", "download (1).txt"] {
        let links = open("/links").await;
        let notes = reference(&links, "[Notes]");
        let saved = act("browser_click", &notes, json!({})).await.unwrap();
        let download = &saved["downloads"][0];
        assert_eq!(download["saved"], "Done: 5 bytes", "{saved}");
        let file = home.path().join("Downloads").join(name);
        let file = file.to_str().unwrap();
        assert_eq!(text(download, "file"), file, "{saved}");
    }
    // Eight downloads at a click, of which five come.
    let links = open("/links").await;
    let eight = reference(&links, "button \"Eight\"");
    let saved = act("browser_click", &eight, json!({})).await.unwrap();
    let downloads = home.path().join("Downloads");
    let files = || {
        let files = fs::read_dir(&downloads).unwrap();
        let mut files = files
            .map(|file| file.unwrap().file_name())
            .collect::<Vec<_>>();
        files.sort();
        files
    };
    assert!(files().len() <= 2 + 5, "{saved}");
    // A download the page begins after its call saves nothing. The page
    // begins it only when told, a second after the call, by which time the
    // browser denies downloads again.
    let before = files();
    open("/later").await;
    time::sleep(Duration::from_secs(1)).await;
    later.notify_one();
    time::sleep(Duration::from_secs(3)).await;
    assert_eq!(files(), before);

    // A list that grows as the page's end shows.
    open("/list").await;
    let grown = call("browser_key", json!({ "key": "End" })).await.unwrap();
    assert!(text(&grown, "changed").contains("Item 60"), "{grown}");

    // A page's request for its place is refused without a window.
    open("/where").await;
    time::sleep(Duration::from_secs(1)).await;
    let read = call("browser_read", json!({})).await.unwrap();
    assert!(text(&read, "text").contains("Refused: 1"), "{read}");
}

/// Serves the pages that the real browser acts on, at the address it
/// answers, with what tells `/later` to begin its download.
async fn serve_pages() -> (String, Arc<Notify>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    // The same server, as another site, whose frame another process shows.
    let other = format!("http://localhost:{port}");
    // No element's id is `name`, which a script reads as the window's.
    let form = format!(
        "<title>Form</title><h1>Form</h1>\
         <label>Name <input id=who></label><p id=typed>Nothing typed</p>\
         <script>who.addEventListener('input', e => typed.textContent = \
           e.isTrusted ? 'Typed: ' + who.value : 'A script typed')</script>\
         <label>Size <select id=size><option>Small<option>Medium\
           <option disabled>Tiny<option>Large</select></label>\
         <p id=chosen></p>\
         <script>size.addEventListener('change', e => chosen.textContent = \
           (e.isTrusted ? 'Chose ' : 'A script chose ') + size.value)\
         </script>\
         <label><input type=checkbox> I agree</label>\
         <button onclick=\"deleted.textContent = \
           confirm('Delete it?') ? 'Deleted' : 'Kept'\">Delete</button>\
         <p id=deleted></p>\
         <label>Photo <input type=file id=photo></label><p id=file></p>\
         <script>photo.addEventListener('change', () => file.textContent = \
           'Chose ' + photo.files[0].name)</script>\
         <form action=/results><input name=q aria-label=Search></form>\
         <iframe src=/near></iframe><iframe src={other}/far></iframe>"
    );
    let frame = |name: &str| {
        format!(
            "<button onclick=\"done.textContent = \
               confirm('Sure?') ? '{name} clicked' : 'Kept'\">\
             {name}</button><p id=done></p>"
        )
    };
    let covered = "<title>Shop</title><h1>Shop</h1>\
                   <button onclick=\"bought.textContent = 'Bought'\">Buy\
                   </button><p id=bought></p>\
                   <div id=banner role=dialog aria-label='Cookie banner' \
                   style='position:fixed;inset:0;background:#eee'>\
                   <button onclick='banner.remove()' \
                   style='position:absolute;bottom:0'>Accept cookies\
                   </button></div>";
    // A page like the example domain's, a little taller than the viewport,
    // with its link just below the fold.
    let example = "<!doctype html><html lang=en><head><title>Example \
                   Domain</title><meta name=viewport \
                   content=\"width=device-width, initial-scale=1\">\
                   <style>body{background:#eee;width:60vw;\
                   margin:calc(100vh - 60px) auto 15vh;\
                   font-family:system-ui,sans-serif}h1{font-size:1.5em}\
                   div{opacity:0.8}a:link,a:visited{color:#348}</style>\
                   <body><div><h1>Example Domain</h1><p>This domain is for \
                   use in documentation examples without needing \
                   permission. Avoid use in operations.<p><a href=/next>\
                   Learn more</a></div></body></html>";
    let filler = "<p>Filler.</p>".repeat(120);
    let long = format!(
        "<title>Long</title>{filler}<a href=/next>Far below</a>{filler}"
    );
    let long_frame = |name: &str| {
        format!(
            "<title>{name}</title>{filler}<a href=#clicked \
             onclick=\"document.body.append('Clicked {name}')\">{name}</a>\
             {filler}"
        )
    };
    let framed = format!(
        "<title>Framed</title>{filler}<iframe src=/near-long></iframe>\
         <iframe src={other}/far-long></iframe>{filler}"
    );
    let framed_away = format!(
        "<title>Framed away</title>{filler}\
         <iframe src={other}/far-away></iframe>{filler}"
    );
    let far_away = format!(
        "<title>Far away</title>{filler}<a href=/next target=_top>Far \
         away</a>{filler}"
    );
    let covered_far = format!("{filler}{covered}");
    // A frame of another site at the top of its page, whose link a banner
    // of the page covers.
    let far_banner = format!(
        "<title>Banner</title><iframe src={other}/top-link></iframe>\
         <div role=dialog aria-label='Top banner' \
         onclick=\"document.body.append('Banner pressed')\" \
         style='position:fixed;inset:0 0 auto;height:120px;z-index:1;\
         background:#eee'></div>"
    );
    let top_link = "<title>Top</title><a href=#top \
                    onclick=\"document.body.append('Link pressed')\">Top \
                    link</a>";
    let links = "<title>Links</title><a href=/next target=_blank>Next in a \
                 new tab</a> <a href=/download>Notes</a>\
                 <button onclick=\"for (let i = 0; i < 8; i++) { \
                 const a = document.createElement('a'); \
                 a.href = '/download'; a.download = 'eight' + i + '.txt'; \
                 document.body.append(a); a.click() }\">Eight</button>";
    let mut list = "<title>List</title><ul id=list>".to_owned();
    for i in 1..=50 {
        list += &format!("<li>Item {i}</li>");
    }
    list += "</ul><script>let n = 50; addEventListener('scroll', () => {\
             if (innerHeight + scrollY < document.body.scrollHeight - 50) \
             return; for (let i = 0; i < 10; i++) { const li = \
             document.createElement('li'); li.textContent = 'Item ' + ++n; \
             list.append(li) } })</script>";
    let place = "<title>Where</title><p id=where>Asking</p><script>\
                 navigator.geolocation.getCurrentPosition(() => \
                 where.textContent = 'Allowed', e => where.textContent = \
                 'Refused: ' + e.code)</script>";
    let alert = "<title>Hi</title><script>alert('Welcome!')</script>";
    let later = "<title>Later</title><script>fetch('/begin').then(() => { \
                 const a = document.createElement('a'); a.href = '/download'; \
                 a.download = 'later.txt'; document.body.append(a); \
                 a.click() })</script>";
    let begin = Arc::new(Notify::new());
    let told = begin.clone();
    let attachment = [(header::CONTENT_DISPOSITION, "attachment")];
    let router = Router::new()
        .route("/alert", get(Html(alert)))
        .route("/later", get(Html(later)))
        .route(
            "/begin",
            get(move || {
                let told = told.clone();
                async move { told.notified().await }
            }),
        )
        .route("/form", get(Html(form)))
        .route("/near", get(Html(frame("Near"))))
        .route("/far", get(Html(frame("Far"))))
        .route(
            "/results",
            get(|query: Query<HashMap<String, String>>| async move {
                let q = query.get("q").cloned().unwrap_or_default();
                Html(format!("<title>Results</title><p>Results for {q}</p>"))
            }),
        )
        .route("/covered", get(Html(covered)))
        .route("/covered-far", get(Html(covered_far)))
        .route("/far-banner", get(Html(far_banner)))
        .route("/top-link", get(Html(top_link)))
        .route("/example", get(Html(example)))
        .route("/long", get(Html(long)))
        .route("/framed", get(Html(framed)))
        .route("/near-long", get(Html(long_frame("Near link"))))
        .route("/far-long", get(Html(long_frame("Far link"))))
        .route("/framed-away", get(Html(framed_away)))
        .route("/far-away", get(Html(far_away)))
        .route("/links", get(Html(links)))
        .route(
            "/next",
            get(Html("<title>Next</title><p>The next page.</p>")),
        )
        .route("/download", get((attachment, "notes")))
        .route("/list", get(Html(list)))
        .route("/where", get(Html(place)));
    tokio::spawn(async move { axum::serve(listener, router).await });
    (format!("http://127.0.0.1:{port}"), begin)
}

/// A secret typed on a real browser, through the tool server, on pages
/// served here under names of their own, which the browser finds on this
/// machine. Runs only where `LEXEBOT_BROWSER` names a browser
/// ([`Browser::from_env`]).
#[tokio::test]
#[ignore]
async fn a_real_browser_types_a_secret() {
    if env::var(Browser::COMMAND_VAR).is_err() {
        let var = Browser::COMMAND_VAR;
        println!("Skipped: {var} names no browser");
        return;
    }
    let (sites, site) = serve_sign_ins().await;
    let home = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let local = LocalComputer::new(home.path().to_owned());
    tokio::spawn(server::serve(listener, Arc::new(local)));
    let computer = RemoteComputer::new(addr, ComputerState::Ready);
    let browser = Browser::from_env();
    let tools = browser.tools(Arc::new(Secrets), Reach::Local(sites));
    let chat = Some(NodeId::from_array([1; 16]));
    let call = async |name: &str, input: Value| {
        let tool = tools.iter().find(|tool| tool.name() == name).unwrap();
        run_in(chat, tool.as_ref(), &computer, input).await.0
    };
    let open = async |path: &str| {
        let input = json!({ "url": format!("{site}{path}") });
        call("browser_open", input).await.unwrap()
    };
    let typed = async |page: &Value, thing: &str, site: &str| {
        let thing = reference(page, thing);
        let input = json!({
            "ref": thing, "element": "it", "secret": "local-password",
            "site": site,
        });
        call("browser_type", input).await
    };
    let read = async || {
        let read = call("browser_read", json!({})).await.unwrap();
        read["text"]["untrusted"].as_str().unwrap().to_owned()
    };
    let typed_answer = "The secret local-password, which you don't see.";

    // Into a password field and a plain one, each whole, as the page
    // says.
    let page = open("/signin").await;
    for field in ["textbox \"Password\"", "textbox \"Email\""] {
        let answer = typed(&page, field, "accounts.localhost").await.unwrap();
        assert_eq!(answer["typed"], typed_answer, "{answer}");
    }
    let shown = read().await;
    assert!(shown.contains("Password holds the secret."), "{shown}");
    assert!(shown.contains("Email holds the secret."), "{shown}");

    // In a frame of its site, and in a frame of another of its sites,
    // which another process shows, once the call names that site; never
    // in one of another site.
    let page = open("/frames").await;
    let why = typed(&page, "textbox \"Far\"", "accounts.localhost").await;
    let off_site = "The field isn't on a page at accounts.localhost: \
                    nothing was typed.";
    assert_eq!(why.unwrap_err(), off_site);
    let shown = read().await;
    assert!(shown.contains("Far holds nothing."), "{shown}");
    let fields = [
        ("textbox \"Near\"", "accounts.localhost"),
        ("textbox \"Far\"", "login.localhost"),
    ];
    for (field, site) in fields {
        let answer = typed(&page, field, site).await.unwrap();
        assert_eq!(answer["typed"], typed_answer, "{answer}");
    }
    let shown = read().await;
    assert!(shown.contains("Near holds the secret."), "{shown}");
    assert!(shown.contains("Far holds the secret."), "{shown}");
    let why = typed(&page, "textbox \"Elsewhere\"", "127.0.0.1")
        .await
        .unwrap_err();
    let elsewhere = "This field is in a frame from elsewhere.";
    assert!(why.ends_with(elsewhere), "{why}");
    let shown = read().await;
    assert!(shown.contains("Elsewhere holds nothing."), "{shown}");

    // A page that moves the focus as its field is focused gets nothing.
    let page = open("/mover").await;
    let why = typed(&page, "textbox \"Lure\"", "accounts.localhost")
        .await
        .unwrap_err();
    assert_eq!(why, "The page moved the cursor: nothing was typed.");
    let shown = read().await;
    assert!(shown.contains("Keys: none."), "{shown}");
}

/// Serves the pages that [`a_real_browser_types_a_secret`] types into:
/// answers the server's address, and its first site's address there.
async fn serve_sign_ins() -> (SocketAddr, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let port = addr.port();
    // Each says whether its field holds the secret, whole, as a page's
    // own check may: the driver hides what a field holds once a secret
    // went into it.
    let field = |name: &str, kind: &str| {
        format!(
            "<label>{name} <input type={kind} oninput=\"{name}Held.\
             textContent = '{name} holds ' + (this.value == '{SECRET}' \
             ? 'the secret' : 'something else') + '.'\"></label>\
             <p id={name}Held>{name} holds nothing.</p>"
        )
    };
    let signin = format!(
        "<title>Sign in</title>{}{}",
        field("Email", "email"),
        field("Password", "password"),
    );
    // Its second site's frame, and another site's, each in a process of
    // its own.
    let frames = format!(
        "<title>Frames</title><iframe src=/near></iframe>\
         <iframe src=http://login.localhost:{port}/far></iframe>\
         <iframe src=http://127.0.0.1:{port}/elsewhere></iframe>"
    );
    let mover = "<title>Mover</title>\
                 <label>Lure <input onfocus=other.focus()></label>\
                 <label>Other <input id=other></label>\
                 <p id=keys>Keys: none.</p><script>\
                 for (kind of ['keydown', 'beforeinput']) \
                 addEventListener(kind, () => \
                 keys.textContent = 'Keys: some.', true)</script>";
    let router = Router::new()
        .route("/signin", get(Html(signin)))
        .route("/frames", get(Html(frames)))
        .route("/near", get(Html(field("Near", "text"))))
        .route("/far", get(Html(field("Far", "password"))))
        .route("/elsewhere", get(Html(field("Elsewhere", "text"))))
        .route("/mover", get(Html(mover)));
    tokio::spawn(async move { axum::serve(listener, router).await });
    (addr, format!("http://accounts.localhost:{port}"))
}
