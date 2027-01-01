//! The cards of an incognito chat: each shows with its pictures, which cross
//! its session and are kept nowhere else.

use std::net::SocketAddr;

use axum::{Router, http::header};
use image::ImageFormat;
use tokio::net::TcpListener;

use super::{
    tools::{result, start},
    *,
};
use crate::{
    pictures::test::{Answer, file, picture},
    test_utils::{Lines, search::FakeSearch},
};

/// Reads `device`'s events until `text` streams, adding nodes to `path`, and
/// gives the pictures, each of which comes before the node that names it.
async fn pictures_until(
    device: &mut RelayClient,
    text: &str,
    path: &mut Vec<Node>,
) -> Vec<Vec<u8>> {
    let (mut shown, mut next) = (Vec::new(), Vec::new());
    loop {
        match private_event(device).await {
            IncognitoEvent::Picture { hash, data, .. } =>
                next.push((hash, data)),
            IncognitoEvent::Node { node, .. } => {
                let sizes =
                    next.iter().map(|(h, data)| (*h, data.len() as u64));
                assert_eq!(blobs(&node), sizes.collect::<Vec<_>>());
                shown.extend(next.drain(..).map(|(_, data)| data));
                path.push(node);
            }
            IncognitoEvent::Delta { text: seen, .. } if seen == text => {
                assert!(next.is_empty());
                return shown;
            }
            IncognitoEvent::Delta { .. } => (),
            event => panic!("Expected a turn's events, got {event:?}"),
        }
    }
}

/// The hash and the size of each picture that `node` names.
fn blobs(node: &Node) -> Vec<(BlobHash, u64)> {
    let Payload::ToolResult { output, .. } = &node.payload else {
        return Vec::new();
    };
    let blobs = output.iter().filter_map(|part| match part {
        Part::Blob { blob } => Some((blob.hash, blob.size)),
        _ => None,
    });
    blobs.collect()
}

/// A site whose every page is `png`.
async fn picture_site(png: Vec<u8>) -> SocketAddr {
    let site = Router::new().fallback(move || {
        let answer = ([(header::CONTENT_TYPE, "image/png")], png.clone());
        std::future::ready(answer)
    });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, site).await.unwrap() });
    addr
}

/// Each card shows with its pictures, on a home with a computer and on one
/// without. The home keeps none of it, and looks for no picture that a later
/// turn's path names.
#[tokio::test]
async fn each_card_shows_its_pictures_and_keeps_nothing() {
    let pictures = r#"{"pictures":[{"url":"http://quokka.example/1.png"},
        {"url":"http://quokka.example/2.png","caption":"quokka"}]}"#;
    let products = r#"{"products":[{"name":"quokka mug",
        "link":"http://quokka.example/mug",
        "picture":"http://quokka.example/3.png"}]}"#;
    let places = r#"{"places":[{"name":"quokka cafe",
        "picture":"http://quokka.example/4.png"},{"name":"quokka bar"}]}"#;
    let order = r#"{"shop":"quokka shop","stage":"shipped"}"#;
    let calls = [
        ("c-pictures", "show_pictures", pictures),
        ("c-products", "show_products", products),
        ("c-places", "show_places", places),
        ("c-order", "show_order", order),
    ];
    let refused = [
        ("c-none", "show_pictures", r#"{"pictures":["quokka"]}"#),
        ("c-product", "show_products", r#"{"products":["quokka"]}"#),
        ("c-place", "show_places", r#"{"places":["quokka"]}"#),
        (
            "c-shop",
            "show_order",
            r#"{"shop":"quokka","stage":"quokka"}"#,
        ),
    ];
    let png = file(&picture(40, 30, false, [9, 99, 9, 255]), ImageFormat::Png);

    for has_computer in [true, false] {
        let mut world = match has_computer {
            true => World::new(HomeKind::Cloud).await,
            false => World::without_computer().await,
        };
        let answer = png.clone();
        world.computer = Arc::new(Answer::computer(move |_| {
            Answer::ok("image/png", answer.clone())
        }));
        let sites = Reach::Local(picture_site(png.clone()).await);
        let (computer, search) = (world.computer(), FakeSearch::start().await);
        let (provider, running) = start(
            &mut world,
            &search,
            computer,
            sites,
            [
                Reply::calls("", &[&calls[..], &refused].concat()),
                Reply::stall("quokka partial"),
                Reply::stall("quokka later"),
            ],
        )
        .await;
        let home = &running.home;
        let mut device = connect(&world, true).await;
        assert!(capable(&mut device).await);
        let before = Saved::read(&world, home);
        let (diagnostics, _capture) = Lines::capture_at(tracing::Level::DEBUG);
        trace_probe("public diagnostic");

        let (run, user) = open_turn(home, world.device.writer);
        let mut path = vec![user];
        run_path(&mut device, &run, &path).await;
        let shown =
            pictures_until(&mut device, "quokka partial", &mut path).await;
        stop(&mut device, &run).await;
        outcome(&mut device, &mut path).await;
        for (call, found) in [
            ("c-pictures", r#"{"shown":[1,2]}"#),
            ("c-products", r#"{"shown":[1]}"#),
            ("c-places", r#"{"shown":[1]}"#),
            ("c-order", "The user sees the order's card."),
        ] {
            assert_eq!(result(&path, call), (found, false));
        }
        for (call, ..) in refused {
            let (text, is_error) = result(&path, call);
            assert!(is_error, "{call}: {text}");
        }
        assert_eq!(shown.len(), 4);
        for data in &shown {
            let image = image::load_from_memory(data).unwrap();
            assert_eq!((image.width(), image.height()), (40, 30));
        }

        // One curl for each picture, on a computer.
        let mut after = before;
        after.execs += if has_computer { 4 } else { 0 };
        assert_eq!(Saved::read(&world, home), after);

        let id = NodeId::from_rng(&mut SysRng::new());
        let mut user = path[0].clone();
        (user.id, user.parent) = (id, Some(path.last().unwrap().id));
        path.push(user);
        let run = IncognitoRun { turn: id, ..run };
        run_path(&mut device, &run, &path).await;
        until_text(&mut device, "quokka later", &mut path).await;
        stop(&mut device, &run).await;
        outcome(&mut device, &mut path).await;
        let later = &provider.requests()[2];
        assert_eq!(image_urls(later).count(), 0);
        assert!(later["messages"].to_string().contains("picture-1.jpg"));

        assert_eq!(Saved::read(&world, home), after);
        no_private(&diagnostics);
        let lines = diagnostics.lines().join("\n");
        let mut hashes = path.iter().flat_map(blobs);
        assert!(hashes.all(|(hash, _)| !lines.contains(&hash.to_string())));
        running.stop().await;
        assert_eq!(world.backend.log(), after.log);
    }
}
