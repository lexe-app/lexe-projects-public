//! The harness against a scripted endpoint, through the OpenAI-style
//! client, and an in-memory computer.

use std::{
    future::Future,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use lexe_bot_core::{
    ids::{BlobHash, ChatId, HomeId, WriterId},
    keys::AgentSecret,
    log::{Body, Record, RecordRef, Usage},
    seal,
    session::ComputerState,
};
use lexe_byte_array::ByteArray;
use lexe_crypto::{ed25519, rng::FastRng};
use secrecy::{Secret, SecretString};
use serde_json::json;

use super::*;
use crate::{
    computer::{ExitStatus, NoComputer},
    harness::{Approval, Ask, SinkError, Steer, TurnHandle},
    provider::{Image, ResponseStream, openai::OpenAi},
    test_utils::{
        ExecOutput, Inbox, MemoryComputer, RecordingSink, SinkEvent,
        endpoint::{Reply, ScriptedEndpoint},
    },
    tools::ask::AskTool,
    uploads,
};

const MODEL: &str = "glm-5-3";
/// A model that sees images.
const SEEING: &str = "kimi-k3-1-pro";
/// The tokens a response may take.
const MAX_TOKENS: u32 = 4096;
/// The time note alone, as the summarizer reads it.
pub(super) const TIME: &str = "\n\n[Sent Thursday 1970-01-01 00:00 UTC, the \
    person's time zone is not known]";
/// The same note with the reminder, as the answering model reads it.
pub(super) const SENT: &str = "\n\n[Sent Thursday 1970-01-01 00:00 UTC, the \
    person's time zone is not known]\n[If you need a tool, say what you'll do \
    first in one short sentence, then call it in the same response. If you \
    need to ask first, lead with the question.]";

fn harness(endpoint: &ScriptedEndpoint) -> AgentHarness {
    harness_with(endpoint, tools::builtin(), None)
}

fn harness_with(
    endpoint: &ScriptedEndpoint,
    tools: Vec<Arc<dyn Tool>>,
    compact_at: Option<u64>,
) -> AgentHarness {
    let provider = Arc::new(OpenAi::new(endpoint.url(), None));
    AgentHarness::new(provider, tools, models(compact_at))
}

/// Every model with [`MAX_TOKENS`], compacted at `compact_at`: [`SEEING`]
/// sees images, and no other does.
fn models(compact_at: Option<u64>) -> Models {
    let other = ModelConfig {
        max_tokens: MAX_TOKENS,
        compact_at,
        compact_run_at: None,
        sees_images: false,
    };
    let seeing = ModelConfig {
        sees_images: true,
        ..other
    };
    Models {
        by_id: BTreeMap::from([(ModelId::from(SEEING), seeing)]),
        other,
    }
}

fn user(text: &str) -> Payload {
    Payload::User {
        text: text.to_owned(),
        attachments: Vec::new(),
        author: WriterId::from_array([0xd0; 16]),
        from: None,
        tz: None,
    }
}

/// A user node's payload of `text` that attaches `attachments`.
fn attaching(text: &str, attachments: &[BlobRef]) -> Payload {
    let mut payload = user(text);
    if let Payload::User {
        attachments: all, ..
    } = &mut payload
    {
        all.extend_from_slice(attachments);
    }
    payload
}

/// A PNG of 4 by 2 pixels, put on `computer` as an attachment, `cat.png`;
/// and its line, but for its end.
async fn cat(computer: &MemoryComputer) -> (BlobRef, Vec<u8>, String) {
    let mut png = Vec::new();
    let image = image::RgbImage::from_pixel(4, 2, image::Rgb([200, 100, 50]));
    let encoder = image::codecs::png::PngEncoder::new(&mut png);
    image.write_with_encoder(encoder).unwrap();
    let blob = BlobRef {
        hash: BlobHash::from_array([0x0a; 32]),
        name: Some("cat.png".to_owned()),
        media_type: "image/png".to_owned(),
        size: u64::try_from(png.len()).unwrap(),
        rest: Map::new(),
    };
    let path = uploads::path(&blob);
    computer.write(Path::new(&path), &png).await.unwrap();
    let size = png.len();
    let line = format!(
        "[Attached: cat.png (image/png, {size} bytes), saved at {path}"
    );
    (blob, png, line)
}

/// `path` with a user node of `text`, under id `byte…byte`, after it.
fn asked_after(path: &[Node], byte: u8, text: &str) -> Vec<Node> {
    appended(path, byte, user(text))
}

/// `path` with a node of `payload`, under id `byte…byte`, after it.
fn appended(path: &[Node], byte: u8, payload: Payload) -> Vec<Node> {
    let mut path = path.to_vec();
    path.push(Node {
        id: NodeId::from_array([byte; 16]),
        chat: ChatId::from_array([2; 16]),
        parent: path.last().map(|node| node.id),
        at: 0,
        re: None,
        payload,
        harness: None,
    });
    path
}

/// A new chat's path: a user node of `text`.
fn asked(text: &str) -> Vec<Node> {
    asked_after(&[], 0xa0, text)
}

fn turn(harness: &AgentHarness, path: Vec<Node>, mode: Mode) -> Turn {
    Turn {
        chat: ChatId::from_array([2; 16]),
        path,
        runs: BTreeMap::new(),
        prompt: harness.prompt(&[]),
        model: ModelId::from(MODEL),
        effort: None,
        mode,
        unattended: false,
        sections: Vec::new(),
    }
}

/// Runs `turn` on `computer` into `sink`, with `during` beside it, which
/// gets the turn's handle.
async fn run<F: Future<Output = ()>>(
    harness: &AgentHarness,
    turn: Turn,
    computer: &dyn Computer,
    mut sink: RecordingSink,
    during: impl FnOnce(TurnHandle) -> F,
) -> (Result<TurnEnd, HarnessError>, RecordingSink, TurnControl) {
    let (mut ctl, handle) = TurnControl::new();
    let during = during(handle);
    let run = harness.run(turn, computer, &mut sink, &mut ctl);
    let (end, ()) = tokio::join!(run, during);
    (end, sink, ctl)
}

async fn nothing(_: TurnHandle) {}

/// A ready computer with `a.txt`, whose commands print themselves.
fn computer() -> MemoryComputer {
    let computer = MemoryComputer::new(ComputerState::Ready);
    let write = computer.write(Path::new("a.txt"), b"A");
    futures_executor::block_on(write).unwrap();
    computer.on_exec(|exec| ExecOutput {
        stdout: exec.argv[2].clone().into_bytes(),
        stderr: Vec::new(),
        status: ExitStatus::Code(0),
    });
    computer
}

fn shell(command: &str) -> String {
    json!({ "command": command }).to_string()
}

fn read(path: &str) -> String {
    json!({ "path": path }).to_string()
}

/// What `sink` stored after `path`.
fn payloads(sink: &RecordingSink) -> Vec<Payload> {
    sink.finished()
        .into_iter()
        .map(|(_, payload)| payload.clone())
        .collect()
}

/// The model's message, with the scripted endpoint's usage.
fn assistant(text: &str) -> Payload {
    let usage = Usage {
        input_tokens: 100,
        output_tokens: 10,
        cached_tokens: 0,
    };
    answer(text, None, Some(usage))
}

fn answer(
    text: &str,
    reasoning: Option<&str>,
    usage: Option<Usage>,
) -> Payload {
    Payload::Assistant {
        text: text.to_owned(),
        reasoning: reasoning.map(str::to_owned),
        model: ModelId::from(MODEL),
        usage,
    }
}

fn call(id: &str, name: &str, input: &str, gate: Option<Gate>) -> Payload {
    Payload::ToolCall {
        call: id.to_owned(),
        name: name.to_owned(),
        input: input.to_owned(),
        gate,
        reason: None,
        preview: None,
    }
}

fn result(id: &str, text: &str, is_error: bool) -> Payload {
    Payload::ToolResult {
        call: id.to_owned(),
        output: vec![Part::Text {
            text: text.to_owned(),
        }],
        is_error,
    }
}

/// The messages of the request `n`, without the system prompt.
fn messages(endpoint: &ScriptedEndpoint, n: usize) -> Vec<Value> {
    let request = &endpoint.requests()[n];
    request["messages"].as_array().unwrap()[1..].to_vec()
}

fn tool_message(id: &str, text: &str) -> Value {
    json!({ "role": "tool", "tool_call_id": id, "content": text })
}

/// An assistant message that calls `calls`: `(id, name, arguments)`.
fn calling(text: &str, calls: &[(&str, &str, &str)]) -> Value {
    let calls = calls
        .iter()
        .map(|(id, name, arguments)| {
            json!({
                "id": id,
                "type": "function",
                "function": { "name": name, "arguments": arguments },
            })
        })
        .collect::<Vec<_>>();
    json!({ "role": "assistant", "content": text, "tool_calls": calls })
}

fn steer() -> Steer {
    let author = WriterId::from_array([0xd0; 16]);
    Steer {
        node: NodeId::from_array([0xf1; 16]),
        text: "Also this".to_owned(),
        attachments: Vec::new(),
        author,
        from: Some(RecordRef {
            writer: author,
            n: 7,
        }),
        tz: None,
    }
}

/// The user node of [`steer()`].
fn steered() -> Payload {
    let steer = steer();
    Payload::User {
        text: steer.text,
        attachments: steer.attachments,
        author: steer.author,
        from: steer.from,
        tz: None,
    }
}

/// Waits until `endpoint` has had `n` requests.
async fn requested(endpoint: &ScriptedEndpoint, n: usize) {
    while endpoint.requests().len() < n {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn a_turn_streams_its_reply_and_keeps_its_prompt() {
    let replies = [Reply::reasoned("Hmm", "Hello"), Reply::text("Again")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let prompt = harness.prompt(&[]);

    let path = asked("Hi");
    let turn1 = turn(&harness, path.clone(), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn1, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let one = NodeId::from_array([1; 16]);
    let Payload::Assistant { usage, .. } = assistant("") else {
        unreachable!("An answer");
    };
    let reply = answer("Hello", Some("Hmm"), usage);
    assert_eq!(
        sink.events,
        [
            SinkEvent::Begin(one),
            SinkEvent::Delta(one, DeltaField::Reasoning, "Hmm".to_owned()),
            SinkEvent::Delta(one, DeltaField::Text, "Hello".to_owned()),
            SinkEvent::Finish(one, reply),
        ]
    );
    let request = &endpoint.requests()[0];
    assert_eq!(
        request["messages"],
        json!([
            { "role": "system", "content": prompt.system },
            { "role": "user", "content": format!("Hi{SENT}") },
        ])
    );
    assert_eq!(request["tools"], json!(prompt.tools));
    assert_eq!(request["prompt_cache_key"], path[0].id.to_string());

    // The chat goes on with the prompt it started with, though the home's
    // has changed since.
    let path = asked_after(&sink.path(&path), 0xb0, "Again?");
    let mut turn2 = turn(&harness, path, Mode::Ask);
    turn2.prompt = Prompt {
        system: "Changed".to_owned(),
        tools: Vec::new(),
    };
    let sink = RecordingSink::after(&sink);
    let (end, _, _) = run(&harness, turn2, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let request = &endpoint.requests()[1];
    assert_eq!(request["messages"][0]["content"], prompt.system);
    assert_eq!(request["tools"], json!(prompt.tools));
    assert_eq!(
        messages(&endpoint, 1)[1..],
        [
            json!({ "role": "assistant", "content": "Hello" }),
            json!({ "role": "user", "content": format!("Again?{SENT}") }),
        ]
    );
}

/// A response's calls run one at a time, each once the computer is ready,
/// with their input and output streamed.
#[tokio::test]
async fn calls_run_one_at_a_time_once_the_computer_is_ready() {
    let calls = [
        ("c1", "read", &*read("a.txt")),
        ("c2", "shell", &*shell("echo hi")),
    ];
    let replies = [Reply::calls("Reading", &calls), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let computer = computer();
    computer.set_state(ComputerState::Starting);

    let turn = turn(&harness, asked("Go"), Mode::Auto);
    let start = |_| async {
        requested(&endpoint, 1).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(computer.execs().is_empty());
        computer.set_state(ComputerState::Ready);
    };
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer, sink, start).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(
        payloads(&sink),
        [
            assistant("Reading"),
            call("c1", "read", &read("a.txt"), None),
            result("c1", "A", false),
            call("c2", "shell", &shell("echo hi"), None),
            result("c2", "echo hi", false),
            assistant("Done"),
        ]
    );
    assert_eq!(computer.execs().len(), 1);

    // Each call's node is the item its input streamed on, and its result
    // the item its output streamed on.
    let item = |byte| NodeId::from_array([byte; 16]);
    let streamed = |id, field| {
        sink.events
            .iter()
            .filter_map(|event| match event {
                SinkEvent::Delta(on, f, text) if *on == id && *f == field =>
                    Some(text.as_str()),
                _ => None,
            })
            .collect::<String>()
    };
    assert_eq!(streamed(item(2), DeltaField::ToolInput), read("a.txt"));
    assert_eq!(streamed(item(3), DeltaField::ToolInput), shell("echo hi"));
    assert_eq!(sink.finished()[1].0, item(2));
    assert_eq!(sink.finished()[3].0, item(3));
    assert_eq!(streamed(item(5), DeltaField::ToolOutput), "echo hi");
    assert_eq!(sink.finished()[4].0, item(5));

    assert_eq!(
        messages(&endpoint, 1)[1..],
        [
            calling("Reading", &calls),
            tool_message("c1", "A"),
            tool_message("c2", "echo hi"),
        ]
    );
}

/// Each call's name streams once, whole, as the call begins, before any of
/// its input: for a response with one call, and for one with two.
#[tokio::test]
async fn a_calls_name_streams_once_before_its_input() {
    let one = [("c1", "read", &*read("a.txt"))];
    let two = [
        ("c2", "shell", &*shell("echo hi")),
        ("c3", "read", &*read("a.txt")),
    ];
    let replies = [
        Reply::calls("", &one),
        Reply::calls("Two", &two),
        Reply::text("Done"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let turn = turn(&harness, asked("Go"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);

    // Each call's node is the item its name and input streamed on.
    let calls = sink
        .finished()
        .into_iter()
        .filter_map(|(id, payload)| match payload {
            Payload::ToolCall { name, input, .. } => Some((id, name, input)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(calls.len(), 3);
    for (item, name, input) in calls {
        let deltas = sink
            .events
            .iter()
            .filter_map(|event| match event {
                SinkEvent::Delta(on, field, text) if *on == item =>
                    Some((*field, text.as_str())),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(deltas[0], (DeltaField::ToolName, name.as_str()));
        let inputs = deltas[1..]
            .iter()
            .map(|(field, text)| {
                assert_eq!(*field, DeltaField::ToolInput, "{name}");
                *text
            })
            .collect::<String>();
        assert_eq!(inputs, *input);
    }
}

/// A turn rebuilt from the nodes alone after each of its steps, as a
/// restarted `lexebot` would, goes on as the turn would have: but for a call
/// that may have started, which is never run again.
#[tokio::test]
async fn a_turn_restarted_after_any_step_goes_on_from_its_nodes() {
    let calls = [
        ("c1", "shell", &*shell("echo a")),
        ("c2", "shell", &*shell("echo b")),
    ];
    let script = || vec![Reply::calls("", &calls), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(script()).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let asked = asked("Go");
    let whole = turn(&harness, asked.clone(), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, whole, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let path = sink.path(&asked);
    let expected = payloads(&sink);
    let requests = endpoint.requests();
    assert_eq!((expected.len(), requests.len()), (6, 2));

    for step in 0..=6 {
        let replies = match step {
            0 => script(),
            6 => Vec::new(),
            _ => script()[1..].to_vec(),
        };
        let endpoint = ScriptedEndpoint::start(replies).await;
        let harness = self::harness(&endpoint);
        let computer = self::computer();
        let cut = path[..=step].to_vec();
        let turn = turn(&harness, cut.clone(), Mode::Auto);
        let sink = RecordingSink::after(&sink);
        let (end, sink, _) =
            run(&harness, turn, &computer, sink, nothing).await;
        assert_eq!(end.unwrap(), TurnEnd::Done, "From step {step}");
        let after = sink.path(&cut)[1..]
            .iter()
            .map(|node| node.payload.clone())
            .collect::<Vec<_>>();

        // At a call's node, the call may have started.
        let execs = computer.execs().len();
        match step {
            2 => {
                let interrupted = result("c1", reason::INTERRUPTED, true);
                assert_eq!(
                    after[2..5],
                    [
                        interrupted,
                        call("c2", "shell", &shell("echo b"), None),
                        result("c2", NOT_RUN, true),
                    ]
                );
                assert_eq!(execs, 0);
            }
            4 => {
                assert_eq!(after[4], result("c2", reason::INTERRUPTED, true));
                assert_eq!(execs, 0);
            }
            _ => {
                assert_eq!(after, expected, "From step {step}");
                let rest =
                    &requests[requests.len() - endpoint.requests().len()..];
                assert_eq!(endpoint.requests(), rest, "From step {step}");
                let run = match step {
                    0 | 1 => 2,
                    3 => 1,
                    _ => 0,
                };
                assert_eq!(execs, run, "From step {step}");
            }
        }
    }
}

/// A gated call ends the turn until its approval comes, and the next turn
/// stores the approval, then runs the call, or doesn't if denied.
#[tokio::test]
async fn a_gated_call_waits_for_its_approval() {
    let calls = [
        ("c1", "shell", &*shell("echo a")),
        ("c2", "read", &*read("a.txt")),
    ];
    let endpoint = ScriptedEndpoint::start([Reply::calls("", &calls)]).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let asked = asked("Go");
    let turn1 = turn(&harness, asked.clone(), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn1, &computer, sink, nothing).await;
    let gated = sink.finished()[1].0;
    assert_eq!(end.unwrap(), TurnEnd::Approval { call: gated });
    let gated_call =
        call("c1", "shell", &shell("echo a"), Some(Gate::Approval));
    assert_eq!(payloads(&sink)[1..], [gated_call]);
    assert!(computer.execs().is_empty());
    let path = sink.path(&asked);

    // From the same path, without an approval, it still waits.
    let again = turn(&harness, path.clone(), Mode::Ask);
    let after = RecordingSink::after(&sink);
    let (end, after, _) = run(&harness, again, &computer, after, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Approval { call: gated });
    assert!(after.finished().is_empty());

    for allow in [true, false] {
        let endpoint = ScriptedEndpoint::start([Reply::text("Done")]).await;
        let harness = self::harness(&endpoint);
        let computer = self::computer();
        let approval = Approval {
            node: NodeId::from_array([0xf2; 16]),
            call: gated,
            allow,
            sig: None,
        };
        let approve = |handle: TurnHandle| {
            assert!(handle.approve(approval.clone()));
            async {}
        };
        let next = turn(&harness, path.clone(), Mode::Ask);
        let after = RecordingSink::after(&sink);
        let (end, after, _) =
            run(&harness, next, &computer, after, approve).await;
        assert_eq!(end.unwrap(), TurnEnd::Done);
        let (c1, c2) = match allow {
            true => (result("c1", "echo a", false), result("c2", "A", false)),
            false => (
                result("c1", reason::DENIED, true),
                result("c2", NOT_RUN, true),
            ),
        };
        let approved = Payload::Approval {
            call: gated,
            allow,
            sig: None,
        };
        assert_eq!(after.finished()[0], (approval.node, &approved));
        assert_eq!(
            payloads(&after)[1..],
            [
                c1,
                call("c2", "read", &read("a.txt"), None),
                c2,
                assistant("Done"),
            ]
        );
        assert_eq!(computer.execs().len(), usize::from(allow));

        // A path that ends in the approval goes on from it: an allowed call
        // may have started.
        let endpoint = ScriptedEndpoint::start([Reply::text("Done")]).await;
        let harness = self::harness(&endpoint);
        let computer = self::computer();
        let cut = after.path(&path)[..path.len() + 1].to_vec();
        let next = turn(&harness, cut, Mode::Ask);
        let after = RecordingSink::after(&after);
        let (end, after, _) =
            run(&harness, next, &computer, after, nothing).await;
        assert_eq!(end.unwrap(), TurnEnd::Done);
        let c1 = match allow {
            true => result("c1", reason::INTERRUPTED, true),
            false => result("c1", reason::DENIED, true),
        };
        assert_eq!(
            payloads(&after)[..3],
            [
                c1,
                call("c2", "read", &read("a.txt"), None),
                result("c2", NOT_RUN, true),
            ]
        );
        assert!(computer.execs().is_empty());
    }
}

/// A gated call whose turn starts with a steer and no approval isn't run:
/// its result says so, the steer follows it, and the model plans again.
#[tokio::test]
async fn a_message_instead_of_an_approval_skips_the_call() {
    let calls = [
        ("c1", "shell", &*shell("echo a")),
        ("c2", "read", &*read("a.txt")),
    ];
    let replies = [Reply::calls("", &calls), Reply::text("Fine")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let asked = asked("Go");
    let gate = turn(&harness, asked.clone(), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, gate, &computer, sink, nothing).await;
    assert!(matches!(end.unwrap(), TurnEnd::Approval { .. }));

    let next = turn(&harness, sink.path(&asked), Mode::Ask);
    let message = |handle: TurnHandle| {
        assert!(handle.steer(steer()));
        async {}
    };
    let after = RecordingSink::after(&sink);
    let (end, after, _) = run(&harness, next, &computer, after, message).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(
        payloads(&after),
        [
            result("c1", reason::NOT_APPROVED, true),
            call("c2", "read", &read("a.txt"), None),
            result("c2", reason::MESSAGE, true),
            steered(),
            assistant("Fine"),
        ]
    );
    assert_eq!(after.finished()[3].0, steer().node);
    assert!(computer.execs().is_empty());
    assert_eq!(
        messages(&endpoint, 1)[1..],
        [
            calling("", &calls),
            tool_message("c1", reason::NOT_APPROVED),
            tool_message("c2", reason::MESSAGE),
            json!({ "role": "user", "content": format!("Also this{SENT}") }),
        ]
    );
}

/// A turn run again from a path that ends in the model's reply, as after
/// `lexebot` restarts before answering the turn's request, is done if the
/// reply made no calls, and goes on with them if it did.
#[tokio::test]
async fn a_turn_from_a_reply_ends_or_runs_its_calls() {
    let endpoint = ScriptedEndpoint::start([Reply::text("Hello")]).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let asked = asked("Hi");
    let first = turn(&harness, asked.clone(), Mode::Auto);
    let sink = RecordingSink::default();
    let (_, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    let again = turn(&harness, sink.path(&asked), Mode::Auto);
    let after = RecordingSink::after(&sink);
    let (end, after, _) = run(&harness, again, &computer, after, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert!(after.events.is_empty());
    assert_eq!(endpoint.requests().len(), 1);

    let calls = [("c1", "read", &*read("a.txt"))];
    let replies = [Reply::calls("Reading", &calls), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = self::harness(&endpoint);
    let first = turn(&harness, asked.clone(), Mode::Auto);
    let sink = RecordingSink::default();
    let (_, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    // Cut after the reply, before its call's node.
    let cut = sink.path(&asked)[..2].to_vec();
    let endpoint = ScriptedEndpoint::start([Reply::text("Done")]).await;
    let harness = self::harness(&endpoint);
    let again = turn(&harness, cut, Mode::Auto);
    let after = RecordingSink::after(&sink);
    let (end, after, _) = run(&harness, again, &computer, after, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(
        payloads(&after),
        [
            call("c1", "read", &read("a.txt"), None),
            result("c1", "A", false),
            assistant("Done"),
        ]
    );
}

/// An `ask_user` call's input.
fn ask(question: &str, options: &[&str]) -> String {
    json!({ "question": question, "options": options }).to_string()
}

/// A question ends the turn: the model isn't called again, even by a
/// harness that runs the turn again from its nodes. The user's answer
/// starts the next turn, which reads the call, its result and the answer.
#[tokio::test]
async fn a_question_ends_the_turn() {
    let size = ask("Which size?", &["Small", "Large"]);
    let calls = [("c1", "ask_user", &*size)];
    let replies = [Reply::calls("For the shirt:", &calls), Reply::text("No")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let asked = asked("Order a shirt");
    let first = turn(&harness, asked.clone(), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(endpoint.requests().len(), 1);
    assert_eq!(
        payloads(&sink),
        [
            assistant("For the shirt:"),
            call("c1", "ask_user", &size, None),
            result("c1", AskTool::ASKED, false),
        ]
    );

    let endpoint = ScriptedEndpoint::start([Reply::text("No")]).await;
    let harness = self::harness(&endpoint);
    let path = sink.path(&asked);
    let again = turn(&harness, path.clone(), Mode::Ask);
    let after = RecordingSink::after(&sink);
    let (end, after, _) = run(&harness, again, &computer, after, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert!(after.events.is_empty());
    assert!(endpoint.requests().is_empty());

    let endpoint = ScriptedEndpoint::start([Reply::text("Small it is")]).await;
    let harness = self::harness(&endpoint);
    let answered = asked_after(&path, 0xb0, "Small");
    let next = turn(&harness, answered, Mode::Ask);
    let after = RecordingSink::after(&sink);
    let (end, after, _) = run(&harness, next, &computer, after, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(payloads(&after), [assistant("Small it is")]);
    assert_eq!(
        messages(&endpoint, 0)[1..],
        [
            calling("For the shirt:", &calls),
            tool_message("c1", AskTool::ASKED),
            json!({ "role": "user", "content": format!("Small{SENT}") }),
        ]
    );
}

/// A question the tool can't take fails, and the turn goes on. One asked
/// with other calls ends the turn once they have run, and a second question
/// in the response doesn't run.
#[tokio::test]
async fn a_question_ends_the_turn_once_its_batch_has_run() {
    let bad = ask("Which size?", &["Small"]);
    let calls = [("c1", "ask_user", &*bad)];
    let replies = [Reply::calls("", &calls), Reply::text("In words, then")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let first = turn(&harness, asked("Go"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer(), sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(endpoint.requests().len(), 2);
    assert_eq!(
        payloads(&sink)[1..],
        [
            call("c1", "ask_user", &bad, None),
            result("c1", "Give 2 to 6 options.", true),
            assistant("In words, then"),
        ]
    );

    let (size, colour) = (
        ask("Which size?", &["Small", "Large"]),
        ask("Which colour?", &["Red", "Blue"]),
    );
    let calls = [
        ("c1", "ask_user", &*size),
        ("c2", "read", &*read("a.txt")),
        ("c3", "ask_user", &*colour),
    ];
    let replies = [Reply::calls("", &calls), Reply::text("No")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = self::harness(&endpoint);
    let first = turn(&harness, asked("Go"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer(), sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(endpoint.requests().len(), 1);
    assert_eq!(
        payloads(&sink)[1..],
        [
            call("c1", "ask_user", &size, None),
            result("c1", AskTool::ASKED, false),
            call("c2", "read", &read("a.txt"), None),
            result("c2", "A", false),
            call("c3", "ask_user", &colour, None),
            result("c3", reason::ENDS_TURN, true),
        ]
    );
}

/// A question ends a run nobody attends as it ends any turn, and waits for
/// the user to come back and answer it.
#[tokio::test]
async fn a_question_ends_an_unattended_run() {
    let size = ask("Which size?", &["Small", "Large"]);
    let calls = [("c1", "ask_user", &*size)];
    let replies = [Reply::calls("", &calls), Reply::text("Large, then")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let turn = Turn {
        unattended: true,
        sections: Vec::new(),
        ..turn(&harness, asked("Order a shirt"), Mode::Auto)
    };
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer(), sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(endpoint.requests().len(), 1);
    assert_eq!(
        payloads(&sink)[1..],
        [
            call("c1", "ask_user", &size, None),
            result("c1", AskTool::ASKED, false),
        ]
    );
}

/// A tool that runs until it is dropped.
struct Hang(AtomicBool);

#[async_trait]
impl Tool for Hang {
    fn name(&self) -> &str {
        "hang"
    }

    fn description(&self) -> &str {
        "Runs forever"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        _: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.0.store(true, Ordering::SeqCst);
        std::future::pending().await
    }
}

#[tokio::test]
async fn a_stop_ends_the_turn_between_steps_or_during_one() {
    // Before it starts.
    let endpoint = ScriptedEndpoint::start([]).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let stop = |handle: TurnHandle| {
        assert!(handle.stop());
        async {}
    };
    let turn1 = turn(&harness, asked("Go"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn1, &computer, sink, stop).await;
    assert_eq!(end.unwrap(), TurnEnd::Stopped);
    assert!(sink.events.is_empty());
    assert!(endpoint.requests().is_empty());

    // During a model call, which is cancelled; what it said stays.
    let endpoint = ScriptedEndpoint::start([Reply::stall("Thinking")]).await;
    let harness = self::harness(&endpoint);
    let endpoint = &endpoint;
    let stop = |handle: TurnHandle| async move {
        requested(endpoint, 1).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(handle.stop());
    };
    let turn2 = turn(&harness, asked("Go"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn2, &computer, sink, stop).await;
    assert_eq!(end.unwrap(), TurnEnd::Stopped);
    assert_eq!(payloads(&sink), [answer("Thinking", None, None)]);
    endpoint.hangups(1).await;

    // During a call, which is dropped; the calls after it don't run.
    let calls = [("c1", "hang", "{}"), ("c2", "shell", &*shell("echo b"))];
    let endpoint = ScriptedEndpoint::start([Reply::calls("", &calls)]).await;
    let hang = Arc::new(Hang(AtomicBool::new(false)));
    let mut tools = tools::builtin();
    tools.push(hang.clone());
    let harness = harness_with(&endpoint, tools, None);
    let hanging = &hang.0;
    let stop = |handle: TurnHandle| async move {
        while !hanging.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(handle.stop());
    };
    let turn3 = turn(&harness, asked("Go"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn3, &computer, sink, stop).await;
    assert_eq!(end.unwrap(), TurnEnd::Stopped);
    assert_eq!(
        payloads(&sink)[1..],
        [
            call("c1", "hang", "{}", None),
            result("c1", reason::STOPPED, true),
            call("c2", "shell", &shell("echo b"), None),
            result("c2", reason::TURN_STOPPED, true),
        ]
    );
    assert!(computer.execs().is_empty());
}

/// A response that fails mid-answer keeps what it said, as a stopped one
/// does, and the turn fails in words.
#[tokio::test]
async fn a_failed_answer_keeps_what_it_said() {
    let endpoint = ScriptedEndpoint::start([Reply::cut("Thinking")]).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let turn = turn(&harness, asked("Go"), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer, sink, nothing).await;
    let Err(HarnessError::Provider(words)) = end else {
        panic!("Not failed: {end:?}");
    };
    assert_eq!(words, "The model's answer was cut off. Try again.");
    assert_eq!(payloads(&sink), [answer("Thinking", None, None)]);
}

/// A first response with no text and no calls fails the turn, whatever it
/// thought and whatever stopped it: its node is stored, with its thought and
/// its usage, and the words say whether it reached its limit. The next message
/// on the path is answered.
#[tokio::test]
async fn a_response_with_no_answer_fails_the_turn() {
    let at_limit = "The model reached its reply limit while thinking, so no \
                    answer came back. Try again.";
    let ended = "The model ended its reply without an answer. Try again.";
    let cases = [
        ("length", "Hmm", at_limit),
        ("stop", "Hmm", ended),
        ("stop", "", ended),
    ];
    for (reason, thought, expected) in cases {
        let empty = Reply::reasoned(thought, "").ended_for(reason);
        let replies = [empty, Reply::text("Done")];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let harness = harness(&endpoint);
        let computer = computer();
        let path = asked("Go");
        let failing = turn(&harness, path.clone(), Mode::Ask);
        let sink = RecordingSink::default();
        let (end, sink, _) =
            run(&harness, failing, &computer, sink, nothing).await;
        let error = end.unwrap_err();
        assert!(
            matches!(error, HarnessError::Unanswered { .. }),
            "{error:?}"
        );
        assert_eq!(error.to_string(), expected);
        let mut stored = assistant("");
        if let Payload::Assistant { reasoning, .. } = &mut stored {
            *reasoning = (!thought.is_empty()).then(|| thought.to_owned());
        }
        assert_eq!(payloads(&sink), [stored]);
        assert_eq!(endpoint.requests().len(), 1);

        let path = asked_after(&sink.path(&path), 0xb0, "And now?");
        let next = turn(&harness, path, Mode::Ask);
        let sink = RecordingSink::after(&sink);
        let (end, sink, _) =
            run(&harness, next, &computer, sink, nothing).await;
        assert_eq!(end.unwrap(), TurnEnd::Done);
        assert_eq!(payloads(&sink).last(), Some(&assistant("Done")));
    }
}

/// A response with no text and no calls after one that made a call ends the
/// turn as done, or as cut off if it stopped at its token limit.
#[tokio::test]
async fn an_empty_response_after_a_call_ends_the_turn() {
    let cases = [("stop", TurnEnd::Done), ("length", TurnEnd::Cut)];
    for (reason, expected) in cases {
        let calls = [("c1", "read", &*read("a.txt"))];
        let empty = Reply::text("").ended_for(reason);
        let replies = [Reply::calls("", &calls), empty];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let harness = harness(&endpoint);
        let computer = computer();
        let turn = turn(&harness, asked("Go"), Mode::Auto);
        let sink = RecordingSink::default();
        let (end, sink, _) =
            run(&harness, turn, &computer, sink, nothing).await;
        assert_eq!(end.unwrap(), expected, "{reason}");
        let stored = [
            assistant(""),
            call("c1", "read", &read("a.txt"), None),
            result("c1", "A", false),
            assistant(""),
        ];
        assert_eq!(payloads(&sink), stored);
    }
}

/// A reply cut off at its token limit is still the answer, if it has text,
/// and the turn ends as cut off.
#[tokio::test]
async fn a_reply_cut_at_its_limit_is_the_answer() {
    let cut = Reply::text("Half").ended_for("length");
    let endpoint = ScriptedEndpoint::start([cut]).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let turn = turn(&harness, asked("Go"), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Cut);
    assert_eq!(payloads(&sink), [assistant("Half")]);
}

/// A turn run again from a path that ends in a cut response, as after a
/// restart before its ack, ends as cut off, and the model isn't asked again.
/// So does one that failed the first time, as its first response had no
/// answer.
#[tokio::test]
async fn a_turn_run_again_after_a_cut_response_ends_cut() {
    let cut = |reply: Reply| reply.ended_for("length");
    let calls = [("c1", "read", &*read("a.txt"))];
    // Cut off while thinking, in its text, and while thinking after a call.
    let cases = [
        (vec![cut(Reply::reasoned("Hmm", ""))], false),
        (vec![cut(Reply::text("Half"))], true),
        (
            vec![Reply::calls("", &calls), cut(Reply::reasoned("Hmm", ""))],
            true,
        ),
    ];
    for (replies, answered) in cases {
        let asked_for = replies.len();
        let endpoint = ScriptedEndpoint::start(replies).await;
        let harness = harness(&endpoint);
        let computer = computer();
        let path = asked("Go");
        let first = turn(&harness, path.clone(), Mode::Auto);
        let sink = RecordingSink::default();
        let (end, sink, _) =
            run(&harness, first, &computer, sink, nothing).await;
        let failed = matches!(end, Err(HarnessError::Unanswered { .. }));
        assert_eq!(failed, !answered, "{end:?}");

        let stored = sink.path(&path);
        let again = turn(&harness, stored.clone(), Mode::Auto);
        let sink = RecordingSink::default();
        let (end, sink, _) =
            run(&harness, again, &computer, sink, nothing).await;
        assert_eq!(end.unwrap(), TurnEnd::Cut, "{stored:?}");
        assert!(payloads(&sink).is_empty());
        assert_eq!(endpoint.requests().len(), asked_for);
    }
}

/// The entry of each response that stopped at its token limit says so,
/// whatever the response holds, and that of one that ended by itself doesn't.
#[tokio::test]
async fn every_response_at_its_limit_is_marked() {
    let cut = |reply: Reply| reply.ended_for("length");
    let calls = [("c1", "read", &*read("a.txt"))];
    // Cut off while thinking, in its text, in a call, and while thinking
    // after a call.
    let cases = [
        (vec![cut(Reply::reasoned("Hmm", ""))], vec![true]),
        (vec![cut(Reply::text("Half"))], vec![true]),
        (
            vec![cut(Reply::calls("", &calls)), Reply::text("Done")],
            vec![true, false],
        ),
        (
            vec![Reply::calls("", &calls), cut(Reply::reasoned("Hmm", ""))],
            vec![false, true],
        ),
    ];
    for (replies, expected) in cases {
        let endpoint = ScriptedEndpoint::start(replies).await;
        let harness = harness(&endpoint);
        let computer = computer();
        let path = asked("Go");
        let turn = turn(&harness, path.clone(), Mode::Auto);
        let sink = RecordingSink::default();
        let (_, sink, _) = run(&harness, turn, &computer, sink, nothing).await;

        let stored = sink.path(&path);
        let marks = history::items(&stored, &BTreeMap::new())
            .unwrap()
            .into_iter()
            .filter(|item| matches!(item.payload, Payload::Assistant { .. }))
            .map(|item| item.entry.unwrap().cut)
            .collect::<Vec<_>>();
        assert_eq!(marks, expected, "{stored:?}");

        // A response with calls, cut off or not, is followed by their
        // results alone.
        if endpoint.requests().len() == 2 {
            let sent = messages(&endpoint, 1);
            let roles = sent.iter().map(|message| &message["role"]);
            let expected = ["user", "assistant", "tool"];
            assert_eq!(roles.collect::<Vec<_>>(), expected);
        }
    }
}

/// After a turn cut off while thinking, a prefill from the chat's head, made
/// while the user types, sends the model that thinking after the cut
/// response, and the next turn sends the same messages, then the user's.
#[tokio::test]
async fn a_turn_after_a_cut_is_sent_the_thinking() {
    let replies = [
        Reply::reasoned("First the layout", "").ended_for("length"),
        Reply::text("Filled"),
        Reply::text("Done"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let path = asked("Build a site");
    let first = turn(&harness, path.clone(), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    assert!(matches!(end, Err(HarnessError::Unanswered { cut: true })));

    let head = sink.path(&path);
    let typing = turn(&harness, head.clone(), Mode::Ask);
    let prefill = harness.request(&typing, &computer).await.unwrap();
    let provider = OpenAi::new(endpoint.url(), None);
    let response = provider.stream(prefill).await.unwrap();
    response.response().await.unwrap();
    let filled = messages(&endpoint, 1);
    assert_eq!(filled.len(), 3, "{filled:?}");
    let message = format!("Build a site{SENT}");
    assert_eq!(filled[0], json!({ "role": "user", "content": message }));
    assert_eq!(filled[1], json!({ "role": "assistant", "content": "" }));
    assert_eq!(filled[2]["role"], "user");
    let note = filled[2]["content"].as_str().unwrap();
    assert!(note.starts_with("[Your last response was cut"), "{note}");
    assert!(note.contains("]\n\nFirst the layout\n\n["), "{note}");

    let next = turn(&harness, asked_after(&head, 0xb0, "Continue"), Mode::Ask);
    let sink = RecordingSink::after(&sink);
    let (end, _, _) = run(&harness, next, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let sent = messages(&endpoint, 2);
    assert_eq!(sent[..3], filled);
    let message = format!("Continue{SENT}");
    assert_eq!(sent[3..], [json!({ "role": "user", "content": message })]);
}

/// A steer that arrives during a call halts the response's calls after it:
/// each gets a result that says the user sent a message, the message
/// follows, and the model plans again.
#[tokio::test]
async fn a_steer_halts_the_calls_after_it() {
    let calls = [
        ("c1", "shell", &*shell("echo a")),
        ("c2", "shell", &*shell("echo b")),
    ];
    let replies = [Reply::calls("", &calls), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let handle = Arc::new(Mutex::new(None::<TurnHandle>));
    let steerer = handle.clone();
    computer.on_exec(move |exec| {
        if exec.argv[2] == "echo a" {
            let handle = steerer.lock().unwrap();
            assert!(handle.as_ref().unwrap().steer(steer()));
        }
        ExecOutput {
            stdout: exec.argv[2].clone().into_bytes(),
            stderr: Vec::new(),
            status: ExitStatus::Code(0),
        }
    });
    let keep = |turn_handle| {
        *handle.lock().unwrap() = Some(turn_handle);
        async {}
    };
    let turn = turn(&harness, asked("Go"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer, sink, keep).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(
        payloads(&sink)[1..],
        [
            call("c1", "shell", &shell("echo a"), None),
            result("c1", "echo a", false),
            call("c2", "shell", &shell("echo b"), None),
            result("c2", reason::MESSAGE, true),
            steered(),
            assistant("Done"),
        ]
    );
    assert_eq!(sink.finished()[5].0, steer().node);
    assert_eq!(computer.execs().len(), 1);
    assert_eq!(
        messages(&endpoint, 1)[1..],
        [
            calling("", &calls),
            tool_message("c1", "echo a"),
            tool_message("c2", reason::MESSAGE),
            json!({ "role": "user", "content": format!("Also this{SENT}") }),
        ]
    );
}

/// A message's attachments are put on the computer before the model reads
/// it: the path's last message's as the turn starts, and a steer's once its
/// node is stored. If they can't be, the turn ends with why, and the model
/// isn't called on the message.
#[tokio::test]
async fn attachments_are_placed_before_the_model_reads_them() {
    let blob = |first: u8, name: &str| BlobRef {
        hash: lexe_bot_core::ids::BlobHash::from_array([first; 32]),
        name: Some(name.to_owned()),
        media_type: "text/plain".to_owned(),
        size: 5,
        rest: Map::new(),
    };
    let (notes, todo) = (blob(0x3f, "notes.txt"), blob(0x0a, "todo.txt"));
    let mut opener = user("Read this");
    if let Payload::User { attachments, .. } = &mut opener {
        attachments.push(notes.clone());
    }
    let path = appended(&[], 0xa0, opener);
    let mut with_todo = steer();
    with_todo.attachments.push(todo.clone());
    let steered = Payload::User {
        text: with_todo.text.clone(),
        attachments: vec![todo.clone()],
        author: with_todo.author,
        from: with_todo.from,
        tz: None,
    };

    for unplaced in [None, Some("No room for notes.txt")] {
        let endpoint = ScriptedEndpoint::start([Reply::text("Read")]).await;
        let harness = harness(&endpoint);
        let turn = turn(&harness, path.clone(), Mode::Ask);
        let mut sink = RecordingSink::default();
        sink.unplaced = unplaced.map(str::to_owned);
        let (end, sink, _) =
            run(&harness, turn, &computer(), sink, nothing).await;
        assert_eq!(sink.attached, [(0, vec![notes.clone()])]);
        let Some(why) = unplaced else {
            assert_eq!(end.unwrap(), TurnEnd::Done);
            let text = "Read this\n\n[Attached: notes.txt (text/plain, 5 \
                        bytes), saved at uploads/3f3f3f3f/notes.txt]";
            let text = format!("{text}{SENT}");
            let message = json!({ "role": "user", "content": text });
            assert_eq!(messages(&endpoint, 0), [message]);
            continue;
        };
        let end = end.unwrap_err();
        assert!(matches!(&end, HarnessError::Attachment(said) if said == why));
        assert!(endpoint.requests().is_empty());
        assert!(sink.finished().is_empty());
    }

    // A steer's, once its node is stored.
    for unplaced in [None, Some("No room for todo.txt")] {
        let endpoint = ScriptedEndpoint::start([Reply::text("Both")]).await;
        let harness = harness(&endpoint);
        let turn = turn(&harness, asked("Go"), Mode::Ask);
        let mut sink = RecordingSink::default();
        sink.unplaced = unplaced.map(str::to_owned);
        let (mut ctl, handle) = TurnControl::new();
        assert!(handle.steer(with_todo.clone()));
        let end = harness.run(turn, &computer(), &mut sink, &mut ctl).await;
        assert_eq!(sink.attached, [(0, vec![todo.clone()])]);
        assert_eq!(payloads(&sink)[0], steered);
        let Some(why) = unplaced else {
            assert_eq!(end.unwrap(), TurnEnd::Done);
            let text = "Also this\n\n[Attached: todo.txt (text/plain, 5 \
                        bytes), saved at uploads/0a0a0a0a/todo.txt]";
            let text = format!("{text}{SENT}");
            let message = json!({ "role": "user", "content": text });
            assert_eq!(messages(&endpoint, 0)[1], message);
            continue;
        };
        let end = end.unwrap_err();
        assert!(matches!(&end, HarnessError::Attachment(said) if said == why));
        assert!(endpoint.requests().is_empty());
        assert_eq!(payloads(&sink), std::slice::from_ref(&steered));
    }
}

/// A provider that steers the turn as it is called, once.
struct Steering {
    inner: OpenAi,
    handle: Mutex<Option<TurnHandle>>,
}

#[async_trait]
impl Provider for Steering {
    async fn stream(
        &self,
        request: Request,
    ) -> Result<ResponseStream, ProviderError> {
        if let Some(handle) = self.handle.lock().unwrap().take() {
            assert!(handle.steer(steer()));
        }
        self.inner.stream(request).await
    }
}

/// A steer during a model call is taken after it, and the response's calls
/// don't run; unless the response is the turn's answer: then the steer
/// stays, for the next turn.
#[tokio::test]
async fn a_steer_during_a_model_call_waits_for_it() {
    for answer in [false, true] {
        let replies = match answer {
            true => vec![Reply::text("Hi")],
            false => vec![
                Reply::calls("", &[("c1", "read", &read("a.txt"))]),
                Reply::text("Done"),
            ],
        };
        let endpoint = ScriptedEndpoint::start(replies).await;
        let steering = Arc::new(Steering {
            inner: OpenAi::new(endpoint.url(), None),
            handle: Mutex::new(None),
        });
        let harness =
            AgentHarness::new(steering.clone(), tools::builtin(), models(None));
        let computer = computer();
        let keep = |handle| {
            *steering.handle.lock().unwrap() = Some(handle);
            async {}
        };
        let turn = turn(&harness, asked("Go"), Mode::Auto);
        let sink = RecordingSink::default();
        let (end, sink, mut ctl) =
            run(&harness, turn, &computer, sink, keep).await;
        assert_eq!(end.unwrap(), TurnEnd::Done);
        let payloads = payloads(&sink);
        match answer {
            true => {
                assert_eq!(payloads, [assistant("Hi")]);
                assert_eq!(ctl.try_recv(), Some(Control::Steer(steer())));
            }
            false => {
                assert_eq!(
                    payloads[1..4],
                    [
                        call("c1", "read", &read("a.txt"), None),
                        result("c1", reason::MESSAGE, true),
                        steered(),
                    ]
                );
                assert_eq!(ctl.try_recv(), None);
            }
        }
    }
}

/// A computer that is unavailable fails the turn, once the calls it would
/// have run have results.
#[tokio::test]
async fn an_unavailable_computer_fails_the_turn() {
    let calls = [
        ("c1", "read", &*read("a.txt")),
        ("c2", "read", &*read("b.txt")),
    ];
    let endpoint = ScriptedEndpoint::start([Reply::calls("", &calls)]).await;
    let harness = harness(&endpoint);
    let computer = MemoryComputer::new(ComputerState::Failed);
    let turn = turn(&harness, asked("Go"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer, sink, nothing).await;
    assert!(matches!(
        end,
        Err(HarnessError::Computer(ComputerError::Unavailable))
    ));
    assert_eq!(
        payloads(&sink)[1..],
        [
            call("c1", "read", &read("a.txt"), None),
            result("c1", reason::UNAVAILABLE, true),
            call("c2", "read", &read("b.txt"), None),
            result("c2", reason::UNAVAILABLE, true),
        ]
    );
}

/// A sink that won't store a tool call.
struct NoCalls(RecordingSink);

#[async_trait]
impl TurnSink for NoCalls {
    fn begin(&mut self) -> NodeId {
        self.0.begin()
    }

    fn delta(&mut self, item: NodeId, field: DeltaField, text: &str) {
        self.0.delta(item, field, text);
    }

    async fn finish(
        &mut self,
        item: NodeId,
        payload: Payload,
        harness: Option<String>,
    ) -> Result<u64, SinkError> {
        if matches!(payload, Payload::ToolCall { .. }) {
            return Err(SinkError("Refused".to_owned()));
        }
        self.0.finish(item, payload, harness).await
    }
}

/// A call whose node isn't stored doesn't run.
#[tokio::test]
async fn a_call_runs_only_once_stored() {
    let calls = [("c1", "shell", &*shell("rm x"))];
    let endpoint = ScriptedEndpoint::start([Reply::calls("", &calls)]).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let turn = turn(&harness, asked("Go"), Mode::Auto);
    let mut sink = NoCalls(RecordingSink::default());
    let (mut ctl, _handle) = TurnControl::new();
    let end = harness.run(turn, &computer, &mut sink, &mut ctl).await;
    assert!(matches!(end, Err(HarnessError::Sink(_))));
    assert!(computer.execs().is_empty());
}

/// Calls that can't run, and the calls of a response cut off at its token
/// limit, get error results, and the model plans again.
#[tokio::test]
async fn calls_that_cant_run_get_error_results() {
    let calls = [
        ("c1", "nope", "{}"),
        ("c2", "shell", "{not json"),
        ("c3", "read", &*read("a.txt")),
    ];
    let cut = Reply::calls("", &[("c4", "write", "{\"path\":\"b.txt\",\"con")]);
    let replies = [
        Reply::calls("", &calls),
        cut.ended_for("length"),
        Reply::text("Done"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let turn = turn(&harness, asked("Go"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);

    let payloads = payloads(&sink);
    let results = payloads
        .iter()
        .filter_map(|payload| match payload {
            Payload::ToolResult {
                call,
                output,
                is_error,
            } => Some((call.as_str(), history::output_text(output), *is_error)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(results[0], ("c1", "Tool nope not found".to_owned(), true));
    assert!(results[1].1.starts_with("Invalid arguments"), "{results:?}");
    assert_eq!(results[2], ("c3", "A".to_owned(), false));
    assert!(
        results[3]
            .1
            .starts_with("Tool call \"write\" was not executed")
    );
    assert!(computer.file("b.txt").is_none());
    assert_eq!(payloads.last(), Some(&assistant("Done")));

    // A call whose arguments aren't JSON keeps them as written, and the
    // next request sends an empty object, which the endpoint takes.
    assert_eq!(payloads[3], call("c2", "shell", "{not json", None));
    let calls = &endpoint.requests()[1]["messages"][2]["tool_calls"];
    assert_eq!(calls[1]["function"]["arguments"], "{}");
}

/// A response's calls after its most neither stream nor run: each gets an
/// error result that says so, and the model plans again.
#[tokio::test]
async fn a_response_makes_at_most_its_most_calls() {
    let most = AgentHarness::MAX_CALLS;
    let ids = (0..most + 2).map(|n| format!("c{n}")).collect::<Vec<_>>();
    let echo = shell("echo hi");
    let calls = ids
        .iter()
        .map(|id| (id.as_str(), "shell", echo.as_str()))
        .collect::<Vec<_>>();
    let replies = [Reply::calls("", &calls), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let turn = turn(&harness, asked("Go"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);

    let streamed = sink
        .events
        .iter()
        .filter(|event| {
            matches!(event, SinkEvent::Delta(_, DeltaField::ToolName, _))
        })
        .count();
    assert_eq!(streamed, most);
    assert_eq!(computer.execs().len(), most);
    let payloads = payloads(&sink);
    let results = payloads
        .iter()
        .filter_map(|payload| match payload {
            Payload::ToolResult {
                output, is_error, ..
            } => Some((history::output_text(output), *is_error)),
            _ => None,
        })
        .collect::<Vec<_>>();
    let refused = (
        "At most 64 tool calls in one response; call the rest in your next \
         one."
            .to_owned(),
        true,
    );
    assert_eq!(results.len(), most + 2);
    assert_eq!(results[most - 1], ("echo hi".to_owned(), false));
    assert_eq!(results[most..], [refused.clone(), refused]);
    assert_eq!(payloads.last(), Some(&assistant("Done")));
}

/// A tool that reads a web page.
struct Page;

#[async_trait]
impl Tool for Page {
    fn name(&self) -> &str {
        "page"
    }

    fn description(&self) -> &str {
        "Reads a page"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn pages_read(&self, _: &Value) -> usize {
        1
    }

    async fn run(
        &self,
        input: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        if input["fail"] == true {
            return Err(ToolError::Failed("Failed".to_owned()));
        }
        Ok("Read".to_owned())
    }
}

/// The third successful read gets a reminder, the fourth gets none.
/// After two reads only an update with figures starts the count again.
#[tokio::test]
async fn a_page_reminder_is_due_after_three_reads_without_figures() {
    for (update, fail, due) in [
        ("", false, Some("p3")),
        ("I found a flat", false, Some("p3")),
        ("Found 2 flats from $1,400 on example.com", false, None),
        ("", true, Some("p4")),
    ] {
        let first = if fail { r#"{"fail":true}"# } else { "{}" };
        let endpoint = ScriptedEndpoint::start([
            Reply::calls("", &[("p1", "page", first), ("p2", "page", "{}")]),
            Reply::calls(update, &[("p3", "page", "{}")]),
            Reply::calls("", &[("p4", "page", "{}")]),
            Reply::text("Done"),
        ])
        .await;
        let harness = harness_with(&endpoint, vec![Arc::new(Page)], None);
        let turn = turn(&harness, asked("Find a flat"), Mode::Auto);
        let sink = RecordingSink::default();
        let (end, ..) = run(&harness, turn, &computer(), sink, nothing).await;
        assert_eq!(end.unwrap(), TurnEnd::Done);

        for (n, id) in [(1, "p2"), (2, "p3"), (3, "p4")] {
            let sent = messages(&endpoint, n);
            let last = sent.last().unwrap();
            assert_eq!(last["tool_call_id"], id);
            let text = last["content"].as_str().unwrap();
            assert_eq!(text.ends_with(history::PAGE_REPORT), due == Some(id));
        }
    }
}

/// A turn without pages gets only the general reminder. A progress
/// message without a figure doesn't put it off.
#[tokio::test]
async fn a_turn_without_pages_gets_only_the_general_reminder() {
    let echo = shell("echo hi");
    let ids = (1..=AgentHarness::CALLS_PER_REPORT)
        .map(|n| format!("c{n}"))
        .collect::<Vec<_>>();
    let calls = ids
        .iter()
        .map(|id| (id.as_str(), "shell", echo.as_str()))
        .collect::<Vec<_>>();
    let endpoint = ScriptedEndpoint::start([
        Reply::calls("", &calls[..1]),
        Reply::calls("Checking", &calls[1..]),
        Reply::text("Done"),
    ])
    .await;
    let harness = harness(&endpoint);
    let turn = turn(&harness, asked("Check"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, ..) = run(&harness, turn, &computer(), sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let sent = messages(&endpoint, 2);
    let results = sent
        .iter()
        .filter(|msg| msg["role"] == "tool")
        .map(|msg| msg["content"].as_str().unwrap())
        .collect::<Vec<_>>();
    let (last, rest) = results.split_last().unwrap();
    assert!(rest.iter().all(|text| *text == "echo hi"));
    assert_eq!(*last, format!("echo hi\n\n{}", history::REPORT));
}

/// Each reminder goes only to the model. A request rebuilt from the nodes
/// includes it again. A turn nobody attends gets neither.
#[tokio::test]
async fn the_model_is_asked_to_tell_what_it_found_every_few_steps() {
    let pages = [
        ("p1", "page", "{}"),
        ("p2", "page", "{}"),
        ("p3", "page", "{}"),
    ];
    let echo = shell("echo hi");
    let ids = (1..=7).map(|n| format!("c{n}")).collect::<Vec<_>>();
    let commands = ids
        .iter()
        .map(|id| (id.as_str(), "shell", echo.as_str()))
        .collect::<Vec<_>>();

    for unattended in [false, true] {
        let replies = [
            Reply::calls("", &pages),
            Reply::calls("Found 2 so far", &[("p4", "page", "{}")]),
            Reply::calls("Reading on", &commands),
            // The general reminder after these calls leaves p4 counted.
            Reply::calls("", &[("p5", "page", "{}"), ("p6", "page", "{}")]),
            Reply::text("Done"),
        ];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let mut tools = tools::builtin();
        tools.push(Arc::new(Page));
        let harness = harness_with(&endpoint, tools, None);
        let computer = computer();
        let asked = asked("Find a flat");
        let first = Turn {
            unattended,
            ..turn(&harness, asked.clone(), Mode::Auto)
        };
        let sink = RecordingSink::default();
        let (end, sink, _) =
            run(&harness, first, &computer, sink, nothing).await;
        assert_eq!(end.unwrap(), TurnEnd::Done);

        let mut expected = vec!["Read".to_owned(); 4];
        expected.extend(vec!["echo hi".to_owned(); 7]);
        expected.extend(vec!["Read".to_owned(); 2]);
        if !unattended {
            expected[2] = format!("Read\n\n{}", history::PAGE_REPORT);
            expected[10] = format!("echo hi\n\n{}", history::REPORT);
            expected[12] = format!("Read\n\n{}", history::PAGE_REPORT);
        }
        let sent = messages(&endpoint, 4)
            .into_iter()
            .filter(|message| message["role"] == "tool")
            .map(|message| message["content"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(sent, expected, "{unattended}");

        for payload in payloads(&sink) {
            if let Payload::ToolResult { output, .. } = payload {
                let text = history::output_text(&output);
                assert!(!text.contains(history::REPORT));
                assert!(!text.contains(history::PAGE_REPORT));
            }
        }

        let rebuilt = turn(&harness, sink.path(&asked), Mode::Auto);
        let request = harness.request(&rebuilt, &computer).await.unwrap();
        let resent = request
            .messages
            .into_iter()
            .filter_map(|message| match message {
                Message::Tool { text, .. } => Some(text),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(resent, expected, "{unattended}");
    }
}

/// A tool that says how many of its calls succeeded before it, and fails
/// when asked to.
struct Counted;

#[async_trait]
impl Tool for Counted {
    fn name(&self) -> &str {
        "counted"
    }

    fn description(&self) -> &str {
        "Counts its calls"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        match input["fail"] == true {
            true => Err(ToolError::Failed("Failed".to_owned())),
            false => Ok(cx.ran_before().to_string()),
        }
    }
}

/// A call is told how many calls of its tool succeeded since the user's
/// last message: neither a failed call nor another tool's counts, and the
/// user's next message starts the count again.
#[tokio::test]
async fn a_call_is_told_how_many_of_its_tool_ran_before_it() {
    let fail = json!({ "fail": true }).to_string();
    let echo = shell("echo hi");
    let replies = [
        Reply::calls(
            "",
            &[
                ("a", "counted", "{}"),
                ("b", "counted", &fail),
                ("c", "shell", &echo),
            ],
        ),
        Reply::calls("", &[("d", "counted", "{}"), ("e", "counted", "{}")]),
        Reply::text("Done"),
        Reply::calls("", &[("f", "counted", "{}")]),
        Reply::text("Again"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let mut tools = tools::builtin();
    tools.push(Arc::new(Counted));
    let harness = harness_with(&endpoint, tools, None);
    let computer = computer();
    // Each result's text, and whether it failed.
    let results = |sink: &RecordingSink| {
        payloads(sink)
            .into_iter()
            .filter_map(|payload| match payload {
                Payload::ToolResult {
                    output, is_error, ..
                } => Some((history::output_text(&output), is_error)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    let asked = asked("Count");
    let first = turn(&harness, asked.clone(), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let ran = [
        ("0", false),
        ("Failed", true),
        ("echo hi", false),
        ("1", false),
        ("2", false),
    ];
    let ran = ran.map(|(text, failed)| (text.to_owned(), failed));
    assert_eq!(results(&sink), ran);

    let again = asked_after(&sink.path(&asked), 0xb0, "Count again");
    let second = turn(&harness, again, Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, second, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(results(&sink), [("0".to_owned(), false)]);
}

#[tokio::test]
async fn compact_summarizes_a_path() {
    let endpoint =
        ScriptedEndpoint::start([Reply::text("## Goal\nSay hi")]).await;
    let harness = harness(&endpoint);
    let summary = harness
        .compact(turn(&harness, asked("Hi"), Mode::Ask))
        .await;
    assert_eq!(
        summary.unwrap(),
        Payload::Summary {
            text: "## Goal\nSay hi".to_owned(),
        }
    );
    let request = &endpoint.requests()[0];
    assert_eq!(request["messages"][0]["content"], compact::SYSTEM);
    let asked = request["messages"][1]["content"].as_str().unwrap();
    let conversation =
        format!("<conversation>\n[User]: Hi{TIME}\n</conversation>");
    assert!(asked.starts_with(&conversation));
    assert!(request.get("tools").is_none());

    // Not at a gate, whose call is still to run.
    let calls = [("c1", "shell", &*shell("echo a"))];
    let endpoint = ScriptedEndpoint::start([Reply::calls("", &calls)]).await;
    let harness = self::harness(&endpoint);
    let computer = computer();
    let asked = self::asked("Go");
    let gate = turn(&harness, asked.clone(), Mode::Ask);
    let sink = RecordingSink::default();
    let (_, sink, _) = run(&harness, gate, &computer, sink, nothing).await;
    let at_gate = turn(&harness, sink.path(&asked), Mode::Ask);
    let refused = harness.compact(at_gate).await;
    assert!(matches!(refused, Err(HarnessError::Invalid(_))));
}

/// Once the context reaches `compact_at`, a summary goes on the path before
/// the next model call, which reads it in place of what it stands for. What
/// the summary used goes to the sink after its node.
#[tokio::test]
async fn the_path_is_compacted_when_due() {
    let replies = [
        Reply::text("Hello").with_usage(1_990, 20),
        Reply::text("We said hi").with_usage(1200, 80),
        Reply::text("Fine"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness_with(&endpoint, Vec::new(), Some(2_000));
    let computer = computer();
    let asked = asked("Hi");
    let first = turn(&harness, asked.clone(), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(endpoint.requests().len(), 1);

    let path = asked_after(&sink.path(&asked), 0xb0, "And now?");
    let second = turn(&harness, path, Mode::Ask);
    let sink = RecordingSink::after(&sink);
    let (end, sink, _) = run(&harness, second, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let payloads = payloads(&sink);
    assert_eq!(
        payloads[0],
        Payload::Summary {
            text: "We said hi\n\nThe user's latest message, verbatim:\n\n\
                   And now?"
                .to_owned(),
        }
    );
    assert_eq!(payloads[1], assistant("Fine"));
    assert_eq!(sink.asks, [Ask::Summary, Ask::Response]);
    let used = Usage {
        input_tokens: 1200,
        output_tokens: 80,
        cached_tokens: 0,
    };
    assert_eq!(sink.used, [(1, ModelId::from(MODEL), used)]);
    let summarize = &endpoint.requests()[1];
    assert_eq!(summarize["messages"][0]["content"], compact::SYSTEM);
    let after = messages(&endpoint, 2);
    assert_eq!(after.len(), 1);
    let words = history::FIRST_WORDS;
    assert!(!summarize.to_string().contains(words.trim()));
    let summary = after[0]["content"].as_str().unwrap();
    assert!(summary.contains(&format!(
        "<summary>\nWe said hi\n\nThe user's latest message, \
             verbatim:\n\nAnd now?{TIME}\n</summary>{words}"
    )));
}

/// A turn nobody attends, as a routine's run, compacts at `compact_run_at`
/// where that is fewer tokens than `compact_at`, at which the person's own
/// turns compact.
#[tokio::test]
async fn a_run_compacts_at_the_run_threshold() {
    let replies = [
        Reply::text("Hello").with_usage(990, 20),
        Reply::text("Fine"),
        Reply::text("We said hi"),
        Reply::text("Checked"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let provider = Arc::new(OpenAi::new(endpoint.url(), None));
    let mut models = models(Some(100_000));
    models.other.compact_run_at = Some(1000);
    let harness = AgentHarness::new(provider, Vec::new(), models);
    let computer = computer();
    let asked = asked("Hi");
    let first = turn(&harness, asked.clone(), Mode::Ask);
    let sink = RecordingSink::default();
    let (_, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    let path = asked_after(&sink.path(&asked), 0xb0, "And now?");

    let attended = turn(&harness, path.clone(), Mode::Ask);
    let after = RecordingSink::after(&sink);
    let (end, after, _) =
        run(&harness, attended, &computer, after, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(payloads(&after), [assistant("Fine")]);

    let unattended = Turn {
        unattended: true,
        ..turn(&harness, path, Mode::Ask)
    };
    let after = RecordingSink::after(&sink);
    let (end, after, _) =
        run(&harness, unattended, &computer, after, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let payloads = payloads(&after);
    assert!(matches!(payloads[0], Payload::Summary { .. }));
    assert_eq!(payloads[1], assistant("Checked"));
}

/// A tool whose result is 24,000 bytes.
struct Long;

#[async_trait]
impl Tool for Long {
    fn name(&self) -> &str {
        "long"
    }

    fn description(&self) -> &str {
        "Answers at length"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        _: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        Ok("l".repeat(24_000))
    }
}

/// Once the results since the last summary pass a third of `compact_at`
/// tokens, the model's request sends the older ones as a line that says so,
/// while the path keeps them whole.
#[tokio::test]
async fn older_results_drop_out_of_the_request() {
    let replies = [
        Reply::calls("", &[("l1", "long", "{}")]).with_usage(100, 10),
        Reply::calls("", &[("l2", "long", "{}")]).with_usage(100, 10),
        Reply::calls("", &[("l3", "long", "{}")]).with_usage(100, 10),
        Reply::text("Done"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let tools = vec![Arc::new(Long) as Arc<dyn Tool>];
    let harness = harness_with(&endpoint, tools, Some(30_000));
    let computer = computer();
    let turn = turn(&harness, asked("Read three"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);

    // Each result after the first brings them to 12,000 tokens, past
    // 10,000, so the one before it drops.
    let results = |n| {
        let sent = messages(&endpoint, n);
        let results = sent.iter().filter(|message| message["role"] == "tool");
        let results = results.map(|message| message["content"].clone());
        results.collect::<Vec<_>>()
    };
    let long = "l".repeat(24_000);
    let long = long.as_str();
    let dropped = "[Dropped from your context to save room: 24000 bytes. Call \
                   the tool again if you need it.]";
    assert_eq!(results(1), [long]);
    assert_eq!(results(2), [dropped, long]);
    assert_eq!(results(3), [dropped, dropped, long]);
    let kept = payloads(&sink)
        .into_iter()
        .filter_map(|payload| match payload {
            Payload::ToolResult { output, .. } =>
                Some(history::output_text(&output)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(kept, [long; 3]);
}

/// A model that sees images is shown a message's after its text, as a
/// prefill's request is; one that doesn't reads why on the image's line.
#[tokio::test]
async fn a_model_that_sees_images_is_shown_them() {
    let replies = [Reply::text("A cat"), Reply::text("I can't see it")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let (cat, png, line) = cat(&computer).await;
    let path = appended(&[], 0xa0, attaching("What is this?", &[cat]));

    let mut seeing = turn(&harness, path.clone(), Mode::Ask);
    seeing.model = ModelId::from(SEEING);
    let prefill = harness.request(&seeing, &computer).await.unwrap();
    let sink = RecordingSink::default();
    let (end, _, _) = run(&harness, seeing, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let text = format!("What is this?\n\n{line}]{SENT}");
    let url = format!("data:image/png;base64,{}", STANDARD.encode(&png));
    let content = json!([
        { "type": "text", "text": text },
        { "type": "image_url", "image_url": { "url": url } },
    ]);
    let message = json!({ "role": "user", "content": content });
    assert_eq!(messages(&endpoint, 0), [message]);
    let image = Image {
        media_type: "image/png",
        data: png.into(),
    };
    let message = Message::User {
        text,
        images: vec![image],
    };
    assert_eq!(prefill.messages[1..], [message]);
    let system = &endpoint.requests()[0]["messages"][0]["content"];
    assert!(system.as_str().unwrap().contains(AgentHarness::IMAGE_RULE));

    let blind = turn(&harness, path, Mode::Ask);
    let sink = RecordingSink::default();
    let (end, _, _) = run(&harness, blind, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let why = "not shown to you: this model can't see images";
    let text = format!("What is this?\n\n{line}; {why}]{SENT}");
    let message = json!({ "role": "user", "content": text });
    assert_eq!(messages(&endpoint, 1), [message]);
}

/// A turn's requests for the model's next message name its effort, and the
/// request of its prefill is the same, body for body. A turn without an
/// effort names none.
#[tokio::test]
async fn a_turns_effort_goes_in_its_requests() {
    let replies = ["Filled", "Hi", "Filled", "Hi"].map(Reply::text);
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let provider = OpenAi::new(endpoint.url(), None);
    for (at, effort) in [(0, Some("high")), (2, None)] {
        let turn = Turn {
            effort: effort.map(Effort::from),
            ..turn(&harness, asked("Hello"), Mode::Ask)
        };
        let prefill = harness.request(&turn, &computer).await.unwrap();
        let filled = provider.stream(prefill).await.unwrap();
        filled.response().await.unwrap();
        let sink = RecordingSink::default();
        let (end, _, _) = run(&harness, turn, &computer, sink, nothing).await;
        assert_eq!(end.unwrap(), TurnEnd::Done);

        let requests = endpoint.requests();
        assert_eq!(requests.len(), at + 2);
        let named = requests[at].get("reasoning_effort");
        assert_eq!(named.cloned(), effort.map(|effort| json!(effort)));
        assert_eq!(requests[at], requests[at + 1]);
    }
}

/// The request for a summary names no effort, though its turn has one,
/// which the turn's response after it names.
#[tokio::test]
async fn a_summarys_request_names_no_effort() {
    let replies = [
        Reply::text("Hello").with_usage(1_990, 20),
        Reply::text("We said hi"),
        Reply::text("Fine"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness_with(&endpoint, Vec::new(), Some(2_000));
    let computer = computer();
    let high = |path| Turn {
        effort: Some(Effort::from("high")),
        ..turn(&harness, path, Mode::Ask)
    };
    let asked = asked("Hi");
    let first = high(asked.clone());
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);

    let second = high(asked_after(&sink.path(&asked), 0xb0, "And now?"));
    let sink = RecordingSink::after(&sink);
    let (end, sink, _) = run(&harness, second, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(sink.asks, [Ask::Summary, Ask::Response]);
    let requests = endpoint.requests();
    let named = requests.iter().map(|body| body.get("reasoning_effort"));
    let high = json!("high");
    let expected = [Some(&high), None, Some(&high)];
    assert_eq!(named.collect::<Vec<_>>(), expected);
}

/// An image attached on the turn that compacts the path is shown to the
/// summary's writer, and stays shown to the model that answers, with the
/// message the summary quotes.
#[tokio::test]
async fn an_image_that_compacts_the_path_stays_shown() {
    let replies = [
        Reply::text("Hello").with_usage(1_990, 20),
        Reply::text("We said hi"),
        Reply::text("A cat"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness_with(&endpoint, Vec::new(), Some(2_000));
    let computer = computer();
    let (cat, png, line) = cat(&computer).await;
    let url = format!("data:image/png;base64,{}", STANDARD.encode(&png));
    let asked = asked("Hi");
    let mut first = turn(&harness, asked.clone(), Mode::Ask);
    first.model = ModelId::from(SEEING);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);

    let path =
        appended(&sink.path(&asked), 0xb0, attaching("And this?", &[cat]));
    let mut second = turn(&harness, path, Mode::Ask);
    second.model = ModelId::from(SEEING);
    let sink = RecordingSink::after(&sink);
    let (end, sink, _) = run(&harness, second, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert!(matches!(payloads(&sink)[0], Payload::Summary { .. }));
    let summarize = &endpoint.requests()[1]["messages"][1]["content"];
    assert_eq!(summarize[1]["image_url"]["url"], url);

    let after = messages(&endpoint, 2);
    assert_eq!(after.len(), 1);
    let content = &after[0]["content"];
    let summary = content[0]["text"].as_str().unwrap();
    let words = history::FIRST_WORDS;
    let quote = format!("And this?\n\n{line}]{TIME}\n</summary>{words}");
    assert!(summary.ends_with(&quote));
    assert_eq!(content[1]["image_url"]["url"], url);
}

#[test]
fn the_prompt_lists_the_tools_and_their_rules() {
    let provider = Arc::new(OpenAi::new("http://127.0.0.1:1/v1", None));
    let harness = AgentHarness::new(provider, tools::builtin(), models(None));
    let prompt = harness.prompt(&[("memory", "Likes tea")]);
    assert!(prompt.system.starts_with(AgentHarness::PREAMBLE));
    assert!(prompt.system.contains(
        "<tools>\n- read: Read file contents\n- shell: Execute bash commands"
    ));
    assert!(prompt.system.contains(
        "<rules>\n- Use read to examine files instead of cat or sed.\n"
    ));
    assert!(prompt.system.contains(
        "\n- When you use what you read in a file, a mail or a web page, \
         say where it is from: the link of a page, the name and page of a \
         file.\n"
    ));
    assert!(prompt.system.contains(
        "\n- Each of the user's messages comes with a note of when they sent \
         it, in their time zone when it is known. Say times, and set \
         schedules, in that zone unless they name another. When it isn't \
         known, ask, or say which zone you used. Don't run a command to find \
         the time.\n"
    ));
    assert!(prompt.system.contains(
        "\n- Call a file the user attached by its name. Give its path only \
         when they ask where it is.\n"
    ));
    // How it answers and asks, and its figures.
    for rule in [
        "End every turn with a message, also when a card or a question \
         follows it. Say what you did, what you found and where things \
         stand: what is in the cart and at what price, what is held and \
         until when, and that nothing is ordered or booked yet when that is \
         so.",
        "A response without a tool call ends your turn. When you say you \
         will take a step, make its call in that same response.",
        "As you read more, older tool results drop out of your context. \
         When you have read three pages for a request, write what you have \
         found so far in a short message, with the figures and the sites \
         that showed them, before you read more.",
        "Your turn ends with ask_user, so say what you have to say in your \
         message before the call: what you did and found, the figures and \
         the links. The question itself is one or two short sentences. Ask \
         one question at a time.",
        "Answer what was asked. For each message from the person, lead with \
         the answer if you need no tool, or a question if you need to ask \
         first. Otherwise, before your first tool call, even to read a \
         skill, write one short sentence about what you'll do for the \
         person. Name the subject and useful places to look. For example, \
         \"I'll compare robot vacuums under $400 on a few review sites, then \
         check prices.\" Or \"I'll save your report as a PDF.\" Skip greetings \
         and filler. Leave out your tools, skills, limits and internal steps \
         by any name, including methods, playbooks, guides and instructions. \
         Make the calls in the same response. When the answer is a list, give \
         it first. Cards showing the items count as the list.",
        "Say nothing of your own tools, skills, connections or limits unless \
         the user asks, or must act on it.",
        "Give a price as the page shows it, with the site that showed it, \
         and say what it covers: one way or return, per night or the stay, \
         with or without taxes and fees. Call a total final only when the \
         checkout page showed it.",
        "Check a sum or a difference before you write it.",
        "A time or a limit the user gave is exact: \"after 7pm\" leaves out \
         7:00.",
    ] {
        let rule = format!("\n- {rule}\n");
        assert_eq!(prompt.system.matches(&rule).count(), 1, "{rule}");
    }
    assert!(
        prompt
            .system
            .ends_with("</rules>\n\n<memory>\nLikes tea\n</memory>")
    );
    assert_eq!(prompt.tools.len(), 7);
    assert_eq!(prompt.tools[0]["function"]["name"], "read");

    // The request for a prefill is the next one a turn would make.
    let turn = turn(&harness, asked("Hi"), Mode::Ask);
    let computer = computer();
    let request = harness.request(&turn, &computer);
    let request = futures_executor::block_on(request).unwrap();
    assert_eq!(
        request.messages,
        [
            Message::System {
                text: turn.prompt.system.clone(),
            },
            Message::User {
                text: format!("Hi{SENT}"),
                images: Vec::new(),
            },
        ]
    );
    assert_eq!(request.tools, prompt.tools);
    assert_eq!(request.cache_key, Some(turn.path[0].id.to_string()));
}

/// A request uses today's rules in place of old rules in a pinned prompt.
#[test]
fn a_chat_pinned_before_today_gets_the_new_rules() {
    // The rules, as chats were pinned with them.
    let uploads = "Files the user attaches are saved on your computer under \
                   uploads/, at the path each message gives. Read them with \
                   the computer's programs. A cloud computer has pdftotext \
                   for a PDF; pandoc for docx, odt, epub, rtf and html; and \
                   python3 with the modules pypdf, openpyxl, docx and pptx. \
                   If pdftotext prints nothing, the PDF is a scan, so render \
                   its pages with `pdftoppm -r 300 -png` and read each with \
                   tesseract";
    let blind = "You can't see images, but tesseract can read English text \
                 in one. When asked to look at an image, say plainly that you \
                 can't see it, and offer to read its text";
    let seeing = "You see the images a message attaches, unless an image's \
                  line says it wasn't shown to you. Then you can't see it: \
                  when asked to look at it, say so plainly, and offer to \
                  read its text with tesseract, which reads English";
    let unlinked = "Show file paths clearly when working with files";
    let system = |system: String| {
        let prompt = Prompt {
            system,
            tools: Vec::new(),
        };
        let model = ModelId::from(MODEL);
        let none = Shown::default();
        let request = helpers::request(
            &[],
            &prompt,
            &[],
            &model,
            None,
            None,
            models(None).other,
            &none,
        );
        request.messages[0].clone()
    };
    let (uploads_now, image_now) =
        (AgentHarness::UPLOADS_RULE, AgentHarness::IMAGE_RULE);

    // Before the model saw images, one rule ended with the blind one.
    let pinned = system(format!("<rules>\n- {uploads}. {blind}\n</rules>"));
    let text = format!("<rules>\n- {uploads_now}. {image_now}\n</rules>");
    assert_eq!(pinned, Message::System { text });

    let pinned = system(format!("<rules>\n- {uploads}\n- {seeing}\n</rules>"));
    let text = format!("<rules>\n- {uploads_now}\n- {image_now}\n</rules>");
    assert_eq!(pinned, Message::System { text });

    let pinned = system(format!("<rules>\n- Be brief\n- {unlinked}\n</rules>"));
    let paths_now = AgentHarness::PATHS_RULE;
    let text = format!("<rules>\n- Be brief\n- {paths_now}\n</rules>");
    assert_eq!(pinned, Message::System { text });

    let list = "Answer what was asked. A request for a list gets the list \
                before anything else, and cards that show the items are that \
                list.";
    let answer = AgentHarness::ANSWER_RULE;
    for old in [list, AgentHarness::OLD_ANSWER_RULE] {
        let pinned = system(format!("<rules>\n- {old}\n</rules>"));
        let text = format!("<rules>\n- {answer}\n</rules>");
        assert_eq!(pinned, Message::System { text });
    }

    let other = "<rules>\n- Be brief\n</rules>".to_owned();
    let text = other.clone();
    assert_eq!(system(other), Message::System { text });
}

/// A new chat's prompt has today's rules, and no old rule's text, which a
/// request would replace inside them.
#[test]
fn a_new_chats_prompt_holds_no_old_rule() {
    let provider = Arc::new(OpenAi::new("http://127.0.0.1:1", None));
    let harness = AgentHarness::new(provider, tools::builtin(), models(None));
    let system = harness.prompt(&[]).system;
    for rule in AgentHarness::RULES {
        assert!(system.contains(rule), "{rule}");
    }
    for (old, _) in AgentHarness::OLD_RULES {
        assert!(!system.contains(old), "{old}");
    }
    assert!(system.contains("link it, as in [trip.md](~/notes/trip.md)"));
}

/// A harness without a computer leaves out the tools that work on one and
/// the rules for it, and opens its prompt with its own words.
#[test]
fn a_start_without_a_computer_offers_no_computer_tool() {
    let provider = Arc::new(OpenAi::new("http://127.0.0.1:1", None));
    let harness = AgentHarness::new(provider, tools::builtin(), models(None));
    let prompt = harness.without_computer().prompt(&[]);
    let declared = prompt
        .tools
        .iter()
        .map(|tool| tool["function"]["name"].clone())
        .collect::<Vec<_>>();
    assert_eq!(declared, [json!(AskTool.name())]);
    let opening = AgentHarness::PREAMBLE_WITHOUT_COMPUTER;
    assert!(prompt.system.starts_with(opening));
    for rule in AgentHarness::COMPUTER_RULES {
        assert!(!prompt.system.contains(rule), "{rule}");
    }
    assert!(prompt.system.contains(AgentHarness::RULES[0]));
}

/// Without a computer, each request says so in its `plan` section, and a
/// call of a tool that works on the computer, which the chat's prompt
/// declares from a start with one, fails with words that say what the plan
/// adds. A tool that the prompt doesn't declare is still not found.
#[tokio::test]
async fn a_pinned_computer_tool_says_what_the_plan_adds() {
    let ls = shell("ls");
    let calls = [("c1", "shell", ls.as_str()), ("c2", "fly", "{}")];
    let replies = [
        Reply::text("Hello"),
        Reply::calls("", &calls),
        Reply::text("I can't"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let with = harness(&endpoint);
    let pinned = with.prompt(&[]);
    let path = asked("Hi");
    let first = turn(&with, path.clone(), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&with, first, &computer(), sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);

    let without = harness(&endpoint).without_computer();
    let path = asked_after(&sink.path(&path), 0xb0, "List my files");
    let next = turn(&without, path, Mode::Ask);
    let sink = RecordingSink::after(&sink);
    let (end, sink, _) = run(&without, next, &NoComputer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let plan = AgentHarness::PLAN;
    let system = format!("{}\n\n<plan>\n{plan}\n</plan>", pinned.system);
    for request in &endpoint.requests()[1..] {
        assert_eq!(request["messages"][0]["content"], system);
        assert_eq!(request["tools"], json!(pinned.tools));
    }
    let refused = without.missing(&pinned, "shell");
    assert!(refused.starts_with("shell works on your computer"));
    let stored = payloads(&sink);
    assert!(stored.contains(&result("c1", &refused, true)));
    assert!(stored.contains(&result("c2", "Tool fly not found", true)));
}

/// A tool named `retired`, declared if `0`, which fails each call with
/// [`Self::WHY`].
struct Retired(bool);

impl Retired {
    const WHY: &str = "retired is gone";
}

#[async_trait]
impl Tool for Retired {
    fn name(&self) -> &str {
        "retired"
    }

    fn description(&self) -> &str {
        "Did something once"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Did something once")
    }

    fn guidelines(&self) -> &[&str] {
        &["Call retired rarely"]
    }

    fn declared(&self) -> bool {
        self.0
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        _: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        Err(ToolError::Failed(Self::WHY.to_owned()))
    }
}

/// A tool that a harness holds and doesn't declare is in no part of its
/// prompt. It still answers a call from a chat whose prompt declares it,
/// without a computer too, where a declared tool that the harness lacks is
/// taken for one of the computer's.
#[tokio::test]
async fn an_undeclared_tool_still_answers() {
    let replies = [
        Reply::text("Hello"),
        Reply::calls("", &[("c1", "retired", "{}")]),
        Reply::text("I can't"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let holding = |declared| {
        let ask = Arc::new(AskTool) as Arc<dyn Tool>;
        let tools = vec![ask, Arc::new(Retired(declared))];
        harness_with(&endpoint, tools, None)
    };
    let lacking = harness_with(&endpoint, vec![Arc::new(AskTool)], None);
    assert_eq!(holding(false).prompt(&[]), lacking.prompt(&[]));

    let declaring = holding(true);
    let pinned = declaring.prompt(&[]);
    assert_ne!(pinned, lacking.prompt(&[]));
    let path = asked("Hi");
    let first = turn(&declaring, path.clone(), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) =
        run(&declaring, first, &computer(), sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);

    let later = holding(false).without_computer();
    let path = asked_after(&sink.path(&path), 0xb0, "Do it again");
    let next = turn(&later, path, Mode::Ask);
    let sink = RecordingSink::after(&sink);
    let (end, sink, _) = run(&later, next, &NoComputer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(endpoint.requests()[1]["tools"], json!(pinned.tools));
    assert!(payloads(&sink).contains(&result("c1", Retired::WHY, true)));
}

/// A chat begun without a computer runs, on a start with one, on that
/// start's prompt, which declares the computer's tools, and then pins it.
#[tokio::test]
async fn a_chat_begun_without_runs_on_the_computers_prompt() {
    let replies = ["Hello", "Now I can", "Still"].map(Reply::text);
    let endpoint = ScriptedEndpoint::start(replies).await;
    let without = harness(&endpoint).without_computer();
    let path = asked("Hi");
    let first = turn(&without, path.clone(), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&without, first, &NoComputer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);

    let with = harness(&endpoint);
    let prompt = with.prompt(&[]);
    let path = asked_after(&sink.path(&path), 0xb0, "Now?");
    let next = turn(&with, path.clone(), Mode::Ask);
    let sink = RecordingSink::after(&sink);
    let (end, sink, _) = run(&with, next, &computer(), sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let request = &endpoint.requests()[1];
    assert_eq!(request["messages"][0]["content"], prompt.system);
    assert_eq!(request["tools"], json!(prompt.tools));

    // The chat goes on with the prompt it pinned then, though the start's
    // has changed since.
    let path = asked_after(&sink.path(&path), 0xc0, "Again?");
    let mut again = turn(&with, path, Mode::Ask);
    again.prompt = Prompt {
        system: "Changed".to_owned(),
        tools: Vec::new(),
    };
    let sink = RecordingSink::after(&sink);
    let (end, _, _) = run(&with, again, &computer(), sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let request = &endpoint.requests()[2];
    assert_eq!(request["messages"][0]["content"], prompt.system);
}

/// A tool whose calls wait for a signed approval if `signed`, and can't
/// be cancelled once they run. If `waits`, a call waits to run until it is
/// stopped.
struct Pay {
    signed: bool,
    waits: bool,
    waiting: AtomicBool,
    started: AtomicBool,
    paid: AtomicBool,
}

impl Pay {
    fn new(signed: bool) -> Arc<Self> {
        Self::with(signed, false)
    }

    /// A `Pay` whose calls wait to run until they are stopped.
    fn waiting() -> Arc<Self> {
        Self::with(false, true)
    }

    fn with(signed: bool, waits: bool) -> Arc<Self> {
        Arc::new(Self {
            signed,
            waits,
            waiting: AtomicBool::new(false),
            started: AtomicBool::new(false),
            paid: AtomicBool::new(false),
        })
    }
}

#[async_trait]
impl Tool for Pay {
    fn name(&self) -> &str {
        "pay"
    }

    fn description(&self) -> &str {
        "Pays"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        self.signed.then_some(Gate::SignedApproval)
    }

    fn cancellable(&self) -> bool {
        false
    }

    async fn ready(&self) {
        if self.waits {
            self.waiting.store(true, Ordering::SeqCst);
            std::future::pending().await
        }
    }

    async fn run(
        &self,
        _: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.started.store(true, Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(200)).await;
        self.paid.store(true, Ordering::SeqCst);
        Ok("Paid".to_owned())
    }
}

/// A tool that answers with `0`.
struct Says(String);

#[async_trait]
impl Tool for Says {
    fn name(&self) -> &str {
        "says"
    }

    fn description(&self) -> &str {
        "Says something"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        _: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        Ok(self.0.clone())
    }
}

/// A tool that says whether anybody attends its call's turn, and the
/// turn's mode.
struct Attended;

#[async_trait]
impl Tool for Attended {
    fn name(&self) -> &str {
        "attended"
    }

    fn description(&self) -> &str {
        "Says whether anybody attends"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        _: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let attended = if cx.unattended() {
            "nobody"
        } else {
            "somebody"
        };
        Ok(format!("{attended} in {:?}", cx.mode()))
    }
}

/// A call knows whether anybody attends its turn, and the turn's mode, as
/// the turn says.
#[tokio::test]
async fn a_call_knows_how_its_turn_runs() {
    for (unattended, mode) in [(false, Mode::Auto), (true, Mode::Ask)] {
        let calls = [("a1", "attended", "{}")];
        let replies = [Reply::calls("", &calls), Reply::text("Done")];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let harness = harness_with(&endpoint, vec![Arc::new(Attended)], None);
        let asked = asked("Who is there?");
        let turn = Turn {
            unattended,
            sections: Vec::new(),
            ..turn(&harness, asked.clone(), mode)
        };
        let sink = RecordingSink::default();
        let (end, sink, _) =
            run(&harness, turn, &computer(), sink, nothing).await;
        assert_eq!(end.unwrap(), TurnEnd::Done);
        let result = sink.path(&asked).into_iter().find_map(|node| match node
            .payload
        {
            Payload::ToolResult { output, .. } => Some(output),
            _ => None,
        });
        let said = if unattended { "nobody" } else { "somebody" };
        let said = vec![Part::Text {
            text: format!("{said} in {mode:?}"),
        }];
        assert_eq!(result, Some(said));
    }
}

/// A tool that sets the user's time zone for the turn's later calls, as
/// its input's `set` says, or else says the zone and the request of the
/// user's latest message, by its `n`.
struct Zone;

#[async_trait]
impl Tool for Zone {
    fn name(&self) -> &str {
        "zone"
    }

    fn description(&self) -> &str {
        "Sets or says the user's time zone"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        if let Some(set) = input.get("set") {
            cx.set_time_zone(set.as_str().map(str::to_owned));
            return Ok("Set".to_owned());
        }
        let zone = cx.time_zone().unwrap_or("none");
        let message =
            cx.message().map_or("none".to_owned(), |m| m.n.to_string());
        Ok(format!("{zone} {message}"))
    }
}

/// A call takes the user's time zone as an earlier call of its turn set
/// it, until the user's next message, whose zone it takes then.
#[tokio::test]
async fn a_call_takes_the_zone_an_earlier_call_set() {
    let set = r#"{"set":"America/New_York"}"#;
    let first = [
        ("z1", "zone", "{}"),
        ("z2", "zone", set),
        ("z3", "zone", "{}"),
        ("c1", "shell", &*shell("echo a")),
    ];
    let replies = [
        Reply::calls("", &first),
        Reply::calls("", &[("z4", "zone", "{}")]),
        Reply::text("Done"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let mut tools = tools::builtin();
    tools.push(Arc::new(Zone));
    let harness = harness_with(&endpoint, tools, None);
    let computer = computer();
    let handle = Arc::new(Mutex::new(None::<TurnHandle>));
    let steerer = handle.clone();
    computer.on_exec(move |exec| {
        let tokyo = Steer {
            tz: Some("Asia/Tokyo".to_owned()),
            ..steer()
        };
        let handle = steerer.lock().unwrap();
        assert!(handle.as_ref().unwrap().steer(tokyo));
        ExecOutput {
            stdout: exec.argv[2].clone().into_bytes(),
            stderr: Vec::new(),
            status: ExitStatus::Code(0),
        }
    });
    let keep = |turn_handle| {
        *handle.lock().unwrap() = Some(turn_handle);
        async {}
    };
    let mut asked = asked("Go");
    if let Payload::User { tz, from, .. } = &mut asked[0].payload {
        *tz = Some("Europe/Berlin".to_owned());
        *from = Some(RecordRef {
            writer: WriterId::from_array([0xd0; 16]),
            n: 3,
        });
    }
    let turn = turn(&harness, asked, Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer, sink, keep).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let said =
        payloads(&sink)
            .into_iter()
            .filter_map(|payload| match payload {
                Payload::ToolResult { call, output, .. }
                    if call.starts_with('z') =>
                    match &output[..] {
                        [Part::Text { text }] => Some(text.clone()),
                        _ => None,
                    },
                _ => None,
            });
    assert_eq!(
        said.collect::<Vec<_>>(),
        [
            "Europe/Berlin 3",
            "Set",
            "America/New_York 3",
            "Asia/Tokyo 7"
        ]
    );
}

/// A tool that gives a blob back, then succeeds or fails as its input says.
struct Gives;

impl Gives {
    fn blob() -> BlobRef {
        BlobRef {
            hash: BlobHash::from_array([7; 32]),
            name: Some("picture-1.jpg".to_owned()),
            media_type: "image/jpeg".to_owned(),
            size: 1234,
            rest: Map::new(),
        }
    }
}

#[async_trait]
impl Tool for Gives {
    fn name(&self) -> &str {
        "gives"
    }

    fn description(&self) -> &str {
        "Gives a blob back"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        cx.give(Self::blob());
        match input["fail"].as_bool() {
            Some(true) => Err(ToolError::Failed("Failed".to_owned())),
            _ => Ok("Given".to_owned()),
        }
    }
}

/// The blobs a call gives come after its text in its result, which the
/// model reads as a line for each; a call that fails gives none.
#[tokio::test]
async fn a_call_gives_blobs_after_its_text() {
    let calls = [("g1", "gives", "{}"), ("g2", "gives", r#"{"fail":true}"#)];
    let replies = [Reply::calls("", &calls), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness_with(&endpoint, vec![Arc::new(Gives)], None);
    let turn = turn(&harness, asked("Give"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer(), sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let given = Payload::ToolResult {
        call: "g1".to_owned(),
        output: vec![
            Part::Text {
                text: "Given".to_owned(),
            },
            Part::Blob {
                blob: Gives::blob(),
            },
        ],
        is_error: false,
    };
    let payloads = payloads(&sink);
    assert_eq!(payloads[2], given);
    assert_eq!(payloads[4], result("g2", "Failed", true));
    let requests = endpoint.requests();
    let read = &requests[1]["messages"][3]["content"];
    let line = "Given\n[Attached: picture-1.jpg (image/jpeg, 1234 bytes)]";
    assert_eq!(read, line);
}

/// A tool that answers the chat its call is in.
struct InChat;

#[async_trait]
impl Tool for InChat {
    fn name(&self) -> &str {
        "in_chat"
    }

    fn description(&self) -> &str {
        "Says which chat it is in"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        _: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        Ok(cx.chat().map(|chat| chat.to_string()).unwrap_or_default())
    }
}

/// A call knows its chat, by the root of the turn's path.
#[tokio::test]
async fn a_call_knows_its_chat() {
    let calls = [("a1", "in_chat", "{}")];
    let replies = [Reply::calls("", &calls), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness_with(&endpoint, vec![Arc::new(InChat)], None);
    let asked = asked_after(&asked("Hello"), 0xa1, "Which chat?");
    let turn = turn(&harness, asked.clone(), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer(), sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let result =
        sink.path(&asked)
            .into_iter()
            .find_map(|node| match node.payload {
                Payload::ToolResult { output, .. } => Some(output),
                _ => None,
            });
    let said = vec![Part::Text {
        text: asked[0].id.to_string(),
    }];
    assert_eq!(result, Some(said));
}
/// A response that reads `a.txt`.
fn reading() -> Reply {
    Reply::calls("", &[("c1", "read", &*read("a.txt"))])
}

/// The most responses a turn takes, by whether nobody attends it.
const MOST_RESPONSES: [(bool, usize); 2] = [
    (false, AgentHarness::MAX_RESPONSES),
    (true, AgentHarness::MAX_UNATTENDED_RESPONSES),
];

/// A model that never stops calling tools is stopped before its response
/// past the most a turn takes, with what it did kept and a line for the
/// user. The count is the path's, so a turn restarted before its last
/// response stops after it, and the user's next message starts it again.
#[tokio::test]
async fn a_looping_model_is_stopped_after_a_turns_most_responses() {
    for (unattended, most) in MOST_RESPONSES {
        let endpoint = ScriptedEndpoint::start(vec![reading(); most]).await;
        let harness = harness(&endpoint);
        let computer = computer();
        let turn_from = |path: &[Node]| Turn {
            unattended,
            sections: Vec::new(),
            ..turn(&harness, path.to_vec(), Mode::Auto)
        };
        let stopped = |end: Result<TurnEnd, HarnessError>| {
            let error = end.unwrap_err();
            assert!(matches!(error, HarnessError::Steps(n) if n == most));
            error.to_string()
        };

        let asked = asked("Go");
        let sink = RecordingSink::default();
        let (end, sink, _) =
            run(&harness, turn_from(&asked), &computer, sink, nothing).await;
        let line = format!(
            "This turn was stopped after {most} steps. Say continue to go on."
        );
        assert_eq!(stopped(end), line);
        assert_eq!(endpoint.requests().len(), most);
        let path = sink.path(&asked);
        assert_eq!(path.len(), 1 + 3 * most);
        assert_eq!(path.last().unwrap().payload, result("c1", "A", false));

        // Restarted before its last response, the turn makes it, then stops.
        endpoint.push([reading()]);
        let cut = &path[..path.len() - 3];
        let sink = RecordingSink::after(&sink);
        let (end, sink, _) =
            run(&harness, turn_from(cut), &computer, sink, nothing).await;
        stopped(end);
        assert_eq!(
            payloads(&sink),
            [
                assistant(""),
                call("c1", "read", &read("a.txt"), None),
                result("c1", "A", false),
            ]
        );
        assert_eq!(endpoint.requests().len(), most + 1);

        // The user's next message goes on from the path.
        endpoint.push([Reply::text("Done")]);
        let next = asked_after(&path, 0, "Continue");
        let sink = RecordingSink::after(&sink);
        let (end, sink, _) =
            run(&harness, turn_from(&next), &computer, sink, nothing).await;
        assert_eq!(end.unwrap(), TurnEnd::Done);
        assert_eq!(payloads(&sink), [assistant("Done")]);
        let sent = messages(&endpoint, most + 1);
        let continued = format!("Continue{SENT}");
        let continued = json!({ "role": "user", "content": continued });
        assert_eq!(sent[sent.len() - 1], continued);
        // The path's last result comes before it, with a note to tell the
        // user what was found where the turn is attended.
        assert_eq!(sent[sent.len() - 2]["tool_call_id"], "c1");
    }
}

/// A turn whose home restarts while each of its calls runs ends, failed,
/// once three of its calls were interrupted, without asking the model
/// again; with two it goes on. The count is the path's, so the user's next
/// message starts it again.
#[tokio::test]
async fn a_turn_that_keeps_restarting_its_home_ends() {
    let endpoint = ScriptedEndpoint::start(Vec::new()).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let mut path = asked("Go");
    let mut sink = RecordingSink::default();
    for interrupted in 0..AgentHarness::MAX_INTERRUPTED {
        endpoint.push([reading(), Reply::text("Done")]);
        let again = turn(&harness, path.clone(), Mode::Auto);
        let after = RecordingSink::after(&sink);
        let (end, after, _) =
            run(&harness, again, &computer, after, nothing).await;
        assert_eq!(end.unwrap(), TurnEnd::Done, "{interrupted} interrupted");
        assert_eq!(endpoint.requests().len(), 2 * (interrupted + 1));
        // Restarted while its call ran: the path ends at the call's node,
        // after the interrupted call's result, if any.
        let cut = path.len() + 2 + usize::from(interrupted > 0);
        path = after.path(&path)[..cut].to_vec();
        sink = after;
    }

    let last = turn(&harness, path.clone(), Mode::Auto);
    let after = RecordingSink::after(&sink);
    let (end, after, _) = run(&harness, last, &computer, after, nothing).await;
    let error = end.unwrap_err();
    assert!(matches!(error, HarnessError::Restarts));
    let line = "The agent's home restarted three times during this turn, so \
                the turn was stopped.";
    assert_eq!(error.to_string(), line);
    assert_eq!(payloads(&after), [result("c1", reason::INTERRUPTED, true)]);
    assert_eq!(endpoint.requests().len(), 6);

    // The user's next message goes on from the path.
    endpoint.push([Reply::text("Done")]);
    let next = asked_after(&after.path(&path), 0, "Try again");
    let next = turn(&harness, next, Mode::Auto);
    let after = RecordingSink::after(&after);
    let (end, after, _) = run(&harness, next, &computer, after, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(payloads(&after), [assistant("Done")]);
}

/// A turn whose model answers in the last response a turn takes is done.
#[tokio::test]
async fn a_turn_that_answers_in_its_last_response_is_done() {
    for (unattended, most) in MOST_RESPONSES {
        let mut replies = vec![reading(); most - 1];
        replies.push(Reply::text("Done"));
        let endpoint = ScriptedEndpoint::start(replies).await;
        let harness = harness(&endpoint);
        let turn = Turn {
            unattended,
            sections: Vec::new(),
            ..turn(&harness, asked("Go"), Mode::Auto)
        };
        let sink = RecordingSink::default();
        let (end, sink, _) =
            run(&harness, turn, &computer(), sink, nothing).await;
        assert_eq!(end.unwrap(), TurnEnd::Done);
        assert_eq!(endpoint.requests().len(), most);
        assert_eq!(payloads(&sink).last(), Some(&assistant("Done")));
    }
}

/// A stop waits for a call that can't be cancelled, then ends the turn.
#[tokio::test]
async fn a_stop_waits_for_a_call_that_cant_be_cancelled() {
    let calls = [("p1", "pay", "{}"), ("c2", "shell", &*shell("echo b"))];
    let endpoint = ScriptedEndpoint::start([Reply::calls("", &calls)]).await;
    let pay = Pay::new(false);
    let mut tools = tools::builtin();
    tools.push(pay.clone());
    let harness = harness_with(&endpoint, tools, None);
    let computer = computer();
    let started = &pay.started;
    let stop = |handle: TurnHandle| async move {
        while !started.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(handle.stop());
    };
    let turn = turn(&harness, asked("Pay"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer, sink, stop).await;
    assert_eq!(end.unwrap(), TurnEnd::Stopped);
    assert_eq!(
        payloads(&sink)[1..],
        [
            call("p1", "pay", "{}", None),
            result("p1", "Paid", false),
            call("c2", "shell", &shell("echo b"), None),
            result("c2", reason::TURN_STOPPED, true),
        ]
    );
}

/// A stop ends a call's wait to run, even one that a stop can't cancel
/// once it runs, and the call doesn't run.
#[tokio::test]
async fn a_stop_ends_a_calls_wait_to_run() {
    let calls = [("p1", "pay", "{}"), ("c2", "shell", &*shell("echo b"))];
    let endpoint = ScriptedEndpoint::start([Reply::calls("", &calls)]).await;
    let pay = Pay::waiting();
    let mut tools = tools::builtin();
    tools.push(pay.clone());
    let harness = harness_with(&endpoint, tools, None);
    let computer = computer();
    let waiting = &pay.waiting;
    let stop = |handle: TurnHandle| async move {
        while !waiting.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(handle.stop());
    };
    let turn = turn(&harness, asked("Pay"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn, &computer, sink, stop).await;
    assert_eq!(end.unwrap(), TurnEnd::Stopped);
    assert_eq!(
        payloads(&sink)[1..],
        [
            call("p1", "pay", "{}", None),
            result("p1", reason::TURN_STOPPED, true),
            call("c2", "shell", &shell("echo b"), None),
            result("c2", reason::TURN_STOPPED, true),
        ]
    );
    assert!(!pay.started.load(Ordering::SeqCst));
}

/// A signed gate's approval without a signature is refused, and its call
/// doesn't run.
#[tokio::test]
async fn a_signed_gate_needs_a_signature() {
    let calls = [("p1", "pay", "{}")];
    let replies = [Reply::calls("", &calls), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let pay = Pay::new(true);
    let mut tools = tools::builtin();
    tools.push(pay.clone());
    let harness = harness_with(&endpoint, tools, None);
    let computer = computer();
    let asked = asked("Pay");
    let first = turn(&harness, asked.clone(), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    let gated = sink.finished()[1].0;
    assert_eq!(end.unwrap(), TurnEnd::Approval { call: gated });

    let path = sink.path(&asked);
    for sig in [None, Some(ed25519::Signature::new([5; 64]))] {
        let approval = Approval {
            node: NodeId::from_array([0xf2; 16]),
            call: gated,
            allow: true,
            sig,
        };
        let approve = |handle: TurnHandle| {
            assert!(handle.approve(approval.clone()));
            async {}
        };
        let next = turn(&harness, path.clone(), Mode::Auto);
        let after = RecordingSink::after(&sink);
        let (end, after, _) =
            run(&harness, next, &computer, after, approve).await;
        match sig {
            None => {
                assert!(matches!(end, Err(HarnessError::Invalid(_))));
                assert!(after.finished().is_empty());
                assert!(!pay.paid.load(Ordering::SeqCst));
            }
            Some(_) => {
                assert_eq!(end.unwrap(), TurnEnd::Done);
                assert_eq!(payloads(&after)[1], result("p1", "Paid", false));
            }
        }
    }
}

/// A tool that asks in `ask` mode, binding its approval to `a.txt` as it
/// is then, and answers with what its approval bound.
struct Binds;

#[async_trait]
impl Tool for Binds {
    fn name(&self) -> &str {
        "binds"
    }

    fn description(&self) -> &str {
        "Binds a.txt"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, mode: Mode, _: &Value) -> Option<Gate> {
        (mode == Mode::Ask).then_some(Gate::Approval)
    }

    async fn bind(
        &self,
        _: &Value,
        computer: &dyn Computer,
        _: Option<NodeId>,
        _: Option<&str>,
    ) -> Result<Bound, ToolError> {
        let read = computer.read(Path::new("a.txt"), None).await;
        let read =
            read.map_err(|_| ToolError::Failed("No a.txt".to_owned()))?;
        Ok(json!(String::from_utf8(read.data).unwrap()).into())
    }

    async fn run(
        &self,
        _: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        Ok(match cx.bound() {
            Some(bound) => format!("Bound {bound}"),
            None => "Unbound".to_owned(),
        })
    }
}

/// An approval of [`Binds`]'s call `b1`, at node `call`.
fn bind_approval(call: NodeId) -> Approval {
    Approval {
        node: NodeId::from_array([0xf2; 16]),
        call,
        allow: true,
        sig: None,
    }
}

/// A gated call's approval binds what its tool read before asking, which
/// the call's node keeps: approved after `a.txt` changed, from the path as
/// a restart has it, the call runs with what was bound. A call that asks
/// nothing binds nothing.
#[tokio::test]
async fn a_gated_call_binds_its_approval_before_asking() {
    let calls = [("b1", "binds", "{}")];
    let replies = || [Reply::calls("", &calls), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(replies()).await;
    let harness = harness_with(&endpoint, vec![Arc::new(Binds)], None);
    let computer = computer();
    let asked = asked("Bind");
    let first = turn(&harness, asked.clone(), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    let gated = sink.finished()[1].0;
    assert_eq!(end.unwrap(), TurnEnd::Approval { call: gated });
    let path = sink.path(&asked);
    let entry = path.last().unwrap().harness.as_deref().unwrap();
    let entry = serde_json::from_str::<Value>(entry).unwrap();
    assert_eq!(entry["bound"], "A");

    computer.write(Path::new("a.txt"), b"B").await.unwrap();
    let approve = |handle: TurnHandle| {
        assert!(handle.approve(bind_approval(gated)));
        async {}
    };
    let next = turn(&harness, path, Mode::Ask);
    let after = RecordingSink::after(&sink);
    let (end, after, _) = run(&harness, next, &computer, after, approve).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(payloads(&after)[1], result("b1", "Bound \"A\"", false));

    let endpoint = ScriptedEndpoint::start(replies()).await;
    let harness = harness_with(&endpoint, vec![Arc::new(Binds)], None);
    let auto = turn(&harness, asked.clone(), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, auto, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(
        payloads(&sink)[1..3],
        [
            call("b1", "binds", "{}", None),
            result("b1", "Unbound", false),
        ]
    );
    assert_eq!(sink.path(&asked)[2].harness, None);
}

/// A gated call whose tool can't bind its approval fails at once, nobody
/// asked, and the model plans again.
#[tokio::test]
async fn a_call_that_cant_bind_is_never_asked() {
    let calls = [("b1", "binds", "{}")];
    let replies = [Reply::calls("", &calls), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness_with(&endpoint, vec![Arc::new(Binds)], None);
    let computer = MemoryComputer::new(ComputerState::Ready);
    let ask = turn(&harness, asked("Bind"), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, ask, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(
        payloads(&sink)[1..],
        [
            call("b1", "binds", "{}", None),
            result("b1", "No a.txt", true),
            assistant("Done"),
        ]
    );
}

/// A gated call that a harness without [`Tool::bind`] asked runs, once
/// approved, with nothing bound.
#[tokio::test]
async fn a_call_asked_before_binding_runs_with_nothing_bound() {
    let endpoint = ScriptedEndpoint::start([Reply::text("Done")]).await;
    let harness = harness_with(&endpoint, vec![Arc::new(Binds)], None);
    let called = json!({ "id": "b1", "name": "binds", "text": "{}" });
    let entry = json!({ "v": 1, "calls": [called] });
    let mut path = appended(&asked("Bind"), 0xb0, answer("", None, None));
    path.last_mut().unwrap().harness = Some(entry.to_string());
    let gated = call("b1", "binds", "{}", Some(Gate::Approval));
    let path = appended(&path, 0xb1, gated);
    let node = path.last().unwrap().id;
    let approve = |handle: TurnHandle| {
        assert!(handle.approve(bind_approval(node)));
        async {}
    };
    let next = turn(&harness, path, Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, next, &computer(), sink, approve).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(payloads(&sink)[1], result("b1", "Bound null", false));
}

/// A tool that asks in `ask` mode, and says that a call will do what its
/// input's `preview` says.
struct Previews;

#[async_trait]
impl Tool for Previews {
    fn name(&self) -> &str {
        "previews"
    }

    fn description(&self) -> &str {
        "Says what it will do"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, mode: Mode, _: &Value) -> Option<Gate> {
        (mode == Mode::Ask).then_some(Gate::Approval)
    }

    async fn bind(
        &self,
        input: &Value,
        _: &dyn Computer,
        _: Option<NodeId>,
        _: Option<&str>,
    ) -> Result<Bound, ToolError> {
        Ok(Bound {
            value: Value::Null,
            preview: input["preview"].as_str().map(str::to_owned),
        })
    }

    async fn run(
        &self,
        _: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        Ok("Done".to_owned())
    }
}

/// A gated call's node keeps what its tool says the call will do, capped
/// ([`text::preview`]), however long the tool made it, and nothing for a
/// preview that says nothing.
#[tokio::test]
async fn a_calls_preview_is_kept_capped() {
    let long = format!("one \u{7}\n\n two\nthree\n{}\nfive", "é".repeat(1300));
    let capped = format!("one\ntwo\nthree\n{}…", "é".repeat(1185));
    let said = [(long.as_str(), Some(capped.as_str())), (" \n\u{7}", None)];
    for (said, kept) in said {
        let input = json!({ "preview": said }).to_string();
        let calls = [("p1", "previews", input.as_str())];
        let replies = [Reply::calls("", &calls)];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let harness = harness_with(&endpoint, vec![Arc::new(Previews)], None);
        let ask = turn(&harness, asked("Preview"), Mode::Ask);
        let sink = RecordingSink::default();
        let (end, sink, _) =
            run(&harness, ask, &computer(), sink, nothing).await;
        let gated = sink.finished()[1].0;
        assert_eq!(end.unwrap(), TurnEnd::Approval { call: gated });
        let Payload::ToolCall { preview, .. } = &payloads(&sink)[1] else {
            panic!("Not a call");
        };
        assert_eq!(preview.as_deref(), kept);
    }
}

/// A path that a later version of this harness wrote to runs, without
/// its entries' fields that this version doesn't know. One whose entries
/// are of a higher version fails the turn, saying to update lexebot.
#[tokio::test]
async fn a_later_harnesss_path_runs_or_asks_for_an_update() {
    let endpoint = ScriptedEndpoint::start([Reply::text("Done")]).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let called =
        json!({ "id": "c1", "name": "read", "text": read("a.txt"), "x": 1 });
    let entry = json!({ "v": 1, "calls": [called], "plan": { "x": 1 } });
    let reading = answer("Reading", None, None);
    let mut path = appended(&asked("Read a"), 0xb0, reading);
    path.last_mut().unwrap().harness = Some(entry.to_string());
    let later = turn(&harness, path.clone(), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, later, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(
        payloads(&sink),
        [
            call("c1", "read", &read("a.txt"), None),
            result("c1", "A", false),
            assistant("Done"),
        ]
    );

    let newer = r#"{"v":2,"plan":{"x":1}}"#.to_owned();
    path.last_mut().unwrap().harness = Some(newer);
    let newer = turn(&harness, path, Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, newer, &computer, sink, nothing).await;
    let error = end.unwrap_err();
    assert!(matches!(error, HarnessError::Newer));
    assert!(error.to_string().contains("Update lexebot"), "{error}");
    assert!(sink.finished().is_empty());
}

// --- A chat that read mail --- //

/// Reading a stranger's mail changes no gate, within the response that read
/// it as well: `shell` runs unasked in `auto` mode, and asks in `ask` mode,
/// its node giving no reason either way.
#[tokio::test]
async fn reading_mail_changes_no_gate() {
    let echo = shell("echo a");
    let calls = [("m1", Inbox::NAME, "{}"), ("c1", "shell", &*echo)];
    let cases = [(Mode::Auto, None), (Mode::Ask, Some(Gate::Approval))];
    for (mode, gate) in cases {
        let replies = [Reply::calls("", &calls), Reply::text("Done")];
        let endpoint = ScriptedEndpoint::start(replies).await;
        let mut tools = tools::builtin();
        tools.push(Arc::new(Inbox));
        let harness = harness_with(&endpoint, tools, None);
        let turn = turn(&harness, asked("Read my mail"), mode);
        let computer = computer();
        let sink = RecordingSink::default();
        let (end, sink, _) =
            run(&harness, turn, &computer, sink, nothing).await;
        let waits = matches!(end.unwrap(), TurnEnd::Approval { .. });
        assert_eq!(waits, gate.is_some());
        assert_eq!(
            payloads(&sink)[1..4],
            [
                call("m1", Inbox::NAME, "{}", None),
                result("m1", Inbox::MAIL, false),
                call("c1", "shell", &echo, gate),
            ]
        );
        assert_eq!(computer.execs().len(), usize::from(gate.is_none()));
    }
}

/// Two calls of a response with one id are two calls. Each runs once, in
/// auto mode or once approved, and the turn ends, through a stop or a
/// restart as well.
#[tokio::test]
async fn calls_with_one_id_run_once_each() {
    let calls = [
        ("x", "shell", &*shell("echo a")),
        ("x", "shell", &*shell("echo b")),
    ];
    let script = || [Reply::calls("", &calls), Reply::text("Done")];

    // In auto mode, the second gets an id of its own.
    let endpoint = ScriptedEndpoint::start(script()).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let turn1 = turn(&harness, asked("Go"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, _, _) = run(&harness, turn1, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(computer.execs().len(), 2);
    assert_eq!(
        messages(&endpoint, 1)[2..],
        [
            tool_message("x", "echo a"),
            tool_message("call_1", "echo b"),
        ]
    );

    // In ask mode, each waits for its own approval.
    let endpoint = ScriptedEndpoint::start(script()).await;
    let harness = self::harness(&endpoint);
    let computer = self::computer();
    let mut path = asked("Go");
    let mut sink = RecordingSink::default();
    for n in 0..3 {
        let next = turn(&harness, path.clone(), Mode::Ask);
        let head = path.last().unwrap().id;
        let approve = |handle: TurnHandle| {
            if n > 0 {
                let approval = Approval {
                    node: NodeId::from_array([0xf0 + n; 16]),
                    call: head,
                    allow: true,
                    sig: None,
                };
                assert!(handle.approve(approval));
            }
            async {}
        };
        let after = RecordingSink::after(&sink);
        let (end, after, _) =
            run(&harness, next, &computer, after, approve).await;
        match n {
            2 => assert_eq!(end.unwrap(), TurnEnd::Done),
            _ => assert!(matches!(end.unwrap(), TurnEnd::Approval { .. })),
        }
        path = after.path(&path);
        sink = after;
    }
    assert_eq!(computer.execs().len(), 2);

    // A stop during the first leaves the second not run.
    let calls = [("x", "hang", "{}"), ("x", "shell", &*shell("echo b"))];
    let endpoint = ScriptedEndpoint::start([Reply::calls("", &calls)]).await;
    let hang = Arc::new(Hang(AtomicBool::new(false)));
    let mut tools = tools::builtin();
    tools.push(hang.clone());
    let harness = harness_with(&endpoint, tools, None);
    let computer = self::computer();
    let hanging = &hang.0;
    let stop = |handle: TurnHandle| async move {
        while !hanging.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(handle.stop());
    };
    let turn2 = turn(&harness, asked("Go"), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, turn2, &computer, sink, stop).await;
    assert_eq!(end.unwrap(), TurnEnd::Stopped);
    assert_eq!(payloads(&sink).len(), 5);
    assert!(computer.execs().is_empty());

    // A path whose entry gives two calls one id, as no parser now does,
    // restarted after the first call's result.
    let entry = json!({
        "v": 1,
        "calls": [
            {
                "id": "x",
                "name": "shell",
                "arguments": { "command": "echo a" },
            },
            {
                "id": "x",
                "name": "shell",
                "arguments": { "command": "echo b" },
            },
        ],
    });
    let mut path = asked("Go");
    let nodes = [
        (assistant(""), Some(entry.to_string())),
        (call("x", "shell", &shell("echo a"), None), None),
        (result("x", "echo a", false), None),
    ];
    for (byte, (payload, harness)) in (0xa1..).zip(nodes) {
        path.push(Node {
            id: NodeId::from_array([byte; 16]),
            chat: ChatId::from_array([2; 16]),
            parent: path.last().map(|node| node.id),
            at: 0,
            re: None,
            payload,
            harness,
        });
    }
    let endpoint = ScriptedEndpoint::start([Reply::text("Done")]).await;
    let harness = self::harness(&endpoint);
    let computer = self::computer();
    let restart = turn(&harness, path, Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, restart, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(
        payloads(&sink)[..2],
        [
            call("x", "shell", &shell("echo b"), None),
            result("x", "echo b", false),
        ]
    );
    assert_eq!(computer.execs().len(), 1);
}

/// A tool that records an effect once it has done its work, then fails
/// if its input says to.
struct Sends;

#[async_trait]
impl Tool for Sends {
    fn name(&self) -> &str {
        "send"
    }

    fn description(&self) -> &str {
        "Sends a note"
    }

    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn cancellable(&self) -> bool {
        false
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let detail = json!({ "to": input["to"] });
        cx.effect("Sent a note".to_owned(), detail);
        match input["fail"].as_bool() {
            Some(true) =>
                Err(ToolError::Failed("Sent, then failed".to_owned())),
            _ => Ok("Sent".to_owned()),
        }
    }
}

/// A call's effects follow its result, whether it failed or not, and the
/// model is sent nothing of them. The turn goes on after one, and from one
/// when restarted there.
#[tokio::test]
async fn effects_follow_their_calls_results() {
    let send = |to: &str, fail: bool| json!({ "to": to, "fail": fail });
    let (a, b) = (send("a", false).to_string(), send("b", true).to_string());
    let calls = [("c1", "send", &*a), ("c2", "send", &*b)];
    let replies = [Reply::calls("", &calls), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let tools = vec![Arc::new(Sends) as Arc<dyn Tool>];
    let harness = harness_with(&endpoint, tools.clone(), None);
    let computer = computer();
    let asked = asked("Send");
    let first = turn(&harness, asked.clone(), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let effect = |to: &str| Payload::Effect {
        what: "Sent a note".to_owned(),
        detail: json!({ "to": to }),
    };
    assert_eq!(
        payloads(&sink),
        [
            assistant(""),
            call("c1", "send", &a, None),
            result("c1", "Sent", false),
            effect("a"),
            call("c2", "send", &b, None),
            result("c2", "Sent, then failed", true),
            effect("b"),
            assistant("Done"),
        ]
    );
    assert_eq!(
        messages(&endpoint, 1)[1..],
        [
            calling("", &calls),
            tool_message("c1", "Sent"),
            tool_message("c2", "Sent, then failed"),
        ]
    );

    // Restarted after the first call's effect, it runs the second.
    let cut = sink.path(&asked)[..5].to_vec();
    let endpoint = ScriptedEndpoint::start([Reply::text("Done")]).await;
    let harness = harness_with(&endpoint, tools, None);
    let again = turn(&harness, cut, Mode::Auto);
    let after = RecordingSink::after(&sink);
    let (end, after, _) = run(&harness, again, &computer, after, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    assert_eq!(
        payloads(&after),
        [
            call("c2", "send", &b, None),
            result("c2", "Sent, then failed", true),
            effect("b"),
            assistant("Done"),
        ]
    );
}

/// Whether `node` seals into a record, as a home writes it.
fn seals(node: &Node) -> bool {
    let agent = AgentSecret::new(Secret::new([7; 32]));
    let home = HomeId::from_array([1; 16]);
    let record = Record {
        v: Record::VERSION,
        epoch: 0,
        writer: home.into(),
        n: 0,
        at: 0,
        body: Body::Node(node.clone()),
        device: None,
    };
    let home_key = agent.derive_home_key(&home);
    agent
        .derive_log_key()
        .seal_record(&mut FastRng::new(), home_key.key_pair(), &record)
        .is_ok()
}

/// Every node the harness stores fits in a record. A call whose arguments
/// don't is cut, marked, and not run, and its result says how big it was.
/// A reply's reasoning is cut first. A tool's binary output is reported by
/// its size, and output too long is cut.
#[tokio::test]
async fn what_is_stored_fits_in_a_record() {
    let limit = seal::MAX_RECORD_LEN;
    let write = json!({ "path": "big.txt", "content": "y".repeat(limit) });
    let write = write.to_string();
    let calls = [
        ("c1", "write", &*write),
        ("c2", "says", "{}"),
        ("c3", "shell", &*shell("cat /bin/sh")),
    ];
    let Reply::Stream(mut chunks) = Reply::calls("Writing", &calls) else {
        unreachable!("Streams");
    };
    let reasoning = json!({ "reasoning": "r".repeat(limit) });
    let reasoning = json!({ "choices": [{ "index": 0, "delta": reasoning }] });
    chunks.insert(1, reasoning);
    let replies = [Reply::Stream(chunks), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let mut tools = tools::builtin();
    tools.push(Arc::new(Says("z\u{7}".repeat(limit))));
    let harness = harness_with(&endpoint, tools, None);
    let computer = computer();
    computer.on_exec(|_| ExecOutput {
        stdout: vec![0; 50 * 1024],
        stderr: Vec::new(),
        status: ExitStatus::Code(0),
    });
    let asked = asked("Write a big file");
    let first = turn(&harness, asked.clone(), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let path = sink.path(&asked);
    assert!(path.iter().all(seals));

    // The reasoning, cut first, and the text whole.
    let Payload::Assistant {
        text, reasoning, ..
    } = &path[1].payload
    else {
        panic!("Not a reply");
    };
    assert_eq!(text, "Writing");
    assert!(reasoning.as_ref().unwrap().ends_with("bytes kept.]"));

    // The call too big to keep, cut in the entry and its node, not run.
    let entry = path[1].harness.as_deref().unwrap();
    assert!(entry.contains("\"cut\":"), "{entry}");
    let Payload::ToolCall { input, .. } = &path[2].payload else {
        panic!("Not a call");
    };
    let len = write.len();
    let marker = format!("cut to fit the log: {len} bytes]");
    assert!(input.ends_with(&marker), "{}", &input[input.len() - 60..]);
    let (cut, _) = text_of(&path[3].payload);
    let size = format!("Not run: its arguments were {len} bytes");
    assert!(cut.starts_with(&size), "{cut}");
    assert!(computer.file("big.txt").is_none());

    // Output too long, cut; control characters replaced; binary output by
    // its size.
    let (said, _) = text_of(&path[5].payload);
    assert!(said.starts_with("z\u{FFFD}z\u{FFFD}"));
    assert!(said.ends_with("bytes kept.]"));
    let (binary, _) = text_of(&path[7].payload);
    assert_eq!(binary, "[Binary output: 50.0KB]");

    // The cut call goes back to the model as an empty object.
    let calls = &endpoint.requests()[1]["messages"][2]["tool_calls"];
    assert_eq!(calls[0]["function"]["arguments"], "{}");
}

/// A shell result is never cut to fit the log, so its status stays its last
/// paragraph, where the client reads it. The tool keeps only its output's
/// last 50KB, which fits in a record even with every byte escaped in JSON.
#[tokio::test]
async fn a_shell_result_keeps_its_status() {
    let calls = [("c1", "shell", &*shell("dump"))];
    let replies = [Reply::calls("", &calls), Reply::text("Done")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness_with(&endpoint, tools::builtin(), None);
    let computer = computer();
    // Far more than the tool keeps, in lines of characters JSON escapes.
    let line = format!("{}\n", "\"\\".repeat(512));
    let stdout = line.repeat(2000).into_bytes();
    computer.on_exec(move |_| ExecOutput {
        stdout: stdout.clone(),
        stderr: Vec::new(),
        status: ExitStatus::Code(3),
    });
    let asked = asked("Dump it");
    let first = turn(&harness, asked.clone(), Mode::Auto);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let path = sink.path(&asked);
    assert!(path.iter().all(seals));

    let (result, failed) = text_of(&path[3].payload);
    assert!(failed);
    let tail = &result[result.len() - 80..];
    assert!(result.ends_with("\n\nCommand exited with code 3"), "{tail}");
    assert!(!result.contains("[Cut to fit the log"), "{tail}");
}

/// A result's text, and whether it is an error.
fn text_of(payload: &Payload) -> (String, bool) {
    match payload {
        Payload::ToolResult {
            output, is_error, ..
        } => (history::output_text(output), *is_error),
        other => panic!("Not a result: {other:?}"),
    }
}

/// A request the model refuses as too long gets the path compacted, and is
/// made once more. A second refusal fails the turn.
#[tokio::test]
async fn a_request_too_long_is_compacted_and_made_again() {
    let replies = [
        Reply::too_long(),
        Reply::text("We said hi"),
        Reply::text("Fine"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = harness(&endpoint);
    let computer = computer();
    let first = turn(&harness, asked("Hi"), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let summary = "We said hi\n\nThe user's latest message, verbatim:\n\nHi";
    assert_eq!(
        payloads(&sink),
        [
            Payload::Summary {
                text: summary.to_owned(),
            },
            assistant("Fine"),
        ]
    );
    assert_eq!(sink.asks, [Ask::Response, Ask::Summary, Ask::Response]);
    assert_eq!(endpoint.requests().len(), 3);

    let replies = [Reply::too_long(), Reply::text("Hi"), Reply::too_long()];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let harness = self::harness(&endpoint);
    let again = turn(&harness, asked("Hi"), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, _, _) = run(&harness, again, &computer, sink, nothing).await;
    let Err(HarnessError::Provider(e)) = end else {
        panic!("Not refused: {end:?}");
    };
    assert!(
        e.starts_with("This chat is too long for the model: "),
        "{e}"
    );

    // A summary that calls a tool fails the turn, in words of its own, and
    // what it used still goes to the sink.
    let call = Reply::calls("", &[("c1", "shell", "{}")]);
    let endpoint = ScriptedEndpoint::start([Reply::too_long(), call]).await;
    let harness = self::harness(&endpoint);
    let summarized = turn(&harness, asked("Hi"), Mode::Ask);
    let sink = RecordingSink::default();
    let (end, sink, _) =
        run(&harness, summarized, &computer, sink, nothing).await;
    let Err(error @ HarnessError::Summary(_)) = end else {
        panic!("Not a failed summary: {end:?}");
    };
    assert_eq!(
        error.to_string(),
        "This chat got too long and couldn't be summarized. Try again, or \
         start a new chat."
    );
    let used = Usage {
        input_tokens: 100,
        output_tokens: 10,
        cached_tokens: 0,
    };
    assert_eq!(sink.used, [(0, ModelId::from(MODEL), used)]);
}

/// A turn asks the model only once its sink lets it. A sink that refuses
/// fails the turn, and a stop ends the wait.
#[tokio::test]
async fn a_turn_asks_only_once_its_sink_lets_it() {
    let endpoint = ScriptedEndpoint::start([Reply::text("Hi")]).await;
    let harness = harness(&endpoint);
    let computer = computer();

    let mut refuses = Holds(Some(SinkError("Refused".to_owned())));
    let (mut ctl, _handle) = TurnControl::new();
    let turn = self::turn(&harness, asked("Hi"), Mode::Ask);
    let end = harness.run(turn, &computer, &mut refuses, &mut ctl).await;
    assert!(matches!(end, Err(HarnessError::Sink(_))), "{end:?}");

    let mut holds = Holds(None);
    let (mut ctl, handle) = TurnControl::new();
    let turn = self::turn(&harness, asked("Hi"), Mode::Ask);
    let run = harness.run(turn, &computer, &mut holds, &mut ctl);
    let stop = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        handle.stop();
    };
    let (end, ()) = tokio::join!(run, stop);
    assert_eq!(end.unwrap(), TurnEnd::Stopped);
    assert!(endpoint.requests().is_empty());
}

/// A sink that refuses each ask with its error, or holds it for good.
struct Holds(Option<SinkError>);

#[async_trait]
impl TurnSink for Holds {
    async fn asking(&mut self, _: Ask) -> Result<(), SinkError> {
        match self.0.take() {
            Some(refused) => Err(refused),
            None => std::future::pending().await,
        }
    }

    fn begin(&mut self) -> NodeId {
        NodeId::from_array([1; 16])
    }

    fn delta(&mut self, _: NodeId, _: DeltaField, _: &str) {}

    async fn finish(
        &mut self,
        _: NodeId,
        _: Payload,
        _: Option<String>,
    ) -> Result<u64, SinkError> {
        Ok(0)
    }
}

/// A short real turn with one tool call, against Tinfoil. Takes the key
/// from `TINFOIL_API_KEY`, and the model from `TINFOIL_MODEL`, by default
/// GLM-5.3.
#[tokio::test]
#[ignore]
async fn a_real_turn_on_tinfoil() {
    let key = std::env::var("TINFOIL_API_KEY").expect("TINFOIL_API_KEY is set");
    let model = std::env::var("TINFOIL_MODEL").unwrap_or(MODEL.to_owned());
    let provider = OpenAi::new(
        "https://inference.tinfoil.sh/v1",
        Some(SecretString::new(key)),
    );
    let harness =
        AgentHarness::new(Arc::new(provider), tools::builtin(), models(None));
    let computer = MemoryComputer::new(ComputerState::Ready);
    let write = computer.write(Path::new("notes.txt"), b"Buy oat milk.\n");
    write.await.unwrap();

    let asked =
        asked("What does notes.txt say? Read it, and answer in a few words.");
    let mut first = turn(&harness, asked.clone(), Mode::Auto);
    first.model = ModelId::from(model.as_str());
    let sink = RecordingSink::default();
    let (end, sink, _) = run(&harness, first, &computer, sink, nothing).await;
    for (_, payload) in sink.finished() {
        println!("{payload:?}");
    }
    assert_eq!(end.unwrap(), TurnEnd::Done);
    let payloads = payloads(&sink);
    assert!(payloads.iter().any(|payload| matches!(
        payload,
        Payload::ToolCall { name, .. } if name == "read"
    )));
    let Some(Payload::Assistant { text, .. }) = payloads.last() else {
        panic!("No answer");
    };
    assert!(text.to_lowercase().contains("oat milk"), "{text}");

    // A next turn whose path holds a call whose arguments aren't JSON,
    // which the request sends as an empty object.
    let bad = "{\"path\": \"notes";
    let entry = json!({
        "v": 1,
        "calls": [{ "id": "bad1", "name": "read", "text": bad }],
    });
    let mut path = sink.path(&asked);
    let nodes = [
        (answer("", None, None), Some(entry.to_string())),
        (call("bad1", "read", bad, None), None),
        (result("bad1", "Invalid arguments: EOF", true), None),
        (user("Then say just its first word."), None),
    ];
    for (byte, (payload, harness)) in (0xc0..).zip(nodes) {
        path.push(Node {
            id: NodeId::from_array([byte; 16]),
            chat: ChatId::from_array([2; 16]),
            parent: path.last().map(|node| node.id),
            at: 0,
            re: None,
            payload,
            harness,
        });
    }
    let mut second = turn(&harness, path, Mode::Auto);
    second.model = ModelId::from(model.as_str());
    let after = RecordingSink::after(&sink);
    let (end, after, _) =
        run(&harness, second, &computer, after, nothing).await;
    for (_, payload) in after.finished() {
        println!("{payload:?}");
    }
    assert_eq!(end.unwrap(), TurnEnd::Done);
}

/// A provider that refuses every request with its error.
struct Refuses(ProviderError);

#[async_trait]
impl Provider for Refuses {
    async fn stream(
        &self,
        _: Request,
    ) -> Result<ResponseStream, ProviderError> {
        Err(self.0.clone())
    }
}

/// A key at its cap fails the turn, saying so; and one whose account has no
/// credit left fails it as such, for a client to tell.
#[tokio::test]
async fn a_refused_key_fails_the_turn() {
    let computer = computer();
    let at_cap = ProviderError::AtCap("Key is over its limit".to_owned());
    for refusal in [at_cap, ProviderError::NoCredit] {
        let provider = Arc::new(Refuses(refusal.clone()));
        let harness =
            AgentHarness::new(provider, tools::builtin(), models(None));
        let turn = turn(&harness, asked("Hi"), Mode::Ask);
        let sink = RecordingSink::default();
        let (end, _, _) = run(&harness, turn, &computer, sink, nothing).await;
        match (refusal, end) {
            (ProviderError::NoCredit, Err(HarnessError::NoCredit)) => (),
            (ProviderError::AtCap(_), Err(HarnessError::Provider(e))) => {
                assert!(e.contains("refused the key at its cap"), "{e}");
                assert!(!e.contains("over its limit"), "{e}");
            }
            (_, end) => panic!("Not refused as such: {end:?}"),
        }
    }
}
