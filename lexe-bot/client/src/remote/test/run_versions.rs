//! A message that a routine's run sent, and the version of it that an edit
//! made: each version's block names whose it is.

use super::*;
use crate::view::{Branches, RoutineRef};

/// The occurrence of the run that [`answered_run`] writes.
const AT: u64 = 1_700_000_000_000;

/// The run's message keeps naming its routine once an edit made a second
/// version of it, the person's, which names none, and the two versions
/// switch back and forth.
#[tokio::test(start_paused = true)]
async fn an_edited_runs_message_keeps_its_routine() {
    let (client, platform, mut watch) = signed_up().await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let writer = Writer::of(&client);
    let (chat, run) = answered_run(&writer, &mut platform.servers(), home);
    let id = chat.to_string();
    watch
        .until("the chat", |w| w.chats.iter().any(|c| c.id == id))
        .await;
    client.dispatch(Intent::OpenChat {
        chat: Some(id.clone()),
    });
    let routine = Some(RoutineRef {
        id: plants().to_string(),
        name: Some("Plants".to_owned()),
    });
    let first = (run.to_string(), false, routine.clone(), None);
    watch
        .until("the run's message", |w| message(w) == Some(first.clone()))
        .await;

    // The edit, which the home answers as a person's.
    client.dispatch(Intent::Edit {
        chat: id.clone(),
        node: run.to_string(),
        text: "Water the ferns".to_owned(),
    });
    answer_once_asked(&platform, &writer, home).await;
    let edited = writer.read(&platform.servers()).path(&chat)[0].id;
    let second = |versions| (edited.to_string(), true, None, versions);
    let versions = Some(Branches {
        index: 1,
        count: 2,
        previous: Some(run.to_string()),
        next: None,
    });
    watch
        .until("the edit", |w| message(w) == Some(second(versions.clone())))
        .await;
    assert_eq!(watch.messages(), [(true, "Water the ferns".to_owned())]);

    // Back to the run's message, which still names its routine.
    client.dispatch(Intent::ShowBranch {
        chat: id.clone(),
        node: run.to_string(),
    });
    answer_once_asked(&platform, &writer, home).await;
    let versions = Some(Branches {
        index: 0,
        count: 2,
        previous: None,
        next: Some(edited.to_string()),
    });
    let first = (run.to_string(), false, routine, versions);
    watch
        .until("the first version", |w| message(w) == Some(first.clone()))
        .await;
    assert_eq!(watch.messages(), [(false, "Water the plants".to_owned())]);

    // And on to the edit again.
    client.dispatch(Intent::ShowBranch {
        chat: id,
        node: edited.to_string(),
    });
    answer_once_asked(&platform, &writer, home).await;
    let versions = Some(Branches {
        index: 1,
        count: 2,
        previous: Some(run.to_string()),
        next: None,
    });
    watch
        .until("the edit again", |w| {
            message(w) == Some(second(versions.clone()))
        })
        .await;
}

/// The routine whose run [`answered_run`] writes.
fn plants() -> RoutineId {
    RoutineId::from_array([1; 16])
}

/// Writes, as `home`, its routine "Plants" and a run of it that sends
/// "Water the plants" in a new chat, which the home answers: the chat and
/// the message's node.
fn answered_run(
    writer: &Writer,
    servers: &mut Servers,
    home: HomeId,
) -> (ChatId, NodeId) {
    let routine = Routine {
        id: plants(),
        home,
        schedule: Schedule::At { at: AT }.into(),
        prompt: "Water the plants".to_owned(),
        name: Some("Plants".to_owned()),
        chat: None,
        own_chat: None,
        enabled: true,
        auto: false,
        deleted: false,
        rest: Map::new(),
    };
    let chat = ChatId::from_rng(&mut SysRng::new());
    let request = Request::NewChat {
        chat,
        text: routine.prompt.clone(),
        attachments: Vec::new(),
        model: None,
        effort: None,
        names_effort: false,
        tz: None,
        opening: None,
        outside_confirmed: false,
    };
    writer.write(servers, home.into(), Body::Routine { routine, re: None });
    let run = Some(RoutineRun {
        routine: plants(),
        at: AT,
    });
    let body = Body::Request {
        home,
        chat: None,
        request,
        run,
        trial: None,
    };
    writer.write(servers, home.into(), body);
    writer.answer(servers, home);
    let message = writer.read(servers).path(&chat)[0].id;
    (chat, message)
}

/// Waits until the log has the client's request of `home`, then answers it
/// as the home would.
async fn answer_once_asked(
    platform: &TestPlatform,
    writer: &Writer,
    home: HomeId,
) {
    let asked = |s: &Servers| writer.read(s).pending(&home).count() == 1;
    servers_hold(platform, "the request", asked).await;
    writer.answer(&mut platform.servers(), home);
}

/// The open chat's message: its node, whether this device sent it, the
/// routine whose run sent it, and its versions.
fn message(
    watch: &Watch,
) -> Option<(String, bool, Option<RoutineRef>, Option<Branches>)> {
    let mut messages =
        watch
            .blocks
            .iter()
            .filter_map(|block| match &block.content {
                BlockContent::User {
                    node,
                    mine,
                    routine,
                    branches,
                    ..
                } => Some((
                    node.clone(),
                    *mine,
                    routine.clone(),
                    branches.clone(),
                )),
                _ => None,
            });
    let message = messages.next();
    assert!(messages.next().is_none(), "One message");
    message
}
