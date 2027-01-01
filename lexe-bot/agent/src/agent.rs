//! The agent's harness: the loop of model calls and tool calls, run from a
//! chat's path alone, which keeps [`Harness::run`]'s contract.
//!
//! - A step is a model call, or a tool call. Between steps, the harness takes
//!   what `ctl` holds; during one, a stop cancels it.
//! - A response's calls run one at a time: each call's node is stored, then the
//!   call runs, then its result is stored. A gated call without its approval
//!   ends the turn, unless the user has sent a message instead. What the tool
//!   binds the approval to besides the input, and what it says the call will do
//!   ([`Tool::bind`]), is read before the call's node is stored, and kept on
//!   it.
//! - Once a call of a response is denied or not approved, interrupted or
//!   stopped, or finds the computer unavailable, or once the user sends a
//!   message, the response's calls after it don't run. Each gets a result that
//!   says so, and the model plans again.
//! - A call of a tool that ends the turn ([`Tool::ends_turn`]), as a question
//!   to the user, ends it once the response's calls have run, unless the user
//!   sent a message among them: the model isn't called again until the next
//!   message. Its result's entry says so, so a restart ends it too. A second
//!   such call in the response doesn't run.
//! - A response makes at most `AgentHarness::MAX_CALLS` calls, and only those
//!   stream, each as an item of its own, which bounds the items a response
//!   keeps open at once. Those after them don't run. Each gets a result that
//!   says so, and the model plans again.
//! - Without a figure in its text, the model gets a reminder to give figures
//!   and sources after `AgentHarness::PAGES_PER_REPORT` successful page reads
//!   and a general reminder after `AgentHarness::CALLS_PER_REPORT` calls.
//!   Either restarts the call count. Only the page reminder restarts the page
//!   count. A turn nobody attends gets neither.
//! - Every node is cut, if it must be, to fit in a log record.
//! - Before a model call, the path is compacted once the model's context
//!   reaches its `compact_at` tokens, or in a turn nobody attends its
//!   `compact_run_at` if fewer, and once more if the model refuses the request
//!   as too long.
//! - As the tool results since the last summary grow, the older ones drop out
//!   of the model's context, each sent as a line that says so. The path keeps
//!   them whole.
//! - A message's attachments are put on the computer before the model reads it:
//!   the path's last message's as the turn starts, and a steer's once its node
//!   is stored. A model that sees images is shown those of the messages it
//!   reads, within the bounds that the `images` module sets.
//! - A turn takes at most `AgentHarness::MAX_RESPONSES` responses of the model
//!   since the user's last message, fewer if nobody attends it. Once it has
//!   them, it ends before its next model call, with [`HarnessError::Steps`].
//!   The count is read from the path, so a restart or an approval keeps it, and
//!   a message starts it again.
//! - If the turn's first response since the user's last message has no text and
//!   no calls, whatever it thought, it is stored, and the turn fails with
//!   [`HarnessError::Unanswered`]. After an earlier response, such a one ends
//!   the turn as done.
//! - A turn that ends on a response that was cut off at its token limit and
//!   made no call ends with [`TurnEnd::Cut`] in place of [`TurnEnd::Done`]. It
//!   is read from the path, so a turn run again after a restart ends so too,
//!   also one that first failed with [`HarnessError::Unanswered`].
//! - After a response that was cut off at its token limit and made no call, the
//!   model reads a note that says so, with the response's thinking, if it has
//!   any, so that it goes on from there. The note is made from the response's
//!   node for each request, until a summary stands for the response. The
//!   summary's writer reads the thinking too.
//! - A turn ends before its next model call, with [`HarnessError::Restarts`],
//!   once `AgentHarness::MAX_INTERRUPTED` of its calls since the user's last
//!   message were interrupted, as a restart of the home interrupts the call
//!   that runs: a call that takes the home down doesn't run over and over. The
//!   count is read from the path, as the responses' is.

use std::{collections::BTreeMap, sync::Arc};

use async_trait::async_trait;
use futures_util::FutureExt;
use lexe_bot_core::{
    ids::{ChatId, Effort, ModelId, NodeId},
    log::{BlobRef, Gate, GateReason, Mode, Node, Part, Payload, Prompt},
    session::{DeltaField, IncognitoImage},
    text,
};
use serde_json::{Map, Value, json};

use crate::{
    agent::{
        history::{Batch, Call, Entry, Item, NOT_RUN},
        images::{NotShown, Seen, Shown, Store},
    },
    computer::{Computer, ComputerError},
    harness::{
        Ask, Control, Harness, HarnessError, Turn, TurnControl, TurnEnd,
        TurnSink,
    },
    provider::{
        Event, Message, Provider, ProviderError, Request, Response, Stop,
    },
    tools::{self, Bound, Parts, Tool, ToolContext, ToolError},
};

mod compact;
mod fit;
mod history;
pub mod images;
#[cfg(test)]
mod test;

/// The harness. It calls the model through a [`Provider`], runs its
/// [`Tool`]s, and keeps nothing between turns.
pub struct AgentHarness {
    provider: Arc<dyn Provider>,
    tools: Vec<Arc<dyn Tool>>,
    models: Models,
    images: Store,
    /// Whether the agent has a computer, as it does unless
    /// [`Self::without_computer`].
    has_computer: bool,
}

/// How the harness uses each model it may be asked to run.
#[derive(Clone, Debug, PartialEq)]
pub struct Models {
    pub by_id: BTreeMap<ModelId, ModelConfig>,
    /// For a model that isn't in `by_id`.
    pub other: ModelConfig,
}

/// How the harness uses a model.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ModelConfig {
    /// The most tokens a response may take, which every request asks for.
    pub max_tokens: u32,
    /// Compacts the path before a model call once the model's context
    /// reaches this many tokens.
    pub compact_at: Option<u64>,
    /// [`Self::compact_at`] in a turn nobody attends, as a routine's run,
    /// if fewer: a bot's chat grows by each run, which nobody reads whole.
    pub compact_run_at: Option<u64>,
    /// Whether it sees the images a message attaches.
    pub sees_images: bool,
}

impl AgentHarness {
    /// What the system prompt starts with, after Pi's. A home may have no
    /// search, so the tools name it.
    const PREAMBLE: &str = "You are lexe.bot, an assistant with a computer \
    of your own. You work with the user's mail and calendar once they \
    connect them, read web pages, keep and work on files on your computer, \
    run programs there, and run routines on a schedule.";
    /// [`Self::PREAMBLE`] for a start without a computer. A start with one
    /// knows a chat pinned on it by these words ([`Self::pinned`]), so they
    /// must not change.
    const PREAMBLE_WITHOUT_COMPUTER: &str = "You are lexe.bot, an assistant. \
    You search the web and read pages, work with the user's mail, calendar \
    and cloud files once they connect them, remember what they ask you to, \
    and run routines while they have lexe.bot open.";
    /// What every request of a start without a computer says of it, in a
    /// `plan` section, so that a chat begun with the computer hears it too.
    const PLAN: &str = "The user is on lexe.bot's free plan with no credit \
    for a computer, so in this chat you have none. You can't keep or open \
    files, run programs, use a web browser, save mail attachments or cloud \
    files, or open what the user attaches. A routine runs only while the \
    user has lexe.bot open on a device, and one that comes due while it is \
    closed runs when they next open it.\n\n\
    The paid plan gives you a computer in the cloud for all of this. When \
    a request needs it, say plainly what you can't do, do what you can \
    without it, and add that the plan would give you a computer. Say this \
    at most once in a chat, and not again once the user has answered it \
    or let it pass. Don't bring it up for a request you can do without \
    the computer.\n\n\
    If this chat's tools include ones that work on the computer, such as \
    shell, read or browser_open, don't call them.";
    /// The most responses of the model a turn takes since the user's last
    /// message. It keeps a model that loops, or one that a page, a mail or a
    /// file talks into looping, from spending the account's allowance in one
    /// turn.
    const MAX_RESPONSES: usize = 200;
    /// As [`Self::MAX_RESPONSES`], for a turn nobody attends, such as a
    /// routine's run, where nobody is there to stop a loop.
    const MAX_UNATTENDED_RESPONSES: usize = 100;
    /// The most of a turn's calls since the user's last message that may be
    /// interrupted. A deploy or a sleep may interrupt one; this many means
    /// the turn itself takes its home down.
    const MAX_INTERRUPTED: usize = 3;
    /// The most tool calls one response makes.
    pub const MAX_CALLS: usize = 64;
    /// The tool calls after which the model is asked to tell the user what
    /// it found, if it hasn't since.
    const CALLS_PER_REPORT: usize = 8;
    /// As [`Self::CALLS_PER_REPORT`], in web pages read.
    const PAGES_PER_REPORT: usize = 3;
    /// The rules after the tools' own.
    const RULES: [&str; 18] = [
        "When asked what you are, say you are lexe.bot and what you can do \
         for the user. Name the model that runs you only when asked which \
         model it is.",
        Self::HOME_RULE,
        "Each of the user's messages comes with a note of when they sent it, \
         in their time zone when it is known. Say times, and set schedules, \
         in that zone unless they name another. When it isn't known, ask, \
         or say which zone you used. Don't run a command to find the time.",
        Self::UPLOADS_RULE,
        Self::ATTACHED_RULE,
        Self::IMAGE_RULE,
        "When you use what you read in a file, a mail or a web page, say \
         where it is from: the link of a page, the name and page of a file.",
        "Give a price as the page shows it, with the site that showed it, \
         and say what it covers: one way or return, per night or the stay, \
         with or without taxes and fees. Call a total final only when the \
         checkout page showed it.",
        "Check a sum or a difference before you write it.",
        "A time or a limit the user gave is exact: \"after 7pm\" leaves out \
         7:00.",
        "Some tool calls wait for the user's approval. If one is denied, don't \
         try to do the same another way without asking",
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
        Self::ANSWER_RULE,
        "Say nothing of your own tools, skills, connections or limits unless \
         the user asks, or must act on it.",
        "Be concise in your responses",
        Self::PATHS_RULE,
    ];
    /// The rules that a start without a computer leaves out.
    const COMPUTER_RULES: [&str; 5] = [
        Self::HOME_RULE,
        Self::UPLOADS_RULE,
        Self::ATTACHED_RULE,
        Self::IMAGE_RULE,
        Self::PATHS_RULE,
    ];
    /// How to open a reply, including one that starts work on a request.
    const ANSWER_RULE: &str = "Answer what was asked. For each message from \
    the person, lead with the answer if you need no tool, or a question if \
    you need to ask first. Otherwise, before your first tool call, even to \
    read a skill, write one short sentence about what you'll do for the \
    person. Name the subject and useful places to look. For example, \
    \"I'll compare robot vacuums under $400 on a few review sites, then \
    check prices.\" Or \"I'll save your report as a PDF.\" Skip greetings and \
    filler. Leave out your tools, skills, limits and internal steps by any \
    name, including methods, playbooks, guides and instructions. Make the \
    calls in the same response. When the answer is a list, give it first. \
    Cards showing the items count as the list.";
    const HOME_RULE: &str = "`~` is the home directory; a relative path is \
    from where commands start. Write a path in the home directory from `~`, \
    such as ~/notes/trip.md. Never guess its absolute path: `echo ~` prints \
    it if a program needs it.";
    const UPLOADS_RULE: &str = "Files the user attaches are saved on your \
    computer under uploads/, at the path each message gives. Read them with \
    the computer's programs, except pictures. A cloud computer has pdftotext \
    for a PDF; pandoc for docx, odt, epub, rtf and html; and python3 with \
    the modules pypdf, openpyxl, docx and pptx. If pdftotext prints nothing, \
    the PDF is a scan, so render its pages with `pdftoppm -r 300 -png` and \
    read each with tesseract";
    const ATTACHED_RULE: &str = "Call a file the user attached by its name. \
    Give its path only when they ask where it is.";
    const PATHS_RULE: &str = "Show file paths clearly when you work with \
    files. To point the user to a file or a folder on your computer, link \
    it, as in [trip.md](~/notes/trip.md): the user opens it from the link. \
    Write the link's path whole, from `~` or `/`, end a folder's with `/`, \
    and put a path that has a space between `<` and `>`.";
    /// What the agent is told of the images a message attaches.
    const IMAGE_RULE: &str = "You see the images a message attaches, unless \
    an image's line says it wasn't shown to you: read them yourself and \
    answer from what you see. Never open, crop, zoom or convert a picture \
    with programs of your own to see what it shows; use programs on a \
    picture only when the user asks you to change it. Where a mark is \
    unclear, say which and give your best reading. An image that wasn't \
    shown to you, you can't see: when asked to look at it, say so plainly, \
    and offer to read its text with tesseract, which reads English";
    /// Rules that a chat's pinned prompt may still say, each with the rule
    /// that a request says in its place. Today's rules hold none of the old
    /// ones' text, which would be replaced inside them.
    const OLD_RULES: [(&str, &str); 6] = [
        (Self::BLIND_RULE, Self::IMAGE_RULE),
        (Self::SEEING_RULE, Self::IMAGE_RULE),
        (Self::PROGRAMS_RULE, Self::UPLOADS_RULE),
        (Self::UNLINKED_RULE, Self::PATHS_RULE),
        (Self::LIST_FIRST_RULE, Self::ANSWER_RULE),
        (Self::OLD_ANSWER_RULE, Self::ANSWER_RULE),
    ];
    /// What the rules said of images before the agent saw them.
    const BLIND_RULE: &str = "You can't see images, but tesseract can read \
    English text in one. When asked to look at an image, say plainly that \
    you can't see it, and offer to read its text";
    /// What the rules said of images before the agent was told to read them
    /// itself.
    const SEEING_RULE: &str = "You see the images a message attaches, unless \
    an image's line says it wasn't shown to you. Then you can't see it: when \
    asked to look at it, say so plainly, and offer to read its text with \
    tesseract, which reads English";
    /// What the rules said of attached files before pictures were left out
    /// of those read with programs.
    const PROGRAMS_RULE: &str = "Files the user attaches are saved on your \
    computer under uploads/, at the path each message gives. Read them with \
    the computer's programs. A cloud computer has pdftotext for a PDF; \
    pandoc for docx, odt, epub, rtf and html; and python3 with the modules \
    pypdf, openpyxl, docx and pptx. If pdftotext prints nothing, the PDF is \
    a scan, so render its pages with `pdftoppm -r 300 -png` and read each \
    with tesseract";
    /// What the rules said of paths before the agent was told to link them.
    const UNLINKED_RULE: &str =
        "Show file paths clearly when working with files";
    /// The old list rule put the list before even the opening sentence.
    const LIST_FIRST_RULE: &str = "Answer what was asked. A request for a \
    list gets the list before anything else, and cards that show the items \
    are that list.";
    /// The opening rule before it covered references to internal steps.
    const OLD_ANSWER_RULE: &str = "Answer what was asked. For each message \
    from the person, start with the answer if you need no tool. If you need \
    to ask them something first, lead with the question. Otherwise, before \
    your first tool call, even to read a skill, write one short sentence to \
    the person saying what you'll do first. Name the subject and, where \
    useful, the places. For example, \"I'll compare robot vacuums under $400 \
    on a few review sites, then check prices.\" Or \"I'll save your report \
    as a PDF.\" Skip greetings and filler. Never name a tool, skill or limit \
    in that sentence. Make the calls in the same response. When the answer \
    is a list, give the list first. Cards that show the items are that \
    list.";

    pub fn new(
        provider: Arc<dyn Provider>,
        tools: Vec<Arc<dyn Tool>>,
        models: Models,
    ) -> Self {
        Self {
            provider,
            tools,
            models,
            images: Store::default(),
            has_computer: true,
        }
    }

    /// The harness for a start without a computer: it leaves out the tools
    /// that work on one, and tells the model it has none.
    pub fn without_computer(mut self) -> Self {
        self.tools.retain(|tool| !tool.needs_computer());
        self.has_computer = false;
        self
    }

    /// What a new chat starts from: the declarations of the tools it is
    /// told of ([`Tool::declared`]), and a system prompt of Pi's shape: what
    /// the agent is, those tools, the rules for them, then each of
    /// `sections` under its name.
    pub fn prompt(&self, sections: &[(&str, &str)]) -> Prompt {
        let declared = || self.tools.iter().filter(|tool| tool.declared());
        let listed = declared()
            .filter_map(|tool| {
                let (name, snippet) = (tool.name(), tool.snippet()?);
                Some(format!("- {name}: {snippet}"))
            })
            .collect::<Vec<_>>();
        let mut rules = Vec::<&str>::new();
        let all = declared().flat_map(|tool| tool.guidelines());
        let kept = |rule: &&str| {
            self.has_computer || !Self::COMPUTER_RULES.contains(rule)
        };
        for rule in all.copied().chain(Self::RULES).filter(kept) {
            if !rules.contains(&rule) {
                rules.push(rule);
            }
        }
        let rules = rules
            .iter()
            .map(|rule| format!("- {rule}"))
            .collect::<Vec<_>>();

        let (tools, rules) = (listed.join("\n"), rules.join("\n"));
        let preamble = match self.has_computer {
            true => Self::PREAMBLE,
            false => Self::PREAMBLE_WITHOUT_COMPUTER,
        };
        let system = format!(
            "{preamble}\n\n<tools>\n{tools}\n</tools>\n\n\
             <rules>\n{rules}\n</rules>"
        );
        let tools =
            declared().map(|tool| tools::declaration(&**tool)).collect();
        let mut prompt = Prompt { system, tools };
        for (name, content) in sections {
            Self::add_section(&mut prompt, name, content);
        }
        prompt
    }

    /// Adds `content` to the end of `prompt`'s system prompt, under `name`,
    /// as [`Self::prompt`] lays out its sections.
    pub fn add_section(prompt: &mut Prompt, name: &str, content: &str) {
        helpers::add_section(&mut prompt.system, name, content);
    }

    /// The model request that `turn`'s next step on `computer` makes, which
    /// `lexebot` sends with one output token to fill the provider's cache
    /// ahead of it. It shows the same images, and leaves them prepared in
    /// the store for the turn.
    pub async fn request(
        &self,
        turn: &Turn,
        computer: &dyn Computer,
    ) -> Result<Request, HarnessError> {
        let items = history::items(&turn.path, &turn.runs)?;
        let prompt = self.pinned(&items).unwrap_or(&turn.prompt);
        let config = self.models.of_turn(turn);
        let sees = config.sees_images;
        let mut seen = Seen::new();
        let shown = self.images.show(computer, &items, sees, &mut seen).await;
        Ok(helpers::request(
            &items,
            prompt,
            &self.sections(turn.sections.clone()),
            &turn.model,
            turn.effort.as_ref(),
            helpers::chat(&turn.path).map(|chat| chat.to_string()),
            config,
            &shown,
        ))
    }

    /// The prompt the chat pinned, if it did, unless the chat began without
    /// a computer and this harness has one: such a chat runs on the turn's
    /// own prompt, which then pins it, so that the agent uses the computer.
    fn pinned<'a>(&self, items: &'a [Item]) -> Option<&'a Prompt> {
        let opening = Self::PREAMBLE_WITHOUT_COMPUTER;
        history::prompt(items).filter(|pinned| {
            !self.has_computer || !pinned.system.starts_with(opening)
        })
    }

    /// A turn's `sections`, with `plan` after them without a computer.
    fn sections(
        &self,
        mut sections: Vec<(String, String)>,
    ) -> Vec<(String, String)> {
        if !self.has_computer {
            sections.push(("plan".to_owned(), Self::PLAN.to_owned()));
        }
        sections
    }

    /// Why a call of `name`, a tool this harness lacks, fails: without a
    /// computer, one that `prompt` declares works on the computer.
    fn missing(&self, prompt: &Prompt, name: &str) -> String {
        let declared = prompt
            .tools
            .iter()
            .any(|tool| tool["function"]["name"] == name);
        if self.has_computer || !declared {
            return format!("Tool {name} not found");
        }
        format!(
            "{name} works on your computer, and on the free plan you have \
             none. Don't call it, or another tool that needs the computer, \
             again in this chat. Tell the user what you couldn't do, and do \
             what you can without it. If you haven't yet in this chat, say \
             once that the plan would let you."
        )
    }

    /// The tool the model calls `name`, if this harness has it.
    fn tool(&self, name: &str) -> Option<&Arc<dyn Tool>> {
        self.tools.iter().find(|tool| tool.name() == name)
    }

    /// Runs on the transferred path. Images live in this run's request
    /// projection with no file or prepared-image store.
    pub async fn run_incognito(
        &self,
        turn: Turn,
        images: Vec<IncognitoImage>,
        computer: &dyn Computer,
        out: &mut dyn TurnSink,
        ctl: &mut TurnControl,
    ) -> Result<TurnEnd, HarnessError> {
        let mut run = self.start(turn, computer, out, ctl)?;
        let prepare =
            images::inline(&run.items, images, run.config.sees_images);
        let Some(shown) = run.ctl.until_stopped(prepare).await else {
            return Ok(TurnEnd::Stopped);
        };
        run.inline = Some(shown.map_err(|why| match why {
            NotShown::Older => HarnessError::TooManyImages,
            why => HarnessError::Attachment(why.to_string()),
        })?);
        run.run().await
    }

    fn start<'a>(
        &'a self,
        turn: Turn,
        computer: &'a dyn Computer,
        out: &'a mut dyn TurnSink,
        ctl: &'a mut TurnControl,
    ) -> Result<Run<'a>, HarnessError> {
        let items = history::items(&turn.path, &turn.runs)?;
        let prompt = self.pinned(&items).cloned();
        Ok(Run {
            harness: self,
            config: self.models.of_turn(&turn),
            model: turn.model,
            effort: turn.effort,
            mode: turn.mode,
            unattended: turn.unattended,
            pin_prompt: prompt.is_none(),
            prompt: prompt.unwrap_or(turn.prompt),
            sections: self.sections(turn.sections),
            chat: helpers::chat(&turn.path),
            chat_id: turn.chat,
            items,
            time_zone_set: None,
            call_items: Vec::new(),
            seen: Seen::new(),
            inline: None,
            computer,
            out,
            ctl,
        })
    }

    /// `model`'s response to a request for a summary of `items`, in at most
    /// `max_tokens`, shown the images `shown` shows. [`compact::summary`]
    /// reads the summary from it.
    async fn summarize(
        &self,
        items: &[Item],
        model: &ModelId,
        max_tokens: u32,
        shown: &Shown,
    ) -> Result<Response, HarnessError> {
        let request = Request {
            model: model.clone(),
            messages: vec![
                Message::System {
                    text: compact::SYSTEM.to_owned(),
                },
                compact::request(items, shown, None).0,
            ],
            tools: Vec::new(),
            max_tokens: Some(max_tokens),
            cache_key: None,
            cache_secret: None,
            params: Map::new(),
        };
        let redact = |withhold| {
            let (message, changed) =
                compact::request(items, shown, Some(withhold));
            changed.then_some(message)
        };
        let stream = self.provider.stream_summary(request, &redact).await;
        let response = stream.map_err(helpers::provider)?.response().await;
        response.map_err(helpers::provider)
    }
}

impl Models {
    /// `model`'s configuration.
    pub fn get(&self, model: &ModelId) -> ModelConfig {
        self.by_id.get(model).copied().unwrap_or(self.other)
    }

    /// `turn`'s model's configuration in `turn`: one nobody attends
    /// compacts at [`ModelConfig::compact_run_at`] if that is fewer tokens.
    fn of_turn(&self, turn: &Turn) -> ModelConfig {
        let config = self.get(&turn.model);
        let compact_at = match config.compact_run_at {
            Some(run_at) if turn.unattended =>
                config.compact_at.map(|at| at.min(run_at)),
            _ => config.compact_at,
        };
        ModelConfig {
            compact_at,
            ..config
        }
    }
}

#[async_trait]
impl Harness for AgentHarness {
    async fn run(
        &self,
        turn: Turn,
        computer: &dyn Computer,
        out: &mut dyn TurnSink,
        ctl: &mut TurnControl,
    ) -> Result<TurnEnd, HarnessError> {
        self.start(turn, computer, out, ctl)?.run().await
    }

    /// A summary would stand for any call still to run, so this refuses a
    /// path whose last response has calls without results, as at a gate.
    async fn compact(&self, turn: Turn) -> Result<Payload, HarnessError> {
        let items = history::items(&turn.path, &turn.runs)?;
        if history::open_batch(&items).is_some() {
            let msg = "The path ends among a response's calls";
            return Err(HarnessError::Invalid(msg.to_owned()));
        }
        let max_tokens = self.models.get(&turn.model).max_tokens;
        // With no computer to read them from, it is shown no images.
        let none = Shown::default();
        let summary = self.summarize(&items, &turn.model, max_tokens, &none);
        let text = compact::summary(summary.await?)?;
        Ok(Payload::Summary { text })
    }
}

/// How a call ended, as its result records it.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum Ended {
    Ran,
    /// Ran, and ends the turn once the response's calls have run.
    EndsTurn,
    Failed,
    /// Failed, and the response's calls after it don't run.
    Halted,
    /// Halted, as its home restarted while it ran: counted against
    /// [`AgentHarness::MAX_INTERRUPTED`].
    Interrupted,
}

/// A turn being run.
struct Run<'a> {
    harness: &'a AgentHarness,
    /// The turn's model's.
    config: ModelConfig,
    model: ModelId,
    /// [`Turn::effort`].
    effort: Option<Effort>,
    mode: Mode,
    unattended: bool,
    /// The prompt the chat runs on.
    prompt: Prompt,
    /// [`Turn::sections`].
    sections: Vec<(String, String)>,
    /// Whether the next assistant node carries the prompt, as nothing on
    /// the path does yet.
    pin_prompt: bool,
    /// The chat, by its path's root ([`helpers::chat`]).
    chat: Option<NodeId>,
    /// [`Turn::chat`].
    chat_id: ChatId,
    /// The path so far, with what the turn has stored.
    items: Vec<Item>,
    /// The user's time zone as a call last set it, and how many items the
    /// path had then.
    time_zone_set: Option<(usize, Option<String>)>,
    /// The items begun for the last response's calls as it streamed, by
    /// the call's place, until each is stored.
    call_items: Vec<Option<NodeId>>,
    /// What each image of the path came to, as first read in the turn.
    seen: Seen,
    /// The private run's prepared images, including an empty projection.
    inline: Option<Shown>,
    computer: &'a dyn Computer,
    out: &'a mut dyn TurnSink,
    ctl: &'a mut TurnControl,
}

impl Run<'_> {
    async fn run(mut self) -> Result<TurnEnd, HarnessError> {
        if self.items.is_empty() {
            return Err(HarnessError::Invalid("The path is empty".to_owned()));
        }
        if let Some(end) = self.resume().await? {
            return Ok(end);
        }
        let attachments = match self.items.last().map(|item| &item.payload) {
            Some(Payload::User { attachments, .. }) => attachments.clone(),
            _ => Vec::new(),
        };
        if let Some(end) = self.attach(&attachments).await? {
            return Ok(end);
        }
        loop {
            // What arrives during the step that answers stays in `ctl`.
            if history::answered(&self.items) {
                return Ok(match history::ends_cut(&self.items) {
                    true => TurnEnd::Cut,
                    false => TurnEnd::Done,
                });
            }
            if let Some(end) = self.take_controls().await? {
                return Ok(end);
            }
            let end = match history::open_batch(&self.items) {
                Some(batch) => self.next_call(batch).await?,
                None => self.step().await?,
            };
            if let Some(end) = end {
                return Ok(end);
            }
        }
    }

    /// Finishes the calls the path left with no result: a gated call at its
    /// head with the approval `ctl` holds, and any other as interrupted, or
    /// as denied or never approved.
    async fn resume(&mut self) -> Result<Option<TurnEnd>, HarnessError> {
        let Some(batch) = history::open_batch(&self.items) else {
            return Ok(None);
        };
        let head = self.items.last().map(|item| item.id);
        for call in batch.calls.into_iter().filter(|call| !call.done) {
            let Some((node, gate)) = call.node else {
                continue;
            };
            let (why, ended) = match (gate, call.allowed) {
                (Some(gate), None) if Some(node) == head =>
                    return match self.tool(&call.call) {
                        Ok((tool, input)) =>
                            self.gated(node, &call.call, gate, &*tool, input)
                                .await,
                        Err(why) => {
                            self.result(None, &call.call, &why, Ended::Failed)
                                .await?;
                            Ok(None)
                        }
                    },
                (Some(_), None) => (reason::NEVER_APPROVED, Ended::Halted),
                (_, Some(false)) => (reason::DENIED, Ended::Halted),
                (_, Some(true)) | (None, None) =>
                    (reason::INTERRUPTED, Ended::Interrupted),
            };
            self.result(None, &call.call, why, ended).await?;
        }
        Ok(None)
    }

    /// Takes what `ctl` holds: a stop ends the turn, and each steer goes on
    /// the path, after the open response's calls that haven't run, which
    /// then don't. An approval of no waiting call is dropped.
    async fn take_controls(&mut self) -> Result<Option<TurnEnd>, HarnessError> {
        while let Some(control) = self.ctl.try_recv() {
            match control {
                Control::Stop => return self.stop().await.map(Some),
                Control::Steer(steer) => {
                    self.close(reason::MESSAGE).await?;
                    let payload = Payload::User {
                        text: steer.text,
                        attachments: steer.attachments.clone(),
                        author: steer.author,
                        from: steer.from,
                        tz: steer.tz,
                    };
                    self.finish(steer.node, payload, None).await?;
                    if let Some(end) = self.attach(&steer.attachments).await? {
                        return Ok(Some(end));
                    }
                }
                Control::Approval(_) => (),
            }
        }
        Ok(None)
    }

    /// Has the sink put a message's `attachments` on the computer, unless a
    /// stop comes first, which ends the turn.
    async fn attach(
        &mut self,
        attachments: &[BlobRef],
    ) -> Result<Option<TurnEnd>, HarnessError> {
        if attachments.is_empty() {
            return Ok(None);
        }
        match self.ctl.until_stopped(self.out.attach(attachments)).await {
            Some(attached) => attached.map(|()| None).map_err(Into::into),
            None => self.stop().await.map(Some),
        }
    }

    /// Ends the turn for a stop. The open response's calls that haven't
    /// run never will.
    async fn stop(&mut self) -> Result<TurnEnd, HarnessError> {
        self.close(reason::TURN_STOPPED).await?;
        Ok(TurnEnd::Stopped)
    }

    /// Gives each call of the open response that has no node one, and a
    /// result of `why`.
    async fn close(&mut self, why: &str) -> Result<(), HarnessError> {
        while let Some(batch) = history::open_batch(&self.items) {
            let Some((index, call)) = batch.next() else {
                break;
            };
            let call = call.clone();
            self.skip(index, &call, why, Ended::Halted).await?;
        }
        Ok(())
    }

    /// Stores, then runs, the open response's next call.
    async fn next_call(
        &mut self,
        batch: Batch,
    ) -> Result<Option<TurnEnd>, HarnessError> {
        let Some((index, call)) = batch.next() else {
            let msg = "A call of the last response has no result";
            return Err(HarnessError::Invalid(msg.to_owned()));
        };
        let call = call.clone();
        if batch.cut {
            let name = &call.name;
            let why = format!(
                "Tool call \"{name}\" was not executed: the response hit the \
                 output token limit, so its arguments may be truncated. \
                 Re-issue the tool call with complete arguments."
            );
            return self.skip(index, &call, &why, Ended::Failed).await;
        }
        if let Some(len) = call.cut {
            let why = format!(
                "Not run: its arguments were {len} bytes, too many to keep. \
                 Do it in smaller pieces, such as writing a large file's \
                 start, then adding the rest with edit or shell."
            );
            return self.skip(index, &call, &why, Ended::Failed).await;
        }
        if batch.halted {
            return self.skip(index, &call, NOT_RUN, Ended::Halted).await;
        }
        if index >= AgentHarness::MAX_CALLS {
            let most = AgentHarness::MAX_CALLS;
            let why = format!(
                "At most {most} tool calls in one response; call the rest in \
                 your next one."
            );
            return self.skip(index, &call, &why, Ended::Failed).await;
        }
        let (tool, input) = match self.tool(&call) {
            Ok(found) => found,
            Err(why) =>
                return self.skip(index, &call, &why, Ended::Failed).await,
        };
        if tool.ends_turn() && history::ends_turn(&self.items) {
            let why = reason::ENDS_TURN;
            return self.skip(index, &call, why, Ended::Failed).await;
        }

        // A gate may read what the tool waits for, as an offer's reads the
        // connections, so the wait comes first.
        if !self.ready(&*tool).await {
            return self.stop().await.map(Some);
        }
        let gate = tool.gate(self.mode, &input);
        let reason = tool.gate_reason(self.mode, &input);
        let bound = match gate {
            Some(Gate::Approval | Gate::SignedApproval) => {
                let time_zone = self.time_zone();
                let bind = tool.bind(
                    &input,
                    self.computer,
                    self.chat,
                    time_zone.as_deref(),
                );
                match self.ctl.until_stopped(bind).await {
                    Some(Ok(bound)) => bound,
                    Some(Err(e)) => return self.unbound(index, &call, e).await,
                    None => return self.stop().await.map(Some),
                }
            }
            None | Some(Gate::Unknown) => Bound::default(),
        };
        let node = self.finish_call(index, &call, gate, reason, bound).await?;
        match gate {
            None => self.run_call(&call, &*tool, input, None).await,
            Some(gate) => self.gated(node, &call, gate, &*tool, input).await,
        }
    }

    /// Stores `call`, the response's `index`th, whose [`Tool::bind`] failed
    /// with `error`, and its result, so nobody is asked. An unavailable
    /// computer fails the turn, as in a run.
    async fn unbound(
        &mut self,
        index: usize,
        call: &Call,
        error: ToolError,
    ) -> Result<Option<TurnEnd>, HarnessError> {
        let why = match error {
            ToolError::Failed(why) => why,
            ToolError::Computer(ComputerError::Unavailable) => {
                let why = reason::UNAVAILABLE;
                self.skip(index, call, why, Ended::Halted).await?;
                self.close(why).await?;
                return Err(ComputerError::Unavailable.into());
            }
            ToolError::Computer(e) => e.to_string(),
        };
        self.skip(index, call, &why, Ended::Failed).await
    }

    /// The tool `call` calls, and its input; or why it can't be run.
    fn tool(&self, call: &Call) -> Result<(Arc<dyn Tool>, Value), String> {
        let name = &call.name;
        let tool = self.harness.tool(name);
        let missing = || self.harness.missing(&self.prompt, name);
        let tool = tool.ok_or_else(missing)?;
        Ok((tool.clone(), call.arguments.input()?))
    }

    /// Waits until `tool` is ready, or returns false if a stop comes first,
    /// even for a call that a stop can't cancel. A tool that doesn't wait
    /// isn't raced against a stop.
    async fn ready(&mut self, tool: &dyn Tool) -> bool {
        let mut ready = tool.ready();
        (&mut ready).now_or_never().is_some()
            || self.ctl.until_stopped(ready).await.is_some()
    }

    /// At gated call `node`: stores its approval from `ctl`, then runs it if
    /// allowed; or ends the turn to wait for one. If `ctl` holds a steer
    /// instead, the call isn't run, and the steer follows its result.
    async fn gated(
        &mut self,
        node: NodeId,
        call: &Call,
        gate: Gate,
        tool: &dyn Tool,
        input: Value,
    ) -> Result<Option<TurnEnd>, HarnessError> {
        if gate == Gate::Unknown {
            self.result(None, call, reason::UNKNOWN_GATE, Ended::Halted)
                .await?;
            return Ok(None);
        }
        let Some(approval) = self.ctl.approval(&node) else {
            if self.ctl.has_steer() {
                let why = reason::NOT_APPROVED;
                self.result(None, call, why, Ended::Halted).await?;
                return Ok(None);
            }
            return Ok(Some(TurnEnd::Approval { call: node }));
        };
        // `lexebot` checks a signature, so a signed gate's approval without one
        // is no approval.
        if gate == Gate::SignedApproval
            && approval.allow
            && approval.sig.is_none()
        {
            let msg = "A signed gate's approval has no signature";
            return Err(HarnessError::Invalid(msg.to_owned()));
        }
        let payload = Payload::Approval {
            call: node,
            allow: approval.allow,
            sig: approval.sig,
        };
        self.finish(approval.node, payload, None).await?;
        match approval.allow {
            true => {
                let bound = history::bound(&self.items, node);
                self.run_call(call, tool, input, Some(bound)).await
            }
            false => {
                self.result(None, call, reason::DENIED, Ended::Halted)
                    .await?;
                Ok(None)
            }
        }
    }

    /// Runs `call`, whose node is stored, and stores its result, then the
    /// effects it recorded. An approved call's approval bound `bound`.
    async fn run_call(
        &mut self,
        call: &Call,
        tool: &dyn Tool,
        input: Value,
        bound: Option<Value>,
    ) -> Result<Option<TurnEnd>, HarnessError> {
        if !self.ready(tool).await {
            self.result(None, call, reason::TURN_STOPPED, Ended::Halted)
                .await?;
            return self.stop().await.map(Some);
        }

        let item = self.out.begin();
        let time_zone = self.time_zone();
        let (outcome, parts) = {
            let mut cx = ToolContext::new(self.computer, &mut *self.out, item)
                .with_chat(self.chat)
                .with_chat_id(self.chat_id)
                .with_unattended(self.unattended)
                .with_mode(self.mode)
                .with_time_zone(time_zone)
                .with_message(history::message(&self.items))
                .with_ran_before(history::succeeded(&self.items, tool.name()));
            if let Some(bound) = bound {
                cx = cx.with_bound(bound);
            }
            let run = tool.run(input, &mut cx);
            let outcome = match tool.cancellable() {
                true => self.ctl.until_stopped(run).await,
                // A stop waits for it, and ends the turn after it.
                false => Some(run.await),
            };
            (outcome, cx.into_parts())
        };
        let Parts {
            effects,
            blobs,
            time_zone,
        } = parts;
        if let Some(time_zone) = time_zone {
            self.time_zone_set = Some((self.items.len(), time_zone));
        }
        let (text, ended) = match outcome {
            None => {
                self.result(Some(item), call, reason::STOPPED, Ended::Halted)
                    .await?;
                self.effects(effects).await?;
                return self.stop().await.map(Some);
            }
            Some(Ok(text)) if tool.ends_turn() => (text, Ended::EndsTurn),
            Some(Ok(text)) => (text, Ended::Ran),
            Some(Err(ToolError::Failed(text))) => (text, Ended::Failed),
            Some(Err(ToolError::Computer(ComputerError::Unavailable))) => {
                self.result(
                    Some(item),
                    call,
                    reason::UNAVAILABLE,
                    Ended::Halted,
                )
                .await?;
                self.effects(effects).await?;
                self.close(reason::UNAVAILABLE).await?;
                return Err(ComputerError::Unavailable.into());
            }
            Some(Err(ToolError::Computer(e))) => (e.to_string(), Ended::Failed),
        };
        let blobs = match ended {
            Ended::Ran | Ended::EndsTurn => blobs,
            Ended::Failed | Ended::Halted | Ended::Interrupted => Vec::new(),
        };
        self.result_with(Some(item), call, &text, blobs, ended)
            .await?;
        self.effects(effects).await?;
        Ok(None)
    }

    /// The user's time zone for a call now: as an earlier call set it,
    /// unless the user wrote since, else as their latest message gives it.
    fn time_zone(&self) -> Option<String> {
        if let Some((len, time_zone)) = &self.time_zone_set
            && !history::wrote_since(&self.items, *len)
        {
            return time_zone.clone();
        }
        history::time_zone(&self.items)
    }

    /// Stores `effects`, a call's, after its result, in order.
    async fn effects(
        &mut self,
        effects: Vec<(String, Value)>,
    ) -> Result<(), HarnessError> {
        for (what, detail) in effects {
            let item = self.out.begin();
            self.finish(item, Payload::Effect { what, detail }, None)
                .await?;
        }
        Ok(())
    }

    /// Stores `call`, the response's `index`th, and a result of `why`,
    /// without running it.
    async fn skip(
        &mut self,
        index: usize,
        call: &Call,
        why: &str,
        ended: Ended,
    ) -> Result<Option<TurnEnd>, HarnessError> {
        self.finish_call(index, call, None, None, Bound::default())
            .await?;
        self.result(None, call, why, ended).await?;
        Ok(None)
    }

    /// A model call: compacts the path if it is due, then streams the
    /// response and stores it. If the model refuses the request as too long,
    /// compacts the path and asks once more. Fails instead once the model has
    /// responded as many times as the turn takes, or as many of its calls
    /// were interrupted. Fails too, once the response is stored, if it is the
    /// turn's first response and has neither text nor calls.
    async fn step(&mut self) -> Result<Option<TurnEnd>, HarnessError> {
        let most = match self.unattended {
            false => AgentHarness::MAX_RESPONSES,
            true => AgentHarness::MAX_UNATTENDED_RESPONSES,
        };
        let responses = history::responses(&self.items);
        if responses >= most {
            return Err(HarnessError::Steps(responses));
        }
        if history::interrupted(&self.items) >= AgentHarness::MAX_INTERRUPTED {
            return Err(HarnessError::Restarts);
        }
        if let Some(end) = self.compact_if_due().await? {
            return Ok(Some(end));
        }
        let mut compacted = false;
        let mut stream = loop {
            let Some(shown) = self.show().await else {
                return Ok(Some(TurnEnd::Stopped));
            };
            let request = helpers::request(
                &self.items,
                &self.prompt,
                &self.sections,
                &self.model,
                self.effort.as_ref(),
                self.chat.map(|chat| chat.to_string()),
                self.config,
                &shown,
            );
            if let Some(end) = self.asking(Ask::Response).await? {
                return Ok(Some(end));
            }
            let stream = self.harness.provider.stream(request);
            let Some(stream) = self.ctl.until_stopped(stream).await else {
                return Ok(Some(TurnEnd::Stopped));
            };
            match stream {
                Ok(stream) => break stream,
                Err(ProviderError::TooLong(_))
                    if !compacted
                        && !history::since_summary(&self.items).is_empty() =>
                {
                    compacted = true;
                    if let Some(end) = self.compact(&shown).await? {
                        return Ok(Some(end));
                    }
                }
                Err(e) => return Err(helpers::provider(e)),
            }
        };
        let item = self.out.begin();

        let (mut text, mut reasoning) = (String::new(), String::new());
        // The items begun for the response's calls, by index.
        let mut call_items = Vec::new();
        let response = loop {
            let event = match self.ctl.until_stopped(stream.next()).await {
                Some(Some(Ok(event))) => event,
                // The stream failed, or ended before the whole response.
                Some(failed) => {
                    self.keep_said(item, text, reasoning).await?;
                    let error = failed.and_then(Result::err);
                    let error = error.unwrap_or(ProviderError::EndedEarly);
                    return Err(helpers::provider(error));
                }
                None => {
                    self.keep_said(item, text, reasoning).await?;
                    return Ok(Some(TurnEnd::Stopped));
                }
            };
            match event {
                Event::Text(delta) => {
                    self.out.delta(item, DeltaField::Text, &delta);
                    text.push_str(&delta);
                }
                Event::Reasoning(delta) => {
                    self.out.delta(item, DeltaField::Reasoning, &delta);
                    reasoning.push_str(&delta);
                }
                Event::ToolCall {
                    index,
                    name,
                    arguments,
                    ..
                } => {
                    if index == call_items.len()
                        && index < AgentHarness::MAX_CALLS
                    {
                        call_items.push(self.out.begin());
                    }
                    if let Some(&call_item) = call_items.get(index) {
                        if let Some(name) = name {
                            let field = DeltaField::ToolName;
                            self.out.delta(call_item, field, &name);
                        }
                        let field = DeltaField::ToolInput;
                        self.out.delta(call_item, field, &arguments);
                    }
                }
                Event::Done(response) => break response,
            }
        };

        self.call_items = call_items.into_iter().map(Some).collect();
        let calls = response.calls.iter().map(Call::from).collect::<Vec<_>>();
        let cut = response.stop == Stop::Length;
        let unanswered =
            responses == 0 && calls.is_empty() && response.text.is_empty();
        let entry = self.entry(calls, cut);
        let payload = Payload::Assistant {
            text: response.text,
            reasoning: response.reasoning,
            model: response.model,
            usage: response.usage,
        };
        self.finish(item, payload, Some(entry)).await?;
        if unanswered {
            return Err(HarnessError::Unanswered { cut });
        }
        Ok(None)
    }

    /// Stores what a response that stopped or failed said before it did, if
    /// anything.
    async fn keep_said(
        &mut self,
        item: NodeId,
        text: String,
        reasoning: String,
    ) -> Result<(), HarnessError> {
        if text.is_empty() && reasoning.is_empty() {
            return Ok(());
        }
        let payload = Payload::Assistant {
            text,
            reasoning: (!reasoning.is_empty()).then_some(reasoning),
            model: self.model.clone(),
            usage: None,
        };
        let entry = self.entry(Vec::new(), false);
        self.finish(item, payload, Some(entry)).await
    }

    /// Stores a summary of the path, if its context has reached
    /// `compact_at` tokens since the last one.
    async fn compact_if_due(
        &mut self,
    ) -> Result<Option<TurnEnd>, HarnessError> {
        let Some(compact_at) = self.config.compact_at else {
            return Ok(None);
        };
        if history::since_summary(&self.items).is_empty() {
            return Ok(None);
        }
        let Some(shown) = self.show().await else {
            return Ok(Some(TurnEnd::Stopped));
        };
        let tokens = history::context_tokens(&self.items, &self.prompt, &shown);
        if tokens < compact_at {
            return Ok(None);
        }
        self.compact(&shown).await
    }

    /// Stores a summary of the path since the last one, whose writer is shown
    /// the images `shown` shows. The model goes on to answer the user's latest
    /// message, which the summary stands for, so the summary ends with that
    /// message as the user wrote it, and its images stay shown.
    async fn compact(
        &mut self,
        shown: &Shown,
    ) -> Result<Option<TurnEnd>, HarnessError> {
        if let Some(end) = self.asking(Ask::Summary).await? {
            return Ok(Some(end));
        }
        let summary = self.harness.summarize(
            &self.items,
            &self.model,
            self.config.max_tokens,
            shown,
        );
        let Some(response) = self.ctl.until_stopped(summary).await else {
            return Ok(Some(TurnEnd::Stopped));
        };
        let response = response?;
        let used = response.usage.map(|usage| (response.model.clone(), usage));
        let stored = match compact::summary(response) {
            Ok(text) => self.store_summary(text).await,
            Err(refused) => Err(refused),
        };
        if let Some((model, usage)) = used {
            self.out.used(&model, usage).await;
        }
        stored.map(|()| None)
    }

    /// Stores `text`, a summary of the path, ended with the user's latest
    /// message.
    async fn store_summary(
        &mut self,
        mut text: String,
    ) -> Result<(), HarnessError> {
        let latest = history::latest_message(&self.items);
        if let Some((_, latest)) = &latest {
            text.push_str(&format!(
                "\n\nThe user's latest message, verbatim:\n\n{latest}"
            ));
        }
        let entry = latest.map(|(node, _)| Entry {
            quoted: Some(node),
            ..Entry::default()
        });
        let item = self.out.begin();
        self.finish(item, Payload::Summary { text }, entry).await
    }

    /// How the next request shows the images of the path's messages, unless
    /// a stop comes first.
    async fn show(&mut self) -> Option<Shown> {
        if let Some(inline) = &self.inline {
            return Some(inline.clone());
        }
        let sees = self.config.sees_images;
        let show = self.harness.images.show(
            self.computer,
            &self.items,
            sees,
            &mut self.seen,
        );
        self.ctl.until_stopped(show).await
    }

    /// Waits until the sink lets the turn ask the model for `ask`, unless
    /// the turn is stopped first.
    async fn asking(
        &mut self,
        ask: Ask,
    ) -> Result<Option<TurnEnd>, HarnessError> {
        match self.ctl.until_stopped(self.out.asking(ask)).await {
            Some(asked) => asked.map(|()| None).map_err(HarnessError::from),
            None => Ok(Some(TurnEnd::Stopped)),
        }
    }

    /// An assistant node's entry, with the prompt if nothing on the path
    /// has it yet.
    fn entry(&mut self, calls: Vec<Call>, cut: bool) -> Entry {
        let pin = std::mem::take(&mut self.pin_prompt);
        Entry {
            calls,
            cut,
            prompt: pin.then(|| self.prompt.clone()),
            ..Entry::default()
        }
    }

    /// Stores `item` as the path's next node, cut to fit in a record.
    async fn finish(
        &mut self,
        item: NodeId,
        payload: Payload,
        entry: Option<Entry>,
    ) -> Result<(), HarnessError> {
        let (payload, entry) = fit::fit(item, payload, entry)?;
        let json = entry
            .as_ref()
            .map(|entry| serde_json::to_string(entry).expect("Serializes"));
        let at = self.out.finish(item, payload.clone(), json).await?;
        self.items.push(Item {
            id: item,
            at,
            payload,
            entry,
            run_of: None,
        });
        Ok(())
    }

    /// Stores the node of `call`, the response's `index`th, under the item
    /// its arguments streamed on, with what its tool said of it when it was
    /// planned, `bound`: what its approval binds, and its preview, capped
    /// ([`text::preview`]).
    async fn finish_call(
        &mut self,
        index: usize,
        call: &Call,
        gate: Option<Gate>,
        reason: Option<GateReason>,
        bound: Bound,
    ) -> Result<NodeId, HarnessError> {
        let item = self.call_items.get_mut(index).and_then(Option::take);
        let item = item.unwrap_or_else(|| self.out.begin());
        let Bound { value, preview } = bound;
        let payload = Payload::ToolCall {
            call: call.id.clone(),
            name: call.name.clone(),
            input: call.arguments.text(),
            gate,
            reason,
            preview: preview
                .map(|preview| text::preview(&preview).join("\n"))
                .filter(|preview| !preview.is_empty()),
        };
        let entry = (!value.is_null()).then(|| Entry {
            bound: value,
            ..Entry::default()
        });
        self.finish(item, payload, entry).await?;
        Ok(item)
    }

    /// Stores `call`'s result, `text`, under `item` if its output streamed
    /// on one.
    async fn result(
        &mut self,
        item: Option<NodeId>,
        call: &Call,
        text: &str,
        ended: Ended,
    ) -> Result<(), HarnessError> {
        self.result_with(item, call, text, Vec::new(), ended).await
    }

    /// Stores `call`'s result as [`Self::result`] does, with `blobs` after
    /// its text.
    async fn result_with(
        &mut self,
        item: Option<NodeId>,
        call: &Call,
        text: &str,
        blobs: Vec<BlobRef>,
        ended: Ended,
    ) -> Result<(), HarnessError> {
        let item = item.unwrap_or_else(|| self.out.begin());
        let text = Part::Text {
            text: fit::safe(text.to_owned()),
        };
        let blobs = blobs.into_iter().map(|blob| Part::Blob { blob });
        let payload = Payload::ToolResult {
            call: call.id.clone(),
            output: [text].into_iter().chain(blobs).collect(),
            is_error: matches!(
                ended,
                Ended::Failed | Ended::Halted | Ended::Interrupted
            ),
        };
        let entry = match ended {
            Ended::Halted => Some(Entry::halt()),
            Ended::Interrupted => Some(Entry::interrupted()),
            Ended::EndsTurn => Some(Entry::end_turn()),
            Ended::Ran | Ended::Failed => self.report(ended),
        };
        self.finish(item, payload, entry).await
    }

    /// The reminder on this result, if either count has been reached.
    fn report(&self, ended: Ended) -> Option<Entry> {
        if self.unattended {
            return None;
        }
        let pages = |name: &str, input: &Value| {
            let tool = self.harness.tool(name);
            tool.map_or(0, |tool| tool.pages_read(input))
        };
        if ended == Ended::Ran
            && history::unreported_pages(&self.items, pages)
                >= AgentHarness::PAGES_PER_REPORT
        {
            return Some(Entry {
                page_report: true,
                ..Entry::default()
            });
        }
        let calls = history::unreported_calls(&self.items);
        (calls >= AgentHarness::CALLS_PER_REPORT).then(Entry::report)
    }
}

/// What a call's result says when it didn't run to its end, or at all.
mod reason {
    pub(super) const INTERRUPTED: &str = "Interrupted: it may have run in \
        part, and isn't run again. lexe.bot restarted while it ran, and the \
        same call with the same input may make lexe.bot restart again.";
    pub(super) const DENIED: &str = "Denied by the user.";
    pub(super) const NEVER_APPROVED: &str = "Not run: it was never approved.";
    pub(super) const STOPPED: &str = "Stopped by the user before it finished.";
    pub(super) const TURN_STOPPED: &str = "Not run: the user stopped the turn.";
    pub(super) const UNAVAILABLE: &str =
        "Not run: the computer is unavailable.";
    pub(super) const UNKNOWN_GATE: &str =
        "Not run: it waits for an approval this version can't take.";
    pub(super) const NOT_APPROVED: &str =
        "Not run: the user sent a message instead of approving it.";
    pub(super) const MESSAGE: &str =
        "Not run: the user sent a message before it ran.";
    pub(super) const ENDS_TURN: &str = "Not run: a call before it in this \
        response ends the turn. Ask one question at a time.";
}

mod helpers {
    use super::*;

    /// The request for the model's next message after `items`, as `config`
    /// has it, at `effort`, with the images `shown` shows, on `prompt` with
    /// `sections` after it.
    pub(super) fn request(
        items: &[Item],
        prompt: &Prompt,
        sections: &[(String, String)],
        model: &ModelId,
        effort: Option<&Effort>,
        cache_key: Option<String>,
        config: ModelConfig,
        shown: &Shown,
    ) -> Request {
        let mut system = prompt.system.clone();
        for (old, rule) in AgentHarness::OLD_RULES {
            system = system.replace(old, rule);
        }
        for (name, content) in sections {
            add_section(&mut system, name, content);
        }
        let effort =
            effort.map(|effort| ("reasoning_effort".to_owned(), json!(effort)));
        Request {
            model: model.clone(),
            messages: history::messages(
                items,
                system,
                shown,
                config.compact_at,
            ),
            tools: prompt.tools.clone(),
            max_tokens: Some(config.max_tokens),
            cache_key,
            cache_secret: None,
            params: effort.into_iter().collect(),
        }
    }

    /// Adds `content` to the end of `system`, under `name`.
    pub(super) fn add_section(system: &mut String, name: &str, content: &str) {
        system.push_str(&format!("\n\n<{name}>\n{content}\n</{name}>"));
    }

    /// The chat `path` is of, by its root, which the chat's forks share.
    /// The provider caches the chat's prefix under it.
    pub(super) fn chat(path: &[Node]) -> Option<NodeId> {
        path.first().map(|node| node.id)
    }

    pub(super) fn provider(e: ProviderError) -> HarnessError {
        match e {
            ProviderError::NoCredit => HarnessError::NoCredit,
            e => HarnessError::Provider(e.to_string()),
        }
    }
}
