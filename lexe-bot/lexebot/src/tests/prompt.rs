//! What a new chat's prompt says of the computer its home runs on.

use lexe_bot_agent::test_utils::endpoint::Reply;

use super::{memory::system, *};

/// A cloud home's computer sleeps, which stops what the agent left running,
/// and a machine doesn't. So a new chat on a cloud home starts from its
/// harness's prompt with a section after it that says so, and one on a
/// machine home from its harness's prompt alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_says_its_computer_sleeps() {
    let sleep = "Your computer sleeps a few minutes after your work ends \
                 and the user stops writing, and wakes when they write \
                 again or a routine comes due. What you leave running in \
                 the background is stopped by the sleep and doesn't start \
                 again, but your files are kept. So finish within your \
                 turn what must be finished, make a routine of what is for \
                 later, and don't tell the user that something keeps \
                 running after you answer.";
    let section = format!("\n\n<computer>\n{sleep}\n</computer>");

    let (sent, harness) = first_system(HomeKind::Cloud).await;
    assert_eq!(sent, format!("{harness}{section}"));
    let (sent, harness) = first_system(HomeKind::Machine).await;
    assert_eq!(sent, harness);
    assert!(!sent.contains("sleeps"), "{sent}");
}

/// The system prompt that a new chat on a home of `kind` sends the model,
/// and the home's harness's own.
async fn first_system(kind: HomeKind) -> (String, String) {
    let mut world = World::new(kind).await;
    let endpoint = ScriptedEndpoint::start([Reply::text("Hi")]).await;
    let running = world.start_agent(&endpoint).await;
    let re = world.new_chat(chat_id(), "hi");
    world.answered(re).await;
    let harness = running.home.harness.prompt().system;
    running.stop().await;
    (system(&endpoint.requests()[0]).to_owned(), harness)
}
