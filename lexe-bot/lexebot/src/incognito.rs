//! A private turn whose output belongs to one device.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    panic::AssertUnwindSafe,
    sync::{Arc, Mutex},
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
    ids::{ChatId, NodeId},
    log::{BlobRef, Node, Part, Payload},
    session::{DeltaField, IncognitoRefusal, IncognitoRun},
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

pub(crate) struct Incognito {
    log: Arc<HomeLog>,
    secrets: Arc<Secrets>,
    tap: Arc<Tap>,
    active: Arc<Mutex<HashSet<ChatId>>>,
    #[cfg(test)]
    test_tools: Mutex<Vec<Arc<dyn Tool>>>,
}

pub(crate) struct Permit {
    active: Arc<Mutex<HashSet<ChatId>>>,
    chat: ChatId,
}

#[async_trait]
pub(crate) trait Output: Send {
    fn delta(&mut self, item: NodeId, field: DeltaField, text: String);
    async fn node(&mut self, node: Node) -> Result<(), SinkError>;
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
            active: Arc::default(),
            #[cfg(test)]
            test_tools: Mutex::default(),
        }
    }

    pub(crate) fn reserve(&self, chat: ChatId) -> Option<Permit> {
        self.active.lock().unwrap().insert(chat).then(|| Permit {
            active: self.active.clone(),
            chat,
        })
    }

    #[cfg(test)]
    pub(crate) fn add_tool(&self, tool: Arc<dyn Tool>) {
        self.test_tools.lock().unwrap().push(tool);
    }

    pub(crate) async fn run(
        &self,
        request: IncognitoRun,
        path: Vec<Node>,
        ctl: &mut TurnControl,
        emit: &mut dyn Output,
    ) -> Result<TurnEnd, IncognitoRefusal> {
        let run = AssertUnwindSafe(self.run_inner(request, path, ctl, emit))
            .catch_unwind()
            .with_subscriber(NoSubscriber::default());
        match PRIVATE_TURN.scope((), run).await {
            Ok(result) => result,
            Err(_) => {
                tracing::error!("An incognito turn panicked");
                Err(IncognitoRefusal::Turn)
            }
        }
    }

    async fn run_inner(
        &self,
        request: IncognitoRun,
        path: Vec<Node>,
        ctl: &mut TurnControl,
        emit: &mut dyn Output,
    ) -> Result<TurnEnd, IncognitoRefusal> {
        let IncognitoRun {
            chat,
            effort,
            model,
            privacy: confirmed,
            cache,
            ..
        } = request;
        if path.iter().any(|node| has_attachment(&node.payload)) {
            return Err(IncognitoRefusal::Attachment);
        }
        if !self.log.is_checked() || self.log.halted().is_some() {
            return Err(IncognitoRefusal::Checking);
        }

        let provider = self.tap.incognito(self.log.clone(), cache, confirmed);
        let models = agent::models(self.tap.models(), &[], false);
        let tools: Vec<Arc<dyn Tool>> = vec![Arc::new(AskTool)];
        #[cfg(test)]
        let tools = tools
            .into_iter()
            .chain(self.test_tools.lock().unwrap().iter().cloned())
            .collect();
        let harness = AgentHarness::new(provider, tools, models);
        let (prompt, mode) = self.log.read(|account| {
            if account.has_chat(&chat)
                || path.iter().any(|node| account.node(&node.id).is_some())
            {
                return Err(IncognitoRefusal::Path);
            }
            let level = self
                .tap
                .authorize(&model)
                .map_err(|_| IncognitoRefusal::Model)?;
            privacy::incognito(account, level, confirmed)
                .map_err(|_| IncognitoRefusal::Model)?;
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
        })?;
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
                HarnessError::NoCredit => IncognitoRefusal::NoCredit,
                _ => IncognitoRefusal::Turn,
            })
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.active.lock().unwrap().remove(&self.chat);
    }
}

/// The sink has no access to the account log, the computer, or other sessions.
struct Sink<'a> {
    chat: ChatId,
    parent: Option<NodeId>,
    secrets: &'a Secrets,
    streams: HashMap<(NodeId, DeltaField), Streamed>,
    emit: &'a mut dyn Output,
}

#[async_trait]
impl TurnSink for Sink<'_> {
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
            self.emit.delta(item, field, text);
        }
    }

    async fn finish(
        &mut self,
        item: NodeId,
        mut payload: Payload,
        harness: Option<String>,
    ) -> Result<u64, SinkError> {
        if has_attachment(&payload) {
            return Err(SinkError(IncognitoRefusal::Attachment.to_string()));
        }
        self.streams.retain(|(node, field), streamed| {
            if *node != item {
                return true;
            }
            let rest = std::mem::take(streamed).finish(self.secrets);
            if !rest.is_empty() {
                self.emit.delta(item, *field, rest);
            }
            false
        });
        self.secrets.scrub_payload(&mut payload);
        let harness =
            harness.map(|entry| self.secrets.scrub(&entry).into_owned());
        let at = time::now_ms();
        self.emit
            .node(Node {
                chat: self.chat,
                id: item,
                parent: self.parent.replace(item),
                at,
                re: None,
                payload,
                harness,
            })
            .await?;
        Ok(at)
    }

    async fn attach(
        &mut self,
        attachments: &[BlobRef],
    ) -> Result<(), AttachError> {
        if attachments.is_empty() {
            return Ok(());
        }
        Err(AttachError::Unplaced(
            IncognitoRefusal::Attachment.to_string(),
        ))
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
