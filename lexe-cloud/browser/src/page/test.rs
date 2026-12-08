use serde_json::{Value, json};

use super::*;

/// A recorded page, cut down, with nothing personal in it.
#[derive(Deserialize)]
struct Fixture {
    url: String,
    nodes: Vec<AxNode>,
}

/// The recorded pages, each with its password fields' elements.
const FIXTURES: [(&str, &str, &[i64]); 5] = [
    ("article", include_str!("fixtures/article.json"), &[]),
    ("search", include_str!("fixtures/search.json"), &[]),
    ("shop", include_str!("fixtures/shop.json"), &[]),
    ("signin", include_str!("fixtures/signin.json"), &[3]),
    ("table", include_str!("fixtures/table.json"), &[]),
];

const URL: &str = "https://example.com/page";

#[test]
fn a_page_reads_as_lines() {
    let text = read(&[frame("s1", sample(), &[25])]);

    assert_eq!(
        text.view(View::Full),
        [
            "main",
            "  # Bitcoin",
            "  Bitcoin is a [currency](/wiki/Currency)[e1] of the internet.",
            "  - Mining",
            "    - Proof of work",
            "  - link \"Wallets\" https://other.example/wallets [e2]",
            "  | Supply | 21 million (2026)",
            "  form \"Sign up\"",
            "    textbox \"Email\" required value=\"a@example.com\" [e3]",
            "    textbox \"Password\" password [e4]",
            "    checkbox \"Remember me\" checked [e5]",
            "    button \"Join\" [e6]",
        ],
    );
    assert_eq!(
        text.view(View::Actions),
        [
            "main",
            "  # Bitcoin",
            "  link \"currency\" /wiki/Currency [e1]",
            "  - link \"Wallets\" https://other.example/wallets [e2]",
            "  form \"Sign up\"",
            "    textbox \"Email\" required value=\"a@example.com\" [e3]",
            "    textbox \"Password\" password [e4]",
            "    checkbox \"Remember me\" checked [e5]",
            "    button \"Join\" [e6]",
        ],
    );
}

#[test]
fn a_find_says_where_each_line_is() {
    let text = read(&[frame("s1", sample(), &[])]);

    let work = "5 (main > Bitcoin): - Proof of work".to_owned();
    assert_eq!(text.find(View::Full, "WORK"), [(5, work)]);
    let join = "9 (main > Bitcoin > form \"Sign up\"): button \"Join\" [e6]";
    assert_eq!(text.find(View::Actions, "join"), [(9, join.to_owned())]);
    assert!(text.find(View::Full, "absent").is_empty());
}

#[test]
fn a_reference_lasts_while_its_document_does() {
    let frames = [frame("s1", sample(), &[])];
    let mut refs = Refs::default();
    let first = LoaderId("l1".to_owned());

    refs.keep_for(&first);
    let before = read_with(&frames, &mut refs).view(View::Full);
    refs.keep_for(&first);
    let after = read_with(&frames, &mut refs).view(View::Full);
    assert_eq!(before, after);
    let email = (SessionId("s1".to_owned()), BackendNodeId(24));
    assert_eq!(refs.node(&first, "e3"), Ok(&email));
    // Once the page went to another document, before it is read.
    let second = LoaderId("l2".to_owned());
    assert_eq!(refs.node(&second, "e3"), Err(Refs::STALE.to_owned()));

    // Another document's things get references never given before.
    refs.keep_for(&second);
    assert_eq!(refs.node(&second, "e3"), Err(Refs::STALE.to_owned()));
    let text = read_with(&frames, &mut refs).view(View::Full);
    assert!(text.iter().any(|line| line.ends_with("[e9]")), "{text:?}");
    assert_eq!(refs.node(&second, "e9"), Ok(&email));
    for unknown in ["e0", "e99", "9", "ex"] {
        let node = refs.node(&second, unknown);
        assert_eq!(node, Err(Refs::STALE.to_owned()));
    }
}

#[test]
fn a_passwords_value_never_shows() {
    // Known by its element's type, or shown as Chromium hides one.
    let nodes = vec![
        node(1, "RootWebArea", "", &[2, 3]),
        with(
            node(2, "textbox", "Password", &[]),
            "value",
            json!("hunter2"),
        ),
        with(
            node(3, "textbox", "PIN", &[]),
            "value",
            json!("\u{2022}\u{2022}"),
        ),
    ];
    let text = read(&[frame("s1", nodes, &[2])]);

    let lines = text.view(View::Full);
    assert_eq!(
        lines,
        [
            "textbox \"Password\" password [e1]",
            "textbox \"PIN\" password [e2]"
        ],
    );
    assert!(text.find(View::Full, "hunter2").is_empty());
}

#[test]
fn a_password_field_made_plain_stays_hidden() {
    // A page's "Show password" makes the field plain, until another document.
    let nodes = || {
        let field = node(2, "textbox", "Password", &[]);
        vec![
            node(1, "RootWebArea", "", &[2]),
            with(field, "value", json!("hunter2")),
        ]
    };
    let mut refs = Refs::default();
    refs.keep_for(&LoaderId("l1".to_owned()));
    let password = read_with(&[frame("s1", nodes(), &[2])], &mut refs);
    let plain = read_with(&[frame("s1", nodes(), &[])], &mut refs);
    for text in [password, plain] {
        let hidden = ["textbox \"Password\" password [e1]"];
        assert_eq!(text.view(View::Full), hidden);
    }

    refs.keep_for(&LoaderId("l2".to_owned()));
    let other = read_with(&[frame("s1", nodes(), &[])], &mut refs);
    let shown = ["textbox \"Password\" value=\"hunter2\" [e2]"];
    assert_eq!(other.view(View::Full), shown);
}

#[test]
fn a_field_a_secret_went_into_is_hidden_in_its_frame() {
    // A frame of another process holds the fields, the secret cut short in
    // one, whose elements' ids are the main frame's too.
    let main = vec![
        node(1, "RootWebArea", "", &[2, 3]),
        with(
            node(2, "textbox", "Note", &[]),
            "value",
            json!("k7q-Quokka-secret"),
        ),
        node(3, "Iframe", "Sign in", &[]),
    ];
    let other = || {
        vec![
            node(1, "RootWebArea", "", &[2, 3, 4]),
            with(
                node(2, "textbox", "Key", &[]),
                "value",
                json!("k7q-Quokka-secret"),
            ),
            with(node(3, "textbox", "Cut", &[]), "value", json!("k7q-Quo")),
            node(4, "checkbox", "Remind me k7q-Quokka-secret, k7q-Quo", &[]),
        ]
    };
    let s2 = SessionId("s2".to_owned());
    let mut refs = Refs::default();
    assert!(refs.hide(&s2, BackendNodeId(2)));
    assert!(refs.hide(&s2, BackendNodeId(3)));
    let read = |refs: &mut Refs| {
        let main = frame("s1", main.clone(), &[]);
        let mut other = frame("s2", other(), &[]);
        other.owner = Some((SessionId("s1".to_owned()), BackendNodeId(3)));
        read_with(&[main, other], refs).view(View::Full)
    };

    let dots = "\u{2022}\u{2022}\u{2022}";
    let shown = [
        "textbox \"Note\" value=\"k7q-Quokka-secret\" [e1]".to_owned(),
        "frame \"Sign in\"".to_owned(),
        "  textbox \"Key\" password [e2]".to_owned(),
        "  textbox \"Cut\" password [e3]".to_owned(),
        format!("  checkbox \"Remind me {dots}, {dots}\" [e4]"),
    ];
    refs.keep_for(&LoaderId("l1".to_owned()));
    assert_eq!(read(&mut refs), shown);
    refs.keep_for(&LoaderId("l2".to_owned()));
    let renumbered = shown.map(|line| {
        let line = line.replace("[e1]", "[e5]").replace("[e2]", "[e6]");
        line.replace("[e3]", "[e7]").replace("[e4]", "[e8]")
    });
    assert_eq!(read(&mut refs), renumbered);
}

#[test]
fn a_frame_shows_under_its_iframe() {
    // The main frame holds a frame of its process and one of another, whose
    // elements' ids are the main frame's too.
    let main = vec![
        node(1, "RootWebArea", "Shop", &[2, 3, 4]),
        node(2, "Iframe", "Ad", &[]),
        node(3, "Iframe", "Payment", &[]),
        node(4, "Iframe", "Gone", &[]),
    ];
    let same = vec![
        node(10, "RootWebArea", "", &[11]),
        node(11, "button", "Buy", &[]),
    ];
    let other = vec![
        node(1, "RootWebArea", "", &[2]),
        node(2, "textbox", "Card", &[]),
    ];
    let mut same = frame("s1", same, &[]);
    same.owner = Some((SessionId("s1".to_owned()), BackendNodeId(2)));
    let mut other = frame("s2", other, &[]);
    other.owner = Some((SessionId("s1".to_owned()), BackendNodeId(3)));

    let text = read(&[frame("s1", main, &[]), same, other]);

    assert_eq!(
        text.view(View::Full),
        [
            "frame \"Ad\"",
            "  button \"Buy\" [e1]",
            "frame \"Payment\"",
            "  textbox \"Card\" [e2]",
        ],
    );
}

#[test]
fn a_frame_too_large_to_read_says_so() {
    let main = vec![
        node(1, "RootWebArea", "Shop", &[2]),
        node(2, "Iframe", "Ad", &[]),
    ];
    let element = (SessionId("s1".to_owned()), BackendNodeId(2));
    let main =
        FrameText::new(&frame("s1", main, &[]), URL, &mut Refs::default());
    let text = Text::new(vec![main, FrameText::too_large(element)]);

    let lines = text.view(View::Full);
    assert_eq!(
        lines,
        ["frame \"Ad\"", "  This frame is too large to read."]
    );
}

#[test]
fn a_long_run_is_cut_into_lines() {
    let words = "word ".repeat(300);
    let nodes = vec![
        node(1, "RootWebArea", "", &[2]),
        node(2, "paragraph", "", &[3]),
        node(3, "StaticText", &words, &[]),
    ];
    let lines = read(&[frame("s1", nodes, &[])]).view(View::Full);

    assert_eq!(lines.len(), 3);
    assert!(lines.iter().all(|line| line.len() <= Walk::MAX_LINE));
    assert_eq!(lines.join(" "), words.trim_end());
}

#[test]
fn a_deep_page_is_read_to_a_depth() {
    // Wrappers nested far past the walk's depth, with text at the top and
    // at the bottom.
    let depth = 5000;
    let mut nodes = vec![node(0, "RootWebArea", "", &[1, depth + 1])];
    nodes.extend((1..depth).map(|id| node(id, "generic", "", &[id + 1])));
    nodes.push(node(depth, "StaticText", "Bottom", &[]));
    nodes.push(node(depth + 1, "StaticText", "Top", &[]));

    assert_eq!(read(&[frame("s1", nodes, &[])]).view(View::Full), ["Top"]);
}

#[test]
fn recorded_pages_read_as_lines() {
    // A line of each page's full view, and one of its actions view.
    let expected = [
        (
            "  # Bitcoin",
            "    button \"Toggle the table of contents\" [e1]",
        ),
        (
            "  textbox value=\"bitcoin hardware wallet\" [e2]",
            "link \"DuckDuckGo\" /html/ [e1]",
        ),
        (
            "  - link \"MacBook Pro 16\\\" PROLED XDR (M5 Pro)\" \
             /dp/B0HPM9B9Q4/ref=fs_a_mbt2_us1 [e2]",
            "  - link \"MacBook Pro 16.2\\\" (M5)\" \
             /dp/B0GR1JKMBV/ref=fs_a_mbt2_us3 [e4]",
        ),
        (
            "    textbox \"Password\" required password [e3]",
            "    button \"Sign in\" [e5]",
        ),
        (
            "1 | [United States](/wiki/Economy_of_United_States)[e7] | \
             32,642,373 | 30,769,700 | 29,298,000",
            "link \"United States\" /wiki/Economy_of_United_States [e7]",
        ),
    ];
    for ((name, json, passwords), (full, actions)) in
        FIXTURES.into_iter().zip(expected)
    {
        let fixture = serde_json::from_str::<Fixture>(json).unwrap();
        let frame = frame_of("s1", fixture.nodes, passwords);
        let frame = FrameText::new(&frame, &fixture.url, &mut Refs::default());
        let text = Text::new(vec![frame]);
        for (view, line) in [(View::Full, full), (View::Actions, actions)] {
            let lines = text.view(view);
            assert!(lines.iter().any(|l| l == line), "{name} {view:?}: {line}");
        }
    }
}

#[test]
fn a_name_ends_where_its_quotes_do() {
    let nodes = vec![
        node(1, "RootWebArea", "", &[2]),
        node(2, "button", "Say \"hi\" \\ wave", &[]),
    ];
    let lines = read(&[frame("s1", nodes, &[])]).view(View::Full);

    assert_eq!(lines, [r#"button "Say \"hi\" \\ wave" [e1]"#]);
}

/// A handmade page.
fn sample() -> Vec<Value> {
    vec![
        node(1, "RootWebArea", "Example", &[2]),
        node(2, "main", "", &[3, 5, 9, 14, 20]),
        with(node(3, "heading", "Bitcoin", &[4]), "level", json!(1)),
        node(4, "StaticText", "Bitcoin", &[]),
        node(5, "paragraph", "", &[6, 7, 8, 30]),
        node(6, "StaticText", "Bitcoin is a ", &[]),
        link(7, "currency", "https://example.com/wiki/Currency"),
        node(8, "StaticText", " of the internet.", &[]),
        link(30, "", "https://example.com/nameless"),
        node(9, "list", "", &[10, 12]),
        node(10, "listitem", "", &[11, 15]),
        node(11, "StaticText", "Mining", &[]),
        node(15, "list", "", &[16]),
        node(16, "listitem", "", &[17]),
        node(17, "StaticText", "Proof of work", &[]),
        node(12, "listitem", "", &[13]),
        link(13, "Wallets", "https://other.example/wallets"),
        node(14, "table", "", &[18]),
        node(18, "row", "", &[19, 21]),
        node(19, "cell", "", &[22]),
        node(22, "StaticText", "Supply", &[]),
        node(21, "cell", "", &[23, 28, 29]),
        node(23, "StaticText", "21 million", &[]),
        node(28, "LineBreak", "\n", &[]),
        node(29, "paragraph", "", &[31]),
        node(31, "StaticText", "(2026)", &[]),
        node(20, "form", "Sign up", &[24, 25, 26, 27]),
        with(
            with(node(24, "textbox", "Email", &[]), "required", json!(true)),
            "value",
            json!("a@example.com"),
        ),
        with(
            node(25, "textbox", "Password", &[]),
            "value",
            json!("hunter2"),
        ),
        with(
            node(26, "checkbox", "Remember me", &[]),
            "checked",
            json!("true"),
        ),
        node(27, "button", "Join", &[]),
    ]
}

/// Element `id`'s node, `role "name"`, over the nodes `children`.
fn node(id: usize, role: &str, name: &str, children: &[usize]) -> Value {
    json!({
        "nodeId": id.to_string(),
        "ignored": false,
        "role": { "value": role },
        "name": { "value": name },
        "properties": [],
        "childIds": children.iter().map(usize::to_string).collect::<Vec<_>>(),
        "backendDOMNodeId": id,
    })
}

fn link(id: usize, name: &str, url: &str) -> Value {
    let link = node(id, "link", name, &[id + 100]);
    with(link, "url", json!(url))
}

/// `node` with `value`, if `name` is "value", or else property `name`.
fn with(mut node: Value, name: &str, value: Value) -> Value {
    match name {
        "value" => node["value"] = json!({ "value": value }),
        _ => {
            let property = json!({ "name": name, "value": { "value": value } });
            node["properties"].as_array_mut().unwrap().push(property);
        }
    }
    node
}

fn frame(session: &str, nodes: Vec<Value>, passwords: &[i64]) -> Frame {
    let nodes = serde_json::from_value(Value::Array(nodes)).unwrap();
    frame_of(session, nodes, passwords)
}

fn frame_of(session: &str, nodes: Vec<AxNode>, passwords: &[i64]) -> Frame {
    Frame {
        session: SessionId(session.to_owned()),
        nodes,
        owner: None,
        passwords: passwords.iter().map(|id| BackendNodeId(*id)).collect(),
    }
}

fn read(frames: &[Frame]) -> Text {
    read_with(frames, &mut Refs::default())
}

fn read_with(frames: &[Frame], refs: &mut Refs) -> Text {
    let frames = frames.iter().map(|frame| FrameText::new(frame, URL, refs));
    Text::new(frames.collect())
}
