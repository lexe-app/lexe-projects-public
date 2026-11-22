//! A turn against a real model, ignored as it needs a key, and for Tinfoil
//! `tinfoil-proxy`, which the README says how to build:
//!
//! ```sh
//! LEXEBOT_TINFOIL_PROXY=<path> cargo test -p lexebot real_model -- --ignored
//! ```

use std::fs;

use super::*;
use crate::{
    agent::RealWiring,
    proxy::{Proxy, State},
};

/// A machine home runs a turn with the real harness, its provider and a
/// computer in a temporary home, reading a file with a tool. Takes the
/// provider from the environment, as [`test_utils::real_provider`] says.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn a_real_model_reads_a_file() {
    let (url, provider) =
        test_utils::real_provider().expect("TINFOIL_API_KEY is set");
    let model = provider.default_model.clone();
    let mut world = World::new(HomeKind::Machine).await;
    world.patience = Duration::from_secs(120);
    world.account.provider_url = url;
    world.account.write_state_dir(
        world.dir.path(),
        &world.backend.url,
        world.home,
    );
    world.backend.set_provider(provider);

    let home = tempfile::tempdir().unwrap();
    fs::write(home.path().join("notes.txt"), "Buy oat milk.\n").unwrap();
    let wiring = RealWiring {
        home: home.path().to_owned(),
        ..RealWiring::default()
    };
    let running = Running::start(world.start_config().await, &wiring)
        .await
        .unwrap();

    let chat = ChatId::from_rng(&mut SysRng::new());
    let text = "What does notes.txt say? Read it, and answer in a few words.";
    let asked = world.new_chat(chat, text);
    world.answered(asked).await;
    // A turn to Tinfoil went through the proxy, once it checked the enclave
    // and said its version.
    if let Some(proxied) = &running.home.proxy {
        let state = proxied.state();
        let ready = matches!(
            &state,
            State::Ready { version, .. } if version == Proxy::VERSION
        );
        assert!(ready, "{state:?}");
    }
    running.stop().await;

    let log = world.model();
    let path = log.path(&chat);
    for node in &path {
        println!("{}", describe(node));
    }
    world.assert_clean().await;
    let read = |node: &&Node| {
        matches!(
            &node.payload,
            Payload::ToolCall { name, .. } if name == "read"
        )
    };
    assert!(path.iter().any(read));
    let Some(Payload::Assistant { text, .. }) =
        path.last().map(|node| &node.payload)
    else {
        panic!("No answer");
    };
    assert!(text.to_lowercase().contains("oat milk"), "{text}");

    // The home reported the tokens the turn used.
    let usage = world.backend.usage();
    assert!(usage[0].models[&model].input_tokens > 0);
}
