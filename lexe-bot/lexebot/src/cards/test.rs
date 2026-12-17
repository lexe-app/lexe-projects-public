//! `show_products` and `show_order` over a fake curl on a
//! [`MemoryComputer`] and the fake backend.

use image::{ImageFormat, ImageReader};
use lexe_bot_agent::{computer::ComputerError, test_utils::MemoryComputer};
use lexe_bot_core::{
    log::{BlobRef, Part},
    session::ComputerState,
};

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

/// The products of `input` paired with the blobs of a call's result, as a
/// client pairs them: whether each has a picture.
fn pictured(input: &Value, said: &str, blobs: &[BlobRef]) -> Vec<bool> {
    let products = Products::from_value(input.clone()).unwrap();
    let text = Part::Text {
        text: said.to_owned(),
    };
    let blobs = blobs.iter().map(|blob| Part::Blob { blob: blob.clone() });
    let output = [text].into_iter().chain(blobs).collect::<Vec<_>>();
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
    let tool = ShowProducts {
        keeper: world.keeper.clone(),
    };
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
    let tool = ShowProducts {
        keeper: world.keeper.clone(),
    };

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
    let tool = ShowProducts {
        keeper: world.keeper.clone(),
    };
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
    let tool = ShowProducts {
        keeper: world.keeper.clone(),
    };
    let input = input(&[
        Some("https://cdn.example/1.png"),
        None,
        Some("https://cdn.example/3.png"),
    ]);

    let (result, blobs) =
        World::run(&tool, computer, input.clone(), false).await;
    let said = result.unwrap();
    let why = "the computer is unavailable";
    let expected = json!({ "shown": [], "not_shown": [
        { "picture": 1, "why": why },
        { "picture": 3, "why": why },
    ] });
    assert_eq!(serde_json::from_str::<Value>(&said).unwrap(), expected);
    assert!(blobs.is_empty());
    assert_eq!(pictured(&input, &said, &blobs), [false, false, false]);
    assert_eq!(world.fake.blob_puts(), 0);
}

/// In a routine's run, which nobody attends, both tools show their cards as
/// in a chat.
#[tokio::test]
async fn both_work_in_a_routines_run() {
    let world = World::new().await;
    let computer = pictures_computer();
    let products = ShowProducts {
        keeper: world.keeper.clone(),
    };
    let input = input(&[Some("https://cdn.example/1.png")]);
    let (result, blobs) = World::run(&products, &computer, input, true).await;
    assert_eq!(result.unwrap(), r#"{"shown":[1]}"#);
    assert_eq!(blobs.len(), 1);

    let order = json!({ "shop": "Mug Shop", "stage": "shipped" });
    let (result, blobs) = World::run(&ShowOrder, &computer, order, true).await;
    assert_eq!(result.unwrap(), ShowOrder::SHOWN);
    assert!(blobs.is_empty());
}

/// An order is shown as its input says, with nothing fetched; an input the
/// tool wouldn't take fails, saying why; and a bad product's input fails
/// before anything is fetched.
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
    assert!(why.contains("unknown variant `returned`"), "{why}");

    let tool = ShowProducts {
        keeper: world.keeper.clone(),
    };
    let mut bad = input(&[Some("https://cdn.example/1.png")]);
    bad["products"][0]["link"] = json!("javascript:alert(1)");
    let (result, blobs) = World::run(&tool, &computer, bad, false).await;
    let Err(ToolError::Failed(why)) = result else {
        panic!("{result:?}");
    };
    assert!(why.starts_with("Product 1's link isn't"), "{why}");
    assert!(blobs.is_empty() && computer.execs().is_empty());
}

/// The tools are declared: neither waits for approval in any mode or ends
/// the turn, only `show_products` runs a program, and the model is told
/// where a card's values come from, not to repeat them, to say which
/// product it would take, to show a set of products once, and that the user
/// can't answer on a card.
#[tokio::test]
async fn the_tools_are_declared() {
    let world = World::new().await;
    let [products, order] = tools(world.keeper.clone());
    assert_eq!(products.name(), "show_products");
    assert_eq!(order.name(), "show_order");
    let any = json!({ "shop": "Mug Shop", "stage": "shipped" });
    for mode in [Mode::Ask, Mode::Auto, Mode::Unknown] {
        assert_eq!(products.gate(mode, &input(&[None])), None);
        assert_eq!(order.gate(mode, &any), None);
    }
    assert!(products.runs_programs() && !order.runs_programs());
    assert!(!products.ends_turn() && !order.ends_turn());

    let guidelines = products.guidelines().join("\n");
    for words in [
        "from a page or a mail read in this chat, never from memory",
        "a value none showed is left out",
        "your reply doesn't repeat it",
        "say which you would take and why",
        "Show a set of products once, in one show_products call",
        "to ask, use ask_user",
    ] {
        assert!(guidelines.contains(words), "{words}");
    }
    assert!(products.description().contains("you don't see"));
    assert!(order.description().contains("for news of it, call again"));
}
