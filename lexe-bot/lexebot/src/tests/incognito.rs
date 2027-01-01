use std::{
    fs,
    path::{Path, PathBuf},
};

use async_trait::async_trait;
use lexe_bot_agent::{
    harness::Approval,
    test_utils::endpoint::Reply,
    tools::{Tool, ToolContext, ToolError},
};
use lexe_bot_core::{
    api::UsageReport,
    ids::{BlobHash, WriterId},
    log::{BlobRef, Gate, Mode, Privacy, PrivacyChange, Usage},
};
use lexe_byte_array::ByteArray;
use serde_json::{Value, json};

use super::*;
use crate::{
    incognito::{Cache, Failed, Input, Output},
    run::ReleaseGates,
};

#[tokio::test]
async fn a_private_turn_has_no_saved_chat_or_tool_output() {
    let mut world = World::new(HomeKind::Machine).await;
    memory::set_memory(&mut world, "A shared note the model can read");
    for change in [
        PrivacyChange::TeeOnly(false),
        PrivacyChange::NonTeeMemory(true),
    ] {
        let after = world.model().privacy().revision;
        world.device.write(
            &world.backend,
            Body::Privacy(Privacy::V1 { after, change }),
        );
    }

    let call = ("call-private", "probe", r#"{"text":"private tool input"}"#);
    let provider = ScriptedEndpoint::start([
        Reply::calls("private answer", &[call]).with_usage(23, 5),
        Reply::stall("private partial answer"),
    ])
    .await;
    world.account.provider_url = provider.url().to_owned();
    world.account.write_state_dir(
        world.dir.path(),
        &world.backend.url,
        world.home,
    );
    let wiring = TapWiring {
        computer: world.computer(),
        sites: Reach::Public,
    };
    let running = Running::start_with_gates(
        world.start_config().await,
        &wiring,
        ReleaseGates {
            incognito: true,
            ..ReleaseGates::default()
        },
        None,
    )
    .await
    .unwrap();
    world.prompt_saved(&running).await;
    world.read_by(&running).await;
    let home = &running.home;
    let before_log = world.backend.log();
    let before_disk = disk(world.dir.path());
    let before_memory = home.log.read(|model| home.log.memory(model));
    let before_writes = world.computer.writes();
    let before_execs = world.computer.execs().len();
    let (diagnostics, _capture) = test_utils::Lines::capture();
    trace_probe("public diagnostic");

    let private = home.incognito.as_ref().unwrap().with_tool(Arc::new(Probe));
    let model = home.tap.default_model().clone();
    let turn = open_turn(model.clone(), world.device.writer);
    let chat = turn.chat;
    let mut path = turn.path.clone();
    let mut ctl = TurnControl::new().0;
    let end = tokio::time::timeout(
        PATIENCE,
        private.run(turn, cache(), &mut ctl, |out| {
            if let Output::Node(node) = out {
                path.push(node);
            }
        }),
    )
    .await
    .unwrap()
    .unwrap();
    let TurnEnd::Approval { call } = end else {
        panic!("Expected an approval, got {end:?}");
    };
    assert!(matches!(
        path.last(),
        Some(Node { id, payload: Payload::ToolCall { gate: Some(Gate::Approval), .. }, .. })
            if *id == call
    ));
    assert_eq!(world.backend.log(), before_log);

    let turn = Input {
        chat,
        effort: None,
        model: model.clone(),
        path,
    };
    let (mut ctl, handle) = TurnControl::new();
    let approval = Approval {
        node: NodeId::from_array([6; 16]),
        call,
        allow: true,
        sig: None,
    };
    assert!(handle.approve(approval.clone()));
    let mut continued = Vec::new();
    let mut stopped_item = None;
    let end = tokio::time::timeout(
        PATIENCE,
        private.run(turn, cache(), &mut ctl, |out| match out {
            Output::Delta(item, DeltaField::Text, text)
                if text == "private partial answer" =>
            {
                assert!(handle.stop());
                stopped_item = Some(item);
            }
            Output::Node(node) => continued.push(node),
            Output::Delta(..) => (),
        }),
    )
    .await
    .unwrap();
    assert_eq!(end, Ok(TurnEnd::Stopped));
    assert!(stopped_item.is_some());
    assert!(matches!(
        &continued[0],
        Node { id, payload: Payload::Approval { allow: true, .. }, .. }
            if *id == approval.node
    ));
    assert!(matches!(
        &continued[1].payload,
        Payload::ToolResult { output, is_error: false, .. }
            if output == &[Part::Text { text: "private tool output".to_owned() }]
    ));
    assert_eq!(continued[1].parent, Some(approval.node));

    let mut image_turn = open_turn(model.clone(), world.device.writer);
    let Payload::User { attachments, .. } = &mut image_turn.path[0].payload
    else {
        unreachable!();
    };
    attachments.push(BlobRef {
        hash: BlobHash::from_array([9; 32]),
        name: Some("private attachment.png".to_owned()),
        media_type: "image/png".to_owned(),
        size: 20,
        rest: Default::default(),
    });
    assert_eq!(
        private
            .run(image_turn, cache(), &mut ctl, |_| panic!(
                "Unexpected output"
            ))
            .await,
        Err(Failed::Attachment)
    );

    let captures = provider.requests();
    assert_eq!(captures.len(), 2);
    for request in &captures {
        assert_eq!(request["prompt_cache_key"], "2a".repeat(16));
        assert_eq!(request["user_cache_secret"], "2b".repeat(32));
        assert!(
            request["messages"]
                .to_string()
                .contains("private title and input")
        );
        let system = request["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains("A shared note the model can read"));
        assert!(!request["tools"].to_string().contains("remember"));
    }

    assert_eq!(world.backend.log(), before_log);
    assert_eq!(home.log.read(|model| home.log.memory(model)), before_memory);
    assert!(home.log.read(|model| model.chat(&chat).is_none()));
    assert_eq!(disk(world.dir.path()), before_disk);
    assert_eq!(world.computer.writes(), before_writes);
    assert_eq!(world.computer.execs().len(), before_execs);
    let diagnostics = diagnostics.lines().join("\n");
    assert!(diagnostics.contains("public diagnostic"));
    assert!(!diagnostics.contains("private tool input"));
    running.stop().await;
    assert_eq!(world.backend.log(), before_log);
    assert!(world.backend.slow().is_empty());
    assert_eq!(
        world.backend.usage(),
        [UsageReport {
            home: world.home,
            models: BTreeMap::from([(
                model,
                Usage {
                    input_tokens: 23,
                    output_tokens: 5,
                    cached_tokens: 0,
                },
            )]),
        }]
    );
}

fn open_turn(model: ModelId, author: WriterId) -> Input {
    let chat = chat_id();
    let user = Node {
        chat,
        id: NodeId::from_array([5; 16]),
        parent: None,
        re: None,
        at: 0,
        payload: Payload::User {
            text: "private title and input".to_owned(),
            attachments: Vec::new(),
            author,
            from: None,
            tz: None,
        },
        harness: None,
    };
    Input {
        chat,
        path: vec![user],
        model,
        effort: None,
    }
}

fn cache() -> Cache {
    Cache {
        key: [42; 16],
        namespace: [43; 32],
    }
}

fn disk(path: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let path = entry.path();
        if kind.is_dir() {
            files.extend(disk(&path));
        } else if kind.is_file() {
            files.insert(path.clone(), fs::read(path).unwrap());
        }
    }
    files
}

struct Probe;

fn trace_probe(text: &str) {
    tracing::warn!("Probe saw {text}");
}

#[async_trait]
impl Tool for Probe {
    fn name(&self) -> &str {
        "probe"
    }

    fn description(&self) -> &str {
        "Return a test value."
    }

    fn schema(&self) -> Value {
        json!({ "type": "object", "properties": { "text": { "type": "string" } } })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        Some(Gate::Approval)
    }

    async fn run(
        &self,
        input: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let text = input["text"].as_str().unwrap();
        assert_eq!(text, "private tool input");
        trace_probe(text);
        Ok("private tool output".to_owned())
    }
}
