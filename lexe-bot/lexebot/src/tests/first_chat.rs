//! A chat started under the opening that a device draws above an account's
//! first chat: its prompt gains the `first_chat` section, which quotes the
//! opening, for the whole chat, and no other chat has it.

use lexe_bot_agent::test_utils::endpoint::{Reply, ScriptedEndpoint};

use super::{
    about::set_about, chat_only::vouch, memory::system,
    user_secrets::with_none_kept, *,
};

const OPENING: &str = "Hi, I'm your agent. Nice to meet you.\n\nWhat would \
                       you rather not do yourself?";

/// The opening as the section quotes it.
const QUOTED: &str = "\"Hi, I'm your agent. Nice to meet you.\\n\\nWhat \
                      would you rather not do yourself?\"";

/// What the section asks of an account without a name.
const ASKS_NAME: &str = "You don't know what to call them.";

/// Starts chat `chat` with `text`, under the opening.
fn first_chat(world: &mut World, chat: ChatId, text: &str) -> RecordRef {
    let request = Request::NewChat {
        chat,
        text: text.to_owned(),
        attachments: Vec::new(),
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: Some(OPENING.to_owned()),
        outside_confirmed: false,
    };
    world.request(None, request)
}

/// A first chat's prompt quotes its opening, and keeps the section for
/// the chat's next turn; a chat started without it has none.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_chat_is_told_of_its_opening() {
    let world = &mut World::new(HomeKind::Cloud).await;
    let replies = ["Done", "More", "Other"].map(Reply::text);
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let base = running.home.prompt.system.clone();

    let chat = chat_id();
    let re = first_chat(world, chat, "Compare robot vacuums");
    world.answered(re).await;
    let re = world.send(chat, "Cheaper ones?");
    world.answered(re).await;
    let re = world.new_chat(chat_id(), "Plan my week");
    world.answered(re).await;

    let requests = endpoint.requests();
    let systems = requests.iter().map(system).collect::<Vec<_>>();
    let first = systems[0];
    let section = "\n\n<first_chat>\nThis is the user's first chat with you.";
    assert!(first.starts_with(&format!("{base}{section}")));
    assert!(first.contains(&format!("\n\n{QUOTED}\n\n")));
    assert!(first.contains(ASKS_NAME));
    assert!(first.contains("as a routine"));
    assert_eq!(systems[1], first);
    assert_eq!(systems[2], with_none_kept(&base));
    running.stop().await;
}

/// The section asks the name only of an account without one.
#[tokio::test(flavor = "multi_thread")]
async fn a_named_account_is_not_asked_its_name() {
    let world = &mut World::new(HomeKind::Cloud).await;
    set_about(world, Some("Sam"), None);
    let endpoint = ScriptedEndpoint::start([Reply::text("Done")]).await;
    let running = world.start_agent(&endpoint).await;

    let re = first_chat(world, chat_id(), "Compare robot vacuums");
    world.answered(re).await;

    let requests = endpoint.requests();
    let first = system(&requests[0]);
    assert!(first.contains("<first_chat>") && first.contains("Name: Sam"));
    assert!(!first.contains(ASKS_NAME));
    running.stop().await;
}

/// A home without a computer, which runs no routine while the user is
/// away, offers none as the next step.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_without_a_computer_offers_no_routine() {
    let world = &mut World::without_computer().await;
    let (running, harness) = world.start(vec![vec![say("Done")]]).await;
    vouch(&running, None);

    let re = first_chat(world, chat_id(), "What's on this week?");
    world.answered(re).await;

    let turns = harness.turns();
    let system = &turns[0].prompt.system;
    assert!(system.contains("<first_chat>") && system.contains(QUOTED));
    assert!(!system.contains("as a routine"));
    running.stop().await;
}
