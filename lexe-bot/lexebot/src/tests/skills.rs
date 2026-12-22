//! Skills: what a new chat's prompt lists, as the home saves it, what the
//! model reads of a skill, and the kit that reading `documents` writes.

use std::{fs, path::Path};

use lexe_bot_agent::{computer::ComputerError, test_utils::endpoint::Reply};

use super::{
    chat_only::vouch,
    memory::{last, system},
    *,
};

/// The documents kit's files, as `lexebot` carries them.
const KIT: [&str; 7] = [
    "page.html",
    "dashboard.html",
    "deck.html",
    "house.css",
    "chart.js",
    "deck.js",
    "inline.py",
];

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
    let unknown =
        "No such skill. Yours are: shopping, booking, travel, documents";
    assert_eq!(last(&requests[2]), unknown);
}

/// Reading `documents` writes its kit whole to the computer, under the
/// agent's own folder on a machine, and answers the text with the kit's
/// and the made files' places written in.
#[tokio::test(flavor = "multi_thread")]
async fn reading_documents_writes_its_kit() {
    for (kind, kit, made) in [
        (HomeKind::Cloud, ".kit", "~/artifacts"),
        (HomeKind::Machine, "lexebot/.kit", "~/lexebot/artifacts"),
    ] {
        let mut world = World::new(kind).await;
        let text = read_documents(&mut world).await;
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        for file in KIT {
            let ours = fs::read(dir.join("src/skills/documents").join(file));
            let written = world.computer.file(format!("{kit}/{file}"));
            assert_eq!(written, Some(ours.unwrap()), "{kind:?} {file}");
        }
        let inline = format!("python3 ~/{kit}/inline.py");
        assert!(text.starts_with("# Documents\n"), "{text}");
        assert!(text.contains(&inline), "{kind:?} {text}");
        assert!(text.contains(&format!("({made}/q3-brief.html)")), "{text}");
        let unfilled = ["{kit}", "{made}"].iter().any(|s| text.contains(s));
        assert!(!unfilled, "{text}");
    }
}

/// A kit the computer refuses still answers the text, followed by each
/// file that could not be written and why.
#[tokio::test(flavor = "multi_thread")]
async fn a_kit_not_written_is_said() {
    let mut world = World::new(HomeKind::Cloud).await;
    let full = ComputerError::Other("No space left on device".to_owned());
    world.computer.refuse_writes(Some(full));
    let text = read_documents(&mut world).await;
    let (ours, failed) = text.split_once("\n\nThese files of the kit").unwrap();
    assert!(ours.starts_with("# Documents\n"), "{ours}");
    for file in KIT {
        let line = format!("\n- ~/.kit/{file}: No space left on device");
        assert!(failed.contains(&line), "{failed}");
    }
}

/// A cloud home without its computer lists no skill that has a kit, and
/// reading one answers that it needs a computer.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_without_a_computer_lists_no_documents() {
    let mut world = World::without_computer().await;
    let replies = [
        Reply::calls("", &[("c1", "read_skill", r#"{"name":"documents"}"#)]),
        Reply::text("Done"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let new = world.new_chat(chat_id(), "Make me a report");
    vouch(&running, None);
    world.answered(new).await;
    running.stop().await;

    let requests = endpoint.requests();
    let system = system(&requests[0]);
    assert!(system.contains("\n- travel: "), "{system}");
    assert!(!system.contains("documents"), "{system}");
    let refused = "This skill needs a computer, and you have none here.";
    let answer = last(&requests[1]);
    assert!(answer.contains(refused), "{answer}");
    assert_eq!(world.computer.writes(), 0);
}

/// What the model reads of `documents` on `world`'s home.
async fn read_documents(world: &mut World) -> String {
    let replies = [
        Reply::calls("", &[("c1", "read_skill", r#"{"name":"documents"}"#)]),
        Reply::text("Done"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let re = world.new_chat(chat_id(), "Make me a report");
    world.answered(re).await;
    running.stop().await;
    last(&endpoint.requests()[1]).to_owned()
}
