//! The tools' entries, as each kind of home gives them to its model.

use lexe_bot_agent::{test_utils::endpoint::Reply, tools::args};

use super::{folders::MachineHome, *};
use crate::agent::test::sample;

/// No entry faults an input made from it, whichever home's tool it is of.
#[tokio::test(flavor = "multi_thread")]
async fn every_entry_takes_its_own_example() {
    let mut names = Vec::new();
    for kind in [HomeKind::Cloud, HomeKind::Machine] {
        let mut world = World::new(kind).await;
        world.backend.set_bots(true);
        let endpoint = ScriptedEndpoint::start([Reply::text("Hi")]).await;
        let re = world.new_chat(chat_id(), "hi");
        match kind {
            HomeKind::Machine => {
                let machine = MachineHome::start(&world, &endpoint).await;
                world.answered(re).await;
                machine.running.stop().await;
            }
            _ => {
                let running = world.start_agent(&endpoint).await;
                world.answered(re).await;
                running.stop().await;
            }
        }

        let request = endpoint.requests().remove(0);
        for tool in request["tools"].as_array().unwrap() {
            let tool = &tool["function"];
            let (name, entry) = (tool["name"].as_str(), &tool["parameters"]);
            let name = name.unwrap().to_owned();
            assert_eq!(args::misfit(entry, &sample(entry)), None, "{name}");
            names.push(name);
        }
    }

    // One that each of the homes' parts adds, so that none is left out.
    for name in [
        "read",
        "remember",
        "set_about_user",
        "create_routine",
        "end_bot",
        "web_search",
        "read_page",
        "show_pictures",
        "show_order",
        "send_mail",
        "upload_cloud_file",
        "browser_open",
        "browser_key",
        "browser_hand_over",
        "secret_request",
        "call_connector_tool",
        "read_skill",
        "request_folder",
    ] {
        assert!(names.iter().any(|n| n == name), "{name} isn't in {names:?}");
    }
}
