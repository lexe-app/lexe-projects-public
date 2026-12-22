use std::sync::Mutex;

use serde_json::json;

use super::*;
use crate::{
    driver::test::{
        field, guarded, listed, open, reference, said, test_driver,
    },
    fake::{Arrival, FakeBrowser, Reaction, Site, node},
    page::View,
};

/// Forward goes to the page Back left, and says when there is none.
#[tokio::test]
async fn forward_undoes_back() {
    let (browser, computer) = FakeBrowser::on_machine();
    let (first, second) = ("https://example.com/", "https://example.com/2");
    browser.serve(first, page("First", vec![]));
    browser.serve(second, page("Second", vec![]));
    let driver = test_driver();
    let on = &*computer;
    open(&driver, on, first).await.unwrap();
    open(&driver, on, second).await.unwrap();

    let back = act(&driver, on, Act::Back).await.unwrap();
    assert_eq!(page_url(&back), first);
    let forward = act(&driver, on, Act::Forward).await.unwrap();
    assert_eq!(page_url(&forward), second);
    let error = act(&driver, on, Act::Forward).await.err().unwrap();
    assert_eq!(
        error.to_string(),
        "There is no page after this one in the tab."
    );
}

/// A reload shows the page as it is now, as a new document.
#[tokio::test]
async fn a_reload_loads_the_page_anew() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    browser.serve(url, page("Shop", vec![node(2, "button", "Buy", &[])]));
    let driver = test_driver();
    let on = &*computer;
    open(&driver, on, url).await.unwrap();

    let sold = vec![node(2, "StaticText", "Sold out", &[])];
    browser.serve(url, page("Shop", sold));
    let reloaded = act(&driver, on, Act::Reload).await.unwrap();
    let Shown::Page { loaded, new_tab } = reloaded.shown else {
        panic!("The same page");
    };
    assert_eq!(new_tab, None);
    assert_eq!(loaded.text.view(View::Full), ["Sold out"]);
    assert_eq!(browser.sent("Page.reload").len(), 1);
}

/// A scroll turns the wheel over the tab's middle, or over a thing, within
/// its bound.
#[tokio::test]
async fn a_scroll_turns_the_wheel() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let more = node(3, "button", "Results", &[]);
    browser.serve(url, page("Results", vec![more]));
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let list = reference(&lines, "Results");

    let scroll = |reference, dx, dy| Act::Scroll { reference, dx, dy };
    act(&driver, on, scroll(None, 0, 300)).await.unwrap();
    let over = act(&driver, on, scroll(Some(list), -40, 0)).await.unwrap();
    assert_eq!(over.did.as_deref(), Some("button \"Results\""));
    let wheels = wheels(&browser);
    // The middle of the 640 by 400 viewport, then of the list's row.
    assert_eq!(
        wheels,
        [(320.0, 200.0, 0.0, 300.0), (50.0, 65.0, -40.0, 0.0)]
    );

    let max = Act::MAX_SCROLL;
    let far = act(&driver, on, scroll(None, 0, max + 1))
        .await
        .err()
        .unwrap();
    assert_eq!(far.to_string(), "A scroll goes 10000 pixels at most.");
    act(&driver, on, scroll(None, -max, max)).await.unwrap();
}

/// A hover moves the mouse onto a thing, with no button held, and the page
/// answers it.
#[tokio::test]
async fn a_hover_moves_the_mouse_onto_a_thing() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let menu = node(2, "button", "Menu", &[]);
    browser.serve(url, page("Shop", vec![menu.clone()]));
    let opened = vec![
        node(1, "RootWebArea", "Shop", &[2, 3]),
        menu,
        node(3, "link", "Orders", &[]),
    ];
    browser.on_hover(2, vec![Reaction::Change(Value::Array(opened))]);
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);

    let hover = Act::Hover {
        reference: reference(&lines, "Menu"),
    };
    let hovered = act(&driver, on, hover).await.unwrap();
    assert!(
        said(&hovered).contains("link \"Orders\""),
        "{}",
        said(&hovered)
    );
    assert_eq!(browser.inputs(), ["mouseMoved"]);
    let moved = &browser.sent("Input.dispatchMouseEvent")[0]["params"];
    assert_eq!((&moved["buttons"], &moved["y"]), (&json!(0), &json!(45.0)));
}

/// A drag presses on the thing, moves the mouse in steps with the button
/// held, and lets go on the other.
#[tokio::test]
async fn a_drag_presses_moves_and_lets_go() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let items = vec![
        node(2, "button", "Eggs", &[]),
        node(5, "button", "Milk", &[]),
    ];
    browser.serve(url, page("List", items));
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);

    let drag = Act::Drag {
        from: reference(&lines, "Eggs"),
        to: reference(&lines, "Milk"),
    };
    let dragged = act(&driver, on, drag).await.unwrap();
    assert_eq!(dragged.did.as_deref(), Some("button \"Eggs\""));
    let sent = browser.sent("Input.dispatchMouseEvent");
    let events = sent.iter().map(|event| {
        let params = &event["params"];
        let kind = params["type"].as_str().unwrap().to_owned();
        (
            kind,
            params["y"].as_f64().unwrap(),
            params["buttons"].as_u64(),
        )
    });
    let events = events.collect::<Vec<_>>();
    assert_eq!(events.len(), 13, "{events:?}");
    assert_eq!(events[0], ("mouseMoved".to_owned(), 45.0, Some(0)));
    assert_eq!(events[1], ("mousePressed".to_owned(), 45.0, Some(1)));
    let moves = &events[2..12];
    assert!(moves.iter().all(|(kind, _, buttons)| {
        kind == "mouseMoved" && *buttons == Some(1)
    }));
    assert_eq!(moves[4].1, 75.0);
    assert_eq!(events[12], ("mouseReleased".to_owned(), 105.0, Some(0)));
}

/// A drag onto a thing that shows only once the other is out of view is
/// refused, before any button is pressed.
#[tokio::test]
async fn a_drag_between_things_apart_is_refused() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let items = vec![
        node(2, "button", "Eggs", &[]),
        node(100, "button", "Milk", &[]),
    ];
    browser.serve(url, page("List", items));
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);

    let drag = Act::Drag {
        from: reference(&lines, "Eggs"),
        to: reference(&lines, "Milk"),
    };
    let error = act(&driver, on, drag).await.err().unwrap();
    assert!(error.to_string().contains("don't show at once"), "{error}");
    assert!(browser.inputs().is_empty(), "{:?}", browser.inputs());
}

/// A drag never starts on a field that hides what it holds, a password
/// field or one a secret went into, and is refused before the page gets
/// any input. One may end on such a field.
#[tokio::test]
async fn a_drag_never_starts_on_a_hidden_field() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let fields = vec![
        field(2, "textbox", "Password"),
        field(3, "textbox", "Key"),
        field(4, "textbox", "Note"),
    ];
    browser.serve(url, page("Form", fields));
    browser.set_password(2);
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let [password, key, note] =
        ["Password", "Key", "Note"].map(|name| reference(&lines, name));
    let typed = Act::Type {
        reference: key.clone(),
        text: guarded("k7q-Quokka-secret"),
        enter: false,
    };
    act(&driver, on, typed).await.unwrap();

    let inputs = browser.inputs();
    for from in [&password, &key] {
        let drag = Act::Drag {
            from: from.clone(),
            to: note.clone(),
        };
        let error = act(&driver, on, drag).await.err().unwrap();
        assert!(error.to_string().contains("no drag starts"), "{error}");
        assert_eq!(browser.inputs(), inputs);
    }
    let drag = Act::Drag {
        from: note,
        to: key,
    };
    act(&driver, on, drag).await.unwrap();
}

/// A check clicks only what isn't checked, and an uncheck only what is;
/// what can't be, or didn't take the click, is refused.
#[tokio::test]
async fn a_check_clicks_only_to_change_it() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let form = |agree: bool| {
        let nodes = vec![
            node(1, "RootWebArea", "Form", &[2, 3, 4, 5]),
            checkable(2, "checkbox", "I agree", agree),
            checkable(3, "radio", "Large", true),
            node(4, "button", "Send", &[]),
            checkable(5, "checkbox", "Stuck", false),
        ];
        Value::Array(nodes)
    };
    browser.serve(
        url,
        Site {
            title: "Form".to_owned(),
            nodes: form(false),
        },
    );
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let (agree, large) =
        (reference(&lines, "I agree"), reference(&lines, "Large"));
    let (send, stuck) = (reference(&lines, "Send"), reference(&lines, "Stuck"));
    let check = |reference: &String, checked| Act::Check {
        reference: reference.clone(),
        checked,
    };

    // Checked once, then left as it is.
    browser.on_click(2, vec![Reaction::Change(form(true))]);
    let checked = act(&driver, on, check(&agree, true)).await.unwrap();
    assert!(
        said(&checked).contains("\"I agree\" checked"),
        "{}",
        said(&checked)
    );
    let clicks = browser.inputs().len();
    act(&driver, on, check(&agree, true)).await.unwrap();
    assert_eq!(browser.inputs().len(), clicks);
    browser.on_click(2, vec![Reaction::Change(form(false))]);
    let unchecked = act(&driver, on, check(&agree, false)).await.unwrap();
    let unchecked = said(&unchecked);
    assert!(!unchecked.contains("\"I agree\" checked"), "{unchecked}");

    // A radio button checked already, but not unchecked; a button; and a
    // box that ignores its click.
    act(&driver, on, check(&large, true)).await.unwrap();
    let radio = act(&driver, on, check(&large, false)).await.err().unwrap();
    assert!(radio.to_string().starts_with("A radio button"), "{radio}");
    let button = act(&driver, on, check(&send, true)).await.err().unwrap();
    assert!(button.to_string().contains("isn't a checkbox"), "{button}");
    let ignored = act(&driver, on, check(&stuck, true)).await.err().unwrap();
    assert_eq!(
        ignored.to_string(),
        "It is still unchecked after the click."
    );
}

/// A new tab becomes the session's, blank or at an address, and the tab
/// before stays, as no session's.
#[tokio::test]
async fn a_new_tab_is_the_sessions() {
    let (browser, computer) = FakeBrowser::on_machine();
    let (first, second) = ("https://example.com/", "https://example.com/2");
    browser.serve(first, page("First", vec![]));
    browser.serve(second, page("Second", vec![]));
    let driver = test_driver();
    let on = &*computer;
    open(&driver, on, first).await.unwrap();

    let blank = open_tab(&driver, on, None).await.unwrap();
    let Shown::Page { loaded, new_tab } = blank.shown else {
        panic!("No page");
    };
    assert_eq!((loaded.url.as_str(), new_tab), ("about:blank", Some(2)));
    let tabs = listed(&driver, on, None).await;
    assert_eq!(tabs, [(1, None), (2, Some(InUse::Here))]);

    let opened = open_tab(&driver, on, Some(second)).await.unwrap();
    let Shown::Page { loaded, new_tab } = opened.shown else {
        panic!("No page");
    };
    assert_eq!((loaded.title.as_str(), new_tab), ("Second", Some(3)));
    let tabs = listed(&driver, on, None).await;
    assert_eq!(tabs, [(1, None), (2, None), (3, Some(InUse::Here))]);
}

/// A settle waits for a page still loading, until its bound.
#[tokio::test]
async fn a_settle_waits_for_the_load() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    browser.serve(url, page("Slow", vec![node(2, "StaticText", "Done", &[])]));
    let driver = test_driver();
    let on = &*computer;
    open(&driver, on, url).await.unwrap();

    // A page loaded already, however long the caller would wait.
    for ms in [5000, u64::MAX] {
        let (loaded, _) = settle(&driver, on, None, ms).await.unwrap();
        assert!(!loaded.loading);
    }

    // One still loading, past the bound, then within it.
    browser.set_arrival(Arrival::Loading);
    let (loaded, _) = settle(&driver, on, None, 200).await.unwrap();
    assert!(loaded.loading);
    let loading = async {
        time::sleep(Duration::from_millis(100)).await;
        browser.finish_loading();
    };
    let settling = settle(&driver, on, None, 5000);
    let (settled, ()) = tokio::join!(settling, loading);
    let (settled, _) = settled.unwrap();
    assert!(!settled.loading);
    assert_eq!(settled.text.view(View::Full), ["Done"]);

    // A session with no tab has none to wait for.
    let other = Session::new(b"other").ok();
    let error = settle(&driver, on, other, 0).await.err().unwrap();
    assert!(
        error.to_string().starts_with("This chat has no tab"),
        "{error}"
    );
}

/// Enter and Space press what holds the page's focus, which `pressed`
/// names without pressing; another key, or nothing focused, names nothing.
#[tokio::test]
async fn enter_and_space_name_the_focused_button() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let order = node(2, "button", "Place order", &[]);
    browser.serve(url, page("Shop", vec![order]));
    browser.mark_focus();
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let key = |name| Act::Press(Key::named(name).unwrap());
    assert_eq!(pressed(&driver, on, &key("Enter")).await.unwrap(), None);

    let click = Act::Click {
        reference: reference(&lines, "Place order"),
    };
    let order = Some(Pressed {
        role: "button".to_owned(),
        name: "Place order".to_owned(),
        frame_host: None,
    });
    assert_eq!(pressed(&driver, on, &click).await.unwrap(), order);
    act(&driver, on, click).await.unwrap();
    for name in ["Enter", "Space"] {
        assert_eq!(pressed(&driver, on, &key(name)).await.unwrap(), order);
    }
    assert_eq!(pressed(&driver, on, &key("Tab")).await.unwrap(), None);
    let keys = browser.sent("Input.dispatchKeyEvent");
    assert!(keys.is_empty(), "{keys:?}");
}

/// Enter in a field presses its form's default button, its first submit
/// button, which a type with Enter names, as Enter does once the field
/// holds the focus; a field of no form, or a type without Enter, names
/// nothing.
#[tokio::test]
async fn a_type_with_enter_names_its_forms_default_button() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let nodes = vec![
        node(1, "RootWebArea", "Shop", &[2, 6]),
        node(2, "form", "", &[3, 4, 5]),
        field(3, "textbox", "Card"),
        node(4, "button", "Show help", &[]),
        node(5, "button", "Place order", &[]),
        field(6, "textbox", "Note"),
    ];
    let site = Site {
        title: "Shop".to_owned(),
        nodes: Value::Array(nodes),
    };
    browser.serve(url, site);
    browser.element(4, "BUTTON", &["type", "button"]);
    browser.mark_focus();
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let typed = |name, enter| Act::Type {
        reference: reference(&lines, name),
        text: Typed::Text("4242".to_owned()),
        enter,
    };

    let order = Some(Pressed {
        role: "button".to_owned(),
        name: "Place order".to_owned(),
        frame_host: None,
    });
    let card = pressed(&driver, on, &typed("Card", true)).await.unwrap();
    assert_eq!(card, order);
    for typed in [typed("Note", true), typed("Card", false)] {
        assert_eq!(pressed(&driver, on, &typed).await.unwrap(), None);
    }

    act(&driver, on, typed("Card", false)).await.unwrap();
    let enter = Act::Press(Key::named("Enter").unwrap());
    assert_eq!(pressed(&driver, on, &enter).await.unwrap(), order);
}

/// A thing in a frame of another site names the frame's host, and one of
/// the tab's own page none.
#[tokio::test]
async fn a_frame_of_another_site_names_its_host() {
    let (browser, computer) = FakeBrowser::on_machine();
    let (url, frame_url) = ("https://example.com/", "https://pay.example.net/");
    let framed = vec![
        node(2, "button", "Stay", &[]),
        node(5, "Iframe", "Pay", &[]),
    ];
    browser.serve(url, page("Framed", framed));
    browser.serve(frame_url, page("Pay", vec![node(2, "button", "Buy", &[])]));
    browser.serve_remote(url, 5, frame_url);
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let host = async |name| {
        let click = Act::Click {
            reference: reference(&lines, name),
        };
        let pressed = pressed(&driver, on, &click).await.unwrap().unwrap();
        pressed.frame_host
    };

    assert_eq!(host("Buy").await.as_deref(), Some("pay.example.net"));
    assert_eq!(host("Stay").await, None);
}

/// Enter and Space name the button that holds the focus in a frame, whose
/// root holds it, while the page's root holds none and the page's own focus
/// is the frame's element: in a frame of another site with its host, in one
/// of the page's own site with none.
#[tokio::test]
async fn enter_and_space_name_a_frames_focused_button() {
    a_frames_focused_button_is_named(false).await;
}

/// The same, where the page's root says it holds the focus too, as a
/// browser may: the frame's element that holds it is passed over.
#[tokio::test]
async fn a_focused_frame_element_is_passed_over() {
    a_frames_focused_button_is_named(true).await;
}

/// Enter and Space name the button that holds the focus in a frame, as
/// [`enter_and_space_name_a_frames_focused_button`] has them, the page's
/// root saying it holds the focus if `root_focused`.
async fn a_frames_focused_button_is_named(root_focused: bool) {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let (menu_url, pay_url) =
        ("https://example.com/menu", "https://pay.example.net/");
    let focused = || json!([{ "name": "focused", "value": { "value": true } }]);
    // The page, whose own focus is its element of frame `owner`.
    let framed = |owner| {
        let frame = |id, name| {
            let mut frame = node(id, "Iframe", name, &[]);
            if id == owner {
                frame["properties"] = focused();
            }
            frame
        };
        let nodes = vec![
            node(2, "button", "Stay", &[]),
            frame(3, "Menu"),
            frame(5, "Pay"),
        ];
        let mut framed = page("Framed", nodes);
        if root_focused {
            framed.nodes[0]["properties"] = focused();
        }
        framed
    };
    browser.serve(url, framed(5));
    let menu = vec![
        node(10, "RootWebArea", "Menu", &[11]),
        node(11, "button", "Open menu", &[]),
    ];
    browser.serve_frame_from(url, 3, menu_url, Value::Array(menu));
    // The fake describes an element of a frame in the page's process only
    // as `element` has it.
    browser.element(11, "BUTTON", &[]);
    let pay = page("Pay", vec![node(7, "button", "Pay now", &[])]);
    browser.serve(pay_url, pay);
    browser.serve_remote(url, 5, pay_url);
    browser.mark_focus();
    let driver = test_driver();
    let on = &*computer;
    open(&driver, on, url).await.unwrap();
    let named = async |name| {
        let key = Act::Press(Key::named(name).unwrap());
        pressed(&driver, on, &key).await.unwrap()
    };
    let button = |name: &str, host: Option<&str>| {
        Some(Pressed {
            role: "button".to_owned(),
            name: name.to_owned(),
            frame_host: host.map(str::to_owned),
        })
    };

    browser.focus(7);
    let pay_now = button("Pay now", Some("pay.example.net"));
    for name in ["Enter", "Space"] {
        assert_eq!(named(name).await, pay_now);
    }

    browser.serve(url, framed(3));
    browser.focus(11);
    let open_menu = button("Open menu", None);
    for name in ["Enter", "Space"] {
        assert_eq!(named(name).await, open_menu);
    }
}

/// A check that compares what a click presses with what `pressed` named
/// refuses a button the page relabelled in between, with its sentence and
/// before the mouse goes; the same button, as it was, is clicked.
#[tokio::test]
async fn a_check_refuses_a_relabelled_button() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let shop = |name| page("Shop", vec![node(2, "button", name, &[])]);
    browser.serve(url, shop("Continue"));
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let click = || Act::Click {
        reference: reference(&lines, "Continue"),
    };
    let named = pressed(&driver, on, &click()).await.unwrap();
    let changed = "The page changed what this presses.";
    let compare = |now: Option<&Pressed>| match now == named.as_ref() {
        true => Ok(()),
        false => Err(changed.to_owned()),
    };

    browser.serve(url, shop("Place order and pay"));
    let refused = checked(&driver, on, click(), &compare).await;
    assert!(matches!(refused, Err(DriverError::Failed(why)) if why == changed));
    assert!(browser.inputs().is_empty(), "{:?}", browser.inputs());

    browser.serve(url, shop("Continue"));
    checked(&driver, on, click(), &compare).await.unwrap();
    assert!(browser.inputs().contains(&"mousePressed".to_owned()));
}

/// A check sees what a key presses, and what the Enter after a text does,
/// before the key goes, and its refusal keeps the key from going.
#[tokio::test]
async fn a_check_comes_before_the_key() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let nodes = vec![
        node(1, "RootWebArea", "Shop", &[2]),
        node(2, "form", "", &[3, 4]),
        field(3, "textbox", "Card"),
        node(4, "button", "Place order", &[]),
    ];
    let site = Site {
        title: "Shop".to_owned(),
        nodes: Value::Array(nodes),
    };
    browser.serve(url, site);
    browser.mark_focus();
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let seen = Mutex::new(Vec::new());
    let refuse = |pressed: Option<&Pressed>| {
        seen.lock().unwrap().push(pressed.map(|p| p.name.clone()));
        Err("No.".to_owned())
    };
    let enters = || {
        let keys = browser.sent("Input.dispatchKeyEvent");
        let enters = keys.iter().filter(|key| key["params"]["key"] == "Enter");
        enters.count()
    };

    let typed = Act::Type {
        reference: reference(&lines, "Card"),
        text: Typed::Text("4242".to_owned()),
        enter: true,
    };
    let refused = checked(&driver, on, typed, &refuse).await;
    assert!(matches!(refused, Err(DriverError::Failed(why)) if why == "No."));
    let enter = Act::Press(Key::named("Enter").unwrap());
    let refused = checked(&driver, on, enter, &refuse).await;
    assert!(matches!(refused, Err(DriverError::Failed(why)) if why == "No."));
    let order = Some("Place order".to_owned());
    assert_eq!(*seen.lock().unwrap(), [order.clone(), order]);
    assert_eq!(enters(), 0);
}

/// An upload into a file field sets its files with no click, unchecked;
/// one into anything else is a click, which meets the check first.
#[tokio::test]
async fn an_upload_clicks_only_what_isnt_a_file_field() {
    let (browser, computer) = FakeBrowser::on_machine();
    let url = "https://example.com/";
    let nodes = vec![
        node(2, "button", "Add a photo", &[]),
        node(3, "button", "Photo", &[]),
    ];
    browser.serve(url, page("Shop", nodes));
    browser.element(3, "INPUT", &["type", "file"]);
    browser.on_click(2, vec![Reaction::Chooser]);
    let driver = test_driver();
    let on = &*computer;
    let lines = open(&driver, on, url).await.unwrap().text.view(View::Full);
    let upload = |name| Act::Upload {
        reference: reference(&lines, name),
        path: "~/photo.png".to_owned(),
    };
    let seen = Mutex::new(Vec::new());
    let refuse = |pressed: Option<&Pressed>| {
        seen.lock().unwrap().push(pressed.map(|p| p.name.clone()));
        Err("No.".to_owned())
    };
    let photo = [["/home/agent/photo.png"]];

    checked(&driver, on, upload("Photo"), &refuse)
        .await
        .unwrap();
    assert_eq!(browser.files(), photo);
    assert!(browser.inputs().is_empty(), "{:?}", browser.inputs());
    assert!(seen.lock().unwrap().is_empty());

    let refused = checked(&driver, on, upload("Add a photo"), &refuse).await;
    assert!(matches!(refused, Err(DriverError::Failed(why)) if why == "No."));
    assert_eq!(*seen.lock().unwrap(), [Some("Add a photo".to_owned())]);
    assert!(browser.inputs().is_empty(), "{:?}", browser.inputs());
    assert_eq!(browser.files(), photo);

    act(&driver, on, upload("Add a photo")).await.unwrap();
    assert!(browser.inputs().contains(&"mousePressed".to_owned()));
    assert_eq!(browser.files().len(), 2);
}

/// A page titled `title`, of `nodes` under its root.
fn page(title: &str, nodes: Vec<Value>) -> Site {
    let ids = nodes.iter().map(|node| node["backendDOMNodeId"].as_u64());
    let ids = ids.map(|id| id.unwrap() as usize).collect::<Vec<_>>();
    let root = node(1, "RootWebArea", title, &ids);
    Site {
        title: title.to_owned(),
        nodes: Value::Array([root].into_iter().chain(nodes).collect()),
    }
}

/// A checkbox or radio button, checked or not.
fn checkable(id: usize, role: &str, name: &str, checked: bool) -> Value {
    let mut node = node(id, role, name, &[]);
    let value = json!({ "type": "tristate", "value": checked.to_string() });
    node["properties"] = json!([{ "name": "checked", "value": value }]);
    node
}

/// Does `act` in session `None`'s tab.
async fn act(
    driver: &Driver,
    computer: &dyn Machine,
    act: Act,
) -> Result<Outcome, DriverError> {
    driver.act(computer, None, act, &mut |_| ()).await
}

/// What `act` would press in session `None`'s tab.
async fn pressed(
    driver: &Driver,
    computer: &dyn Machine,
    act: &Act,
) -> Result<Option<Pressed>, DriverError> {
    driver.pressed(computer, None, act, &mut |_| ()).await
}

/// Does `act` in session `None`'s tab, pressing only what `check` lets it.
async fn checked(
    driver: &Driver,
    computer: &dyn Machine,
    act: Act,
    check: &Check<'_>,
) -> Result<Outcome, DriverError> {
    driver
        .act_checked(computer, None, act, check, &mut |_| ())
        .await
}

/// Opens a new tab in session `None`, at `url` if one is given.
async fn open_tab(
    driver: &Driver,
    computer: &dyn Machine,
    url: Option<&str>,
) -> Result<Outcome, DriverError> {
    let url = url.map(|url| Url::parse(url).unwrap());
    let say = &mut |_: &str| ();
    driver.open_tab(computer, None, url.as_ref(), say).await
}

/// Waits for the page in `session`'s tab to settle, for `ms` at most.
async fn settle(
    driver: &Driver,
    computer: &dyn Machine,
    session: Option<Session>,
    ms: u64,
) -> Result<(Loaded, Happened), DriverError> {
    let until = Duration::from_millis(ms);
    driver.settle(computer, session, until, &mut |_| ()).await
}

/// The address of the page an act went to.
fn page_url(outcome: &Outcome) -> &str {
    match &outcome.shown {
        Shown::Page { loaded, .. } => &loaded.url,
        _ => panic!("The same page"),
    }
}

/// Each turn of the wheel: where, and by how much.
fn wheels(browser: &FakeBrowser) -> Vec<(f64, f64, f64, f64)> {
    let sent = browser.sent("Input.dispatchMouseEvent");
    let wheels = sent.iter().map(|event| &event["params"]);
    let wheels = wheels.filter(|params| params["type"] == "mouseWheel");
    let number = |value: &Value| value.as_f64().unwrap_or_default();
    let wheels = wheels.map(|params| {
        let (x, y) = (number(&params["x"]), number(&params["y"]));
        (x, y, number(&params["deltaX"]), number(&params["deltaY"]))
    });
    wheels.collect()
}
