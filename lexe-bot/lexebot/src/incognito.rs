//! A private turn whose output belongs to one device.

use std::{
    collections::{BTreeMap, HashMap, hash_map::Entry},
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
        Tool, ask::AskTool, edit::EditTool, list::ListTool, read::ReadTool,
        search::SearchTool, shell::PrivateShellTool, write::WriteTool,
    },
};
use lexe_bot_core::{
    enclave::PrivacyLevel,
    ids::{BlobHash, ChatId, HomeId, NodeId},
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
    browser::private::{Folders, PrivateBrowser},
    cards,
    connections::{self, ConnectionSource},
    connectors::{self, Connectors},
    home::Home,
    hub::ClientId,
    log::HomeLog,
    pictures::{self, Album, Keeper},
    plan, privacy,
    secrets::{Secrets, Streamed},
    skills,
    tap::Tap,
    time,
    title::{self, Opening},
    user_secrets::Reach,
    web::{self, Fetcher, host::HostFetcher, search::WebSearch},
};

/// What the model is told of such a chat, over what the prompt says of
/// every chat.
const PROMPT: &str = "This chat is incognito: this home saves none of it. \
                      What you do in it stays done: a file you write, a mail \
                      you send and an event you make are kept where they are. \
                      So write, send or change only what the user asks for, \
                      and make no notes or files for yourself. Whatever the \
                      rest of this prompt says, here you can't ";
const PROMPT_REST: &str = "make routines, share documents, change memory or \
                           settings, ask for a folder, or connect, repair or \
                           disconnect an account. A skill's step that needs \
                           one of these is left out. When the user asks for \
                           one, say plainly that an incognito chat can't do \
                           it and that an ordinary chat can, and do the rest.";

pub(crate) struct Incognito {
    log: Arc<HomeLog>,
    secrets: Arc<Secrets>,
    tap: Arc<Tap>,
    tools: Tools,
    /// Where its runs' browsers keep their files.
    folders: Folders,
    active: Arc<Mutex<Active>>,
    #[cfg(test)]
    test_tools: Mutex<Vec<Arc<dyn Tool>>>,
}

/// What the tools of a home's incognito chats work on and through.
pub(crate) struct Tools {
    pub computer: Arc<dyn Computer>,
    pub connections: Arc<dyn ConnectionSource>,
    /// `None` on a home that keeps none.
    pub connectors: Option<Arc<Connectors>>,
    /// The home's, whose turn to clean a picture these chats share.
    pub keeper: Arc<Keeper>,
    pub search: Option<Arc<WebSearch>>,
    pub site: Site,
    /// Where a home without a computer reaches the sites it reads.
    pub sites: Reach,
}

/// The chats that have a run.
type Active = HashMap<ChatId, ActiveRun>;

struct ActiveRun {
    client: ClientId,
    /// `None` on a home without a browser.
    browser: Option<Arc<PrivateBrowser>>,
}

/// Holds a chat for one run, and ends the run's browser when dropped.
pub(crate) struct Permit {
    active: Arc<Mutex<Active>>,
    chat: ChatId,
}

#[async_trait]
pub(crate) trait Output: Send {
    fn delta(&mut self, item: NodeId, field: DeltaField, text: String);
    async fn node(&mut self, node: Node) -> Result<(), SinkError>;
    /// A picture of the next node's, which names it by `hash`.
    async fn picture(
        &mut self,
        hash: BlobHash,
        data: Vec<u8>,
    ) -> Result<(), SinkError>;
}

impl Incognito {
    /// How long after the first turn the home may hold what it makes the
    /// title from.
    pub(crate) const TITLE_BOUND: Duration = Duration::from_secs(10);

    pub(crate) fn new(
        home: HomeId,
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
            folders: Folders::of(home),
            active: Arc::default(),
            #[cfg(test)]
            test_tools: Mutex::default(),
        }
    }

    /// Holds `chat` for a run of `client`'s whose path starts at `root`,
    /// or `None` while it has another.
    pub(crate) fn reserve(
        &self,
        client: ClientId,
        chat: ChatId,
        root: NodeId,
    ) -> Option<Permit> {
        let mut active = self.active.lock().unwrap();
        let Entry::Vacant(entry) = active.entry(chat) else {
            return None;
        };
        let browser = match self.tools.site {
            Site::Cloud(Some(_)) =>
                Some(Arc::new(PrivateBrowser::from_env(root, &self.folders))),
            Site::Cloud(None) | Site::Machine(_) => None,
        };
        entry.insert(ActiveRun { client, browser });
        let active = self.active.clone();
        Some(Permit { active, chat })
    }

    /// Removes the browsers' files that an earlier process of the home's,
    /// killed with its computer's tool server, left in memory.
    pub(crate) async fn remove_left(&self) {
        if let Site::Cloud(Some(_)) = self.tools.site {
            self.folders.remove_left(&*self.tools.computer).await;
        }
    }

    /// The browser of `chat`'s run, if `client` has one there.
    pub(crate) fn browser(
        &self,
        client: ClientId,
        chat: &ChatId,
    ) -> Option<Arc<PrivateBrowser>> {
        let active = self.active.lock().unwrap();
        let run = active.get(chat).filter(|run| run.client == client)?;
        run.browser.clone()
    }

    #[cfg(test)]
    pub(crate) fn add_tool(&self, tool: Arc<dyn Tool>) {
        self.test_tools.lock().unwrap().push(tool);
    }

    pub(crate) async fn run(
        &self,
        permit: &Permit,
        request: IncognitoRun,
        path: IncognitoPath,
        ctl: &mut TurnControl,
        emit: &mut dyn Output,
    ) -> Result<TurnEnd, IncognitoRefusal> {
        let run =
            AssertUnwindSafe(self.run_inner(permit, request, path, ctl, emit))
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
        if self.tap.authorize_first(&writer) != Ok(level) {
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
        permit: &Permit,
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
            turn,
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
        let album = Album::new(&turn, &path);
        let tools = self.tools.of_run(&album, permit.browser());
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
                .authorize_first(&model)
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
            album,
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
            sections: self.tools.sections(),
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
    /// The tools of one run, which shows its pictures through `album`. None
    /// keeps a record of what it is given or finds, and one that writes or
    /// sends does so only where the call says. Those that remember a chat,
    /// such as which sites refused `read_page`, are made anew.
    fn of_run(
        &self,
        album: &Arc<Album>,
        browser: Option<Arc<PrivateBrowser>>,
    ) -> Vec<Arc<dyn Tool>> {
        let fetcher = match self.site.has_computer() {
            true => Fetcher::Computer,
            false => Fetcher::Host(HostFetcher::incognito(self.sites.clone())),
        };
        let keeper = self.keeper.incognito(fetcher.clone(), album.clone());
        let shell = self.site.runs_private_commands();
        let shell = shell.then(|| Arc::new(PrivateShellTool) as Arc<dyn Tool>);
        let search = self.search.clone();
        let web = web::tools(search, browser.is_some(), fetcher, shell);
        let tools: [Arc<dyn Tool>; 6] = [
            Arc::new(ReadTool),
            Arc::new(WriteTool),
            Arc::new(EditTool),
            Arc::new(SearchTool),
            Arc::new(ListTool),
            Arc::new(AskTool),
        ];
        let connectors = self.connectors.iter();
        let connectors = connectors
            .filter(|connectors| connectors.section().is_some())
            .flat_map(|c| connectors::tools::calling(c.clone()));
        let tools = connections::tools::connected(self.connections.clone())
            .chain(connectors)
            .chain(web)
            .chain([pictures::tool(keeper.clone())])
            .chain(cards::tools(keeper))
            // No kits, which a skill writes to the computer.
            .chain(skills::tools(None))
            .chain(browser.iter().flat_map(PrivateBrowser::tools))
            .chain(tools);
        self.site.guarded(tools)
    }

    /// What such a chat starts from.
    fn prompt(&self, harness: &AgentHarness) -> Prompt {
        let skills = skills::section(false);
        let mut sections = vec![("skills", skills.as_str())];
        if let Site::Cloud(Some(_)) = self.site {
            sections.push(("computer", Site::NOT_THEIRS));
        }
        harness.prompt(&sections)
    }

    /// The sections that end the prompt of each request, such a chat's own
    /// last.
    fn sections(&self) -> Vec<(String, String)> {
        let connectors = self.connectors.as_ref().and_then(|c| c.section());
        let folders = match &self.site {
            Site::Machine(walls) => walls.folders.as_ref(),
            Site::Cloud(_) => None,
        };
        let folders =
            folders.map(|folders| ("folders".to_owned(), folders.section()));
        let programs = match self.site.runs_private_commands() {
            true => "",
            false => "run programs, ",
        };
        let text = format!("{PROMPT}{programs}{PROMPT_REST}");
        connectors
            .into_iter()
            .chain(folders)
            .chain([("incognito".to_owned(), text)])
            .collect()
    }
}

impl Permit {
    fn browser(&self) -> Option<Arc<PrivateBrowser>> {
        self.active.lock().unwrap().get(&self.chat)?.browser.clone()
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        let run = self.active.lock().unwrap().remove(&self.chat);
        if let Some(browser) = run.and_then(|run| run.browser) {
            browser.close();
        }
    }
}

/// The sink has no access to the account log, the computer, or other sessions.
struct Sink<'a> {
    chat: ChatId,
    parent: Option<NodeId>,
    album: Arc<Album>,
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
        match &mut payload {
            // The signature was checked, and nothing needs it again.
            Payload::Approval { sig, .. } => *sig = None,
            Payload::ToolResult { output, .. } => self.show(output).await?,
            _ => (),
        }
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

impl Sink<'_> {
    /// Sends the device each picture in a tool's `output`.
    async fn show(&mut self, output: &[Part]) -> Result<(), SinkError> {
        for part in output {
            if let Part::Blob { blob } = part {
                let data = self.album.take(&blob.hash).ok_or_else(|| {
                    SinkError("A picture isn't in the album".to_owned())
                })?;
                self.emit.picture(blob.hash, data).await?;
            }
        }
        Ok(())
    }
}

fn has_attachment(payload: &Payload) -> bool {
    matches!(payload, Payload::User { attachments, .. }
        if !attachments.is_empty())
}
