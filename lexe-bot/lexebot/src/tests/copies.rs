//! What a home writes back of records that a later device extended keeps
//! what this version doesn't know.

use lexe_bot_agent::{test_utils::RecordingSink, tools::ToolContext};
use lexe_bot_core::{
    ids::RoutineId,
    log::{BlobRef, Routine},
};
use serde_json::{Value, json};

use super::*;
use crate::schedule;

/// Attachments that a later device described enter their user nodes, which
/// are immutable, whole: through a send, a steer and an edit.
#[tokio::test(flavor = "multi_thread")]
async fn attachments_keep_what_a_later_device_wrote() {
    let mut world = World::new(HomeKind::Machine).await;
    let scripts = vec![
        vec![say("Hello")],
        vec![say("Seen")],
        vec![say("Thinking"), Step::Wait, say("Seen both")],
        vec![say("Seen again")],
    ];
    let (_running, _) = world.start(scripts).await;
    let c = chat_id();
    let [sent_blob, steered_blob, edited_blob] = ["sent", "steered", "edited"]
        .map(|name| helpers::later_blob(&world, name));
    let send = |text: &str, later: &Value| Request::Send {
        text: text.to_owned(),
        attachments: vec![helpers::blob(later)],
        tz: None,
        after_stop: None,
        continues: false,
    };
    let new = world.new_chat(c, "hi");
    world.answered(new).await;

    let sent = world.request(Some(c), send("sent", &sent_blob));
    world.answered(sent).await;
    let attached = helpers::attachments(&world.model(), c, "sent");
    assert_eq!(attached, json!([sent_blob]));

    // Sent while a turn runs, which it steers.
    let first = world.send(c, "first");
    world
        .until("the turn to start", |model| {
            let last = path(model, &c).pop()?;
            (last == "assistant: Thinking").then_some(())
        })
        .await;
    let steered = world.request(Some(c), send("steered", &steered_blob));
    world.answered(first).await;
    world.answered(steered).await;
    let model = world.model();
    let tail = path(&model, &c);
    assert_eq!(
        tail[tail.len() - 2..],
        ["user: steered", "assistant: Seen both"]
    );
    let attached = helpers::attachments(&model, c, "steered");
    assert_eq!(attached, json!([steered_blob]));

    let hi = user_node(&model, &c, "hi").unwrap();
    let edit = world.request(
        Some(c),
        Request::Edit {
            node: hi,
            text: "edited".to_owned(),
            attachments: vec![helpers::blob(&edited_blob)],
            tz: None,
        },
    );
    world.answered(edit).await;
    let attached = helpers::attachments(&world.model(), c, "edited");
    assert_eq!(attached, json!([edited_blob]));
}

/// A routine that a later device extended is written back whole, as the
/// home answers it and as its tool deletes it: with a field this version
/// doesn't know, and a schedule of a kind it doesn't know, or of one it
/// knows with a field it doesn't.
#[tokio::test(flavor = "multi_thread")]
async fn routines_keep_what_a_later_device_wrote() {
    let mut world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    let (running, _) = world.start(Vec::new()).await;
    let later = |schedule: &Value, deleted: bool| {
        json!({
            "id": RoutineId::from_rng(&mut SysRng::new()),
            "home": home,
            "schedule": schedule,
            "prompt": "Water the plants",
            "chat": null,
            "enabled": true,
            "auto": false,
            "deleted": deleted,
            "color": "teal",
        })
    };
    let cron = json!({
        "kind": "cron",
        "expr": "0 9 * * *",
        "tz": "UTC",
        "jitter": 5,
    });
    let sunrise = json!({ "kind": "sunrise", "lat": 52 });

    // A home takes a schedule of a kind it doesn't know only to delete it.
    for asked in [later(&cron, false), later(&sunrise, true)] {
        let routine = helpers::routine(&asked);
        let re = world.request(None, Request::Routine(routine.clone()));
        world.answered(re).await;
        let written = helpers::written(&world, routine.id);
        assert_eq!(written, Some(asked));
    }

    // One the home wrote, as a later version of it may.
    let mut theirs = later(&sunrise, false);
    let routine = helpers::routine(&theirs);
    let body = Body::Routine {
        routine: routine.clone(),
        re: None,
    };
    running.home.log.hand(vec![body]).await.unwrap();
    let deadline = tokio::time::Instant::now() + PATIENCE;
    while running.home.log.read(|m| m.routine(&routine.id).is_none()) {
        assert!(tokio::time::Instant::now() < deadline, "No routine");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let tools = schedule::tools(running.home.log.clone(), home, false, false);
    let delete = tools.iter().find(|t| t.name() == "delete_routine");
    let mut sink = RecordingSink::default();
    let item = NodeId::from_rng(&mut SysRng::new());
    let mut cx = ToolContext::new(&*world.computer, &mut sink, item);
    let input = json!({ "id": routine.id });
    delete.unwrap().run(input, &mut cx).await.unwrap();
    theirs["deleted"] = json!(true);
    assert_eq!(helpers::written(&world, routine.id), Some(theirs));
}

mod helpers {
    use super::*;

    /// An attachment named `name`, uploaded, as a later device describes
    /// it: with a field this version doesn't know.
    pub(super) fn later_blob(world: &World, name: &str) -> Value {
        let key = world.account.log_key();
        let sealed = key.seal_blob(&mut SysRng::new(), b"\x89PNG").unwrap();
        world.backend.put_blob(sealed.hash, sealed.data);
        json!({
            "hash": sealed.hash,
            "name": name,
            "media_type": "image/png",
            "size": 4,
            "thumbnail": { "hash": "07".repeat(32) },
        })
    }

    pub(super) fn blob(later: &Value) -> BlobRef {
        serde_json::from_value(later.clone()).unwrap()
    }

    /// The attachments of `chat`'s user node with `text`, as JSON.
    pub(super) fn attachments(
        model: &Model,
        chat: ChatId,
        text: &str,
    ) -> Value {
        let node = user_node(model, &chat, text).unwrap();
        let payload = &model.node(&node).unwrap().node.payload;
        let Payload::User { attachments, .. } = payload else {
            panic!("Not a user node");
        };
        serde_json::to_value(attachments).unwrap()
    }

    pub(super) fn routine(json: &Value) -> Routine {
        serde_json::from_value(json.clone()).unwrap()
    }

    /// The last routine record for `id` in the log, as JSON.
    pub(super) fn written(world: &World, id: RoutineId) -> Option<Value> {
        let records = test_utils::records(&world.backend, &world.account);
        records
            .into_iter()
            .rev()
            .find_map(|record| match record.body {
                Body::Routine { routine, .. } if routine.id == id =>
                    Some(serde_json::to_value(routine).unwrap()),
                _ => None,
            })
    }
}
