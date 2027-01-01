mod actions;
mod browser;
mod cards;
mod title;
mod tools;

use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ExtendedColorType, ImageEncoder, codecs::png::PngEncoder};
use lexe_bot_agent::{
    harness::{Approval, SinkError, TurnHandle},
    test_utils::endpoint::Reply,
    tools::{Tool, ToolContext, ToolError},
};
use lexe_bot_core::{
    api::{LogEntry, UsageReport},
    ids::{BlobHash, WriterId},
    log::{
        BlobRef, Gate, Mode, Privacy, PrivacyChange, Usage,
        model::{Chat, memory::HomeMemory},
    },
    session::{
        Abilities, IncognitoCache, IncognitoEvent, IncognitoImage,
        IncognitoOutcome, IncognitoPath, IncognitoPrivacy, IncognitoRefusal,
        IncognitoRequest, IncognitoRun, MAX_INCOGNITO_MESSAGE_LEN,
        MAX_INCOGNITO_PATH_LEN, ToHome,
    },
};
use lexe_byte_array::ByteArray;
use lexe_crypto::ed25519;
use serde_json::{Value, json};

use super::{sessions::RelayClient, *};
use crate::{
    browser::private::Folders,
    home::Home,
    incognito::{Output, Permit},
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

    let private = home.incognito.as_ref().unwrap();
    private.add_tool(Arc::new(Probe));
    let model = home.tap.default_model().clone();
    let (turn, user) = open_turn(home, world.device.writer);
    let chat = turn.chat;
    let permit = reserve(home, &turn).unwrap();
    let mut output = TestOutput::default();
    let mut ctl = TurnControl::new().0;
    let end = tokio::time::timeout(
        PATIENCE,
        private.run(
            &permit,
            turn.clone(),
            text_path(vec![user.clone()]),
            &mut ctl,
            &mut output,
        ),
    )
    .await
    .unwrap()
    .unwrap();
    let mut path = vec![user];
    path.extend(output.nodes);
    let TurnEnd::Approval { call } = end else {
        panic!("Expected an approval, got {end:?}");
    };
    assert!(matches!(
        path.last(),
        Some(Node { id, payload: Payload::ToolCall { gate: Some(Gate::Approval), .. }, .. })
            if *id == call
    ));
    assert_eq!(world.backend.log(), before_log);

    let (mut ctl, handle) = TurnControl::new();
    let approval = Approval {
        node: NodeId::from_array([6; 16]),
        call,
        allow: true,
        sig: None,
    };
    assert!(handle.approve(approval.clone()));
    let mut output = TestOutput {
        stop: Some(handle),
        ..TestOutput::default()
    };
    let end = tokio::time::timeout(
        PATIENCE,
        private.run(&permit, turn, text_path(path), &mut ctl, &mut output),
    )
    .await
    .unwrap();
    assert_eq!(end, Ok(TurnEnd::Stopped));
    assert!(output.stopped);
    let continued = output.nodes;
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

    let (image_turn, mut user) = open_turn(home, world.device.writer);
    let Payload::User { attachments, .. } = &mut user.payload else {
        unreachable!();
    };
    attachments.push(BlobRef {
        hash: BlobHash::from_array([9; 32]),
        name: Some("private attachment.png".to_owned()),
        media_type: "image/png".to_owned(),
        size: 20,
        rest: Default::default(),
    });
    let mut output = TestOutput::default();
    assert_eq!(
        private
            .run(
                &permit,
                image_turn,
                text_path(vec![user]),
                &mut ctl,
                &mut output,
            )
            .await,
        Err(IncognitoRefusal::Attachment)
    );
    assert!(output.nodes.is_empty());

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

pub(super) fn open_turn(home: &Home, author: WriterId) -> (IncognitoRun, Node) {
    let chat = chat_id();
    let id = NodeId::from_rng(&mut SysRng::new());
    let tz = Some("America/Los_Angeles".to_owned());
    let user = Node {
        chat,
        id,
        parent: None,
        re: None,
        at: 0,
        payload: Payload::User {
            text: "private title and input".to_owned(),
            attachments: Vec::new(),
            author,
            from: None,
            tz: tz.clone(),
        },
        harness: None,
    };
    let model = home.tap.default_model().clone();
    let level = home.tap.authorize(&model).unwrap();
    let revision = home.log.read(|account| account.privacy().revision);
    let turn = IncognitoRun {
        chat,
        turn: id,
        model,
        effort: None,
        privacy: IncognitoPrivacy {
            level,
            revision: IncognitoPrivacy::revision(revision),
            confirmed: true,
        },
        tz,
        cache: IncognitoCache {
            key: [42; 16],
            namespace: [43; 32],
        },
    };
    (turn, user)
}

/// Holds `run`'s chat for it, unless it has a run.
fn reserve(home: &Home, run: &IncognitoRun) -> Option<Permit> {
    let private = home.incognito.as_ref().unwrap();
    private.reserve(0, run.chat, run.turn)
}

fn is_free(home: &Home, run: &IncognitoRun) -> bool {
    reserve(home, run).is_some()
}

#[derive(Default)]
struct TestOutput {
    nodes: Vec<Node>,
    stop: Option<TurnHandle>,
    stopped: bool,
}

#[async_trait]
impl Output for TestOutput {
    fn delta(&mut self, _: NodeId, field: DeltaField, text: String) {
        if field == DeltaField::Text
            && text == "private partial answer"
            && let Some(stop) = self.stop.take()
        {
            assert!(stop.stop());
            self.stopped = true;
        }
    }

    async fn node(&mut self, node: Node) -> Result<(), SinkError> {
        self.nodes.push(node);
        Ok(())
    }

    async fn picture(
        &mut self,
        _: BlobHash,
        _: Vec<u8>,
    ) -> Result<(), SinkError> {
        panic!("No tool here shows a picture");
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

#[tokio::test]
async fn a_private_session_keeps_its_turn_and_approval_to_itself() {
    let mut world = World::new(HomeKind::Machine).await;
    model_sees_images(&world);
    let (provider, running) = start_session_home(
        &mut world,
        true,
        [
            Reply::calls("private answer", &[PROBE_CALL]).with_usage(23, 5),
            Reply::stall("private partial answer"),
        ],
    )
    .await;
    let home = &running.home;
    let mut owner = connect(&world, true).await;
    let mut other = connect(&world, true).await;
    let mut old = connect(&world, false).await;
    assert!(capable(&mut owner).await);
    assert!(capable(&mut other).await);
    assert!(!capable(&mut old).await);
    let before = Saved::read(&world, home);
    let (diagnostics, _capture) = test_utils::Lines::capture();
    trace_probe("public diagnostic");

    let (run, user) = open_turn(home, world.device.writer);
    let chat = run.chat;
    other.send(ToHome::Watch { chat: Some(chat) }).await;
    ordinary(&mut other, chat).await;
    let images = [png(user.id, [11, 42, 93]), png(user.id, [72, 36, 4])];
    let urls = images.each_ref().map(image_url);
    let mut path = IncognitoPath {
        nodes: vec![user],
        images: images.to_vec(),
    };
    run_images(&mut owner, &run, path.clone()).await;
    let mut streamed = false;
    let (call, receipt) = loop {
        match private_event(&mut owner).await {
            IncognitoEvent::Delta {
                chat: seen, turn, ..
            } => {
                assert_eq!((seen, turn), (chat, run.turn));
                streamed = true;
            }
            IncognitoEvent::Node {
                chat: seen,
                turn,
                node,
            } => {
                assert_eq!((seen, turn), (chat, run.turn));
                path.nodes.push(node);
            }
            IncognitoEvent::Finished {
                outcome: IncognitoOutcome::Approval { call, receipt },
                ..
            } => break (call, receipt),
            event => panic!("Expected an approval, got {event:?}"),
        }
    };
    assert!(streamed);
    assert_eq!(path.nodes.last().unwrap().id, call);
    assert!(!home.in_use.working(Instant::now()));
    ordinary(&mut other, chat).await;

    approve_path(&mut other, &run, &path, call, receipt).await;
    refused(&mut other, IncognitoRefusal::Approval).await;

    let mut changed = path.clone();
    let Payload::User { text, .. } = &mut changed.nodes[0].payload else {
        unreachable!();
    };
    text.push_str(" edited");
    approve_path(&mut owner, &run, &changed, call, receipt).await;
    refused(&mut owner, IncognitoRefusal::Approval).await;

    let mut changed = path.clone();
    changed.images[0].data = png(changed.images[0].node, [55, 33, 99]).data;
    approve_path(&mut owner, &run, &changed, call, receipt).await;
    refused(&mut owner, IncognitoRefusal::Approval).await;
    assert_eq!(provider.requests().len(), 1);
    assert_eq!(Saved::read(&world, home), before);

    approve_path(&mut owner, &run, &path, call, receipt).await;
    let mut got_result = false;
    let mut streamed_partial = false;
    while !got_result || !streamed_partial {
        match private_event(&mut owner).await {
            IncognitoEvent::Node { node, .. } => {
                if let Payload::ToolResult { output, .. } = node.payload {
                    assert_eq!(
                        output,
                        [Part::Text {
                            text: "private tool output".to_owned()
                        }]
                    );
                    got_result = true;
                }
            }
            IncognitoEvent::Delta {
                field: DeltaField::Text,
                text,
                ..
            } if text == "private partial answer" => streamed_partial = true,
            IncognitoEvent::Delta { .. } => (),
            event => panic!("Expected an active turn, got {event:?}"),
        }
    }
    run_path(&mut other, &run, &path.nodes[..1]).await;
    refused(&mut other, IncognitoRefusal::Busy).await;
    send(
        &mut owner,
        IncognitoRequest::Stop {
            chat,
            turn: run.turn,
        },
    )
    .await;
    finished(&mut owner, IncognitoOutcome::Stopped).await;

    approve_path(&mut owner, &run, &path, call, receipt).await;
    refused(&mut owner, IncognitoRefusal::Approval).await;
    ordinary(&mut other, chat).await;
    ordinary(&mut old, chat).await;
    assert_eq!(Saved::read(&world, home), before);
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    for request in &requests {
        assert_eq!(image_urls(request).collect::<Vec<_>>(), urls);
    }
    let lines = diagnostics.lines().join("\n");
    assert!(lines.contains("public diagnostic"));
    assert!(!lines.contains("private "));
    assert!(urls.iter().all(|url| !lines.contains(url)));
    running.stop().await;
    assert_eq!(world.backend.log(), before.log);
    assert!(world.backend.slow().is_empty());
}

#[tokio::test]
async fn refused_private_images_leave_no_copy() {
    let mut world = World::new(HomeKind::Machine).await;
    model_sees_images(&world);
    let (provider, running) = start_session_home(&mut world, true, []).await;
    let home = &running.home;
    let mut device = connect(&world, true).await;
    assert!(capable(&mut device).await);
    let before = Saved::read(&world, home);
    let (diagnostics, _capture) = test_utils::Lines::capture();
    trace_probe("public diagnostic");
    let (run, user) = open_turn(home, world.device.writer);
    let mut mismatched = png(user.id, [42, 81, 3]);
    mismatched.media_type = "image/jpeg".to_owned();
    let mut oversized = png(user.id, [15, 44, 75]);
    // Replace the signature and IHDR with one for an 8000 by 5000 RGB image.
    let header = STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAH0AAABOICAIAAACziMwO")
        .unwrap();
    oversized.data[..header.len()].copy_from_slice(&header);
    let mut unlinked = png(user.id, [34, 41, 58]);
    unlinked.node = NodeId::from_rng(&mut SysRng::new());
    for (image, bad_link) in
        [(mismatched, false), (oversized, false), (unlinked, true)]
    {
        let encoded = STANDARD.encode(&image.data);
        run_images(
            &mut device,
            &run,
            IncognitoPath {
                nodes: vec![user.clone()],
                images: vec![image],
            },
        )
        .await;
        if bad_link {
            refused(&mut device, IncognitoRefusal::Path).await;
        } else {
            finished(
                &mut device,
                IncognitoOutcome::Failed {
                    why: IncognitoRefusal::Attachment,
                },
            )
            .await;
        }
        assert_eq!(Saved::read(&world, home), before);
        let lines = diagnostics.lines().join("\n");
        assert!(lines.contains("public diagnostic"));
        assert!(!lines.contains(&encoded));
        assert!(!lines.contains("private title and input"));
    }
    ordinary(&mut device, run.chat).await;
    assert!(provider.requests().is_empty());
    running.stop().await;
}

#[tokio::test]
async fn a_closed_gate_refuses_private_requests() {
    let mut world = World::new(HomeKind::Machine).await;
    let (provider, running) = start_session_home(&mut world, false, []).await;
    let home = &running.home;
    let mut device = connect(&world, true).await;
    let before = Saved::read(&world, home);
    assert!(!capable(&mut device).await);
    let (run, _) = open_turn(home, world.device.writer);
    ordinary(&mut device, run.chat).await;
    send(
        &mut device,
        IncognitoRequest::Run {
            transfer: run.turn,
            run,
        },
    )
    .await;
    refused(&mut device, IncognitoRefusal::Unsupported).await;
    assert_eq!(Saved::read(&world, home), before);
    assert!(provider.requests().is_empty());
    running.stop().await;
}

#[tokio::test]
async fn a_session_checks_path_order_and_size_as_it_arrives() {
    let mut world = World::new(HomeKind::Machine).await;
    let (provider, running) = start_session_home(&mut world, true, []).await;
    let before = Saved::read(&world, &running.home);
    let mut device = connect(&world, true).await;
    assert!(capable(&mut device).await);
    let (run, user) = open_turn(&running.home, world.device.writer);
    let transfer = run.turn;

    let event = piece(&mut device, transfer, 0, vec![b'x'], false).await;
    assert_eq!(event, IncognitoEvent::PathTaken { transfer, taken: 1 });
    send(
        &mut device,
        IncognitoRequest::Run {
            transfer,
            run: run.clone(),
        },
    )
    .await;
    refused(&mut device, IncognitoRefusal::Path).await;
    assert_eq!(
        piece(&mut device, transfer, 1, vec![b'x'], true).await,
        IncognitoEvent::PathRefused {
            transfer,
            why: IncognitoRefusal::Path
        }
    );

    let mut out_of_order = user.clone();
    out_of_order.parent = Some(transfer);
    run_path(&mut device, &run, &[out_of_order]).await;
    refused(&mut device, IncognitoRefusal::Path).await;

    let mut pixels = vec![0_u8; 640 * 540 * 3];
    let mut random = 5_u32;
    for pixel in &mut pixels {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *pixel = (random >> 24) as u8;
    }
    let image = IncognitoImage {
        node: user.id,
        media_type: "image/png".to_owned(),
        data: encode_png(&pixels, 640, 540),
    };
    let path = IncognitoPath {
        nodes: vec![user],
        images: vec![image; 10],
    };
    let json = serde_json::to_vec(&path).unwrap();
    let oversized = json[..MAX_INCOGNITO_MESSAGE_LEN * 3 / 4].to_vec();
    assert_eq!(
        piece(&mut device, transfer, 0, oversized, false).await,
        IncognitoEvent::PathRefused {
            transfer,
            why: IncognitoRefusal::TooLarge
        }
    );

    let mut encoded = 0;
    let mut offset = 0;
    for data in json.chunks(700 * 1024) {
        let next = offset + data.len();
        let request = ToHome::Incognito {
            request: IncognitoRequest::Path {
                transfer,
                offset,
                data: data.to_vec(),
                last: next == json.len(),
            },
        };
        let len = serde_json::to_vec(&request).unwrap().len();
        assert!(len <= MAX_INCOGNITO_MESSAGE_LEN);
        encoded += len;
        device.send(request).await;
        let reply = private_event(&mut device).await;
        if encoded > MAX_INCOGNITO_PATH_LEN {
            assert!(next < json.len());
            assert_eq!(
                reply,
                IncognitoEvent::PathRefused {
                    transfer,
                    why: IncognitoRefusal::TooLarge
                }
            );
            break;
        }
        offset = next;
        assert_eq!(
            reply,
            IncognitoEvent::PathTaken {
                transfer,
                taken: offset
            }
        );
    }
    assert!(encoded > MAX_INCOGNITO_PATH_LEN);

    assert_eq!(Saved::read(&world, &running.home), before);
    assert!(provider.requests().is_empty());
    running.stop().await;
}

#[tokio::test]
async fn a_lost_session_discards_its_run_transfer_and_receipt() {
    let mut world = World::new(HomeKind::Machine).await;
    model_sees_images(&world);
    let (provider, running) = start_session_home(
        &mut world,
        true,
        [
            Reply::calls("private answer", &[PROBE_CALL]),
            Reply::stall("private partial answer"),
        ],
    )
    .await;
    let home = &running.home;
    let mut owner = connect(&world, true).await;
    let mut runner = connect(&world, true).await;
    assert!(capable(&mut owner).await);
    assert!(capable(&mut runner).await);
    let before = Saved::read(&world, home);
    let (diagnostics, _capture) = test_utils::Lines::capture();
    trace_probe("public diagnostic");

    let (gated, user) = open_turn(home, world.device.writer);
    let mut path = vec![user];
    run_path(&mut owner, &gated, &path).await;
    let (call, receipt) = loop {
        match private_event(&mut owner).await {
            IncognitoEvent::Node { node, .. } => path.push(node),
            IncognitoEvent::Delta { .. } => (),
            IncognitoEvent::Finished {
                outcome: IncognitoOutcome::Approval { call, receipt },
                ..
            } => break (call, receipt),
            event => panic!("Expected approval, got {event:?}"),
        }
    };

    let (run, user) = open_turn(home, world.device.writer);
    let image = png(user.id, [51, 125, 64]);
    let url = image_url(&image);
    run_images(
        &mut runner,
        &run,
        IncognitoPath {
            nodes: vec![user],
            images: vec![image],
        },
    )
    .await;
    loop {
        if matches!(
            private_event(&mut runner).await,
            IncognitoEvent::Delta { .. }
        ) {
            break;
        }
    }
    assert!(home.in_use.working(Instant::now()));
    let transfer = run.turn;
    assert_eq!(
        piece(&mut runner, transfer, 0, vec![b'x'], false).await,
        IncognitoEvent::PathTaken { transfer, taken: 1 }
    );
    drop(runner);
    world
        .until("the stranded turn to drop", |_| {
            (!home.in_use.working(Instant::now())).then_some(())
        })
        .await;

    runner = connect(&world, true).await;
    assert!(capable(&mut runner).await);
    assert_eq!(
        piece(&mut runner, transfer, 1, vec![b'y'], true).await,
        IncognitoEvent::PathRefused {
            transfer,
            why: IncognitoRefusal::Path
        }
    );
    assert_eq!(Saved::read(&world, home), before);
    running.stop().await;

    world
        .until("the old relay connection to close", |_| {
            (!world.backend.relay_connected(&world.home)).then_some(())
        })
        .await;
    let restarted = wire_home(&world, true).await;
    let restarted_before = Saved::read(&world, &restarted.home);
    let mut next = connect(&world, true).await;
    assert!(capable(&mut next).await);
    approve(&mut next, &gated, &path, call, receipt).await;
    refused(&mut next, IncognitoRefusal::Approval).await;
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(image_urls(&requests[1]).collect::<Vec<_>>(), [url.as_str()]);
    let lines = diagnostics.lines().join("\n");
    assert!(lines.contains("public diagnostic"));
    assert!(!lines.contains(&url));
    assert!(!lines.contains("private title and input"));
    assert_eq!(Saved::read(&world, &restarted.home), restarted_before);
    restarted.stop().await;
}

#[tokio::test]
async fn private_requests_refuse_saved_references_and_stale_privacy() {
    let mut world = World::new(HomeKind::Machine).await;
    let (provider, running) = start_session_home(
        &mut world,
        true,
        [Reply::calls("private answer", &[PROBE_CALL])],
    )
    .await;
    let home = &running.home;
    let mut device = connect(&world, true).await;
    assert!(capable(&mut device).await);
    let saved_chat = chat_id();
    world.write_as_home(vec![Body::Chat {
        chat: saved_chat,
        home: world.home,
        title: "Saved".to_owned(),
        model: None,
        effort: None,
        level: None,
        re: None,
    }]);
    world.read_by(&running).await;
    assert!(home.log.read(|model| model.has_chat(&saved_chat)));
    let before = Saved::read(&world, home);

    let (mut run, mut user) = open_turn(home, world.device.writer);
    run.chat = saved_chat;
    user.chat = saved_chat;
    run_path(&mut device, &run, &[user]).await;
    finished(
        &mut device,
        IncognitoOutcome::Failed {
            why: IncognitoRefusal::Path,
        },
    )
    .await;

    let (run, mut user) = open_turn(home, world.device.writer);
    let Payload::User { attachments, .. } = &mut user.payload else {
        unreachable!();
    };
    attachments.push(BlobRef {
        hash: BlobHash::from_array([9; 32]),
        name: Some("example.png".to_owned()),
        media_type: "image/png".to_owned(),
        size: 12,
        rest: Default::default(),
    });
    run_path(&mut device, &run, &[user]).await;
    refused(&mut device, IncognitoRefusal::Attachment).await;
    assert_eq!(Saved::read(&world, home), before);

    let (mut missing, user) = open_turn(home, world.device.writer);
    missing.model = ModelId::from("unknown-model");
    run_path(&mut device, &missing, &[user]).await;
    finished(
        &mut device,
        IncognitoOutcome::Failed {
            why: IncognitoRefusal::Model,
        },
    )
    .await;
    assert!(provider.requests().is_empty());

    let (run, user) = open_turn(home, world.device.writer);
    let mut path = vec![user];
    run_path(&mut device, &run, &path).await;
    let (call, receipt) = loop {
        match private_event(&mut device).await {
            IncognitoEvent::Node { node, .. } => path.push(node),
            IncognitoEvent::Delta { .. } => (),
            IncognitoEvent::Finished {
                outcome: IncognitoOutcome::Approval { call, receipt },
                ..
            } => break (call, receipt),
            event => panic!("Expected approval, got {event:?}"),
        }
    };
    let (next, user) = open_turn(home, world.device.writer);
    let after = world.model().privacy().revision;
    world.device.write(
        &world.backend,
        Body::Privacy(Privacy::V1 {
            after,
            change: PrivacyChange::TeeOnly(true),
        }),
    );
    world.read_by(&running).await;
    assert!(home.log.read(|model| model.privacy().tee_only));
    let before = Saved::read(&world, home);
    approve(&mut device, &run, &path, call, receipt).await;
    finished(
        &mut device,
        IncognitoOutcome::Failed {
            why: IncognitoRefusal::Model,
        },
    )
    .await;
    run_path(&mut device, &next, &[user]).await;
    finished(
        &mut device,
        IncognitoOutcome::Failed {
            why: IncognitoRefusal::Model,
        },
    )
    .await;
    assert_eq!(provider.requests().len(), 1);
    assert_eq!(Saved::read(&world, home), before);
    running.stop().await;
}

/// In every private text of the tests of actions, cards, titles and tools.
const PRIVATE: &str = "quokka";

const PROBE_CALL: (&str, &str, &str) =
    ("call-private", "probe", r#"{"text":"private tool input"}"#);

pub(super) fn model_sees_images(world: &World) {
    let mut provider = models::provider("glm-5.3", &["glm-5.3", "kimi-k3"]);
    provider.sees_images.push(provider.default_model.clone());
    world.backend.set_provider(provider);
}

fn encode_png(pixels: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut data = Vec::new();
    PngEncoder::new(&mut data)
        .write_image(pixels, width, height, ExtendedColorType::Rgb8)
        .unwrap();
    data
}

pub(super) fn png(node: NodeId, pixel: [u8; 3]) -> IncognitoImage {
    IncognitoImage {
        node,
        media_type: "image/png".to_owned(),
        data: encode_png(&pixel, 1, 1),
    }
}

pub(super) fn image_url(image: &IncognitoImage) -> String {
    let media = &image.media_type;
    let data = STANDARD.encode(&image.data);
    format!("data:{media};base64,{data}")
}

pub(super) fn image_urls(request: &Value) -> impl Iterator<Item = &str> {
    request["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|message| message["content"].as_array())
        .flatten()
        .filter_map(|part| part["image_url"]["url"].as_str())
}

/// Has the home's model answer with `replies`, and its account share memory
/// with any model.
async fn script(
    world: &mut World,
    replies: impl IntoIterator<Item = Reply>,
) -> ScriptedEndpoint {
    memory::set_memory(world, "A shared note the model can read");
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
    let provider = ScriptedEndpoint::start(replies).await;
    world.account.provider_url = provider.url().to_owned();
    if world.kind == HomeKind::Machine {
        world.account.write_state_dir(
            world.dir.path(),
            &world.backend.url,
            world.home,
        );
    }
    provider
}

async fn start_session_home(
    world: &mut World,
    enabled: bool,
    replies: impl IntoIterator<Item = Reply>,
) -> (ScriptedEndpoint, Running) {
    let provider = script(world, replies).await;
    let running = wire_home(world, enabled).await;
    (provider, running)
}

async fn wire_home(world: &World, enabled: bool) -> Running {
    let wiring = TapWiring {
        computer: world.computer(),
        sites: Reach::Public,
    };
    wire(world, world.start_config().await, &wiring, enabled).await
}

/// Starts the home from `start`, its incognito chats with [`Probe`] too.
async fn wire(
    world: &World,
    start: Start,
    wiring: &TapWiring,
    enabled: bool,
) -> Running {
    let gates = ReleaseGates {
        incognito: enabled,
        ..ReleaseGates::default()
    };
    let running = Running::start_with_gates(start, wiring, gates, None)
        .await
        .unwrap();
    if !world.has_computer {
        // It writes nothing until a device says how far it read.
        chat_only::vouch(&running, None);
    }
    world.prompt_saved(&running).await;
    world.read_by(&running).await;
    if let Some(private) = &running.home.incognito {
        private.add_tool(Arc::new(Probe));
    }
    running
}

pub(super) async fn connect(
    world: &World,
    reads_incognito: bool,
) -> RelayClient {
    let own_key = world.device.own_key.as_ref().unwrap();
    let key = ed25519::KeyPair::from_seed(own_key.secret_key());
    RelayClient::connect_with(
        world,
        key,
        Abilities {
            reads_incognito,
            ..Abilities::default()
        },
    )
    .await
}

pub(super) async fn capable(device: &mut RelayClient) -> bool {
    device
        .message(|message| match message {
            ToClient::Status { incognito, .. } => Some(*incognito),
            _ => None,
        })
        .await
}

async fn ordinary(device: &mut RelayClient, chat: ChatId) {
    device
        .send(ToHome::ListFiles {
            request: 19,
            path: String::new(),
            after: None,
        })
        .await;
    device
        .message(|message| match message {
            ToClient::Files { request: 19, .. } => Some(()),
            ToClient::Incognito { .. } =>
                panic!("A different device got a private event"),
            ToClient::Delta { chat: seen, .. }
            | ToClient::Item { chat: seen, .. }
                if *seen == chat =>
                panic!("Private output reached the hub"),
            ToClient::Status { runs, .. } => {
                assert!(!runs.iter().any(|run| run.chat == chat));
                None
            }
            _ => None,
        })
        .await;
}

async fn private_event(device: &mut RelayClient) -> IncognitoEvent {
    device
        .message(|message| match message {
            ToClient::Incognito { event } => Some(event.clone()),
            _ => None,
        })
        .await
}

async fn send(device: &mut RelayClient, request: IncognitoRequest) {
    device.send(ToHome::Incognito { request }).await;
}

async fn piece(
    device: &mut RelayClient,
    transfer: NodeId,
    offset: usize,
    data: Vec<u8>,
    last: bool,
) -> IncognitoEvent {
    send(
        device,
        IncognitoRequest::Path {
            transfer,
            offset,
            data,
            last,
        },
    )
    .await;
    private_event(device).await
}

fn text_path(nodes: Vec<Node>) -> IncognitoPath {
    IncognitoPath {
        nodes,
        images: Vec::new(),
    }
}

async fn path_to(device: &mut RelayClient, path: &IncognitoPath) -> NodeId {
    let transfer = NodeId::from_rng(&mut SysRng::new());
    let json = serde_json::to_vec(path).unwrap();
    let mut offset = 0;
    for data in json.chunks(json.len().div_ceil(2).min(700 * 1024)) {
        let next = offset + data.len();
        let reply =
            piece(device, transfer, offset, data.to_vec(), next == json.len())
                .await;
        assert_eq!(
            reply,
            IncognitoEvent::PathTaken {
                transfer,
                taken: next
            }
        );
        offset = next;
    }
    transfer
}

pub(super) async fn run_path(
    device: &mut RelayClient,
    run: &IncognitoRun,
    nodes: &[Node],
) {
    run_images(device, run, text_path(nodes.to_vec())).await;
}

pub(super) async fn run_images(
    device: &mut RelayClient,
    run: &IncognitoRun,
    path: IncognitoPath,
) {
    let transfer = path_to(device, &path).await;
    send(
        device,
        IncognitoRequest::Run {
            transfer,
            run: run.clone(),
        },
    )
    .await;
}

async fn approve(
    device: &mut RelayClient,
    run: &IncognitoRun,
    nodes: &[Node],
    call: NodeId,
    receipt: NodeId,
) {
    approve_path(device, run, &text_path(nodes.to_vec()), call, receipt).await;
}

async fn approve_path(
    device: &mut RelayClient,
    run: &IncognitoRun,
    path: &IncognitoPath,
    call: NodeId,
    receipt: NodeId,
) {
    answer(device, run, path, call, receipt, true, None).await;
}

/// Answers the call that waits at the end of `path` with `allow` and `sig`.
async fn answer(
    device: &mut RelayClient,
    run: &IncognitoRun,
    path: &IncognitoPath,
    call: NodeId,
    receipt: NodeId,
    allow: bool,
    sig: Option<ed25519::Signature>,
) {
    let transfer = path_to(device, path).await;
    send(
        device,
        IncognitoRequest::Approve {
            transfer,
            run: run.clone(),
            call,
            receipt,
            allow,
            sig,
        },
    )
    .await;
}

async fn refused(device: &mut RelayClient, expected: IncognitoRefusal) {
    let event = private_event(device).await;
    assert!(
        matches!(event, IncognitoEvent::Refused { why, .. } if why == expected),
        "{event:?}"
    );
}

pub(super) async fn finished(
    device: &mut RelayClient,
    expected: IncognitoOutcome,
) {
    loop {
        match private_event(device).await {
            IncognitoEvent::Node { .. } | IncognitoEvent::Delta { .. } => (),
            IncognitoEvent::Finished { outcome, .. } => {
                assert_eq!(outcome, expected);
                return;
            }
            event => panic!("Expected a turn outcome, got {event:?}"),
        }
    }
}

/// Reads `device`'s events to the turn's outcome, adding its nodes to
/// `path`.
async fn outcome(
    device: &mut RelayClient,
    path: &mut Vec<Node>,
) -> IncognitoOutcome {
    loop {
        match private_event(device).await {
            IncognitoEvent::Node { node, .. } => path.push(node),
            IncognitoEvent::Delta { .. } => (),
            IncognitoEvent::Finished { outcome, .. } => return outcome,
            _ => panic!("Expected a turn's events"),
        }
    }
}

/// Reads `device`'s events until `text` streams, adding nodes to `path`.
async fn until_text(
    device: &mut RelayClient,
    text: &str,
    path: &mut Vec<Node>,
) {
    loop {
        match private_event(device).await {
            IncognitoEvent::Node { node, .. } => path.push(node),
            IncognitoEvent::Delta { text: seen, .. } if seen == text => return,
            IncognitoEvent::Delta { .. } => (),
            IncognitoEvent::Finished { outcome, .. } =>
                panic!("Ended early: {outcome:?}"),
            _ => panic!("Expected a turn's events"),
        }
    }
}

async fn stop(device: &mut RelayClient, run: &IncognitoRun) {
    let IncognitoRun { chat, turn, .. } = *run;
    send(device, IncognitoRequest::Stop { chat, turn }).await;
}

/// Checks that `diagnostics`, which hold the public line, hold nothing
/// private.
fn no_private(diagnostics: &test_utils::Lines) {
    let lines = diagnostics.lines();
    assert!(lines.iter().any(|line| line.contains("public diagnostic")));
    let private = lines.iter().find(|line| {
        line.contains(PRIVATE) || line.contains("private title and input")
    });
    assert_eq!(private, None);
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Saved {
    log: Vec<LogEntry>,
    blobs: BTreeMap<String, Vec<u8>>,
    blob_puts: usize,
    blob_reads: usize,
    disk: BTreeMap<PathBuf, Vec<u8>>,
    chats: Vec<Chat>,
    memory: HomeMemory,
    writes: usize,
    execs: usize,
}

impl Saved {
    pub(super) fn read(world: &World, home: &Home) -> Self {
        // The start's own command may come at any time.
        let execs = world.computer.execs();
        let execs = execs.iter();
        Self {
            log: world.backend.log(),
            blobs: world.backend.blobs(),
            blob_puts: world.backend.blob_puts(),
            blob_reads: world.backend.blob_reads(),
            disk: disk(world.dir.path()),
            chats: home.log.read(|model| model.chats().cloned().collect()),
            memory: home.log.read(|model| home.log.memory(model)),
            writes: world.computer.writes(),
            execs: execs.filter(|exec| !Folders::removes_left(exec)).count(),
        }
    }
}
