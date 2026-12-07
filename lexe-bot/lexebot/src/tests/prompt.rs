//! What a new chat's prompt adds to its harness's: the skills, and on a
//! cloud home, that its computer sleeps.

use lexe_bot_agent::test_utils::endpoint::Reply;

use super::{
    memory::{set_memory, system, with_memory},
    user_secrets::with_no_secrets,
    *,
};

/// A new chat on any home lists the skills after its harness's rules. A
/// cloud home's computer sleeps, which stops what the agent left running,
/// and a machine doesn't, so a cloud home's then says so, and a machine
/// home's doesn't. The memory comes after both, and on a cloud home,
/// the `<secrets>` section last.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_chat_lists_the_skills_and_a_cloud_home_its_sleep() {
    let skills = "Skills are your own methods for tasks that need more than \
                  a habit. Before you start a task one covers, read it with \
                  read_skill, and follow it where it differs from what you \
                  would have done.\n\n- shopping: The user wants to find, \
                  compare or buy a product, asks whether a price is good, \
                  or wants an order followed.";
    let skills = format!("\n\n<skills>\n{skills}\n</skills>");
    let sleep = "Your computer sleeps a few minutes after your work ends \
                 and the user stops writing, and wakes when they write \
                 again or a routine comes due. What you leave running in \
                 the background is stopped by the sleep and doesn't start \
                 again, but your files are kept. So finish within your \
                 turn what must be finished, make a routine of what is for \
                 later, and don't tell the user that something keeps \
                 running after you answer.";
    let computer = format!("\n\n<computer>\n{sleep}\n</computer>");

    let (sent, harness) = first_system(HomeKind::Cloud).await;
    let expected = format!("{harness}{skills}{computer}");
    assert_eq!(sent, with_no_secrets(&with_memory(&expected, "Likes tea")));
    let (sent, harness) = first_system(HomeKind::Machine).await;
    assert_eq!(
        sent,
        with_memory(&format!("{harness}{skills}"), "Likes tea")
    );
    assert!(harness.ends_with("</rules>"), "{harness}");
    let listed = "\n- read_skill: Read one of your skills\n";
    assert!(harness.contains(listed), "{harness}");
}

/// The system prompt that a new chat on a home of `kind` sends the model,
/// with the home's memory set, and the home's harness's own.
async fn first_system(kind: HomeKind) -> (String, String) {
    let mut world = World::new(kind).await;
    set_memory(&mut world, "Likes tea");
    let endpoint = ScriptedEndpoint::start([Reply::text("Hi")]).await;
    let running = world.start_agent(&endpoint).await;
    let re = world.new_chat(chat_id(), "hi");
    world.answered(re).await;
    let harness = running.home.harness.prompt().system;
    running.stop().await;
    (system(&endpoint.requests()[0]).to_owned(), harness)
}
