//! How `botd` builds the agent: the provider, the harness, the tools and
//! the computer. [`Wiring`] is the one place the real ones are chosen.
//!
//! The agent crate doesn't have a tool trait, a provider, a harness of its
//! own, computers or the tool server yet, so this module has the narrowest
//! stand-ins for them, each marked with what it waits for.

use std::{net::SocketAddr, ops::Range, path::Path, sync::Arc, time::Duration};

use anyhow::bail;
use async_trait::async_trait;
use lexe_bot_agent::{
    computer::{Computer, ComputerError, DirEntry, Exec, ExecStream},
    harness::{
        Control, Harness, HarnessError, Turn, TurnControl, TurnEnd, TurnSink,
    },
};
use lexe_bot_core::{
    api,
    ids::{ModelId, NodeId},
    log::{Gate, Mode, Part, Payload, Prompt, Usage},
    session::{ComputerState, DeltaField},
};
use serde_json::{Value, json};

use crate::{start::Place, tap::Tap};

/// How `botd` builds the agent's parts, once it knows what `home/start`
/// gave it. [`RealWiring`] for `botd run`; tests give their own.
pub trait Wiring: Send + Sync {
    /// A client of the provider at `url`, with what `home/start` gave for
    /// it.
    fn provider(
        &self,
        url: &str,
        provider: &api::Provider,
    ) -> Arc<dyn Provider>;

    /// The harness, calling the model through `tap`, with `tools` besides
    /// its own.
    fn harness(
        &self,
        tap: Arc<Tap>,
        tools: Vec<Arc<dyn Tool>>,
    ) -> Arc<dyn Harness>;

    /// The computer of a home at `place`. On a machine, the agent's tools
    /// act as `botd`'s user, so they must refuse paths inside the state
    /// directory.
    fn computer(&self, place: &Place) -> Arc<dyn Computer>;
}

/// The parts `botd run` uses.
pub struct RealWiring;

impl Wiring for RealWiring {
    fn provider(
        &self,
        url: &str,
        provider: &api::Provider,
    ) -> Arc<dyn Provider> {
        // TODO(ai): The agent crate's OpenAI-style provider, at `url` with
        // `provider.key`.
        let _ = (url, provider);
        Arc::new(NoProvider)
    }

    fn harness(
        &self,
        tap: Arc<Tap>,
        tools: Vec<Arc<dyn Tool>>,
    ) -> Arc<dyn Harness> {
        // TODO(ai): The agent crate's harness, calling the model through
        // `tap`, with `tools` besides its own.
        let _ = (tap, tools);
        Arc::new(EchoHarness)
    }

    fn computer(&self, place: &Place) -> Arc<dyn Computer> {
        // TODO(ai): The agent crate's `RemoteComputer` to `computer` on a
        // cloud home, and its `LocalComputer` on a machine home, whose file
        // tools refuse paths inside the state directory.
        let _ = place;
        Arc::new(AbsentComputer)
    }
}

/// `botd computer --listen <addr>`: the tool server, in the tenant's
/// container.
pub async fn serve_computer(listen: SocketAddr) -> anyhow::Result<()> {
    // TODO(ai): Call the agent crate's tool server.
    bail!("The tool server isn't built yet; can't listen on {listen}")
}

/// What a new chat on this home starts from: the opening prompt, and the
/// declarations of `tools` besides the harness's own.
pub fn prompt(tools: &[Arc<dyn Tool>]) -> Prompt {
    // TODO(ai): The harness's own opening prompt and tools.
    Prompt {
        system: "You are lexe.bot, an agent with a computer of its own."
            .to_owned(),
        tools: tools.iter().map(|tool| declaration(&**tool)).collect(),
    }
}

/// `tool` declared to the model, as chat completions take it.
pub fn declaration(tool: &dyn Tool) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": tool.name(),
            "description": tool.description(),
            "parameters": tool.schema(),
        },
    })
}

// --- Tool --- //

// TODO(ai): The agent crate's `Tool` trait, which the routine tools
// implement instead.
/// A tool the model may call.
#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &'static str;

    /// For the model.
    fn description(&self) -> &'static str;

    /// The JSON schema of its input.
    fn schema(&self) -> Value;

    /// What a call waits for in `mode` before it runs.
    fn gate(&self, mode: Mode) -> Option<Gate>;

    /// Runs a call with `input`, JSON text, returning its output for the
    /// model, or why it failed.
    async fn run(&self, input: &str) -> Result<String, String>;
}

// --- Provider --- //

// TODO(ai): The agent crate's `Provider` trait and its request, which the
// tap wraps instead.
/// A model provider: an OpenAI-style chat completions endpoint.
#[async_trait]
pub trait Provider: Send + Sync {
    async fn complete(
        &self,
        request: Completion,
    ) -> Result<Completed, ProviderError>;
}

/// A chat completions request.
#[derive(Clone, Debug, PartialEq)]
pub struct Completion {
    pub model: ModelId,
    pub messages: Vec<Value>,
    pub tools: Vec<Value>,
    /// One, to prefill the provider's cache.
    pub max_tokens: Option<u32>,
    /// The provider's prompt cache namespace.
    pub cache_key: Option<String>,
}

/// What a completion reports besides its output.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Completed {
    pub usage: Option<Usage>,
}

#[derive(Debug, thiserror::Error)]
#[error("Provider: {0}")]
pub struct ProviderError(pub String);

/// The request a turn from `turn` would start with, as a prefill sends it.
pub fn completion(turn: &Turn) -> Completion {
    // TODO(ai): The harness's own first request for `turn`, so that the
    // prefill warms the cache the turn then reads.
    let mut messages =
        vec![json!({ "role": "system", "content": turn.prompt.system })];
    for node in &turn.path {
        let (role, content) = match &node.payload {
            Payload::User { text, .. } => ("user", text),
            Payload::Assistant { text, .. } => ("assistant", text),
            _ => continue,
        };
        messages.push(json!({ "role": role, "content": content }));
    }
    Completion {
        model: turn.model.clone(),
        messages,
        tools: turn.prompt.tools.clone(),
        max_tokens: None,
        cache_key: None,
    }
}

/// No provider: every request fails.
struct NoProvider;

#[async_trait]
impl Provider for NoProvider {
    async fn complete(
        &self,
        _: Completion,
    ) -> Result<Completed, ProviderError> {
        Err(ProviderError("No provider client yet".to_owned()))
    }
}

// --- Harness --- //

/// A harness that answers each message by echoing it, streamed, so that a
/// home can be run end to end before the real harness is wired in.
// TODO(ai): Remove once `RealWiring` uses the agent crate's harness.
struct EchoHarness;

impl EchoHarness {
    const WORD_DELAY: Duration = Duration::from_millis(40);

    /// Finishes `item` as the reply `text`.
    async fn reply(
        out: &mut dyn TurnSink,
        item: NodeId,
        text: String,
        model: &ModelId,
    ) -> Result<(), HarnessError> {
        let payload = Payload::Assistant {
            text,
            reasoning: None,
            model: model.clone(),
            usage: None,
        };
        out.finish(item, payload, None).await?;
        Ok(())
    }
}

#[async_trait]
impl Harness for EchoHarness {
    async fn run(
        &self,
        turn: Turn,
        _: &dyn Computer,
        out: &mut dyn TurnSink,
        ctl: &mut TurnControl,
    ) -> Result<TurnEnd, HarnessError> {
        // A path that ends in a reply is a finished turn.
        let last = turn.path.last().map(|node| &node.payload);
        if let Some(Payload::Assistant { .. }) = last {
            return Ok(TurnEnd::Done);
        }

        // A call left at the head was interrupted, so it ends in an error.
        if let Some(Payload::ToolCall { call, .. }) = last {
            let item = out.begin();
            let payload = Payload::ToolResult {
                call: call.clone(),
                output: vec![Part::Text {
                    text: "Interrupted; not run again".to_owned(),
                }],
                is_error: true,
            };
            out.finish(item, payload, None).await?;
        }

        let mut said =
            turn.path.iter().rev().find_map(|node| match &node.payload {
                Payload::User { text, .. } => Some(text.clone()),
                _ => None,
            });
        while let Some(text) = said.take() {
            let item = out.begin();
            let mut reply = String::new();
            let mut control = None;
            for word in format!("You said: {text}").split_inclusive(' ') {
                control = ctl.try_recv();
                if matches!(control, Some(Control::Stop | Control::Steer(_))) {
                    break;
                }
                tokio::time::sleep(Self::WORD_DELAY).await;
                out.delta(item, DeltaField::Text, word);
                reply.push_str(word);
            }
            Self::reply(out, item, reply, &turn.model).await?;
            match control {
                Some(Control::Stop) => return Ok(TurnEnd::Stopped),
                Some(Control::Steer(steer)) => {
                    let payload = Payload::User {
                        text: steer.text.clone(),
                        attachments: steer.attachments,
                        author: steer.author,
                        from: steer.from,
                    };
                    out.finish(steer.node, payload, None).await?;
                    said = Some(steer.text);
                }
                Some(Control::Approval(_)) | None => (),
            }
        }
        Ok(TurnEnd::Done)
    }

    async fn compact(&self, turn: Turn) -> Result<Payload, HarnessError> {
        let len = turn.path.len();
        Ok(Payload::Summary {
            text: format!("{len} messages"),
        })
    }
}

// --- Computer --- //

/// No computer: a tool call fails as if it were asleep.
// TODO(ai): Remove once `RealWiring` uses the agent crate's computers.
struct AbsentComputer;

#[async_trait]
impl Computer for AbsentComputer {
    fn state(&self) -> ComputerState {
        ComputerState::Absent
    }

    async fn ready(&self) -> Result<(), ComputerError> {
        Err(ComputerError::Unavailable)
    }

    async fn exec(&self, _: Exec) -> Result<ExecStream, ComputerError> {
        Err(ComputerError::Unavailable)
    }

    async fn read(
        &self,
        _: &Path,
        _: Option<Range<u64>>,
    ) -> Result<Vec<u8>, ComputerError> {
        Err(ComputerError::Unavailable)
    }

    async fn write(&self, _: &Path, _: &[u8]) -> Result<(), ComputerError> {
        Err(ComputerError::Unavailable)
    }

    async fn list(&self, _: &Path) -> Result<Vec<DirEntry>, ComputerError> {
        Err(ComputerError::Unavailable)
    }
}
