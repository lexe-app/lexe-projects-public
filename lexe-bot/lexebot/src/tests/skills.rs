//! Skills: what a new chat's prompt lists, as the home saves it, and what
//! the model reads of a skill.

use std::{fs, path::Path};

use lexe_bot_agent::test_utils::endpoint::Reply;

use super::{memory::last, *};

/// A home whose saved prompt is an older `lexebot`'s, without the skills,
/// saves its own once: a restart saves it no more.
#[tokio::test(flavor = "multi_thread")]
async fn a_homes_saved_prompt_changes_once() {
    let mut world = World::new(HomeKind::Machine).await;
    let older = Prompt {
        system: "An older prompt".to_owned(),
        tools: Vec::new(),
    };
    world.write_as_home(vec![Body::Prompt(older)]);
    let replies = ["Hi", "Hi again"].map(Reply::text);
    let endpoint = ScriptedEndpoint::start(replies).await;
    for text in ["hi", "hi again"] {
        let running = world.start_agent(&endpoint).await;
        let re = world.new_chat(chat_id(), text);
        world.answered(re).await;
        running.stop().await;
    }

    let records = test_utils::records(&world.backend, &world.account);
    let saved = records.iter().filter_map(|record| match &record.body {
        Body::Prompt(prompt) => Some(prompt.system.as_str()),
        _ => None,
    });
    let saved = saved.collect::<Vec<_>>();
    assert_eq!(saved.len(), 2, "{saved:#?}");
    assert!(saved[1].contains("\n\n<skills>\n"), "{}", saved[1]);
}

/// The model reads a skill it names as the skill's file has it, unframed,
/// as the agent's own; a name that isn't a skill's fails, listing those
/// that are.
#[tokio::test(flavor = "multi_thread")]
async fn the_model_reads_a_skill_whole() {
    let mut world = World::new(HomeKind::Cloud).await;
    let replies = [
        Reply::calls("", &[("c1", "read_skill", r#"{"name":"shopping"}"#)]),
        Reply::calls("", &[("c2", "read_skill", r#"{"name":"cooking"}"#)]),
        Reply::text("Done"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let re = world.new_chat(chat_id(), "Find me a kettle");
    world.answered(re).await;
    running.stop().await;

    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let file = fs::read_to_string(dir.join("src/skills/shopping.md"));
    let requests = endpoint.requests();
    assert_eq!(last(&requests[1]), file.unwrap());
    let unknown = "No such skill. Yours are: shopping, booking, travel";
    assert_eq!(last(&requests[2]), unknown);
}
