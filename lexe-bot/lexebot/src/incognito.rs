//! A private turn whose output belongs to one device.

use std::{
    collections::{BTreeMap, HashMap},
    panic::AssertUnwindSafe,
    sync::Arc,
};

use async_trait::async_trait;
use futures_util::FutureExt;
use lexe_bot_agent::{
    agent::AgentHarness,
    computer::NoComputer,
    harness::{
        AttachError, Harness, HarnessError, SinkError, Turn, TurnControl,
        TurnEnd, TurnSink,
    },
    tools::{Tool, ask::AskTool},
};
use lexe_bot_core::{
    ids::{ChatId, Effort, ModelId, NodeId},
    log::{BlobRef, Node, Part, Payload},
    session::DeltaField,
};
use lexe_crypto::rng::SysRng;
use tracing::{instrument::WithSubscriber, subscriber::NoSubscriber};

use crate::{
    agent, agent_memory,
    home::Home,
    log::HomeLog,
    plan, privacy,
    secrets::{Secrets, Streamed},
    tap::Tap,
    time,
};

const PROMPT_SECTION: (&str, &str) = (
    "incognito",
    "This chat has no computer tools. Shared memory is read-only.",
);

tokio::task_local! {
    static PRIVATE_TURN: ();
}

/// Whether the panic hook is running inside a private turn.
pub(crate) fn running() -> bool {
    PRIVATE_TURN.try_with(|_| ()).is_ok()
}

/// Random provider cache values owned by one device for one chat.
pub(crate) struct Cache {
    pub key: [u8; 16],
    pub namespace: [u8; 32],
}

pub(crate) struct Input {
    pub chat: ChatId,
    pub effort: Option<Effort>,
    pub model: ModelId,
    pub path: Vec<Node>,
}

pub(crate) struct Incognito {
    log: Arc<HomeLog>,
    secrets: Arc<Secrets>,
    tap: Arc<Tap>,
    tools: Vec<Arc<dyn Tool>>,
}

// TODO(ai): Remove the allowance once sessions forward private output.
#[allow(dead_code)]
pub(crate) enum Output {
    Delta(NodeId, DeltaField, String),
    Node(Node),
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub(crate) enum Failed {
    #[error("This home supports text only in incognito.")]
    Attachment,
    #[error("This home's account log isn't ready.")]
    Checking,
    #[error("{0}")]
    Model(&'static str),
    #[error("The account is out of credit.")]
    NoCredit,
    #[error("The incognito turn couldn't finish.")]
    Turn,
}

impl Incognito {
    pub(crate) fn new(
        log: Arc<HomeLog>,
        secrets: Arc<Secrets>,
        tap: Arc<Tap>,
    ) -> Self {
        Self {
            log,
            secrets,
            tap,
            tools: vec![Arc::new(AskTool)],
        }
    }

    #[cfg(test)]
    pub(crate) fn with_tool(&self, tool: Arc<dyn Tool>) -> Self {
        let mut next =
            Self::new(self.log.clone(), self.secrets.clone(), self.tap.clone());
        next.tools.push(tool);
        next
    }

    // TODO(ai): Remove the allowance once sessions run private turns.
    #[allow(dead_code)]
    pub(crate) async fn run(
        &self,
        input: Input,
        cache: Cache,
        ctl: &mut TurnControl,
        emit: impl FnMut(Output) + Send,
    ) -> Result<TurnEnd, Failed> {
        let run = AssertUnwindSafe(self.run_inner(input, cache, ctl, emit))
            .catch_unwind()
            .with_subscriber(NoSubscriber::default());
        match PRIVATE_TURN.scope((), run).await {
            Ok(result) => result,
            Err(_) => {
                tracing::error!("An incognito turn panicked");
                Err(Failed::Turn)
            }
        }
    }

    async fn run_inner(
        &self,
        input: Input,
        cache: Cache,
        ctl: &mut TurnControl,
        emit: impl FnMut(Output) + Send,
    ) -> Result<TurnEnd, Failed> {
        let Input {
            chat,
            effort,
            model,
            path,
        } = input;
        if path.iter().any(|node| has_attachment(&node.payload)) {
            return Err(Failed::Attachment);
        }
        if !self.log.is_checked() || self.log.halted().is_some() {
            return Err(Failed::Checking);
        }

        let provider = self.tap.incognito(self.log.clone(), cache);
        let models = agent::models(self.tap.models(), &[], false);
        let harness = AgentHarness::new(provider, self.tools.clone(), models);
        let (prompt, mode) = self
            .log
            .read(|account| {
                let level = self.tap.authorize(&model)?;
                privacy::authorize(account, level)?;
                let prompt = harness.prompt(&[PROMPT_SECTION]);
                let prompt = if privacy::allows_memory(account, level) {
                    agent_memory::prompt(
                        account,
                        &self.log.memory(account),
                        plan::opening_zone(&path),
                        &prompt,
                    )
                } else {
                    prompt
                };
                Ok((prompt, Home::mode(account)))
            })
            .map_err(Failed::Model)?;
        let mut sink = Sink {
            chat,
            parent: path.last().map(|node| node.id),
            secrets: &self.secrets,
            streams: HashMap::new(),
            emit,
        };
        let turn = Turn {
            chat,
            path,
            runs: BTreeMap::new(),
            prompt,
            model,
            effort,
            mode,
            unattended: false,
            sections: Vec::new(),
        };
        harness
            .run(turn, &NoComputer, &mut sink, ctl)
            .await
            .map_err(|error| match error {
                HarnessError::NoCredit => Failed::NoCredit,
                _ => Failed::Turn,
            })
    }
}

/// The sink has no access to the account log, the computer, or other sessions.
struct Sink<'a, Emit> {
    chat: ChatId,
    parent: Option<NodeId>,
    secrets: &'a Secrets,
    streams: HashMap<(NodeId, DeltaField), Streamed>,
    emit: Emit,
}

#[async_trait]
impl<Emit: FnMut(Output) + Send> TurnSink for Sink<'_, Emit> {
    fn begin(&mut self) -> NodeId {
        NodeId::from_rng(&mut SysRng::new())
    }

    fn delta(&mut self, item: NodeId, field: DeltaField, text: &str) {
        let text = match field {
            DeltaField::ToolName => self.secrets.scrub(text).into_owned(),
            _ => self
                .streams
                .entry((item, field))
                .or_default()
                .push(self.secrets, text),
        };
        if !text.is_empty() {
            (self.emit)(Output::Delta(item, field, text));
        }
    }

    async fn finish(
        &mut self,
        item: NodeId,
        mut payload: Payload,
        harness: Option<String>,
    ) -> Result<u64, SinkError> {
        if has_attachment(&payload) {
            return Err(SinkError(Failed::Attachment.to_string()));
        }
        self.streams.retain(|(node, field), streamed| {
            if *node != item {
                return true;
            }
            let rest = std::mem::take(streamed).finish(self.secrets);
            if !rest.is_empty() {
                (self.emit)(Output::Delta(item, *field, rest));
            }
            false
        });
        self.secrets.scrub_payload(&mut payload);
        let harness =
            harness.map(|entry| self.secrets.scrub(&entry).into_owned());
        let at = time::now_ms();
        (self.emit)(Output::Node(Node {
            chat: self.chat,
            id: item,
            parent: self.parent.replace(item),
            at,
            re: None,
            payload,
            harness,
        }));
        Ok(at)
    }

    async fn attach(
        &mut self,
        attachments: &[BlobRef],
    ) -> Result<(), AttachError> {
        if attachments.is_empty() {
            return Ok(());
        }
        Err(AttachError::Unplaced(Failed::Attachment.to_string()))
    }
}

fn has_attachment(payload: &Payload) -> bool {
    match payload {
        Payload::User { attachments, .. } => !attachments.is_empty(),
        Payload::ToolResult { output, .. } =>
            output.iter().any(|part| matches!(part, Part::Blob { .. })),
        _ => false,
    }
}
