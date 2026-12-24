//! `show_products`, `show_places` and `show_order` over a fake curl on a
//! [`MemoryComputer`] and the fake backend.

use image::{ImageFormat, ImageReader};
use lexe_bot_agent::{
    computer::ComputerError,
    test_utils::{MemoryComputer, RecordingSink},
};
use lexe_bot_core::{
    ids::WriterId,
    log::{BlobRef, Part},
    session::ComputerState,
};
use lexe_byte_array::ByteArray;

use super::*;
use crate::pictures::test::{Answer, World, file, picture};

/// A call's input of products named "Product 1" and on, each with the
/// picture `pictures` gives it, if any.
fn input(pictures: &[Option<&str>]) -> Value {
    let products = pictures.iter().zip(1..).map(|(picture, n)| {
        json!({
            "name": format!("Product {n}"),
            "link": format!("https://shop.example/{n}"),
            "price": "$12.00",
            "picture": picture,
        })
    });
    json!({ "products": products.collect::<Vec<_>>() })
}

/// The call result as a client reads it.
fn output(said: &str, blobs: &[BlobRef]) -> Vec<Part> {
    let text = Part::Text {
        text: said.to_owned(),
    };
    let blobs = blobs.iter().cloned().map(|blob| Part::Blob { blob });
    [text].into_iter().chain(blobs).collect()
}

/// Whether the client sees a picture for each product.
fn pictured(input: &Value, said: &str, blobs: &[BlobRef]) -> Vec<bool> {
    let products = Products::from_value(input.clone()).unwrap();
    let output = output(said, blobs);
    let paired = products.pair(&output).expect("Pairs");
    paired.iter().map(|(_, blob)| blob.is_some()).collect()
}

/// A computer whose curl answers every address with a PNG.
fn pictures_computer() -> MemoryComputer {
    let png = file(&picture(40, 30, false, [9, 99, 9, 255]), ImageFormat::Png);
    Answer::computer(move |_| Answer::ok("image/png", png.clone()))
}

/// Each product's picture is kept as a blob, in order, which a device opens
/// to the picture made anew, and which a client pairs with its product.
#[tokio::test]
async fn every_products_picture_is_stored() {
    let world = World::new().await;
    let computer = pictures_computer();
    let tool = ShowProducts::new(world.keeper.clone());
    let input = input(&[
        Some("https://cdn.example/1.png"),
        None,
        Some("https://cdn.example/3.png"),
    ]);

    let (result, blobs) =
        World::run(&tool, &computer, input.clone(), false).await;
    let said = result.unwrap();
    assert_eq!(said, r#"{"shown":[1,3]}"#);
    assert_eq!(blobs.len(), 2);
    assert_eq!(blobs[0].name.as_deref(), Some("picture-1.jpg"));
    assert_eq!(blobs[1].name.as_deref(), Some("picture-3.jpg"));
    let opened = world.open(&blobs[0]);
    let format = ImageReader::new(std::io::Cursor::new(opened))
        .with_guessed_format()
        .unwrap()
        .format();
    assert_eq!(format, Some(ImageFormat::Jpeg));
    assert_eq!(pictured(&input, &said, &blobs), [true, false, true]);
    assert_eq!(computer.execs().len(), 2);
}

/// A product whose picture fails shows without one, and the result says
/// why; a call whose pictures all fail still shows its products.
#[tokio::test]
async fn a_product_whose_picture_fails_shows_without_it() {
    let world = World::new().await;
    let png = file(&picture(8, 8, false, [1, 2, 3, 255]), ImageFormat::Png);
    let computer = Answer::computer(move |url| match url.ends_with("2.png") {
        true => Answer::ok("image/png", png.clone()),
        false => Answer::code(404),
    });
    let tool = ShowProducts::new(world.keeper.clone());

    let one_fails = input(&[
        Some("https://cdn.example/1.png"),
        Some("https://cdn.example/2.png"),
    ]);
    let (result, blobs) =
        World::run(&tool, &computer, one_fails.clone(), false).await;
    let said = result.unwrap();
    let shown = serde_json::from_str::<Shown>(&said).unwrap();
    assert_eq!(shown.shown, [2]);
    assert_eq!(shown.not_shown[0].picture, 1);
    assert!(shown.not_shown[0].why.contains("404"), "{said}");
    assert_eq!(pictured(&one_fails, &said, &blobs), [false, true]);

    let all_fail = input(&[Some("https://cdn.example/1.png")]);
    let (result, blobs) =
        World::run(&tool, &computer, all_fail.clone(), false).await;
    let said = result.unwrap();
    assert!(blobs.is_empty());
    assert!(said.starts_with(r#"{"shown":[],"not_shown":"#), "{said}");
    assert_eq!(pictured(&all_fail, &said, &blobs), [false]);
}

/// Products without pictures fetch nothing, so they show even while the
/// computer is away.
#[tokio::test]
async fn products_without_pictures_need_no_computer() {
    let world = World::new().await;
    let computer = MemoryComputer::new(ComputerState::Absent);
    let tool = ShowProducts::new(world.keeper.clone());
    let input = input(&[None, None]);

    let (result, blobs) =
        World::run(&tool, &computer, input.clone(), false).await;
    let said = result.unwrap();
    assert_eq!(said, r#"{"shown":[]}"#);
    assert!(blobs.is_empty() && computer.execs().is_empty());
    assert_eq!(pictured(&input, &said, &blobs), [false, false]);
    assert_eq!(world.fake.blob_puts(), 0);
}

/// Products show without their pictures on a computer that is unavailable
/// when the call asks for it, and the result says why, as `show_pictures`
/// would.
#[tokio::test]
async fn products_show_while_the_computer_is_away() {
    let computer = MemoryComputer::new(ComputerState::Absent);
    shows_without_pictures(&computer).await;
}

/// Products show without their pictures on a computer that goes away as
/// they are fetched.
#[tokio::test]
async fn products_show_when_the_computer_goes_away() {
    let computer = pictures_computer();
    computer.refuse_execs(Some(ComputerError::Unavailable));
    shows_without_pictures(&computer).await;
}

/// Shows two products with pictures and one without on `computer`, which
/// is unavailable: the call succeeds, with every picture not shown, and
/// nothing is kept.
async fn shows_without_pictures(computer: &MemoryComputer) {
    let world = World::new().await;
    let tool = ShowProducts::new(world.keeper.clone());
    let input = input(&[
        Some("https://cdn.example/1.png"),
        None,
        Some("https://cdn.example/3.png"),
    ]);

    let (result, blobs) =
        World::run(&tool, computer, input.clone(), false).await;
    let said = result.unwrap();
    let why = "The card shows without it: the computer is unavailable";
    let expected = json!({ "shown": [], "not_shown": [
        { "picture": 1, "why": why },
        { "picture": 3, "why": why },
    ] });
    assert_eq!(serde_json::from_str::<Value>(&said).unwrap(), expected);
    assert!(blobs.is_empty());
    assert_eq!(pictured(&input, &said, &blobs), [false, false, false]);
    assert_eq!(world.fake.blob_puts(), 0);
}

fn places_input(pictures: &[Option<&str>]) -> Value {
    let places = pictures.iter().zip(1..).map(|(picture, n)| {
        json!({
            "name": format!("Place {n}"),
            "address": format!("{n} Quay Street"),
            "rating": { "score": 4.5, "by": "Rate It" },
            "picture": picture,
        })
    });
    json!({ "places": places.collect::<Vec<_>>() })
}

/// Missing pictures leave the other cards' positions intact.
#[tokio::test]
async fn places_pair_with_their_pictures() {
    let world = World::new().await;
    let tool = ShowPlaces {
        keeper: world.keeper.clone(),
    };
    let input = places_input(&[
        Some("https://cdn.example/1.png"),
        None,
        Some("https://cdn.example/3.png"),
    ]);
    let places = Places::from_value(input.clone()).unwrap();
    let pictured = |said: &str, blobs: &[BlobRef]| {
        let output = output(said, blobs);
        let paired = places.pair(&output).expect("Pairs");
        paired.iter().map(|(_, b)| b.is_some()).collect::<Vec<_>>()
    };

    let computer = pictures_computer();
    let (result, blobs) =
        World::run(&tool, &computer, input.clone(), false).await;
    let said = result.unwrap();
    assert_eq!(said, r#"{"shown":[1,3]}"#);
    assert_eq!(blobs.len(), 2);
    assert_eq!(pictured(&said, &blobs), [true, false, true]);

    let away = MemoryComputer::new(ComputerState::Absent);
    let (result, blobs) = World::run(&tool, &away, input, false).await;
    let said = result.unwrap();
    assert!(said.contains("The card shows without it: the computer"));
    assert_eq!(pictured(&said, &blobs), [false, false, false]);
}

/// Runs `tool` with `input` in chat `chat`, after the user's message `n`:
/// its result, or why it failed.
async fn run_in(
    tool: &dyn Tool,
    chat: u8,
    n: u64,
    input: Value,
) -> Result<String, String> {
    let computer = MemoryComputer::new(ComputerState::Ready);
    let mut sink = RecordingSink::default();
    let item = NodeId::from_array([1; 16]);
    let message = RecordRef {
        writer: WriterId::from_array([2; 16]),
        n,
    };
    let mut cx = ToolContext::new(&computer, &mut sink, item)
        .with_chat(Some(NodeId::from_array([chat; 16])))
        .with_message(Some(message));
    match tool.run(input, &mut cx).await {
        Ok(said) => Ok(said),
        Err(ToolError::Failed(why)) => Err(why),
        Err(error) => panic!("{error}"),
    }
}

/// A product shows once for each of the user's messages: a call that shows
/// one already on a card since the message shows nothing and names it, and
/// one of other products shows. After the next message, or in another
/// chat, the same products show again.
#[tokio::test]
async fn a_product_shows_once_a_message() {
    let world = World::new().await;
    let tool = ShowProducts::new(world.keeper.clone());
    let first = input(&[None, None]);
    run_in(&tool, 1, 1, first.clone()).await.unwrap();

    let why = run_in(&tool, 1, 1, input(&[None, None, None]))
        .await
        .unwrap_err();
    let start = "Not shown: a card already shows \"Product 1\", \"Product \
                 2\" since the user's latest message, and they see it.";
    assert!(why.starts_with(start), "{why}");

    let third = json!({ "products": [
        { "name": "Product 3", "link": "https://shop.example/3" },
    ] });
    run_in(&tool, 1, 1, third.clone()).await.unwrap();
    run_in(&tool, 1, 1, third).await.unwrap_err();

    run_in(&tool, 2, 1, first.clone()).await.unwrap();
    run_in(&tool, 1, 2, first.clone()).await.unwrap();
    run_in(&tool, 1, 2, first).await.unwrap_err();
}

/// In a routine's run, which nobody attends, both tools show their cards as
/// in a chat.
#[tokio::test]
async fn both_work_in_a_routines_run() {
    let world = World::new().await;
    let computer = pictures_computer();
    let products = ShowProducts::new(world.keeper.clone());
    let input = input(&[Some("https://cdn.example/1.png")]);
    let (result, blobs) = World::run(&products, &computer, input, true).await;
    assert_eq!(result.unwrap(), r#"{"shown":[1]}"#);
    assert_eq!(blobs.len(), 1);

    let order = json!({ "shop": "Mug Shop", "stage": "shipped" });
    let (result, blobs) = World::run(&ShowOrder, &computer, order, true).await;
    assert_eq!(result.unwrap(), ShowOrder::SHOWN);
    assert!(blobs.is_empty());
}

/// Orders need no fetch. Reject invalid cards before fetching pictures.
#[tokio::test]
async fn a_bad_input_fails_before_anything_runs() {
    let world = World::new().await;
    let computer = pictures_computer();
    let order = json!({
        "shop": "Mug Shop",
        "stage": "out_for_delivery",
        "items": ["Blue mug"],
        "tracking": "1Z999",
        "link": "https://shop.example/orders/1",
    });
    let (result, _) = World::run(&ShowOrder, &computer, order, false).await;
    assert_eq!(result.unwrap(), ShowOrder::SHOWN);

    let returned = json!({ "shop": "Mug Shop", "stage": "returned" });
    let (result, _) = World::run(&ShowOrder, &computer, returned, false).await;
    let Err(ToolError::Failed(why)) = result else {
        panic!("{result:?}");
    };
    let stages = "Give `stage` as one of \"ordered\", \"shipped\", \
                  \"out_for_delivery\", \"delivered\", \"delayed\", \
                  \"cancelled\".";
    assert_eq!(why, stages);

    let tool = ShowProducts::new(world.keeper.clone());
    let mut bad = input(&[Some("https://cdn.example/1.png")]);
    bad["products"][0]["link"] = json!("javascript:alert(1)");
    let (result, blobs) = World::run(&tool, &computer, bad, false).await;
    let Err(ToolError::Failed(why)) = result else {
        panic!("{result:?}");
    };
    assert!(why.starts_with("Product 1's link isn't"), "{why}");
    assert!(blobs.is_empty() && computer.execs().is_empty());

    let tool = ShowPlaces {
        keeper: world.keeper.clone(),
    };
    let mut unrated = places_input(&[Some("https://cdn.example/1.png")]);
    unrated["places"][0]["rating"]["by"] = json!(" ");
    let (result, blobs) = World::run(&tool, &computer, unrated, false).await;
    let Err(ToolError::Failed(why)) = result else {
        panic!("{result:?}");
    };
    assert!(
        why.starts_with("Place 1's rating doesn't say whose"),
        "{why}"
    );
    assert!(blobs.is_empty() && computer.execs().is_empty());
}

/// Check the tools and the instructions the model receives.
#[tokio::test]
async fn the_tools_are_declared() {
    let world = World::new().await;
    let [products, places, order] = tools(world.keeper.clone());
    assert_eq!(products.name(), "show_products");
    assert_eq!(places.name(), "show_places");
    assert_eq!(order.name(), "show_order");
    let any = json!({ "shop": "Mug Shop", "stage": "shipped" });
    for mode in [Mode::Ask, Mode::Auto, Mode::Unknown] {
        assert_eq!(products.gate(mode, &input(&[None])), None);
        assert_eq!(places.gate(mode, &places_input(&[None])), None);
        assert_eq!(order.gate(mode, &any), None);
    }
    assert!(products.runs_programs() && places.runs_programs());
    assert!(!order.runs_programs());
    for tool in [&products, &places, &order] {
        let name = tool.name();
        assert!(!tool.ends_turn(), "{name}");
    }

    let guidelines = products.guidelines().join("\n");
    for words in [
        "from a page or a mail read in this chat, never from memory",
        "a value none showed is left out",
        "your reply doesn't repeat it",
        "say which you would take and why",
        "Show a set of products once, in one show_products call",
        "never list the same products again as text or a table",
        "to ask, use ask_user",
    ] {
        assert!(guidelines.contains(words), "{words}");
    }
    assert!(products.description().contains("you don't see"));
    assert!(order.description().contains("for news of it, call again"));

    let guidelines = places.guidelines().join("\n");
    for words in [
        "including local options without a booking",
        "standalone reply. Then call show_places",
        "even without ratings or pictures",
        "Read a public page for each place",
        "Use search snippets only to find pages to read",
        "Prefer the venue's own page or an official schedule",
        "Verify hours and exceptions for the exact venue \
         on the requested date",
        "Apply a schedule only to venues it lists",
        "Use only facts from pages read in this chat",
        "Give a rating and name its source only if a page you read \
         supports both for that place",
        "Use a relevant photo of the place or omit the picture",
    ] {
        assert!(guidelines.contains(words), "{words}");
    }
    assert!(places.description().contains("An address adds a map link"));
}
