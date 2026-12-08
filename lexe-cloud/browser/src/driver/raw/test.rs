use serde_json::json;

use super::*;
use crate::{
    driver::test::{Captured, open, serve, test_driver},
    fake::FakeBrowser,
};

const URL: &str = "https://example.com/";

/// A picture is the browser's, of what shows or of the whole page to the
/// tallest and the widest; a page of no size has none.
#[tokio::test]
async fn a_screenshot_is_the_browsers() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, URL, "Example");
    let driver = test_driver();
    let on = &*computer;
    let say = &mut |_: &str| ();
    let error = driver.screenshot(on, None, false, say).await.err().unwrap();
    assert_eq!(error.to_string(), Driver::NO_TAB);
    open(&driver, on, URL).await.unwrap();

    let shown = driver.screenshot(on, None, false, say).await.unwrap();
    assert_eq!(shown, FakeBrowser::SCREENSHOT);
    let whole = driver.screenshot(on, None, true, say).await.unwrap();
    assert_eq!(whole, FakeBrowser::SCREENSHOT);
    let sent = browser.sent("Page.captureScreenshot");
    let [shown, whole] = [&sent[0]["params"], &sent[1]["params"]];
    assert_eq!(shown["format"], "png");
    assert_eq!(shown["captureBeyondViewport"], false);
    assert_eq!(shown.get("clip"), None);
    assert_eq!(whole["captureBeyondViewport"], true);
    let clip = json!({
        "x": 0.0, "y": 0.0, "width": 640.0, "height": 16_384.0, "scale": 1.0,
    });
    assert_eq!(whole["clip"], clip);

    // A page wider than any picture, as a page's styles may make it.
    browser.set_content(1e9, 300.0);
    driver.screenshot(on, None, true, say).await.unwrap();
    let sent = browser.sent("Page.captureScreenshot");
    let clip = json!({
        "x": 0.0, "y": 0.0, "width": 4_096.0, "height": 300.0, "scale": 1.0,
    });
    assert_eq!(sent[2]["params"]["clip"], clip);
    for (width, height) in [(0.0, 300.0), (640.0, -1.0)] {
        browser.set_content(width, height);
        let error = driver.screenshot(on, None, true, say).await.err();
        let error = error.unwrap().to_string();
        assert_eq!(error, "The page has no size to take a picture of.");
    }
    assert_eq!(browser.sent("Page.captureScreenshot").len(), 3);
}

/// A script gives its result as JSON, or what it threw, within its bounds.
#[tokio::test]
async fn a_script_gives_its_result_or_what_it_threw() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, URL, "Example");
    let driver = test_driver();
    let on = &*computer;
    open(&driver, on, URL).await.unwrap();
    let eval = async |script: &str| {
        let say = &mut |_: &str| ();
        driver.eval(on, None, script.to_owned(), say).await
    };

    assert_eq!(eval("void 0").await.unwrap(), Value::Null);
    let sent = browser.sent("Runtime.evaluate");
    let params = json!({
        "expression": "void 0",
        "returnByValue": true,
        "awaitPromise": true,
        "userGesture": false,
        "timeout": 25_000.0,
    });
    assert_eq!(sent[0]["params"], params);
    let title = json!({ "type": "string", "value": "Example" });
    browser.on_eval(json!({ "result": title }));
    assert_eq!(eval("document.title").await.unwrap(), json!("Example"));
    let nan = json!({ "type": "number", "unserializableValue": "NaN" });
    browser.on_eval(json!({ "result": nan }));
    assert_eq!(eval("0 / 0").await.unwrap(), json!("NaN"));

    // What it threw, cut.
    let thrown = |description: &str| {
        json!({
            "result": { "type": "object" },
            "exceptionDetails": {
                "text": "Uncaught",
                "exception": { "type": "object", "description": description },
            },
        })
    };
    browser.on_eval(thrown("Error: boom"));
    let error = eval("boom()").await.err().unwrap().to_string();
    assert_eq!(error, "The script threw: Error: boom");
    browser.on_eval(thrown(&"x".repeat(5_000)));
    let error = eval("boom()").await.err().unwrap().to_string();
    let cut = format!("The script threw: {}…", "x".repeat(2_000));
    assert_eq!(error, cut);

    // A script too long is refused before it goes.
    let long = "1;".repeat(Driver::MAX_SCRIPT / 2 + 1);
    let error = eval(&long).await.err().unwrap().to_string();
    assert_eq!(error, "A script is 65536 bytes at most.");
    assert_eq!(browser.sent("Runtime.evaluate").len(), 5);
}

/// A selector matches a node of the page or doesn't, and one the browser
/// can't read, or too long, is refused.
#[tokio::test]
async fn a_selector_matches_or_is_refused() {
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, URL, "Example");
    let driver = test_driver();
    let on = &*computer;
    open(&driver, on, URL).await.unwrap();
    let selects = async |selector: &str| {
        let say = &mut |_: &str| ();
        driver.selects(on, None, selector, say).await
    };

    assert!(!selects("#done").await.unwrap());
    browser.select("#done");
    assert!(selects("#done").await.unwrap());
    let error = selects("a[[").await.err().unwrap().to_string();
    assert_eq!(error, "The browser can't read that selector.");
    let long = "a".repeat(Driver::MAX_SELECTOR + 1);
    let error = selects(&long).await.err().unwrap().to_string();
    assert_eq!(error, "A selector is 1024 bytes at most.");
    assert_eq!(browser.sent("DOM.querySelector").len(), 3);
}

/// No line a subscriber of every level and target writes carries a picture,
/// a script, what it gave or threw, or a selector.
#[tokio::test]
async fn no_log_line_carries_what_a_raw_step_reads() {
    let (captured, _logging) = Captured::start();
    let (script, given, thrown) = ("script-k7q", "given-k7q", "thrown-k7q");
    let selector = "#selector-k7q";
    let (browser, computer) = FakeBrowser::on_machine();
    serve(&browser, URL, "Example");
    let driver = test_driver();
    let on = &*computer;
    let say = &mut |_: &str| ();
    open(&driver, on, URL).await.unwrap();

    driver.screenshot(on, None, true, say).await.unwrap();
    let value = json!({ "type": "string", "value": given });
    browser.on_eval(json!({ "result": value }));
    driver.eval(on, None, script.to_owned(), say).await.unwrap();
    let exception = json!({ "type": "object", "description": thrown });
    let details = json!({ "text": "Uncaught", "exception": exception });
    browser.on_eval(json!({ "result": {}, "exceptionDetails": details }));
    let error = driver.eval(on, None, script.to_owned(), say).await;
    assert!(error.err().unwrap().to_string().contains(thrown));
    browser.select(selector);
    assert!(driver.selects(on, None, selector, say).await.unwrap());

    tracing::trace!("The capture works");
    let logged = captured.lines();
    let works = logged.iter().any(|line| line.contains("The capture works"));
    assert!(works, "{logged:?}");
    let marks = [FakeBrowser::SCREENSHOT, script, given, thrown, selector];
    for mark in marks {
        let leaked = logged.iter().find(|line| line.contains(mark));
        assert!(leaked.is_none(), "{mark}: {leaked:?}");
    }
}
