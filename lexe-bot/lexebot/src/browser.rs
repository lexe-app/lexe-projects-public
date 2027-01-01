//! The agent's browser tools, on a cloud home's computer, in Brave or
//! another Chromium on its desktop: `browser_open` goes to a page,
//! `browser_read` reads it as text ([`page`]), the tools of [`act`] act on
//! it as a person's hand would, `browser_tabs` lists the tabs, of which
//! each chat uses its own, and `browser_hand_over` hands the page to the
//! user for a step only they can take, ending the turn. The driver
//! ([`driver`]) drives the browser over its DevTools protocol.
//! An act asks for approval as `shell` does; opening, reading, going back
//! and the tabs don't. What a page says reaches the model only framed
//! ([`untrusted`]). A person of the account may watch a chat's tab and
//! take its mouse and keys ([`view`]), as [`frame`], [`control`] and
//! [`input`] answer their device. A deleted chat's tab closes for good
//! ([`forget_deleted`]), and the browser stays open while a press that
//! pays waits for its answer ([`keep_for_cards`]). An incognito chat's runs
//! each have a browser of their own ([`private`]).
//!
//! [`driver`]: lexe_cloud_browser::driver
//! [`page`]: lexe_cloud_browser::page

use std::{
    collections::{HashMap, HashSet},
    env,
    panic::AssertUnwindSafe,
    sync::Arc,
    time::Duration,
};

use async_trait::async_trait;
use futures_util::{
    FutureExt,
    future::{self, BoxFuture},
};
use lexe_bot_agent::{
    computer::Computer,
    incognito,
    tools::{Tool, ToolContext, ToolError, args, truncate},
};
use lexe_bot_core::{
    browser::{HandOver, WAITING},
    ids::{ChatId, HomeId, NodeId},
    log::{Gate, GateReason, Mode, Payload, model::Model},
    session::{
        BrowserControlOutcome, BrowserFrameOutcome, BrowserInput, ToClient,
    },
};
use lexe_byte_array::ByteArray;
use lexe_cloud_browser::{
    driver::{
        Config, Downloads, Driver, DriverError, Forgotten, Happened, InUse,
        Listed, Loaded, Named, Outcome, Saved, Session, Shown,
    },
    machine::Machine,
    page::View,
};
use reqwest::Url;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::Instant;

use self::{
    act::BrowserAct, computer::AsMachine, desktop::DesktopControl,
    private::PrivateBrowser, view::Controls,
};
use crate::{
    backend::Backoff,
    files,
    home::Home,
    hub::ClientId,
    time, untrusted,
    user_secrets::{Reach, SecretSource},
    web,
};

mod act;
pub(crate) mod computer;
mod desktop;
pub(crate) mod private;
#[cfg(test)]
mod test;
mod view;

/// The browser of a cloud home's computer, which the agent's tools drive and
/// a person of the account may watch and take.
pub struct Browser {
    driver: Arc<Driver>,
    controls: Controls,
    desktop: DesktopControl,
}

/// The browser a tool drives.
#[derive(Clone)]
enum Driven {
    Home(Arc<Driver>),
    Private(Arc<PrivateBrowser>),
}

/// A chat's tab, as a device watches it.
struct Watched {
    driver: Arc<Driver>,
    controls: Controls,
    computer: Arc<dyn Machine>,
    /// The chat's; `None` for a chat that has no tab.
    session: Option<Session>,
    /// Whether it is an incognito chat's.
    private: bool,
}

impl Browser {
    /// Each names another browser's command, or display, than a cloud
    /// home's, as for a test.
    pub const COMMAND_VAR: &str = "LEXEBOT_BROWSER";
    pub const DISPLAY_VAR: &str = "LEXEBOT_BROWSER_DISPLAY";

    /// A cloud home's, unless the environment names another.
    pub fn from_env() -> Self {
        let (command, display) = helpers::from_env();
        Self::new(Driver::new(helpers::config(command, display)))
    }

    /// The browser `driver` drives.
    fn new(driver: Driver) -> Self {
        Self {
            driver: Arc::new(driver),
            controls: Controls::default(),
            desktop: DesktopControl::default(),
        }
    }

    /// The browser tools, which share it, and type the user's `secrets`
    /// into pages of their sites, which are where `reach` says.
    pub fn tools(
        &self,
        secrets: Arc<dyn SecretSource>,
        reach: Reach,
    ) -> Vec<Arc<dyn Tool>> {
        let driven = Driven::Home(self.driver.clone());
        helpers::tools(&driven, &secrets, &reach)
    }

    /// Whether a panic poisoned the state its views share.
    pub fn is_poisoned(&self) -> bool {
        self.driver.is_poisoned()
            || self.controls.is_poisoned()
            || self.desktop.is_poisoned()
    }
}

impl Driven {
    fn driver(&self) -> &Driver {
        match self {
            Self::Home(driver) => driver,
            Self::Private(browser) => browser.driver(),
        }
    }

    /// `computer`, as the driver reaches it.
    async fn machine<'c>(
        &self,
        computer: &'c dyn Computer,
    ) -> Result<AsMachine<&'c dyn Computer>, ToolError> {
        let scratch = match self {
            Self::Home(_) => None,
            Self::Private(browser) => Some(browser.scratch(computer).await?),
        };
        Ok(AsMachine { computer, scratch })
    }

    /// The `path` of a file of the home directory, as the driver takes it.
    fn resolve(&self, path: String) -> String {
        match self {
            Self::Home(_) => path,
            Self::Private(browser) => browser.resolve(path),
        }
    }
}

impl Watched {
    /// `chat`'s tab as `client` may watch it: an incognito chat's is for
    /// the device that runs it alone. `None` on a home without a browser.
    fn of(home: &Home, client: ClientId, chat: ChatId) -> Option<Self> {
        let incognito = home.incognito.as_ref();
        if let Some(private) = incognito.and_then(|i| i.browser(client, &chat))
        {
            return Some(private.watched(home.computer.clone()));
        }
        let Browser {
            driver, controls, ..
        } = home.browser.as_ref()?;
        Some(Self {
            driver: driver.clone(),
            controls: controls.clone(),
            computer: Arc::new(AsMachine::new(home.computer.clone())),
            session: helpers::root(home, chat),
            private: false,
        })
    }
}

/// Answers `client`'s `browser_frame` `request`: a picture of `chat`'s tab,
/// newer than `after`, at most `max_width` wide.
pub fn frame(
    home: &Arc<Home>,
    client: ClientId,
    request: u64,
    chat: ChatId,
    after: Option<u64>,
    max_width: u32,
) {
    let answer = move |outcome| ToClient::BrowserFrame { request, outcome };
    let Some(watched) = Watched::of(home, client, chat) else {
        let why = helpers::NO_BROWSER.to_owned();
        home.hub
            .send_to(client, answer(BrowserFrameOutcome::Closed { why }));
        return;
    };
    let Watched {
        driver,
        controls,
        computer,
        session,
        private,
    } = watched;
    let home = home.clone();
    let framing = async move {
        let frame = controls
            .frame(&driver, computer, client, session, after, max_width);
        let frame = AssertUnwindSafe(frame).catch_unwind();
        let outcome = tokio::select! {
            framed = frame => framed.unwrap_or_else(|_| {
                home.end_if_poisoned();
                let why = files::PANICKED.to_owned();
                BrowserFrameOutcome::Closed { why }
            }),
            () = home.stopped() => return,
        };
        home.hub.send_to(client, answer(outcome));
    };
    // Off the task that reads the session, as the answer may wait.
    match private {
        true => tokio::spawn(incognito::scope(framing)),
        false => tokio::spawn(framing),
    };
}

/// Answers `client`'s `browser_control` `request`, which takes control of
/// `chat`'s tab or gives it back.
pub fn control(
    home: &Home,
    client: ClientId,
    request: u64,
    chat: ChatId,
    take: bool,
) {
    let outcome = match Watched::of(home, client, chat) {
        Some(Watched {
            driver,
            controls,
            session,
            ..
        }) => controls.control(&driver, client, session, take),
        None => BrowserControlOutcome::Refused {
            why: helpers::NO_BROWSER.to_owned(),
        },
    };
    home.hub
        .send_to(client, ToClient::BrowserControl { request, outcome });
}

/// Takes `client`'s input to `chat`'s tab.
pub fn input(
    home: &Home,
    client: ClientId,
    chat: ChatId,
    events: Vec<BrowserInput>,
) {
    if let Some(Watched {
        controls,
        session: Some(session),
        ..
    }) = Watched::of(home, client, chat)
    {
        controls.input(client, session, events);
    }
}

/// Has `client` take control of the desktop, or give it back, as `take`
/// says.
pub fn desktop_control(home: &Home, client: ClientId, take: bool) {
    if let Some(Browser {
        driver, desktop, ..
    }) = &home.browser
    {
        desktop.take(driver, client, take);
    }
}

/// Forgets `client`, which has gone: its asks for pictures, and its
/// controls.
pub fn client_gone(home: &Home, client: ClientId) {
    if let Some(browser) = &home.browser {
        browser.controls.client_gone(&browser.driver, client);
        browser.desktop.take(&browser.driver, client, false);
    }
}

/// Has the driver forget the tab of each of the home's deleted chats, which
/// closes it for good ([`Driver::forget`]): first those deleted before the
/// home started, then each as its delete comes. Each session is forgotten
/// once a run, unless a chat not deleted shares it, as a fork shares its
/// chat's. A forget that fails is called again after a wait, and at the
/// log's next change.
pub async fn forget_deleted(home: Arc<Home>) {
    let Some(browser) = &home.browser else {
        return;
    };
    if home.log.checked().await.is_err() {
        return;
    }
    let computer = AsMachine::new(home.computer.clone());
    let forget =
        |session| browser.driver.forget(&computer, Some(session)).boxed();
    let mut changes = home.log.subscribe();
    let mut backoff = Backoff::new();
    let mut forgetting = Forgetting::default();
    loop {
        home.log.read(|model| forgetting.read(model, home.id()));
        // A computer that isn't ready would read as one without the file of
        // tabs, where no session has a tab.
        let failed = !forgetting.owed.is_empty()
            && (home.computer.ready().await.is_err()
                || !forgetting.forget(forget).await);
        if failed {
            tracing::warn!("Failed to forget a deleted chat's tab");
        }
        tokio::select! {
            Ok(()) = changes.changed() => (),
            () = backoff.wait(), if failed => (),
            _ = home.log.ended() => return,
        }
        changes.mark_unchanged();
    }
}

/// The sessions of the chats deleted, which [`forget_deleted`] has the
/// driver forget.
#[derive(Default)]
struct Forgetting {
    /// The deleted chats seen.
    seen: HashSet<ChatId>,
    /// Their sessions still to forget.
    owed: HashSet<Session>,
    /// Those forgotten this run.
    forgotten: HashSet<Session>,
}

impl Forgetting {
    /// Owes the session of each chat of `home` that `model` deleted since
    /// the last read, but one that a chat of `home` not deleted shares, or
    /// one forgotten already. Another home's chats never use its browser.
    fn read(&mut self, model: &Model, home: HomeId) {
        let heads = model
            .deleted_chats()
            .filter(|chat| chat.home == home && !self.seen.contains(&chat.id))
            .map(|chat| (chat.id, chat.head))
            .collect::<Vec<_>>();
        if heads.is_empty() {
            return;
        }
        let live = model
            .chats()
            .filter(|chat| chat.home == home)
            .filter_map(|chat| helpers::root_node(model, chat.head))
            .collect::<HashSet<_>>();
        self.seen.extend(heads.iter().map(|(chat, _)| *chat));
        let owed = heads
            .into_iter()
            .filter_map(|(_, head)| helpers::root_node(model, head))
            .filter(|root| !live.contains(root))
            .filter_map(|root| Session::new(root.as_slice()).ok())
            .filter(|session| !self.forgotten.contains(session));
        self.owed.extend(owed);
    }

    /// Has `forget` forget each session owed, and answers whether each did.
    /// The calls start together, so one that fails holds up no other, and
    /// all queue for the driver ahead of any call that comes after.
    async fn forget<'f>(
        &mut self,
        forget: impl Fn(Session) -> BoxFuture<'f, Result<Forgotten, DriverError>>,
    ) -> bool {
        let forgets = self.owed.iter().map(|&session| {
            forget(session).map(move |forgot| (session, forgot))
        });
        let mut settled = true;
        for (session, forgot) in future::join_all(forgets).await {
            match forgot {
                Ok(_) => {
                    self.owed.remove(&session);
                    self.forgotten.insert(session);
                }
                Err(error) => {
                    tracing::debug!(
                        "Failed to forget a deleted chat's tab: {error}"
                    );
                    settled = false;
                }
            }
        }
        settled
    }
}

/// Keeps the browser open, and the home in use, while a press that pays
/// waits for its answer ([`act`]): until the answer, or until the call is
/// [`BrowserAct::MAX_AGE`] old, past which its approval is refused. The
/// driver closes a browser no call has used for [`helpers::IDLE`], so as
/// a call's age comes within that of its end, its session uses the browser
/// once, as a call does ([`Driver::has_tab`]). It writes nothing to the
/// log, so no turn starts.
pub async fn keep_for_cards(home: Arc<Home>) {
    let Some(browser) = &home.browser else {
        return;
    };
    if home.log.checked().await.is_err() {
        return;
    }
    let computer = AsMachine::new(home.computer.clone());
    let mut changes = home.log.subscribe();
    let mut keeping = Keeping::default();
    let mut held = None;
    loop {
        let cards = home.log.read(|model| Keeping::cards(model, home.id()));
        let now = Instant::now();
        keeping.read(cards, now, time::now_ms());
        let due = keeping.due(now);
        let next = keeping.next(now);
        held = match next {
            Some(_) => held.or_else(|| Some(home.in_use.card())),
            None => None,
        };
        for session in due {
            let say = &mut |_: &str| ();
            let used = browser.driver.has_tab(&computer, Some(session), say);
            if let Err(error) = used.await {
                tracing::warn!("Failed to keep the browser open: {error}");
            }
        }
        tokio::select! {
            Ok(()) = changes.changed() => (),
            () = tokio::time::sleep_until(next.unwrap_or(now)),
                if next.is_some() => (),
            _ = home.log.ended() => return,
        }
        changes.mark_unchanged();
    }
}

/// The presses that pay waiting for their answers, each by its call's node,
/// which [`keep_for_cards`] keeps the browser open for.
#[derive(Default)]
struct Keeping(HashMap<NodeId, Waiting>);

/// A press that pays waiting for its answer.
struct Waiting {
    /// Its chat's session.
    session: Session,
    /// When it is [`BrowserAct::MAX_AGE`] old.
    until: Instant,
    /// When its session is to use the browser, [`helpers::IDLE`] before
    /// `until`, until it has.
    use_at: Option<Instant>,
}

impl Keeping {
    /// The presses that pay waiting for their answers in the chats of
    /// `home`: each call's node, its chat's session, and when it was asked,
    /// in unix milliseconds.
    fn cards(model: &Model, home: HomeId) -> Vec<(NodeId, Session, u64)> {
        let chats = model.chats().filter(|chat| chat.home == home);
        let cards = chats.filter_map(|chat| {
            let call = model.awaited(&chat.id)?;
            let Payload::ToolCall {
                reason: Some(GateReason::Pays),
                ..
            } = call.payload
            else {
                return None;
            };
            let root = helpers::root_node(model, chat.head)?;
            let session = Session::new(root.as_slice()).ok()?;
            Some((call.id, session, call.at))
        });
        cards.collect()
    }

    /// Keeps `cards`, read at `now`, which is `now_ms` by the wall clock,
    /// and forgets the others, which are answered.
    fn read(
        &mut self,
        cards: Vec<(NodeId, Session, u64)>,
        now: Instant,
        now_ms: u64,
    ) {
        // The asking used the browser, so one use at a card's end less the
        // idle keeps it open from the asking to the end.
        const {
            assert!(2 * helpers::IDLE.as_secs() > BrowserAct::MAX_AGE.as_secs())
        };
        let waiting = cards.iter().map(|(call, ..)| *call);
        let waiting = waiting.collect::<HashSet<_>>();
        self.0.retain(|call, _| waiting.contains(call));
        for (call, session, asked) in cards {
            self.0.entry(call).or_insert_with(|| {
                let age = Duration::from_millis(now_ms.saturating_sub(asked));
                let left = BrowserAct::MAX_AGE.saturating_sub(age);
                Waiting {
                    session,
                    until: now + left,
                    use_at: Some(now + left.saturating_sub(helpers::IDLE)),
                }
            });
        }
    }

    /// The sessions whose use of the browser is due at `now`, each once.
    fn due(&mut self, now: Instant) -> Vec<Session> {
        let waiting = self.0.values_mut().filter(|card| now < card.until);
        let due = waiting.filter_map(|card| {
            let used = card.use_at.take_if(|at| *at <= now);
            used.map(|_| card.session)
        });
        due.collect()
    }

    /// When a use of the browser is next due, or a press next ends, after
    /// `now`; `None` once none waits.
    fn next(&self, now: Instant) -> Option<Instant> {
        let waiting = self.0.values().filter(|card| now < card.until);
        let times = waiting.flat_map(|card| [card.use_at, Some(card.until)]);
        times.flatten().min()
    }
}

/// How the model uses the tools, which each gives, so that the prompt holds
/// it once.
const GUIDELINES: &[&str] = &[
    untrusted::GUIDELINE,
    READING,
    "Hand a page to the user with browser_hand_over only for the one step \
     you are stuck on, and name that step alone: a sign-in that none of \
     their secrets is for, a prompt for a code, a puzzle that tests whether \
     you are human, or a card's details to type. Before you hand over, say \
     in a message what you have done so far: what you put in a cart, which \
     page is open, and any test you pressed. Never offer a sign-in, or to \
     work a test that asks whether you are human, as one of a question's \
     answers, and never ask whether to go on and for a sign-in in one \
     question: hand over the sign-in first. A plain button or checkbox \
     that asks whether you are human, press once yourself. Never press it a \
     second time and never wait and try again: if the test is still there \
     after one press, hand it over, saying you pressed it once, or use \
     another site. Never ask for a password, a code or a card number in \
     chat, and never guess one. After the user answers \"Done\", read the \
     page and go on with what they asked: don't hand them the steps that \
     follow.",
    BLOCKED,
    NO_CONNECTION,
    WATCHED,
    "On a page, the step that can't be taken back is the click that \
     completes the order, the booking, the payment or the sending, whatever \
     its button is called. Open results without asking. Once the choice is \
     settled, fill the form, put the item in the cart or open checkout without \
     asking. Read the page before a click that may complete. Where you can't \
     tell whether a press charges, say it pays.",
    "Before a press that pays, read the page again, so that what you say it \
     settles is what the page shows now.",
];

const READING: &str = "In the browser, read a page with browser_read before \
    you act on it: the references, as [e3], come from it. An act answers what \
    it changed on the page, so read again only for what it didn't show. For \
    reading alone, read_page and web_search are quicker.";

const BLOCKED: &str = "When a site blocks you, with a test still there after \
    one press, a page that refuses automated reading or Too Many Requests, \
    don't go back to it in this turn. Try at most two other sites for the \
    same thing. Then stop, and say what you found, which site showed each \
    figure, and which sites blocked you, naming only sites you tried.";

const WATCHED: &str = "The user may be watching your browser, and may take \
    its mouse and keys, so a page can change between your calls.";

/// The guideline for a service that no tool connects, such as a mail
/// provider other than those `offer_connection` names: a listed service is
/// offered with `offer_connector`, and the browser reaches any other, whose
/// sign-in is handed over.
pub const NO_CONNECTION: &str = "A service with no connection here, such as \
    another mail provider, a chat app or any site behind a sign-in, is still \
    within your reach. If offer_connector lists it, offer it with \
    offer_connector before your browser. Otherwise, use it in your browser. \
    Don't answer that you can't connect it, and don't ask the user to forward \
    or paste what your browser can reach. Say in a line that it has no \
    connection here and that you'll use your browser instead, open it with \
    browser_open, and where it asks to sign in, hand it over with \
    browser_hand_over. Once the user has signed in, do what they asked there; \
    your browser keeps the sign-in. Sending or posting from a page is the one \
    exception to acting on a request: before you send a mail or a message \
    from a page, or post in the user's name, ask the user, also when their \
    request said to.";

/// Goes to a page in the chat's tab, and answers its top.
struct BrowserOpen(Driven);

/// Reads the page in the chat's tab, as it is now.
struct BrowserRead(Driven);

/// Lists the browser's tabs, or makes one the chat's, or closes one.
struct BrowserTabs(Driven);

/// Hands the page in the chat's tab to the user, for a step only they can
/// take, and ends the turn, as `ask_user` does.
struct BrowserHandOver(Driven);

#[derive(Deserialize)]
struct OpenInput {
    url: String,
}

#[derive(Deserialize)]
struct ReadInput {
    /// A line number, which models may send as a float.
    from: Option<f64>,
    find: Option<String>,
    #[serde(default)]
    view: View,
}

#[derive(Deserialize)]
struct TabsInput {
    /// Tab numbers, which models may send as floats.
    switch: Option<f64>,
    close: Option<f64>,
}

impl BrowserOpen {
    async fn open(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let input =
            args::read::<OpenInput>(self, &input).map_err(ToolError::Failed)?;
        let url = Url::parse(&input.url)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https"))
            .ok_or_else(|| {
                let why = "browser_open opens only http and https addresses";
                ToolError::Failed(why.to_owned())
            })?;

        let chat = helpers::session(cx.chat())?;
        let computer = &self.0.machine(cx.computer().await?).await?;
        cx.output(&format!("Opening {url}\n"));
        let mut say = |text: &str| cx.output(text);
        let outcome =
            self.0.driver().open(computer, chat, &url, &mut say).await;
        let outcome = outcome.map_err(helpers::tool_error)?;
        Ok(helpers::outcome(&outcome)?.to_string())
    }
}

#[async_trait]
impl Tool for BrowserOpen {
    fn name(&self) -> &str {
        "browser_open"
    }

    fn description(&self) -> &str {
        "Open a web page in your browser, by its http or https address, and \
         wait for it to load, running its JavaScript: answers its address \
         after any redirects, its title, and the top of its text as \
         browser_read reads it. Use it for a page that needs JavaScript or a \
         sign-in, or that read_page reads badly; read_page is quicker for a \
         plain page. The browser shows on your computer's desktop, and keeps \
         its sign-ins between calls. Each chat has a tab of its own, which \
         this opens if it has none."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "url": {
                    "type": "string",
                    "format": "uri",
                    "description": "The page's http or https address.",
                },
            },
            "required": ["url"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Open a web page in your browser")
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn runs_programs(&self) -> bool {
        true
    }

    fn pages_read(&self, _: &Value) -> usize {
        1
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.open(input, cx).await
    }
}

impl BrowserRead {
    async fn read(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let input =
            args::read::<ReadInput>(self, &input).map_err(ToolError::Failed)?;
        // Models send numbers as floats; a line number is whole.
        let from = input
            .from
            .filter(|from| *from >= 1.0)
            .map_or(1, |from| from as usize);
        let find = input.find.filter(|find| !find.trim().is_empty());

        let chat = helpers::session(cx.chat())?;
        let computer = &self.0.machine(cx.computer().await?).await?;
        let mut say = |text: &str| cx.output(text);
        let read = self.0.driver().read(computer, chat, &mut say).await;
        let (loaded, happened) = read.map_err(helpers::tool_error)?;
        let mut answer = helpers::answer(&loaded);
        helpers::add_happened(&mut answer, &happened);
        let max = web::MAX_READ_BYTES;
        let added = match find {
            None => {
                let lines = loaded.text.view(input.view);
                helpers::add_lines(&mut answer, &lines, from, max)
            }
            Some(find) => {
                let found = loaded.text.find(input.view, &find);
                let total = loaded.text.view(input.view).len();
                helpers::add_found(&mut answer, &found, total, from, max);
                Ok(())
            }
        };
        added.map_err(ToolError::Failed)?;
        Ok(answer.to_string())
    }
}

#[async_trait]
impl Tool for BrowserRead {
    fn name(&self) -> &str {
        "browser_read"
    }

    fn description(&self) -> &str {
        "Read the page open in your browser, as it is now, as lines of text: \
         a heading is a # line, a link is [name](address), and each thing \
         one can act on, such as a button or a field, is `role \"name\"` \
         with its states and a reference, as [e3]. Output is truncated to \
         2000 lines or 24KB (whichever is hit first); continue with from. \
         find answers only the lines that hold some words, each after its \
         number and its place on the page. view=actions answers only what \
         one can act on, under its headings."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "from": {
                    "type": "integer",
                    "description": "The line to start reading from \
                                    (1-indexed).",
                },
                "find": {
                    "type": "string",
                    "description": "Words to look for, ignoring case: \
                                    answers only the lines that hold them.",
                },
                "view": {
                    "type": "string",
                    "enum": ["full", "actions"],
                    "description": "full, the default, for all of the \
                                    page's text; actions for what one can \
                                    act on, under its headings.",
                },
            },
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Read the page open in your browser")
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn runs_programs(&self) -> bool {
        true
    }

    fn pages_read(&self, _: &Value) -> usize {
        1
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.read(input, cx).await
    }
}

impl BrowserTabs {
    async fn tabs(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let input =
            args::read::<TabsInput>(self, &input).map_err(ToolError::Failed)?;
        let chat = helpers::session(cx.chat())?;
        let computer = &self.0.machine(cx.computer().await?).await?;
        let mut say = |text: &str| cx.output(text);
        // A tab's number is whole.
        let number = |number: f64| number as u32;
        match (input.switch.map(number), input.close.map(number)) {
            (Some(_), Some(_)) => Err(ToolError::Failed(
                "Give switch or close, not both".to_owned(),
            )),
            (Some(switch), None) => {
                let switched =
                    self.0.driver().switch(computer, chat, switch, &mut say);
                let (loaded, happened) =
                    switched.await.map_err(helpers::tool_error)?;
                let mut answer = helpers::top(&loaded)?;
                let now = format!("Tab {switch} is now this chat's tab.");
                answer["switched"] = json!(now);
                helpers::add_happened(&mut answer, &happened);
                Ok(answer.to_string())
            }
            (None, Some(close)) => {
                let tabs =
                    self.0.driver().close(computer, chat, close, &mut say);
                let tabs = tabs.await.map_err(helpers::tool_error)?;
                let mut answer = helpers::tabs(&tabs);
                answer["closed"] = json!(format!("Closed tab {close}."));
                Ok(answer.to_string())
            }
            (None, None) => {
                let tabs = self.0.driver().tabs(computer, chat, &mut say).await;
                let tabs = tabs.map_err(helpers::tool_error)?;
                Ok(helpers::tabs(&tabs).to_string())
            }
        }
    }
}

#[async_trait]
impl Tool for BrowserTabs {
    fn name(&self) -> &str {
        "browser_tabs"
    }

    fn description(&self) -> &str {
        "List your browser's tabs, by number, each with its title and \
         address and whether it is this chat's or another chat's; switch \
         makes a tab this chat's and reads it, and close closes one. Each \
         chat has a tab of its own, which the browser tools act in. The \
         browser keeps 6 tabs at most, closing those unused longest."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "switch": {
                    "type": "integer",
                    "description": "The tab to make this chat's.",
                },
                "close": {
                    "type": "integer",
                    "description": "The tab to close.",
                },
            },
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("List, switch or close your browser's tabs")
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn runs_programs(&self) -> bool {
        true
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.tabs(input, cx).await
    }
}

impl BrowserHandOver {
    /// What a call that handed the page over says.
    const HANDED_OVER: &str = "Handed over. The user's answer comes as their \
                               next message: read the page again before you \
                               go on.";
    /// Why a call fails in a chat without a page.
    const NO_PAGE: &str = "This chat has no page in the browser: open it \
                           with browser_open first, then hand it over.";
}

#[async_trait]
impl Tool for BrowserHandOver {
    fn name(&self) -> &str {
        HandOver::TOOL
    }

    fn description(&self) -> &str {
        "Hand the page in your browser to the user, for one step only they \
         can take: a sign-in, a code, a puzzle that tests whether they are \
         human, or a card's details. Open the page first. They see the task \
         with a button that opens your browser for them, and answer \"Done\" \
         or \"I couldn't\". Your turn ends with this call, and their answer \
         comes as their next message: read the page again, then go on with \
         the task yourself."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "task": {
                    "type": "string",
                    "maxLength": HandOver::MAX_TASK_CHARS,
                    "description": "What the user should do, as plain text \
                                    of at most 80 characters, as \"Sign in \
                                    to example.com\".",
                },
            },
            "required": ["task"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Hand the page to the user for a step only they can take")
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn runs_programs(&self) -> bool {
        true
    }

    fn ends_turn(&self) -> bool {
        true
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        HandOver::from_value(input.clone()).map_err(|why| {
            ToolError::Failed(args::refusal(self, &input, why))
        })?;
        let chat = helpers::session(cx.chat())?;
        let computer = &self.0.machine(cx.computer().await?).await?;
        let mut say = |text: &str| cx.output(text);
        let has_tab = self.0.driver().has_tab(computer, chat, &mut say).await;
        match has_tab.map_err(helpers::tool_error)? {
            true => Ok(Self::HANDED_OVER.to_owned()),
            false => Err(ToolError::Failed(Self::NO_PAGE.to_owned())),
        }
    }
}

mod helpers {
    use super::*;

    /// Why a home has no view of a browser: only a cloud home's computer
    /// has one.
    pub(super) const NO_BROWSER: &str =
        "This computer has no browser for the agent.";
    /// lexe.cloud's `tenant.nix` installs Brave as `brave`, and shows the
    /// desktop on Xvnc's display `:1`.
    pub(super) const COMMAND: &str = "brave";
    pub(super) const DISPLAY: &str = ":1";
    /// The browser's directory in the agent's home directory, which holds
    /// its profile, `browser`, its log, `browser.log`, and which tab each
    /// chat uses, `tabs.json`.
    pub(super) const DIR: &str = ".local/share/lexe-bot";
    /// The most tabs the browser keeps.
    pub(super) const MAX_TABS: usize = 6;
    /// How long the browser stays open once no call uses it.
    pub(super) const IDLE: Duration = Duration::from_secs(10 * 60);

    /// The command and the display the environment names, or else a cloud
    /// home's.
    pub(super) fn from_env() -> (String, String) {
        let var = |name: &str, default: &str| {
            let var = env::var(name).ok().filter(|var| !var.is_empty());
            var.unwrap_or_else(|| default.to_owned())
        };
        let command = var(Browser::COMMAND_VAR, COMMAND);
        (command, var(Browser::DISPLAY_VAR, DISPLAY))
    }

    /// The driver's config on a cloud home, to start `command` on
    /// `display`.
    pub(super) fn config(command: String, display: String) -> Config {
        Config {
            command,
            display,
            dir: DIR.to_owned(),
            tabs_file: format!("{DIR}/tabs.json"),
            max_tabs: MAX_TABS,
            idle: IDLE,
            // Wikipedia's "Bitcoin" comes to 5.6 MB, and its list of
            // Falcon 9 launches to 26 MB.
            max_read: 64 << 20,
            waiting: WAITING.to_owned(),
        }
    }

    /// The driver's session of a call's chat, by the chat's `root`; `None`
    /// for a call outside a chat.
    pub(super) fn session(
        root: Option<NodeId>,
    ) -> Result<Option<Session>, ToolError> {
        let session = root.map(|root| Session::new(root.as_slice()));
        session.transpose().map_err(tool_error)
    }

    /// The browser tools, which share `driven`, and type the user's
    /// `secrets` into pages of their sites, which are where `reach` says.
    pub(super) fn tools(
        driven: &Driven,
        secrets: &Arc<dyn SecretSource>,
        reach: &Reach,
    ) -> Vec<Arc<dyn Tool>> {
        let mut tools = vec![
            Arc::new(BrowserOpen(driven.clone())) as Arc<dyn Tool>,
            Arc::new(BrowserRead(driven.clone())),
            Arc::new(BrowserTabs(driven.clone())),
            Arc::new(BrowserHandOver(driven.clone())),
        ];
        let acts = BrowserAct::all(driven, secrets, reach).into_iter();
        tools.extend(acts.map(|act| Arc::new(act) as Arc<dyn Tool>));
        tools
    }

    /// The driver's session of `chat`, by its root; `None` for a chat that
    /// doesn't exist or is empty.
    pub(super) fn root(home: &Home, chat: ChatId) -> Option<Session> {
        let root = home
            .log
            .read(|model| root_node(model, model.chat(&chat)?.head))?;
        Session::new(root.as_slice()).ok()
    }

    /// The first node of the path to `head`, as [`Model::path`] has it: the
    /// root that a chat's calls are named by, which its forks share.
    pub(super) fn root_node(
        model: &Model,
        head: Option<NodeId>,
    ) -> Option<NodeId> {
        let mut root = None;
        let mut next = head;
        while let Some(entry) = next.and_then(|id| model.node(&id)) {
            root = Some(entry.node.id);
            next = entry.node.parent;
        }
        root
    }

    /// How much of a page's text a call that goes to it answers.
    pub(super) const TOP_BYTES: usize = 16 * 1024;
    /// How much of a page's lines that changed an act answers.
    const CHANGED_BYTES: usize = 4 * 1024;
    const CHANGED_LINES: usize = 60;
    /// What a page that is still loading says.
    const LOADING: &str = "The page was still loading after 15 seconds. \
                           Read it again for more, or open it again with \
                           browser_open.";
    /// What a page without text says.
    const EMPTY: &str = "The page shows no text.";

    /// The driver's failure, as a call's. A refusal's words, the page's,
    /// are framed beside its `why`, in the field `why` names.
    pub(super) fn tool_error(error: DriverError) -> ToolError {
        match error {
            DriverError::Computer(error) =>
                ToolError::Computer(computer::computer_error(error)),
            DriverError::Failed(why) => ToolError::Failed(why),
            DriverError::Refused { why, named, words } => {
                let field = match named {
                    Named::Over => "over_it",
                    Named::Options => "options",
                    Named::Thing => "thing",
                };
                let mut answer = json!({ "error": why });
                answer[field] = untrusted::short(&words);
                ToolError::Failed(answer.to_string())
            }
        }
    }

    /// The gate of an act, which changes the page: an approval, unless the
    /// agent runs without asking, as `shell`'s.
    pub(super) fn changes(mode: Mode) -> Option<Gate> {
        match mode {
            Mode::Auto => None,
            Mode::Ask | Mode::Unknown => Some(Gate::Approval),
        }
    }

    /// `loaded`'s address and title, framed, and whether it is loading.
    pub(super) fn answer(loaded: &Loaded) -> Value {
        let mut answer = json!({
            "url": untrusted::short(&loaded.url),
            "title": untrusted::short(&loaded.title),
        });
        if loaded.loading {
            answer["loading"] = json!(LOADING);
        }
        answer
    }

    /// The answer of a call that goes to a page: the page, then its top.
    pub(super) fn top(loaded: &Loaded) -> Result<Value, ToolError> {
        let mut answer = answer(loaded);
        let lines = loaded.text.view(View::Full);
        add_lines(&mut answer, &lines, 1, TOP_BYTES)
            .map_err(ToolError::Failed)?;
        Ok(answer)
    }

    /// The answer of a call that may change the page: what it acted on,
    /// then the page it went to, or the page's lines that changed, and what
    /// the page did on its own.
    pub(super) fn outcome(outcome: &Outcome) -> Result<Value, ToolError> {
        let mut answer = match &outcome.shown {
            Shown::Page { loaded, new_tab } => {
                let mut answer = top(loaded)?;
                if let Some(number) = new_tab {
                    answer["new_tab"] = json!(format!(
                        "It opened tab {number}, which is now this chat's tab."
                    ));
                }
                answer
            }
            Shown::Changed { changed, fewer } => changed_lines(changed, *fewer),
            Shown::Nothing => json!({}),
        };
        if let Some(did) = &outcome.did {
            answer["did"] = untrusted::short(did);
        }
        add_happened(&mut answer, &outcome.happened);
        Ok(answer)
    }

    /// The answer of the page's lines that `changed`, each after its
    /// number, framed, as many as fit, and how many `fewer` it has; or that
    /// nothing changed.
    fn changed_lines(changed: &[(usize, String)], fewer: usize) -> Value {
        let mut answer = json!({});
        if changed.is_empty() && fewer == 0 {
            answer["unchanged"] = json!("Nothing on the page changed.");
            return answer;
        }
        let lines = changed
            .iter()
            .map(|(number, line)| format!("{number}: {line}"));
        let lines = lines.take(CHANGED_LINES).collect::<Vec<_>>();
        let (text, shown) =
            fit(lines.iter().map(String::as_str), CHANGED_BYTES);
        if shown > 0 {
            answer["changed"] = json!({ "untrusted": text });
        }
        let more = changed.len() - shown;
        if more > 0 {
            answer["more"] = json!(format!(
                "{more} more of its lines changed: browser_read reads them."
            ));
        }
        if fewer > 0 {
            answer["fewer"] =
                json!(format!("The page has {fewer} fewer lines than before."));
        }
        answer
    }

    /// Adds to `answer` the dialogs the page opened, as each was answered,
    /// and its downloads, if it did either: each one's file once done, or
    /// else its name as the site gave it.
    pub(super) fn add_happened(answer: &mut Value, happened: &Happened) {
        let dialogs = &happened.dialogs;
        if !dialogs.kept.is_empty() {
            let kept = dialogs.kept.iter().map(|dialog| {
                let kind = match dialog.kind.as_str() {
                    kind @ ("alert" | "confirm" | "prompt") => kind,
                    "beforeunload" => "leave the page?",
                    _ => "dialog",
                };
                let answered = match (kind, dialog.accepted) {
                    ("alert", _) => "closed",
                    (_, true) => "accepted",
                    (_, false) => "dismissed",
                };
                json!({
                    "kind": kind,
                    "message": untrusted::short(&dialog.message),
                    "answered": answered,
                })
            });
            answer["dialogs"] = Value::Array(kept.collect());
        }
        if dialogs.more > 0 {
            let more = dialogs.more;
            answer["more_dialogs"] =
                json!(format!("{more} more dialogs, answered the same way"));
        }

        let downloads = &happened.downloads;
        if !downloads.kept.is_empty() {
            let minutes = Downloads::LONGEST.as_secs() / 60;
            let gib = Downloads::MAX_BYTES >> 30;
            let kept = downloads.kept.iter().map(|download| {
                let name = untrusted::short(&download.name);
                let file = untrusted::short(&download.path);
                match download.saved {
                    Saved::Done { bytes } => json!({
                        "file": file,
                        "saved": format!("Done: {bytes} bytes"),
                    }),
                    Saved::Coming => json!({
                        "name": name,
                        "file": file,
                        "saved": format!(
                            "Still coming. It goes on after this call, and \
                             is canceled if still coming {minutes} minutes \
                             after it began."
                        ),
                    }),
                    Saved::Canceled =>
                        json!({ "name": name, "saved": "Canceled" }),
                    Saved::TooLarge => json!({
                        "name": name,
                        "saved": format!("Canceled: over {gib} GiB"),
                    }),
                }
            });
            answer["downloads"] = Value::Array(kept.collect());
        }
        if downloads.refused > 0 {
            let (refused, max) = (downloads.refused, Downloads::MAX);
            answer["refused_downloads"] = json!(format!(
                "{refused} more downloads the page began were canceled: a \
                 call lets {max} come at most."
            ));
        }
    }

    /// The answer that lists `tabs`.
    pub(super) fn tabs(tabs: &[Listed]) -> Value {
        let tabs = tabs.iter().map(|tab| {
            let mut listed = json!({
                "number": tab.number,
                "title": untrusted::short(&tab.title),
                "url": untrusted::short(&tab.url),
            });
            match tab.in_use {
                Some(InUse::Here) => listed["in_use"] = json!("this chat's"),
                Some(InUse::Elsewhere) =>
                    listed["in_use"] = json!("another chat's"),
                None => (),
            }
            listed
        });
        json!({ "tabs": tabs.collect::<Vec<_>>() })
    }

    /// Adds to `answer` the lines of `lines` from line `from` on, framed,
    /// as many as fit in `max_bytes`, which they are, and where to read on
    /// from.
    pub(super) fn add_lines(
        answer: &mut Value,
        lines: &[String],
        from: usize,
        max_bytes: usize,
    ) -> Result<(), String> {
        let total = lines.len();
        if total == 0 {
            // A page still loading may not have come yet.
            if answer.get("loading").is_none() {
                answer["empty"] = json!(EMPTY);
            }
            return Ok(());
        }
        if from > total {
            return Err(format!("The page's text has {total} lines"));
        }

        let rest = lines[from - 1..].iter().map(String::as_str);
        let (text, shown) = fit(rest, max_bytes);
        let last = from - 1 + shown;
        answer["text"] = json!({ "untrusted": text });
        answer["lines"] = json!(format!("{from}-{last} of {total}"));
        if last < total {
            let next = last + 1;
            answer["more"] =
                json!(format!("Use browser_read with from={next} to read on."));
        }
        Ok(())
    }

    /// Adds to `answer` the lines of `found`, by number, from line `from`
    /// on, framed, as many as fit in `max_bytes`, how many there are of the
    /// `total`, and where to read on from.
    pub(super) fn add_found(
        answer: &mut Value,
        found: &[(usize, String)],
        total: usize,
        from: usize,
        max_bytes: usize,
    ) {
        let found = found.iter().filter(|(number, _)| *number >= from);
        let found = found.collect::<Vec<_>>();
        let count = found.len();
        answer["found"] = match count {
            0 => json!(format!("None of the page's {total} lines")),
            _ => json!(format!("{count} of the page's {total} lines")),
        };
        if count == 0 {
            return;
        }

        let lines = found.iter().map(|(_, line)| line.as_str());
        let (text, shown) = fit(lines, max_bytes);
        answer["text"] = json!({ "untrusted": text });
        if let Some((next, _)) = found.get(shown) {
            answer["more"] = json!(format!(
                "Use browser_read with from={next} and the same find to read \
                 on."
            ));
        }
    }

    /// The first of `lines`, as many as fit in `max_bytes` once escaped in
    /// JSON and at most [`truncate::MAX_LINES`], joined: their text, and how
    /// many there are. The first always fits, as no line of a page is long
    /// ([`page`](lexe_cloud_browser::page)).
    pub(super) fn fit<'a>(
        lines: impl Iterator<Item = &'a str>,
        max_bytes: usize,
    ) -> (String, usize) {
        let mut text = String::new();
        let (mut bytes, mut shown) = (0, 0);
        for line in lines.take(truncate::MAX_LINES) {
            // Its quotes, a line's end before it, and what it escapes.
            let escaped = serde_json::to_string(line).map_or(0, |s| s.len());
            if shown > 0 && bytes + escaped > max_bytes {
                break;
            }
            if shown > 0 {
                text.push('\n');
            }
            text.push_str(line);
            bytes += escaped;
            shown += 1;
        }
        (text, shown)
    }
}
