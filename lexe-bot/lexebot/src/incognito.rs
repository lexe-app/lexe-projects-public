//! A private turn whose output belongs to one device.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    panic::AssertUnwindSafe,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use futures_util::FutureExt;
use lexe_bot_agent::{
    agent::AgentHarness,
    computer::Computer,
    harness::{
        AttachError, HarnessError, SinkError, Turn, TurnControl, TurnEnd,
        TurnSink,
    },
    incognito,
    tools::{
        Tool, ask::AskTool, list::ListTool, read::ReadTool, search::SearchTool,
    },
};
use lexe_bot_core::{
    enclave::PrivacyLevel,
    ids::{ChatId, NodeId},
    log::{BlobRef, Node, Part, Payload, Prompt},
    session::{
        DeltaField, IncognitoCache, IncognitoPath, IncognitoPrivacy,
        IncognitoRefusal, IncognitoRun,
    },
};
use lexe_crypto::rng::SysRng;

use crate::{
    agent::{self, Site},
    agent_memory,
    home::Home,
    log::HomeLog,
    plan, privacy,
    secrets::{Secrets, Streamed},
    skills,
    tap::Tap,
    time,
    title::{self, Opening},
    user_secrets::Reach,
    web::{Fetcher, ReadPage, host::HostFetcher, search::WebSearch},
};

/// What the model is told such a chat can and can't do, over what the
/// prompt says of every chat.
const PROMPT_SECTION: (&str, &str) = (
    "incognito",
    "This chat is incognito: lexe.bot keeps no record of it. Whatever the \
     rest of this prompt says, your tools here only read: files on the \
     computer if you have one, the web, and your skills. You can also ask \
     the user a question. You can't change or save files, run programs, use \
     the browser, show cards or pictures, use mail, calendars, cloud files \
     or other connected services, make routines, or change memory or \
     settings. A skill's step that needs one of these is left out. When the \
     user asks for one, say plainly that an incognito chat can't do it and \
     that an ordinary chat can, and do the rest.",
);

pub(crate) struct Incognito {
    log: Arc<HomeLog>,
    secrets: Arc<Secrets>,
    tap: Arc<Tap>,
    tools: Tools,
    active: Arc<Mutex<HashSet<ChatId>>>,
    #[cfg(test)]
    test_tools: Mutex<Vec<Arc<dyn Tool>>>,
}

/// What the tools of a home's incognito chats work on and through.
pub(crate) struct Tools {
    pub computer: Arc<dyn Computer>,
    pub search: Option<Arc<WebSearch>>,
    pub site: Site,
    /// Where a home without a computer reaches the sites it reads.
    pub sites: Reach,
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
    /// How long after the first turn the home may hold what it makes the
    /// title from.
    pub(crate) const TITLE_BOUND: Duration = Duration::from_secs(10);

    pub(crate) fn new(
        log: Arc<HomeLog>,
        secrets: Arc<Secrets>,
        tap: Arc<Tap>,
        tools: Tools,
    ) -> Self {
        Self {
            log,
            secrets,
            tap,
            tools,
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
        path: IncognitoPath,
        ctl: &mut TurnControl,
        emit: &mut dyn Output,
    ) -> Result<TurnEnd, IncognitoRefusal> {
        let run = AssertUnwindSafe(self.run_inner(request, path, ctl, emit))
            .catch_unwind();
        match incognito::scope(run).await {
            Ok(result) => result,
            Err(_) => {
                tracing::error!("An incognito turn panicked");
                Err(IncognitoRefusal::Turn)
            }
        }
    }

    /// A title for the chat that began with `opening`, by the cheapest model
    /// in an enclave, or `None` within [`Self::TITLE_BOUND`]. `privacy` and
    /// `cache` are the chat's.
    pub(crate) async fn title(
        &self,
        opening: Opening,
        cache: IncognitoCache,
        privacy: IncognitoPrivacy,
    ) -> Option<String> {
        let title = AssertUnwindSafe(self.title_inner(opening, cache, privacy))
            .catch_unwind();
        let title = tokio::time::timeout(Self::TITLE_BOUND, title);
        match incognito::scope(title).await {
            Ok(Ok(title)) => title,
            Ok(Err(_)) => {
                tracing::error!("An incognito title panicked");
                None
            }
            Err(_) => None,
        }
    }

    async fn title_inner(
        &self,
        opening: Opening,
        cache: IncognitoCache,
        privacy: IncognitoPrivacy,
    ) -> Option<String> {
        let writer = self.tap.title_model()?.clone();
        let level = PrivacyLevel::Tee;
        if self.tap.authorize(&writer) != Ok(level) {
            return None;
        }
        let confirmed = IncognitoPrivacy { level, ..privacy };
        let provider = self.tap.incognito(self.log.clone(), cache, confirmed);
        let response = provider.ask(opening.request(writer)).await.ok()?;
        let title = title::written(&response)?;
        Some(self.secrets.scrub(&title).into_owned())
    }

    async fn run_inner(
        &self,
        request: IncognitoRun,
        path: IncognitoPath,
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
        let IncognitoPath {
            nodes: path,
            images,
        } = path;
        if path.iter().any(|node| has_attachment(&node.payload)) {
            return Err(IncognitoRefusal::Attachment);
        }
        if !self.log.is_checked() || self.log.halted().is_some() {
            return Err(IncognitoRefusal::Checking);
        }

        let provider = self.tap.incognito(self.log.clone(), cache, confirmed);
        let models =
            agent::models(self.tap.models(), self.tap.sees_images(), false);
        let tools = self.tools.of_run();
        #[cfg(test)]
        let tools = tools
            .into_iter()
            .chain(self.test_tools.lock().unwrap().iter().cloned())
            .collect();
        let harness = AgentHarness::new(Arc::new(provider), tools, models);
        let harness = match self.tools.site.has_computer() {
            true => harness,
            false => harness.without_computer(),
        };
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
            let prompt = self.tools.prompt(&harness);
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
            .run_incognito(turn, images, &*self.tools.computer, &mut sink, ctl)
            .await
            .map_err(|error| match error {
                HarnessError::NoCredit => IncognitoRefusal::NoCredit,
                HarnessError::Attachment(_) => IncognitoRefusal::Attachment,
                HarnessError::TooManyImages => IncognitoRefusal::TooLarge,
                _ => IncognitoRefusal::Turn,
            })
    }
}

impl Tools {
    /// The tools of one run, none of which writes or keeps what it is given
    /// or finds. `read_page` is made anew, as it remembers the sites that
    /// refused it.
    fn of_run(&self) -> Vec<Arc<dyn Tool>> {
        let fetcher = match self.site.has_computer() {
            true => Fetcher::Computer,
            false => Fetcher::Host(HostFetcher::incognito(self.sites.clone())),
        };
        let search = self.search.clone().map(|search| search as Arc<dyn Tool>);
        let tools: [Arc<dyn Tool>; 5] = [
            Arc::new(ReadPage::new(false, fetcher)),
            Arc::new(ReadTool),
            Arc::new(SearchTool),
            Arc::new(ListTool),
            Arc::new(AskTool),
        ];
        // No kits, which a skill writes to the computer.
        let skills = skills::tools(None);
        let tools = search.into_iter().chain(skills).chain(tools);
        self.site.guarded(tools)
    }

    /// What such a chat starts from, its own section last.
    fn prompt(&self, harness: &AgentHarness) -> Prompt {
        let skills = skills::section(false);
        let mut sections = vec![("skills", skills.as_str())];
        if let Site::Cloud(Some(_)) = self.site {
            sections.push(("computer", Site::NOT_THEIRS));
        }
        sections.push(PROMPT_SECTION);
        harness.prompt(&sections)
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
