//! Approvals, end to end: a call waits as the account's mode says, and a
//! call that pays waits for an approval that the account key signed over
//! what it does.

use async_trait::async_trait;
use lexe_bot_agent::test_utils::endpoint::Reply;
use lexe_bot_core::log::{
    Body, Gate, HomeKind, Mode, Outcome, Request as LogRequest, Settings,
};
use lexe_crypto::ed25519;
use serde_json::Map;

use super::*;

/// A harness whose turn asks to pay, behind a signed gate, then says
/// whether it paid.
struct Pays;

impl Pays {
    const NAME: &str = "pay";
    const INPUT: &str = "{\"sats\": 1000}";
}

#[async_trait]
impl Harness for Pays {
    async fn run(
        &self,
        turn: Turn,
        computer: &dyn Computer,
        out: &mut dyn TurnSink,
        ctl: &mut TurnControl,
    ) -> Result<TurnEnd, HarnessError> {
        let Some(last) = turn.path.last() else {
            return Ok(TurnEnd::Done);
        };
        let reply = |text: &str| Payload::Assistant {
            text: text.to_owned(),
            reasoning: None,
            model: turn.model.clone(),
            usage: None,
        };
        match &last.payload {
            Payload::User { .. } => {
                let call = out.begin();
                let payload = Payload::ToolCall {
                    call: "pay1".to_owned(),
                    name: Self::NAME.to_owned(),
                    input: Self::INPUT.to_owned(),
                    gate: Some(Gate::SignedApproval),
                    reason: None,
                };
                out.finish(call, payload, None).await?;
                Ok(TurnEnd::Approval { call })
            }
            Payload::ToolCall { gate: Some(_), .. } => {
                let Some(approval) = ctl.approval(&last.id) else {
                    return Ok(TurnEnd::Approval { call: last.id });
                };
                let payload = Payload::Approval {
                    call: last.id,
                    allow: approval.allow,
                    sig: approval.sig,
                };
                out.finish(approval.node, payload, None).await?;
                let (output, is_error, said) = match approval.allow {
                    true => {
                        let pay = Exec {
                            argv: vec![Self::NAME.to_owned()],
                            ..Exec::default()
                        };
                        computer.exec(pay).await?.output().await;
                        ("Paid", false, "Paid it")
                    }
                    false => ("Denied", true, "Didn't pay"),
                };
                let result = out.begin();
                let payload = Payload::ToolResult {
                    call: "pay1".to_owned(),
                    output: vec![Part::Text {
                        text: output.to_owned(),
                    }],
                    is_error,
                };
                out.finish(result, payload, None).await?;
                let item = out.begin();
                out.finish(item, reply(said), None).await?;
                Ok(TurnEnd::Done)
            }
            _ => Ok(TurnEnd::Done),
        }
    }

    async fn compact(&self, _: Turn) -> Result<Payload, HarnessError> {
        Ok(Payload::Summary {
            text: String::new(),
        })
    }
}

impl Agent for Pays {
    fn prompt(&self) -> Prompt {
        Prompt {
            system: String::new(),
            tools: Vec::new(),
        }
    }

    fn request(&self, _: &Turn) -> Option<ProviderRequest> {
        None
    }
}

/// An `approve` of `call` signed by `key`, or unsigned.
fn approve(
    call: NodeId,
    allow: bool,
    key: Option<&ed25519::KeyPair>,
) -> LogRequest {
    let message =
        LogRequest::approval_message(&call, allow, Pays::NAME, Pays::INPUT);
    let sig = key.map(|key| key.sign_raw(&message));
    LogRequest::Approve { call, allow, sig }
}

/// An approval without the account key's signature over what the call does
/// is refused, and the call goes on waiting; a signed one opens it, to pay
/// or not.
#[tokio::test(flavor = "multi_thread")]
async fn signed_approvals() {
    let mut world = World::new(HomeKind::Cloud).await;
    let running = world.start_with(Arc::new(Pays)).await;
    let account = world.account.account_key();
    let other = ed25519::KeyPair::from_seed(&[9; 32]);
    let refused = |world: &World, request| {
        let records = test_utils::records(&world.backend, &world.account);
        records.iter().any(|record| {
            matches!(
                &record.body,
                Body::Ack { re, outcome: Outcome::Failed { .. } } if *re == request
            )
        })
    };
    let gate = |chat| {
        move |model: &Model| {
            let last = path(model, &chat).last()?.clone();
            (last == "call pay1 (gated)")
                .then(|| head(model, &chat))
                .flatten()
        }
    };

    let a = chat_id();
    let new = world.new_chat(a, "pay the invoice");
    let call = world.until("the gate", gate(a)).await;
    // Unsigned, signed by another key, and signed for a denial.
    let unsigned = world.request(Some(a), approve(call, true, None));
    let forged = world.request(Some(a), approve(call, true, Some(&other)));
    let mut swapped = approve(call, false, Some(&account));
    if let LogRequest::Approve { allow, .. } = &mut swapped {
        *allow = true;
    }
    let swapped = world.request(Some(a), swapped);
    for request in [unsigned, forged, swapped] {
        world.answered(request).await;
        assert!(refused(&world, request));
    }
    assert!(world.model().running(&a));
    assert!(world.computer.execs().is_empty());

    let signed = world.request(Some(a), approve(call, true, Some(&account)));
    world.answered(new).await;
    world.answered(signed).await;
    world
        .path_is(
            a,
            &[
                "user: pay the invoice",
                "call pay1 (gated)",
                "allowed",
                "result pay1: Paid",
                "assistant: Paid it",
            ],
        )
        .await;
    assert_eq!(world.computer.execs().len(), 1);

    // A signed denial.
    let b = chat_id();
    let new = world.new_chat(b, "pay again");
    let call = world.until("the gate", gate(b)).await;
    world.request(Some(b), approve(call, false, Some(&account)));
    world.answered(new).await;
    world
        .path_is(
            b,
            &[
                "user: pay again",
                "call pay1 (gated)",
                "denied",
                "error pay1: Denied",
                "assistant: Didn't pay",
            ],
        )
        .await;
    assert_eq!(world.computer.execs().len(), 1);
    let model = world.model();
    assert_eq!(model.rejected(), []);
    assert_eq!(model.stray_answers(), []);
    running.stop().await;
}

/// The model's replies: a `shell` call that lists files, then a word.
fn lists() -> [Reply; 2] {
    let ls = [("s1", "shell", "{\"command\": \"ls\"}")];
    [Reply::calls("", &ls), Reply::text("Listed")]
}

/// The path after the `shell` call runs.
const LISTED: [&str; 2] = ["result s1: ran bash -c ls", "assistant: Listed"];

/// A new account, without settings, runs `shell` in its cloud home's first
/// turn unasked.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_account_runs_shell_unasked() {
    let mut world = World::new(HomeKind::Cloud).await;
    assert_eq!(world.model().settings(), None);
    let endpoint = ScriptedEndpoint::start(lists()).await;
    let running = world.start_agent(&endpoint).await;
    let chat = chat_id();
    world.new_chat(chat, "List my files");
    let unasked = ["user: List my files", "assistant: ", "call s1"];
    world
        .path_is(chat, &[&unasked[..], &LISTED[..]].concat())
        .await;
    world.assert_clean().await;
    running.stop().await;
}

/// An account whose settings say `ask` is asked before `shell` runs.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_on_ask_is_asked() {
    let mut world = World::new(HomeKind::Cloud).await;
    let settings = Settings {
        model: None,
        mode: Mode::Ask.into(),
        send: Default::default(),
        unattended: false,
        wallet_budget: None,
        rest: Map::new(),
    };
    world.device.write(&world.backend, Body::Settings(settings));
    let endpoint = ScriptedEndpoint::start(lists()).await;
    let running = world.start_agent(&endpoint).await;
    let chat = chat_id();
    world.new_chat(chat, "List my files");
    let gated = ["user: List my files", "assistant: ", "call s1 (gated)"];
    world.path_is(chat, &gated).await;
    assert!(world.computer.execs().is_empty());

    let call = head(&world.model(), &chat).unwrap();
    world.approve(chat, call, true);
    let ran = [&gated[..], &["allowed"][..], &LISTED[..]].concat();
    world.path_is(chat, &ran).await;
    world.assert_clean().await;
    running.stop().await;
}
