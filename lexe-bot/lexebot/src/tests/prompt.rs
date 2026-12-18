//! A new chat's prompt: the skills and, on a cloud home, that its computer
//! is its own and sleeps, which it adds to its harness's; the rule on what
//! someone else wrote, which every home's holds; where a service is
//! reached, through a connection or, on a cloud home, in the browser; on a
//! cloud home, to ask before a click that commits the user; and, on a
//! machine home, to ask before installing.

use lexe_bot_agent::{test_utils::endpoint::Reply, tools::ask::AskTool};

use super::{
    folders::MachineHome,
    memory::{set_memory, system, with_memory},
    user_secrets::with_no_secrets,
    *,
};
use crate::{agent::Site, browser, connections::tools, untrusted};

/// A new chat on any home lists the skills after its harness's rules. A
/// cloud home's computer is the agent's own and sleeps, which stops what
/// the agent left running, and keeps a Trash for the user's files, while a
/// machine is the user's and doesn't sleep. So a cloud home's then says
/// all three, once, and a machine home's none. The memory comes after both, and
/// on a cloud home, the `<secrets>` section last.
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
                  as a hotel.";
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

    let (sent, harness) = first_system(HomeKind::Cloud).await;
    let expected = format!("{harness}{skills}{computer}");
    assert_eq!(sent, with_no_secrets(&with_memory(&expected, "Likes tea")));
    assert_eq!(sent.matches(not_theirs).count(), 1, "{sent}");
    let (sent, harness) = first_system(HomeKind::Machine).await;
    assert_eq!(
        sent,
        with_memory(&format!("{harness}{skills}"), "Likes tea")
    );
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

/// Every home's prompt says once, with `ask_user`'s rules, to ask a choice
/// in a question of its own, and whether to book or buy it in a later one.
#[tokio::test(flavor = "multi_thread")]
async fn every_home_asks_the_choice_before_the_go_ahead() {
    let rule = format!("\n- {}\n", AskTool::CHOICE_FIRST);
    for kind in [HomeKind::Cloud, HomeKind::Machine] {
        let (sent, _) = first_system(kind).await;
        assert_eq!(sent.matches(&rule).count(), 1, "{kind:?}");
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

/// A cloud home's prompt says once to ask before any click that commits the
/// user, also when the final total shows only after it; what the question
/// shows for a booking; to let the user choose among options that differ;
/// to say what it has done before it hands over;
/// never to offer a sign-in or a test of whether it is human as an answer;
/// to press such a test once at most, and say so; and to leave a site that
/// blocks it, naming only sites it tried. A machine home has no browser, so
/// its prompt says none of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_asks_before_a_click_that_commits() {
    let rules = [
        "Before a click that orders, pays, books, reserves, buys a ticket, \
         subscribes, applies or sends something in the user's name, stop and \
         ask. A button named Complete reservation, Book, Reserve, Place \
         order, Pay, Subscribe or Apply is such a click, and so is Confirm or \
         Submit on a page that does one of these, whatever the site says \
         comes after it.",
        "When the final total shows only after such a click, as behind a \
         Reserve button, ask before it with what the page shows so far and \
         say that fees may follow; then ask again on the final review page, \
         before the click that completes it.",
        "Which product, showing, seats, fare or room to take is the user's \
         choice when they didn't say and the options differ in what they \
         get: show the options and ask before you pick one. Pick seats on a \
         seat map only once the user has said which, since picking them often \
         holds them.",
        "For a table, a room, a seat or a ticket, show what, where, the date \
         and time, for how many, the total with every fee and tax the page \
         shows, what is charged now, and the terms for cancelling.",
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
