//! A turn's model is told what tools the versions of its chat off its path
//! used, as an edit, a regeneration or a step back leaves them.

use lexe_bot_core::log::Routine;

use super::{
    routines::{auto_settings, daily_far_off, routine},
    *,
};

/// An edit after tool calls tells the new version how many there were, and
/// their tools: most used first, eight at most.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_after_calls_tells_of_them() {
    let mut world = World::new(HomeKind::Machine).await;
    let mut calls = vec![exec("c1", "ls"), exec("c2", "pwd"), exec("c3", "df")];
    let tools = [
        "write",
        "browser_open",
        "read",
        "web_fetch",
        "edit",
        "send_mail",
        "browser_type",
        "browser_click",
    ];
    for (i, name) in tools.into_iter().enumerate() {
        calls.extend(called(&format!("t{i}"), name));
    }
    calls.push(say("Looked"));
    let scripts = vec![vec![say("Hello")], calls, vec![say("Again")]];
    let (running, harness) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let send = world.send(c, "look around");
    world.answered(send).await;

    let model = world.model();
    let node = user_node(&model, &c, "look around").unwrap();
    let edit = world.request(
        Some(c),
        Request::Edit {
            node,
            text: "look again".to_owned(),
            attachments: Vec::new(),
            tz: None,
        },
    );
    world.answered(edit).await;

    let turns = harness.turns();
    assert_eq!(replaced(&turns[1]), None);
    let tools = "shell, browser_click, browser_open, browser_type, edit, \
                 read, send_mail, web_fetch and others";
    let expected = told("11 tool calls", tools);
    assert_eq!(replaced(&turns[2]), Some(expected.as_str()));
    world.assert_clean().await;
    running.stop().await;
}

/// An edit with no tool call after it tells of none, though calls before
/// it, on the path, ran.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_with_no_call_after_it_tells_of_none() {
    let mut world = World::new(HomeKind::Machine).await;
    let scripts = vec![
        vec![exec("c1", "ls"), say("One file")],
        vec![say("Welcome")],
        vec![say("Any time")],
    ];
    let (running, harness) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "list files");
    world.answered(new).await;
    let send = world.send(c, "thanks");
    world.answered(send).await;

    let model = world.model();
    let node = user_node(&model, &c, "thanks").unwrap();
    let edit = world.request(
        Some(c),
        Request::Edit {
            node,
            text: "thank you".to_owned(),
            attachments: Vec::new(),
            tz: None,
        },
    );
    world.answered(edit).await;

    let turns = harness.turns();
    assert_eq!(turns.len(), 3);
    assert!(turns.iter().all(|turn| replaced(turn).is_none()));
    world.assert_clean().await;
    running.stop().await;
}

/// A regeneration tells the new reply of the calls its message's old reply
/// made.
#[tokio::test(flavor = "multi_thread")]
async fn a_regeneration_tells_of_the_replaced_replys_calls() {
    let mut world = World::new(HomeKind::Machine).await;
    let scripts = vec![
        vec![exec("c1", "ls"), say("One file")],
        vec![say("Still one file")],
    ];
    let (running, harness) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "list files");
    world.answered(new).await;

    let model = world.model();
    let node = user_node(&model, &c, "list files").unwrap();
    let regenerate = world.request(Some(c), Request::Regenerate { node });
    world.answered(regenerate).await;

    let turns = harness.turns();
    let expected = told("1 tool call", "shell");
    assert_eq!(replaced(&turns[1]), Some(expected.as_str()));
    world.assert_clean().await;
    running.stop().await;
}

/// Going back to before a message, then writing anew, tells the next turn
/// of the calls the message's turn made.
#[tokio::test(flavor = "multi_thread")]
async fn going_back_then_writing_tells_of_the_calls_left() {
    let mut world = World::new(HomeKind::Machine).await;
    let scripts = vec![
        vec![say("Hello")],
        vec![exec("c1", "ls"), exec("c2", "ls -a"), say("Two files")],
        vec![say("Sure")],
    ];
    let (running, harness) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let send = world.send(c, "list files");
    world.answered(send).await;

    let model = world.model();
    let node = user_node(&model, &c, "list files").unwrap();
    let head = model.node(&node).unwrap().node.parent;
    let back = world.request(Some(c), Request::SetHead { head });
    world.answered(back).await;
    let send = world.send(c, "never mind");
    world.answered(send).await;

    let turns = harness.turns();
    let expected = told("2 tool calls", "shell");
    assert_eq!(replaced(&turns[2]), Some(expected.as_str()));
    world.assert_clean().await;
    running.stop().await;
}

/// A routine's run in a bot, after the person went back past a turn that
/// called tools, is told of the calls too, after the `<bot>` section.
#[tokio::test(flavor = "multi_thread")]
async fn a_bots_run_after_going_back_tells_of_the_calls_left() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_bots(true);
    auto_settings(&mut world);
    let mut mailed = called("c1", "send_mail").to_vec();
    mailed.push(say("Sent"));
    let scripts = vec![vec![say("Hello")], mailed, vec![say("Checked")]];
    let (running, harness) = world.start(scripts).await;
    let c = chat_id();
    let new = world.new_chat(c, "hi");
    world.answered(new).await;
    let send = world.send(c, "mail Ana");
    world.answered(send).await;

    // A routine that posts in the chat makes it a bot.
    let daily = Routine {
        name: Some("Prices".to_owned()),
        chat: Some(c),
        ..routine(world.home, daily_far_off(), "Check the prices")
    };
    let re = world.request(None, Request::Routine(daily.clone()));
    world.answered(re).await;
    world
        .until("the bot", |model| model.bot(&c).map(|_| ()))
        .await;

    let model = world.model();
    let node = user_node(&model, &c, "mail Ana").unwrap();
    let head = model.node(&node).unwrap().node.parent;
    let back = world.request(Some(c), Request::SetHead { head });
    world.answered(back).await;
    let run = world.request(None, Request::RunRoutine { routine: daily.id });
    world.answered(run).await;
    world
        .until("the run's reply", |model| {
            let last = path(model, &c).pop()?;
            (last == "assistant: Checked").then_some(())
        })
        .await;

    let turns = harness.turns();
    let ran = &turns[2];
    let names = ran.sections.iter().map(|(name, _)| name.as_str());
    let names = names.collect::<Vec<_>>();
    assert_eq!(names, ["connectors", "secrets", "bot", "replaced"]);
    let expected = told("1 tool call", "send_mail");
    assert_eq!(replaced(ran), Some(expected.as_str()));
    world.assert_clean().await;
    running.stop().await;
}

/// The `<replaced>` section of `turn`, if it has one.
fn replaced(turn: &Turn) -> Option<&str> {
    let mut sections = turn.sections.iter();
    let (_, section) = sections.find(|(name, _)| name == "replaced")?;
    Some(section)
}

/// What the `<replaced>` section says of `calls` of `tools`.
fn told(calls: &str, tools: &str) -> String {
    format!(
        "Parts of this chat that you can't see were replaced: the user \
         edited a message, regenerated a reply, went back or chose another \
         version. In them you made {calls} ({tools}). The computer, its \
         browser tabs and its files are as those calls left them, and \
         anything sent stays sent. Check the state before you rely on it, \
         and ask before you repeat something that may already be done."
    )
}

/// A call of tool `name`, and its result.
fn called(call: &str, name: &str) -> [Step; 2] {
    let item = |payload| Step::Item {
        deltas: Vec::new(),
        payload,
    };
    [
        item(Payload::ToolCall {
            call: call.to_owned(),
            name: name.to_owned(),
            input: "{}".to_owned(),
            gate: None,
            reason: None,
            preview: None,
        }),
        item(Payload::ToolResult {
            call: call.to_owned(),
            output: vec![Part::Text {
                text: "done".to_owned(),
            }],
            is_error: false,
        }),
    ]
}
