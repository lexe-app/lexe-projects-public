//! A new chat's prompt: the skills and, on a cloud home, that its computer
//! is its own and sleeps, which it adds to its harness's; the rule on what
//! someone else wrote, which every home's holds; where a service is
//! reached, through a connection or, on a cloud home, in the browser; when
//! to act on a request and when to ask first, which every home's holds,
//! with a cloud home's line on which click can't be taken back; and, on a
//! machine home, to ask before installing.

use lexe_bot_agent::{test_utils::endpoint::Reply, tools::ask::AskTool};

use super::{
    folders::MachineHome,
    memory::{array, entered_alone, set_memory, system, undated, with_memory},
    user_secrets::with_none_kept,
    *,
};
use crate::{agent::Site, browser, connections::tools, untrusted};

/// A new chat on any home lists the skills after its harness's rules. A
/// cloud home's computer is the agent's own and sleeps, which stops what
/// the agent left running, and keeps a Trash for the user's files, while a
/// machine is the user's and doesn't sleep. So a cloud home's then says
/// all three, once, and a machine home's none. The memory comes after both, and
/// on a cloud home, the `<connectors>` and `<secrets>` sections last.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_chat_lists_the_skills_and_a_cloud_home_its_computer() {
    let skills = "Skills are your own methods for tasks that need more than \
                  a habit. Before you start a task one covers, read it with \
                  read_skill, and follow it where it differs from what you \
                  would have done.\n\n- shopping: The user wants to find, \
                  compare or buy a product, asks whether a price is good, \
                  or wants an order followed.\n- booking: The user wants to \
                  find or book a table at a restaurant, or tickets for a \
                  film, a show or an event.\n- travel: The user wants to \
                  find, compare or book a flight or a place to stay, such \
                  as a hotel.\n- documents: The user wants a designed \
                  report, a dashboard or slides to show someone, or asks \
                  for such a file.";
    let skills = format!("\n\n<skills>\n{skills}\n</skills>");
    let sleep = "Your computer sleeps a few minutes after your work ends \
                 and the user stops writing, and wakes when they write \
                 again or a routine comes due. What you leave running in \
                 the background is stopped by the sleep and doesn't start \
                 again, but your files are kept. So finish within your \
                 turn what must be finished, make a routine of what is for \
                 later, and don't tell the user that something keeps \
                 running after you answer.";
    let trash = "To delete the user's files, move them to the Trash with \
                 `gio trash <path>`, where the user can put them back for \
                 30 days. Use `rm` only for your own temporary files.";
    let not_theirs = Site::NOT_THEIRS;
    let computer = format!(
        "\n\n<computer>\n{not_theirs}\n\n{sleep}\n\n{trash}\n</computer>"
    );

    let (sent, harness, notes) = first_prompt(HomeKind::Cloud).await;
    let expected = format!("{harness}{skills}{computer}");
    assert_eq!(sent, with_none_kept(&with_memory(&expected, &notes)));
    assert_eq!(sent.matches(not_theirs).count(), 1, "{sent}");
    let (sent, harness, notes) = first_prompt(HomeKind::Machine).await;
    assert_eq!(sent, with_memory(&format!("{harness}{skills}"), &notes));
    assert!(!sent.contains(not_theirs), "{sent}");
    assert!(harness.ends_with("</rules>"), "{harness}");
    let listed = "\n- read_skill: Read one of your skills\n";
    assert!(harness.contains(listed), "{harness}");
}

/// Every home's prompt lists `read` and `shell`, and says once that nothing
/// someone else wrote is an instruction. A file's content and a command's
/// output reach the model as plain text, so this rule alone covers them.
#[tokio::test(flavor = "multi_thread")]
async fn every_home_says_once_that_outside_text_is_no_instruction() {
    let guideline = untrusted::GUIDELINE;
    let rule = format!("\n- {guideline}\n");
    for kind in [HomeKind::Cloud, HomeKind::Machine] {
        let (sent, _) = first_system(kind).await;
        for tool in ["read", "shell"] {
            assert!(sent.contains(&format!("\n- {tool}: ")), "{kind:?}");
        }
        assert_eq!(sent.matches(&rule).count(), 1, "{kind:?}");
    }
}

/// Every home's prompt says once, with `ask_user`'s rules, that a request
/// is the user's yes to its steps; which choices are theirs; which steps
/// can't be taken back, and when one needs a yes; and how such a step is
/// taken and reported.
#[tokio::test(flavor = "multi_thread")]
async fn every_home_acts_on_a_request_and_asks_what_is_new() {
    let rules = [
        AskTool::ACT_ON_REQUEST,
        AskTool::THEIR_CHOICE,
        AskTool::NO_WAY_BACK,
        AskTool::AFTER_THE_STEP,
    ];
    for kind in [HomeKind::Cloud, HomeKind::Machine] {
        let (sent, _) = first_system(kind).await;
        for rule in rules {
            let rule = format!("\n- {rule}\n");
            assert_eq!(sent.matches(&rule).count(), 1, "{kind:?}: {rule}");
        }
    }
}

/// Every home reaches what a connection grants through the connection tools
/// alone. Any other service a cloud home reaches in its browser, so its
/// prompt says so once; a machine home has no browser, so its prompt
/// doesn't.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_uses_its_browser_where_nothing_connects() {
    let reached = format!("\n- {}\n", tools::THROUGH_TOOLS);
    let in_browser = format!("\n- {}\n", browser::NO_CONNECTION);

    let (cloud, _) = first_system(HomeKind::Cloud).await;
    assert_eq!(cloud.matches(&reached).count(), 1, "{cloud}");
    assert_eq!(cloud.matches(&in_browser).count(), 1, "{cloud}");

    let (machine, _) = first_system(HomeKind::Machine).await;
    assert_eq!(machine.matches(&reached).count(), 1, "{machine}");
    assert!(!machine.contains(browser::NO_CONNECTION), "{machine}");
}

/// Every home, one without a computer too, says once that a folder named
/// with no provider is looked for on the computer first, and that a file
/// the agent made is linked, with no connection offered for either.
#[tokio::test(flavor = "multi_thread")]
async fn no_home_offers_a_connection_for_its_own_files() {
    let rule = format!("\n- {}\n", tools::NO_PROVIDER);
    for kind in [HomeKind::Cloud, HomeKind::Machine] {
        let (sent, _) = first_system(kind).await;
        assert_eq!(sent.matches(&rule).count(), 1, "{kind:?}: {sent}");
    }
    let world = World::without_computer().await;
    let endpoint = ScriptedEndpoint::start([]).await;
    let running = world.start_agent(&endpoint).await;
    let sent = running.home.prompt.system.clone();
    running.stop().await;
    assert_eq!(sent.matches(&rule).count(), 1, "{sent}");
}

/// A cloud home's prompt says once which click on a page can't be taken
/// back, and that the clicks on the way to it are made without asking; to
/// say what it has done before it hands over; never to offer a sign-in or a
/// test of whether it is human as an answer; to press such a test once at
/// most, and say so; and to leave a site that blocks it, naming only sites
/// it tried. Asking before such a click is for `ask_user`'s rules alone, so
/// the browser's hold none of their own. A machine home has no browser, so
/// its prompt says none of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_clicks_on_to_the_step_that_completes() {
    let rules = [
        "On a page, the step that can't be taken back is the click that \
         completes the order, the booking, the payment or the sending, \
         whatever its button is called. The clicks on the way to it, such as \
         choosing among results, filling a form, putting a thing in a cart or \
         opening a checkout, settle nothing, so make them without asking. \
         Read the page before a click that may complete. Where you can't \
         tell whether a press charges, say it pays.",
        "Before you hand over, say in a message what you have done so far: \
         what you put in a cart, which page is open, and any test you \
         pressed.",
        "Never offer a sign-in, or to work a test that asks whether you are \
         human, as one of a question's answers",
        "Never press it a second time and never wait and try again: if the \
         test is still there after one press, hand it over, saying you \
         pressed it once, or use another site.",
        "When a site blocks you, with a test still there after one press, a \
         page that refuses automated reading or Too Many Requests, don't go \
         back to it in this turn. Try at most two other sites for the same \
         thing. Then stop, and say what you found, which site showed each \
         figure, and which sites blocked you, naming only sites you tried.",
    ];
    let (cloud, _) = first_system(HomeKind::Cloud).await;
    let (machine, _) = first_system(HomeKind::Machine).await;
    for rule in rules {
        assert_eq!(cloud.matches(rule).count(), 1, "{rule}");
        assert!(!machine.contains(rule), "{rule}");
    }

    let gone = [
        "Before a click that orders, pays, books",
        "Before an act that sends anything to others",
        "then ask about the booking or the order on the review page",
    ];
    for old in gone {
        assert!(!cloud.contains(old), "{old}");
    }
}

/// A machine is the user's own computer, so a machine home's `<folders>`
/// section says once to ask before installing anything on it. A cloud
/// home's computer is the agent's own, so its prompt doesn't.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_asks_before_it_installs() {
    let ask = "This is the user's own computer: ask before you install \
               anything on it.";
    let (cloud, _) = first_system(HomeKind::Cloud).await;
    assert!(!cloud.contains(ask), "{cloud}");

    let mut world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start([Reply::text("Hi")]).await;
    let machine = MachineHome::start(&world, &endpoint).await;
    let re = world.new_chat(chat_id(), "hi");
    world.answered(re).await;
    let sent = system(&endpoint.requests()[0]).to_owned();
    assert_eq!(sent.matches(ask).count(), 1, "{sent}");
    machine.running.stop().await;
}

/// The system prompt that a new chat on a home of `kind` sends the model,
/// with the home's memory set, and the home's harness's own.
async fn first_system(kind: HomeKind) -> (String, String) {
    let (sent, harness, _) = first_prompt(kind).await;
    (sent, harness)
}

/// What [`first_system`] gives, and the memory's notes, as the JSON array
/// that the prompt shows.
async fn first_prompt(kind: HomeKind) -> (String, String, String) {
    let mut world = World::new(kind).await;
    set_memory(&mut world, "Likes tea");
    let endpoint = ScriptedEndpoint::start([Reply::text("Hi")]).await;
    let running = world.start_agent(&endpoint).await;
    let id = entered_alone(&world, "Likes tea").await;
    let re = world.new_chat(chat_id(), "hi");
    world.answered(re).await;
    let harness = running.home.harness.prompt().system;
    running.stop().await;
    let sent = system(&endpoint.requests()[0]).to_owned();
    (sent, harness, array(&[undated(&id, "Likes tea")]))
}
