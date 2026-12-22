//! A browser for tests, which answers the driver's commands as Chromium
//! does, over the connections a [`MemoryMachine`] hands out, and starts
//! when the driver runs its start script.
//!
//! Its pages are laid out in rows: the thing whose element is `n` shows
//! from `20n` to `20n + 10` down the page, so a click lands on the element
//! of its row, unless another covers it ([`FakeBrowser::cover`]). A tab
//! paints after input and a navigation, which sends its screencasts a
//! frame.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    mem,
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::{SinkExt, StreamExt};
use image::{ImageEncoder, codecs::jpeg::JpegEncoder};
use lexe_tokio::task::LxTask;
use serde_json::{Value, json};
use tokio::{
    io::DuplexStream,
    sync::mpsc::{self, UnboundedReceiver, UnboundedSender},
    time::Instant,
};
use tokio_tungstenite::tungstenite::Message;

use super::machine::{
    Connection, Exec, ExecOutput, ExitStatus, FileRead, Machine, MachineError,
};

/// A fake browser, which a [`MemoryMachine`] runs.
#[derive(Clone, Default)]
pub struct FakeBrowser(Arc<Mutex<Fake>>);

/// A computer held in memory, as the driver's tests use one: files in a
/// map, and commands and connections answered by handlers, each command
/// kept for the test to read. It is always ready.
#[derive(Default)]
pub struct MemoryMachine(Mutex<Memory>);

/// A page a [`FakeBrowser`] shows at an address.
#[derive(Clone)]
pub struct Site {
    pub title: String,
    /// Its accessibility tree's nodes.
    pub nodes: Value,
}

/// What a page does when a thing of it is clicked, or a key pressed.
#[derive(Clone)]
pub enum Reaction {
    /// Its tree becomes `nodes`, as its script changed it.
    Change(Value),
    /// The tab goes to the address, as a link does.
    Go(String),
    /// The tab's address becomes the address in the same document, as the
    /// page's script may make it: the page and its frames stay.
    Push(String),
    /// A tab opens on the address, as a link to a new tab does.
    NewTab(String),
    /// A dialog of the kind opens, saying the message, which holds the page
    /// until it is answered.
    Dialog(String, String),
    /// A download of a file of the name begins, and is done.
    Download(String),
    /// A download of a file of the name begins, of the size it declares,
    /// and the bytes that came so far, and goes on.
    Coming {
        name: String,
        declared: u64,
        arrived: u64,
    },
    /// A file chooser opens, if the driver catches them.
    Chooser,
}

/// How far the page of a tab has come.
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum Arrival {
    /// Not begun, as a tab's the browser restored before its page comes:
    /// its frame has no address, its title is its address, and it shows
    /// nothing.
    NotBegun,
    /// Begun, but not loaded: it shows nothing yet.
    Loading,
    #[default]
    Loaded,
}

#[derive(Default)]
struct Fake {
    /// Its DevTools port, while it runs.
    port: Option<u16>,
    starts: usize,
    closes: usize,
    tabs: Vec<Tab>,
    /// The tabs closed by the last command, which it lists until it has
    /// answered one more, as a browser answers a close before the tab is
    /// gone.
    closed: Vec<String>,
    /// Whether a tab a call closes stays, as a page might keep it, and
    /// whether the close answers `success: false`, keeping it too.
    keeping_closed: bool,
    refusing_closes: bool,
    /// Whether it exits once it answers the close of its last tab, as a
    /// real browser does.
    exiting_with_last_tab: bool,
    /// How long after a tab's close it saves its session without the tab,
    /// if set, and the tabs closed since it last saved, each with when.
    saving: Option<Duration>,
    unsaved: Vec<(Tab, Instant)>,
    /// How long after a start that restored tabs it takes to list its tabs
    /// at their addresses (`list_restored_after`), and when it so started.
    listing_restored: Duration,
    restored_at: Option<Instant>,
    /// How long after it is brought to the front a tab restored behind
    /// another has no process (`load_restored_after`), if set; and those
    /// tabs, by target, each with when it gets one once it is in front.
    loading_restored: Option<Duration>,
    unloaded: HashMap<String, Option<Instant>>,
    /// The tab last brought to the front, by target, which a start restores
    /// in front.
    front: Option<String>,
    /// Whether it fails its next `Target.getTargets`.
    failing_list: bool,
    /// The tabs whose page hangs, by target: no call to the page is
    /// answered.
    hung: HashSet<String>,
    /// The tabs whose page crashed, by target, and the frames of other
    /// processes whose page did, by session: their page's process answers
    /// nothing, while the browser answers its own calls, until the tab goes
    /// elsewhere.
    crashed: HashSet<String>,
    /// The addresses whose pages crash their process as their tree is
    /// read, and those whose pages crash their tab as they load.
    crashing_reads: Vec<String>,
    crashing_loads: Vec<String>,
    /// What the renderer of the page at each address counts as its DOM
    /// nodes, where not its tree's nodes, and whether the browser refuses
    /// to count.
    counts: HashMap<String, Value>,
    refusing_counts: bool,
    /// How many tabs it has opened, and documents it has loaded.
    opened: usize,
    loads: usize,
    sites: HashMap<String, Site>,
    /// The addresses that are downloads, and those that are PDFs.
    downloads: Vec<String>,
    pdfs: Vec<String>,
    /// The addresses whose pages never come, as a site's that doesn't
    /// answer.
    stalled: Vec<String>,
    /// The frames of the page at each address, each by the element that
    /// holds it, with its own address and its tree's nodes.
    frames: HashMap<String, Vec<(i64, String, Value)>>,
    /// The frame of another process of the page at each address, by the
    /// element that holds it, with its page's address.
    remotes: HashMap<String, (i64, String)>,
    /// The elements that are password fields.
    passwords: Vec<i64>,
    /// The tag and attributes of each element, where not as its role makes
    /// them ([`FakeBrowser::element`]).
    elements: HashMap<i64, (String, Vec<String>)>,
    /// Whether a full tree marks the focus ([`FakeBrowser::mark_focus`]).
    marking_focus: bool,
    /// What a click on each element does, a hover over it, and a press of
    /// each key.
    clicks: HashMap<i64, Vec<Reaction>>,
    hovers: HashMap<i64, Vec<Reaction>>,
    keys: HashMap<String, Vec<Reaction>>,
    /// The element over each element that covers it, and the xs it covers.
    covers: HashMap<i64, (i64, Range<i64>)>,
    /// The xs of each element at which a click lands on what holds it.
    hollows: HashMap<i64, Range<i64>>,
    /// The addresses whose pages open an alert as they load, saying what.
    alerts: HashMap<String, String>,
    focused: Option<i64>,
    /// The element that takes the focus as each element is focused, as a
    /// page's script may move it.
    focus_moves: HashMap<i64, i64>,
    /// The element whose name shows what each field holds, as a page's
    /// script may show it.
    echoes: HashMap<i64, i64>,
    /// What each field makes of what is typed into it, as a page's
    /// `maxlength` or script may change it.
    reshapes: HashMap<i64, fn(&str) -> String>,
    /// Whether the driver catches file choosers, and the files it set.
    catching: bool,
    files: Vec<Vec<String>>,
    /// The messages held back until a dialog is answered.
    held: Vec<Value>,
    /// Whether a mouse button's press or a key's down is left unanswered,
    /// as by a page busy in its handler.
    holding_presses: bool,
    /// The elements whose accessibility node goes unread: a read of it is
    /// left unanswered, as by a page that keeps its renderer busy.
    holding_reads: HashSet<i64>,
    /// Whether it never draws its pages anew, so that a picture of one goes
    /// unanswered.
    undrawn: bool,
    /// The size of each whole page, in CSS pixels, if not
    /// [`FakeBrowser::CONTENT`].
    content: Option<(f64, f64)>,
    /// The selectors that match a node of any page.
    selected: HashSet<String>,
    /// What each script evaluated answers, as `Runtime.evaluate`'s result;
    /// `undefined` if none.
    evaluated: Option<Value>,
    /// The kind of each input event it was sent, in order.
    inputs: Vec<String>,
    /// What it does with a download: `allowAndName` saves it, and any
    /// other cancels it as it begins.
    behavior: String,
    /// The ids of the downloads begun, and of those canceled.
    begun: Vec<String>,
    canceled: Vec<String>,
    /// The files in the Downloads folder, by path, but for those the
    /// browser named by their ids.
    saved: Vec<String>,
    /// The files removed, by path.
    removed: Vec<String>,
    methods: Vec<String>,
    /// Every command it was sent, whole.
    commands: Vec<Value>,
    /// How many sessions each tab was attached in since it started. The
    /// first's is `s-{target}`, as tests name it, and each later one's
    /// `s-{target}~{n}`.
    attaches: HashMap<String, usize>,
    /// The screencasts, by session.
    screencasts: HashMap<String, Screencast>,
    /// How many screencast frames it has sent, which numbers them.
    frames_sent: i64,
    /// Whether its frames are too large, as a busy page's are.
    heavy: bool,
    connections: Vec<LxTask<()>>,
    /// Sends each connection events of its own, as a page does.
    pushes: Vec<UnboundedSender<Value>>,
}

#[derive(Default)]
struct Memory {
    files: BTreeMap<PathBuf, Vec<u8>>,
    execs: Vec<Exec>,
    handler: Option<ExecHandler>,
    connector: Option<ConnectHandler>,
    /// Whether each write fails, as on a full disk.
    failing_writes: bool,
}

type ExecHandler = Box<dyn Fn(&Exec) -> ExecOutput + Send>;
type ConnectHandler =
    Box<dyn Fn(u16) -> Result<Connection, MachineError> + Send>;

/// A screencast of a [`FakeBrowser`]'s tab.
struct Screencast {
    quality: u64,
    max_width: u32,
    /// Whether a frame waits for its acknowledgement, and whether the tab
    /// painted since it was sent.
    unacked: bool,
    painted: bool,
}

/// A tab of a [`FakeBrowser`].
#[derive(Clone)]
struct Tab {
    target: String,
    url: String,
    /// Its document's loader.
    loader: String,
    arrival: Arrival,
    /// The addresses it went to, and which of them it shows.
    history: Vec<String>,
    at: usize,
    /// How far down its page shows: the y of the document at the top of
    /// its viewport.
    scroll: i64,
    /// How far down its page's frame of another process shows its own.
    remote_scroll: i64,
}

impl FakeBrowser {
    /// Its port while it runs; the next start's is one more.
    const FIRST_PORT: u16 = 40000;
    const PATH: &str = "/devtools/browser/fake";
    /// What each password field holds.
    pub const PASSWORD: &str = "hunter2";
    /// Where the files it downloads go.
    pub const DOWNLOADS: &str = "/home/agent/Downloads";
    /// Each tab's viewport, in CSS pixels, and the widest frame of it.
    pub(crate) const VIEWPORT: (u32, u32) = (640, 400);
    /// The data of each picture asked of a page, in place of a JPEG's.
    pub const SCREENSHOT: &str = "screenshot-of-the-page";
    /// The size of each whole page, in CSS pixels.
    pub(crate) const CONTENT: (u32, u32) = (640, 30_000);

    /// A browser on a computer, which runs it.
    pub fn on_machine() -> (Self, Arc<MemoryMachine>) {
        let browser = Self::default();
        let computer = Arc::new(MemoryMachine::default());
        let starting = browser.clone();
        computer.on_exec(move |exec| starting.exec(exec));
        let connecting = browser.clone();
        computer.on_connect(move |port| {
            let stream = connecting.connect(port)?;
            Ok(Box::new(stream) as Connection)
        });
        (browser, computer)
    }

    /// Shows `site` at `url`.
    pub fn serve(&self, url: &str, site: Site) {
        self.0.lock().unwrap().sites.insert(url.to_owned(), site);
    }

    /// Has the page at `url` hold a frame of its process, in its element
    /// `owner`, whose tree's nodes are `nodes`.
    pub fn serve_frame(&self, url: &str, owner: i64, nodes: Value) {
        self.serve_frame_from(url, owner, url, nodes);
    }

    /// The same, the frame's document at `frame_url`. Its tree's root,
    /// as the page's, must be a `RootWebArea`.
    pub fn serve_frame_from(
        &self,
        url: &str,
        owner: i64,
        frame_url: &str,
        nodes: Value,
    ) {
        let mut fake = self.0.lock().unwrap();
        let frames = fake.frames.entry(url.to_owned()).or_default();
        frames.push((owner, frame_url.to_owned(), nodes));
    }

    /// Has element `to` take the focus whenever element `id` is focused.
    pub fn move_focus(&self, id: i64, to: i64) {
        self.0.lock().unwrap().focus_moves.insert(id, to);
    }

    /// Has element `id` hold the focus, as a page's script may put it there.
    pub fn focus(&self, id: i64) {
        self.0.lock().unwrap().focused = Some(id);
    }

    /// Has element `text`'s name show what field `field` holds, once
    /// something is typed into it.
    pub fn echo(&self, field: i64, text: i64) {
        self.0.lock().unwrap().echoes.insert(field, text);
    }

    /// Has the page at `url` hold a frame of another process, in its element
    /// `owner`, which shows the page at `frame_url`. The frame shows from
    /// that element's row down, as large as a viewport, and the tab's
    /// session attaches to it as the page loads.
    pub fn serve_remote(&self, url: &str, owner: i64, frame_url: &str) {
        let mut fake = self.0.lock().unwrap();
        let remote = (owner, frame_url.to_owned());
        fake.remotes.insert(url.to_owned(), remote);
    }

    /// Has `url` be a download.
    pub fn serve_download(&self, url: &str) {
        self.0.lock().unwrap().downloads.push(url.to_owned());
    }

    /// Shows a PDF at `url`.
    pub fn serve_pdf(&self, url: &str) {
        let site = Site {
            title: "report.pdf".to_owned(),
            nodes: json!([]),
        };
        self.serve(url, site);
        self.0.lock().unwrap().pdfs.push(url.to_owned());
    }

    /// Has field `id` hold what `reshape` makes of what is typed into it.
    pub fn reshape(&self, id: i64, reshape: fn(&str) -> String) {
        self.0.lock().unwrap().reshapes.insert(id, reshape);
    }

    /// Has element `id` be a password field, which holds
    /// [`Self::PASSWORD`].
    pub fn set_password(&self, id: i64) {
        self.0.lock().unwrap().passwords.push(id);
    }

    /// Has element `id` be a `tag` of `attributes`, each attribute's name
    /// then its value, in place of what its role makes it.
    pub fn element(&self, id: i64, tag: &str, attributes: &[&str]) {
        let attributes = attributes.iter().map(|a| a.to_string()).collect();
        let element = (tag.to_owned(), attributes);
        self.0.lock().unwrap().elements.insert(id, element);
    }

    /// Has each full tree mark the focus, as a browser's does: the element
    /// that holds it, and its tree's root, say so. A read then shows it.
    pub fn mark_focus(&self) {
        self.0.lock().unwrap().marking_focus = true;
    }

    /// Has the page make password field `id` plain, as its "Show password"
    /// does.
    pub fn show_password(&self, id: i64) {
        self.0
            .lock()
            .unwrap()
            .passwords
            .retain(|field| *field != id);
    }

    /// Has a click on element `id` do `reactions`.
    pub fn on_click(&self, id: i64, reactions: Vec<Reaction>) {
        self.0.lock().unwrap().clicks.insert(id, reactions);
    }

    /// Has the mouse's move onto element `id`, with no button held, do
    /// `reactions`.
    pub fn on_hover(&self, id: i64, reactions: Vec<Reaction>) {
        self.0.lock().unwrap().hovers.insert(id, reactions);
    }

    /// Has a press of `key` do `reactions`; a select-all presses `a`.
    pub fn on_key(&self, key: &str, reactions: Vec<Reaction>) {
        let mut fake = self.0.lock().unwrap();
        fake.keys.insert(key.to_owned(), reactions);
    }

    /// Has element `over` cover element `id` at an x of `xs`.
    pub fn cover(&self, id: i64, over: i64, xs: Range<i64>) {
        self.0.lock().unwrap().covers.insert(id, (over, xs));
    }

    /// Has a click on element `id` at an x of `xs` land on what holds it, as
    /// on a gap of its painted box.
    pub fn hollow(&self, id: i64, xs: Range<i64>) {
        self.0.lock().unwrap().hollows.insert(id, xs);
    }

    /// Scrolls tab `target`'s page to show it from `y` down.
    #[cfg(test)]
    pub(crate) fn scroll(&self, target: &str, y: i64) {
        let mut fake = self.0.lock().unwrap();
        let tab = fake.tabs.iter_mut().find(|tab| tab.target == target);
        tab.unwrap().scroll = y;
    }

    /// Has the page at `url` open an alert saying `message` as it loads.
    pub fn alert_on_load(&self, url: &str, message: &str) {
        let mut fake = self.0.lock().unwrap();
        fake.alerts.insert(url.to_owned(), message.to_owned());
    }

    /// The files the driver put in file fields, by each call.
    pub fn files(&self) -> Vec<Vec<String>> {
        self.0.lock().unwrap().files.clone()
    }

    /// Has a file of the name be in the Downloads folder, as a person's.
    pub fn put_download(&self, name: &str) {
        let path = format!("{}/{name}", Self::DOWNLOADS);
        self.0.lock().unwrap().saved.push(path);
    }

    /// The downloads canceled, by id.
    pub fn canceled(&self) -> Vec<String> {
        self.0.lock().unwrap().canceled.clone()
    }

    /// What it was last told to do with downloads.
    pub fn download_behavior(&self) -> String {
        self.0.lock().unwrap().behavior.clone()
    }

    /// The files removed, by path.
    pub fn removed(&self) -> Vec<String> {
        self.0.lock().unwrap().removed.clone()
    }

    /// The id it gives the first download of a file of the name.
    pub fn download_id(name: &str) -> String {
        format!("id-{name}")
    }

    /// Has the page begin a download of a file of the name now, as its
    /// script may at any time, which goes on.
    pub fn begin_download(&self, name: &str) {
        let mut fake = self.0.lock().unwrap();
        let events = fake.download(name, 0, 0, false);
        fake.push(events);
    }

    /// Puts the page of each tab at `arrival`, as the browser's start
    /// restores its tabs before their pages come.
    pub fn set_arrival(&self, arrival: Arrival) {
        let mut fake = self.0.lock().unwrap();
        for tab in &mut fake.tabs {
            tab.arrival = arrival;
        }
    }

    /// Loads the pages still loading.
    pub fn finish_loading(&self) {
        let mut fake = self.0.lock().unwrap();
        let mut events = Vec::new();
        for tab in &mut fake.tabs {
            if tab.arrival == Arrival::Loading {
                tab.arrival = Arrival::Loaded;
                let session = format!("s-{}", tab.target);
                let steps = Fake::loading(&session, &tab.target, &tab.loader);
                events.extend(steps);
            }
        }
        fake.push(events);
    }

    /// Has the page at `url` never come, as a site's that doesn't answer.
    pub fn stall(&self, url: &str) {
        self.0.lock().unwrap().stalled.push(url.to_owned());
    }

    /// Has a press of a mouse button or a key be left unanswered, as by a
    /// page busy in its handler.
    pub fn hold_presses(&self) {
        self.0.lock().unwrap().holding_presses = true;
    }

    /// Has each read of element `id`'s accessibility node be left
    /// unanswered, as by a page that keeps its renderer busy.
    pub fn hold_reads(&self, id: i64) {
        self.0.lock().unwrap().holding_reads.insert(id);
    }

    /// Makes it never draw its pages anew, as for a page whose code holds up
    /// its drawing.
    pub fn never_draw(&self) {
        self.0.lock().unwrap().undrawn = true;
    }

    /// Makes each whole page `width` by `height` CSS pixels, as its styles
    /// may.
    pub fn set_content(&self, width: f64, height: f64) {
        self.0.lock().unwrap().content = Some((width, height));
    }

    /// Has `selector` match a node of any page from now on. One with `[[`
    /// in it is refused, as the browser refuses one it can't read.
    pub fn select(&self, selector: &str) {
        self.0.lock().unwrap().selected.insert(selector.to_owned());
    }

    /// Has each script evaluated from now on answer `answer`, as
    /// `Runtime.evaluate`'s result, with its `result` and any
    /// `exceptionDetails`.
    pub fn on_eval(&self, answer: Value) {
        self.0.lock().unwrap().evaluated = Some(answer);
    }

    /// The kind of each input event it was sent, in order.
    pub fn inputs(&self) -> Vec<String> {
        self.0.lock().unwrap().inputs.clone()
    }

    /// What field `id` holds, in a page that has it.
    pub fn value_of(&self, id: i64) -> Option<String> {
        let fake = self.0.lock().unwrap();
        let nodes =
            fake.sites.values().filter_map(|site| site.nodes.as_array());
        let mut nodes = nodes.flatten();
        let field = nodes.find(|node| node["backendDOMNodeId"] == json!(id))?;
        field["value"]["value"].as_str().map(str::to_owned)
    }

    /// Each command of `method` it was sent, whole, in order.
    pub fn sent(&self, method: &str) -> Vec<Value> {
        let fake = self.0.lock().unwrap();
        let sent = fake
            .commands
            .iter()
            .filter(|command| command["method"].as_str() == Some(method));
        sent.cloned().collect()
    }

    /// How many commands it was sent on `session`.
    #[cfg(test)]
    pub(crate) fn sent_on(&self, session: &Value) -> usize {
        let fake = self.0.lock().unwrap();
        let on = |command: &&Value| command["sessionId"] == *session;
        fake.commands.iter().filter(on).count()
    }

    /// Has tab `target`'s page paint, as its script would.
    #[cfg(test)]
    pub(crate) fn paint(&self, target: &str) {
        let mut fake = self.0.lock().unwrap();
        let frames = fake.paint(target);
        fake.push(frames);
    }

    /// Makes each frame too large but at the least quality and a width of
    /// 480 or less, as a busy page's might be ([`Fake::cast_frame`]).
    #[cfg(test)]
    pub(crate) fn make_heavy(&self) {
        self.0.lock().unwrap().heavy = true;
    }

    /// Closes tab `target`, as a person would.
    #[cfg(test)]
    pub(crate) fn close_tab(&self, target: &str) {
        let mut fake = self.0.lock().unwrap();
        fake.tabs.retain(|tab| tab.target != target);
        let destroyed = Fake::destroyed(target);
        fake.push(vec![destroyed]);
    }

    /// Keeps each tab a call closes, though it answers the close, as a page
    /// might keep it.
    #[cfg(test)]
    pub(crate) fn keep_closed_tabs(&self) {
        self.0.lock().unwrap().keeping_closed = true;
    }

    /// Answers each close of a tab `success: false`, and keeps the tab.
    #[cfg(test)]
    pub(crate) fn refuse_closes(&self) {
        self.0.lock().unwrap().refusing_closes = true;
    }

    /// Exits once it answers the close of its last tab, as a real browser
    /// does.
    #[cfg(test)]
    pub(crate) fn exit_with_last_tab(&self) {
        self.0.lock().unwrap().exiting_with_last_tab = true;
    }

    /// Saves its session `saving` after each tab's close, as a real browser
    /// does, so that a tab closed less than that before it dies comes back
    /// at its next start. Its close saves at once.
    #[cfg(test)]
    pub(crate) fn save_after(&self, saving: Duration) {
        self.0.lock().unwrap().saving = Some(saving);
    }

    /// After a start that restored tabs, lists its tabs at their addresses
    /// only `after` that start, as Brave started in a computer just woken
    /// lists the tabs it restored: none for the first half of that time,
    /// then each at a blank page, as a restored tab shows one before its
    /// own.
    #[cfg(test)]
    pub(crate) fn list_restored_after(&self, after: Duration) {
        self.0.lock().unwrap().listing_restored = after;
    }

    /// After a start that restored tabs, has each but the one in front get
    /// its page's process only `after` it is brought to the front, as Brave
    /// restores a tab behind another without loading it, and loads it once
    /// in front (or a while after the start, which this leaves out). Until
    /// then the tab answers `Inspector.enable` as one that crashed.
    #[cfg(test)]
    pub(crate) fn load_restored_after(&self, after: Duration) {
        self.0.lock().unwrap().loading_restored = Some(after);
    }

    /// Fails its next `Target.getTargets`, as a browser that fails as it
    /// comes back.
    #[cfg(test)]
    pub(crate) fn fail_next_list(&self) {
        self.0.lock().unwrap().failing_list = true;
    }

    /// Crashes each tab that now shows the page at `url`, as the kernel
    /// killing its renderer would ([`Fake::crash_in`]).
    #[cfg(test)]
    pub(crate) fn crash(&self, url: &str) {
        let mut fake = self.0.lock().unwrap();
        let tabs = fake.tabs.iter().filter(|tab| tab.url == url);
        let targets = tabs.map(|tab| tab.target.clone()).collect::<Vec<_>>();
        let mut crashes = Vec::new();
        for target in targets {
            let session = fake.session_of(&target);
            crashes.push(fake.crash_in(&session));
        }
        fake.push(crashes);
    }

    /// Has the page at `url`, a tab's or a frame's of another process,
    /// crash its process as its tree is read, which then goes unanswered.
    #[cfg(test)]
    pub(crate) fn crash_as_read(&self, url: &str) {
        self.0.lock().unwrap().crashing_reads.push(url.to_owned());
    }

    /// Has the page at `url` crash its tab as it loads, once begun.
    #[cfg(test)]
    pub(crate) fn crash_as_loaded(&self, url: &str) {
        self.0.lock().unwrap().crashing_loads.push(url.to_owned());
    }

    /// Has the renderer of the page at `url` count `nodes` as its DOM
    /// nodes, rather than its tree's.
    #[cfg(test)]
    pub(crate) fn count(&self, url: &str, nodes: Value) {
        let mut fake = self.0.lock().unwrap();
        fake.counts.insert(url.to_owned(), nodes);
    }

    /// Has it refuse to count a renderer's DOM nodes.
    #[cfg(test)]
    pub(crate) fn refuse_counts(&self) {
        self.0.lock().unwrap().refusing_counts = true;
    }

    /// Has each tab that now shows the page at `url` hang, as a page whose
    /// code loops: no call to the page is answered, nor does it paint, while
    /// the browser answers its own calls, as to list or close its tabs.
    #[cfg(test)]
    pub(crate) fn hang(&self, url: &str) {
        let mut fake = self.0.lock().unwrap();
        let tabs = fake.tabs.iter().filter(|tab| tab.url == url);
        let targets = tabs.map(|tab| tab.target.clone()).collect::<Vec<_>>();
        fake.hung.extend(targets);
    }

    /// Starts it as a person would, without the driver.
    pub fn run(&self) -> u16 {
        self.0.lock().unwrap().start()
    }

    /// Kills it, cutting its connections. The tabs closed less than its time
    /// to save its session before (`save_after`) come back at its next start.
    pub fn die(&self) {
        let mut fake = self.0.lock().unwrap();
        let saving = fake.saving.unwrap_or_default();
        let unsaved = mem::take(&mut fake.unsaved).into_iter();
        let unsaved = unsaved.filter(|(_, at)| at.elapsed() < saving);
        let unsaved = unsaved.map(|(tab, _)| tab).collect::<Vec<_>>();
        fake.tabs.extend(unsaved);
        fake.stop();
    }

    /// Closes its tabs, as a person would.
    #[cfg(test)]
    pub(crate) fn close_tabs(&self) {
        self.0.lock().unwrap().tabs.clear();
    }

    /// How many tabs it has.
    pub fn tab_count(&self) -> usize {
        self.0.lock().unwrap().tabs.len()
    }

    /// `DevToolsActivePort`'s text for `port`.
    pub fn port_file(port: u16) -> String {
        format!("{port}\n{}", Self::PATH)
    }

    pub fn starts(&self) -> usize {
        self.0.lock().unwrap().starts
    }

    #[cfg(test)]
    pub(crate) fn closes(&self) -> usize {
        self.0.lock().unwrap().closes
    }

    /// The port of its DevTools, while it runs.
    pub fn port(&self) -> Option<u16> {
        self.0.lock().unwrap().port
    }

    #[cfg(test)]
    pub(crate) fn is_running(&self) -> bool {
        self.0.lock().unwrap().port.is_some()
    }

    /// The methods it was sent, in order.
    pub fn methods(&self) -> Vec<String> {
        self.0.lock().unwrap().methods.clone()
    }

    /// Runs the driver's commands, as `sh` would: its start script, those
    /// for downloads, and the one that finds a file, which finds any but
    /// those named `missing`, in `/home/agent`.
    pub fn exec(&self, exec: &Exec) -> ExecOutput {
        let output = |stdout: String, status| ExecOutput {
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
            status: Some(status),
        };
        let arg = |index: usize| exec.argv.get(index).map(String::as_str);
        if arg(0) == Some("rm") {
            let paths = exec.argv.iter().skip(3).cloned();
            self.0.lock().unwrap().removed.extend(paths);
            return output(String::new(), ExitStatus::Code(0));
        }
        if arg(0) != Some("sh") {
            return output(String::new(), ExitStatus::Code(1));
        }
        if arg(2).is_some_and(|script| script.contains("Downloads")) {
            let downloads = format!("{}\n", FakeBrowser::DOWNLOADS);
            return output(downloads, ExitStatus::Code(0));
        }
        if arg(2).is_some_and(|script| script.contains("ln -T")) {
            let mut fake = self.0.lock().unwrap();
            let names = exec.argv.iter().skip(5);
            let folder = Self::DOWNLOADS;
            let paths = names.map(|name| format!("{folder}/{name}"));
            let mut paths = paths.collect::<Vec<_>>();
            paths.retain(|path| !fake.saved.contains(path));
            let Some(path) = paths.into_iter().next() else {
                return output(String::new(), ExitStatus::Code(1));
            };
            fake.saved.push(path.clone());
            return output(format!("{path}\n"), ExitStatus::Code(0));
        }
        if arg(2).is_some_and(|script| script.contains("realpath")) {
            let path = arg(4).unwrap_or_default();
            if path.contains("missing") {
                return output(String::new(), ExitStatus::Code(1));
            }
            let path = path.trim_start_matches("~/");
            let file = format!("/home/agent/{path}\n");
            return output(file, ExitStatus::Code(0));
        }
        let port = self.0.lock().unwrap().start();
        output(Self::port_file(port), ExitStatus::Code(0))
    }

    /// A connection to its DevTools at `port`, if it runs there.
    pub fn connect(&self, port: u16) -> Result<DuplexStream, MachineError> {
        let mut fake = self.0.lock().unwrap();
        if fake.port != Some(port) {
            let why = format!("Can't connect to port {port}: refused");
            return Err(MachineError::Other(why));
        }
        let (client, server) = tokio::io::duplex(1 << 20);
        let (push, pushed) = mpsc::unbounded_channel();
        let serve = Self::serve_connection(self.clone(), server, pushed);
        let serving = LxTask::spawn_unlogged("fake cdp connection", serve);
        fake.connections.push(serving);
        fake.pushes.push(push);
        Ok(client)
    }

    async fn serve_connection(
        self,
        stream: DuplexStream,
        mut pushed: UnboundedReceiver<Value>,
    ) {
        let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await
        else {
            return;
        };
        loop {
            let text = tokio::select! {
                message = socket.next() => match message {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(_)) => continue,
                    _ => return,
                },
                Some(event) = pushed.recv() => {
                    let event = Message::text(event.to_string());
                    if socket.send(event).await.is_err() {
                        return;
                    }
                    continue;
                }
            };
            let command = serde_json::from_str::<Value>(&text).unwrap();
            let (messages, closing) = self.0.lock().unwrap().answer(&command);
            for message in messages {
                let message = Message::text(message.to_string());
                if socket.send(message).await.is_err() {
                    return;
                }
            }
            if closing {
                self.0.lock().unwrap().stop();
                return;
            }
        }
    }
}

impl Fake {
    fn start(&mut self) -> u16 {
        self.stop();
        let port = FakeBrowser::FIRST_PORT + self.starts as u16;
        self.starts += 1;
        self.port = Some(port);
        self.attaches.clear();
        self.crashed.clear();
        // Its tabs, restored, or a new tab's.
        self.restored_at = (!self.tabs.is_empty()).then(Instant::now);
        self.unloaded.clear();
        if self.loading_restored.is_some() {
            let front = self.front.as_ref();
            let behind =
                self.tabs.iter().filter(|tab| Some(&tab.target) != front);
            self.unloaded
                .extend(behind.map(|tab| (tab.target.clone(), None)));
        }
        if self.tabs.is_empty() {
            self.open_tab("chrome://newtab/");
        }
        port
    }

    fn stop(&mut self) {
        self.port = None;
        self.screencasts.clear();
        self.pushes.clear();
        for connection in self.connections.drain(..) {
            connection.abort();
        }
    }

    fn open_tab(&mut self, url: &str) -> String {
        self.opened += 1;
        self.loads += 1;
        let target = format!("t{}", self.opened);
        self.tabs.push(Tab {
            target: target.clone(),
            url: url.to_owned(),
            loader: format!("l{}", self.loads),
            arrival: Arrival::Loaded,
            history: vec![url.to_owned()],
            at: 0,
            scroll: 0,
            remote_scroll: 0,
        });
        target
    }

    /// Sends `events` on each connection, as a page does when it will.
    fn push(&self, events: Vec<Value>) {
        for event in events {
            for push in &self.pushes {
                let _ = push.send(event.clone());
            }
        }
    }

    fn tab_mut(&mut self, session: &str) -> Option<&mut Tab> {
        let target = Self::target_of(session)?;
        self.tabs.iter_mut().find(|tab| tab.target == target)
    }

    /// The target of the tab `session` is attached to.
    fn target_of(session: &str) -> Option<&str> {
        session.strip_prefix("s-")?.split('~').next()
    }

    /// The session `target`'s tab was last attached in.
    fn session_of(&self, target: &str) -> String {
        match self.attaches.get(target).copied().unwrap_or(1) {
            1 => format!("s-{target}"),
            n => format!("s-{target}~{n}"),
        }
    }

    /// Whether the page `session` shows crashed its process: its tab's, or
    /// its frame's of another process.
    fn is_crashed(&self, session: &str) -> bool {
        match session.starts_with("r-") {
            true => self.crashed.contains(session),
            false => Self::target_of(session)
                .is_some_and(|target| self.crashed.contains(target)),
        }
    }

    /// Whether the tab `session` is attached to was restored behind another
    /// and has no process yet ([`FakeBrowser::load_restored_after`]).
    fn is_unloaded(&self, session: &str) -> bool {
        let target = Self::target_of(session);
        let unloaded = target.and_then(|target| self.unloaded.get(target));
        unloaded.is_some_and(|at| at.is_none_or(|at| Instant::now() < at))
    }

    /// Crashes the process of the page `session` shows, and answers the
    /// event it sends, as Chromium does when its renderer is killed.
    fn crash_in(&mut self, session: &str) -> Value {
        let crashed = match session.starts_with("r-") {
            true => session,
            false => Self::target_of(session).unwrap_or_default(),
        };
        self.crashed.insert(crashed.to_owned());
        Self::inspector(session, "Inspector.targetCrashed")
    }

    /// The event `method` of the `Inspector` domain, of `session`.
    fn inspector(session: &str, method: &str) -> Value {
        json!({ "method": method, "sessionId": session, "params": {} })
    }

    /// The session of the frame of another process of `target`'s tab, which
    /// is also its target's id.
    fn remote_session(target: &str) -> String {
        format!("r-{target}")
    }

    /// The frame of another process of the page in `session`'s tab: its
    /// session, and the element that holds it.
    fn remote_in(&mut self, session: &str) -> Option<(String, i64)> {
        let tab = self.tab_mut(session)?;
        let frame = Self::remote_session(&tab.target);
        let url = tab.url.clone();
        let &(owner, _) = self.remotes.get(&url)?;
        Some((frame, owner))
    }

    /// The tab `session` is attached to, and whether to its frame of another
    /// process ([`Self::remote_session`]) rather than to its page.
    fn attached(&mut self, session: &str) -> Option<(&mut Tab, bool)> {
        let (target, remote) = match session.strip_prefix("r-") {
            Some(target) => (target, true),
            None => (Self::target_of(session)?, false),
        };
        let tab = self.tabs.iter_mut().find(|tab| tab.target == target)?;
        Some((tab, remote))
    }

    /// The address of the page `session` shows.
    fn url_in(&mut self, session: &str) -> Option<String> {
        let (tab, remote) = self.attached(session)?;
        let url = tab.url.clone();
        match remote {
            true => self.remotes.get(&url).map(|(_, url)| url.clone()),
            false => Some(url),
        }
    }

    /// The nodes of the page `session` shows.
    fn nodes(&mut self, session: &str) -> Option<&mut Vec<Value>> {
        let url = self.url_in(session)?;
        self.sites.get_mut(&url)?.nodes.as_array_mut()
    }

    /// What it sends for `command`, and whether it then closes. The tab
    /// paints after input and a navigation. The tabs closed by the command
    /// before are gone once it answers this one. A page that hangs answers
    /// nothing, and one that crashed only what the browser answers itself,
    /// which brings it back if it takes the tab elsewhere.
    fn answer(&mut self, command: &Value) -> (Vec<Value>, bool) {
        self.commands.push(command.clone());
        let method = command["method"].as_str().unwrap_or_default();
        let session = command["sessionId"].as_str().unwrap_or_default();
        let target = Self::target_of(session);
        if target.is_some_and(|target| self.hung.contains(target)) {
            return (Vec::new(), false);
        }
        let mut sent = Vec::new();
        if self.is_crashed(session) {
            match method {
                "Inspector.enable"
                | "Page.getNavigationHistory"
                | "Target.setAutoAttach" => (),
                "Page.navigate"
                | "Page.navigateToHistoryEntry"
                | "Page.reload" => {
                    let target = target.unwrap_or_default();
                    self.crashed.remove(target);
                    let method = "Inspector.targetReloadedAfterCrash";
                    sent.push(Self::inspector(session, method));
                }
                _ => return (Vec::new(), false),
            }
        }
        let gone = mem::take(&mut self.closed);
        let (answered, closing) = self.respond(command);
        sent.extend(answered);
        let closed = self.tabs.extract_if(.., |tab| gone.contains(&tab.target));
        let closed = closed.collect::<Vec<_>>();
        if self.saving.is_some() {
            let now = Instant::now();
            let closed = closed.into_iter().map(|tab| (tab, now));
            self.unsaved.extend(closed);
        }
        sent.extend(gone.iter().map(|target| Self::destroyed(target)));
        let painting =
            method.starts_with("Input.") || method.starts_with("Page.navigate");
        if let Some(target) = target.filter(|_| painting) {
            sent.extend(self.paint(target));
        }
        (sent, closing)
    }

    /// What it sends for `command`, but for paints, and whether it then
    /// closes.
    fn respond(&mut self, command: &Value) -> (Vec<Value>, bool) {
        let id = command["id"].clone();
        let method = command["method"].as_str().unwrap_or_default();
        let params = &command["params"];
        let session = command["sessionId"].as_str().unwrap_or_default();
        self.methods.push(method.to_owned());
        let result = |result: Value| json!({ "id": id, "result": result });
        let error = |message: &str| {
            let error = json!({ "code": -32000, "message": message });
            json!({ "id": id, "error": error })
        };
        let node_id = params["backendNodeId"].as_i64().unwrap_or_default();

        let answer = match method {
            "Browser.close" => {
                // As a person closes it, which saves its session.
                self.closes += 1;
                self.unsaved.clear();
                return (vec![result(json!({}))], true);
            }
            "Target.getTargets" =>
                if mem::take(&mut self.failing_list) {
                    error("Internal error")
                } else {
                    let infos = self.tabs.iter();
                    let infos = infos.filter_map(|tab| self.listed(tab));
                    let infos = infos.collect::<Vec<_>>();
                    result(json!({ "targetInfos": infos }))
                },
            "Target.getTargetInfo" => {
                let target = params["targetId"].as_str().unwrap_or_default();
                match self.tabs.iter().find(|tab| tab.target == target) {
                    Some(tab) =>
                        result(json!({ "targetInfo": self.info(tab) })),
                    None => error("No target with given id found"),
                }
            }
            "Target.createTarget" => {
                let url = params["url"].as_str().unwrap_or_default();
                let target = self.open_tab(url);
                result(json!({ "targetId": target }))
            }
            "Target.closeTarget" => {
                let target = params["targetId"].as_str().unwrap_or_default();
                if !self.keeping_closed && !self.refusing_closes {
                    self.closed.push(target.to_owned());
                }
                let closed = &self.closed;
                let last =
                    self.tabs.iter().all(|tab| closed.contains(&tab.target));
                if self.exiting_with_last_tab && last {
                    self.tabs.clear();
                    self.closed.clear();
                    return (vec![result(json!({ "success": true }))], true);
                }
                result(json!({ "success": !self.refusing_closes }))
            }
            "Target.attachToTarget" => {
                let target = params["targetId"].as_str().unwrap_or_default();
                *self.attaches.entry(target.to_owned()).or_default() += 1;
                result(json!({ "sessionId": self.session_of(target) }))
            }
            "Target.detachFromTarget" => {
                let session = params["sessionId"].as_str().unwrap_or_default();
                self.screencasts.remove(session);
                let target = Self::target_of(session).unwrap_or_default();
                let detached = json!({
                    "method": "Target.detachedFromTarget",
                    "params": { "sessionId": session, "targetId": target },
                });
                return (vec![detached, result(json!({}))], false);
            }
            "Target.activateTarget" => {
                let target = params["targetId"].as_str().unwrap_or_default();
                let after = self.loading_restored.unwrap_or_default();
                if let Some(at) = self.unloaded.get_mut(target) {
                    at.get_or_insert(Instant::now() + after);
                }
                self.front = Some(target.to_owned());
                result(json!({}))
            }
            "Page.startScreencast" => {
                let screencast = Screencast {
                    quality: params["quality"].as_u64().unwrap_or(100),
                    max_width: params["maxWidth"].as_u64().unwrap_or(u64::MAX)
                        as u32,
                    unacked: false,
                    painted: false,
                };
                self.screencasts.insert(session.to_owned(), screencast);
                let mut sent = vec![result(json!({}))];
                sent.extend(self.cast_frame(session));
                return (sent, false);
            }
            "Page.stopScreencast" => {
                self.screencasts.remove(session);
                result(json!({}))
            }
            "Page.screencastFrameAck" => {
                let mut sent = vec![result(json!({}))];
                if let Some(screencast) = self.screencasts.get_mut(session) {
                    screencast.unacked = false;
                    if mem::take(&mut screencast.painted) {
                        sent.extend(self.cast_frame(session));
                    }
                }
                return (sent, false);
            }
            "Page.getLayoutMetrics" => {
                let (width, height) = FakeBrowser::VIEWPORT;
                let viewport = json!({
                    "clientWidth": width, "clientHeight": height,
                    "pageX": 0, "pageY": self.scroll(session),
                });
                let mut shown = viewport.clone();
                shown["scale"] = json!(1);
                let (width, height) = self.content.unwrap_or_else(|| {
                    let (width, height) = FakeBrowser::CONTENT;
                    (width.into(), height.into())
                });
                let content = json!({
                    "x": 0, "y": 0, "width": width, "height": height,
                });
                result(json!({
                    "cssLayoutViewport": viewport,
                    "cssVisualViewport": shown,
                    "cssContentSize": content,
                }))
            }
            "Page.navigate" =>
                return (self.navigate(id, session, params), false),
            "Page.getFrameTree" => match self.frame_tree(session) {
                Some(tree) => result(json!({ "frameTree": tree })),
                None => error("Session with given id not found"),
            },
            // As Chromium does, the steps its document has taken, which here
            // are those of its whole load, or none before it loads.
            "Page.setLifecycleEventsEnabled" => {
                let mut sent = vec![result(json!({}))];
                let tab = self.tab_mut(session);
                let tab = tab.filter(|tab| tab.arrival == Arrival::Loaded);
                if let Some(tab) = tab {
                    let (frame, loader) = (&tab.target, &tab.loader);
                    sent.extend(Self::loading(session, frame, loader));
                }
                return (sent, false);
            }
            "Page.handleJavaScriptDialog" => {
                let mut sent = vec![result(json!({}))];
                sent.append(&mut self.held);
                return (sent, false);
            }
            "Page.getNavigationHistory" => match self.tab_mut(session) {
                Some(tab) => {
                    let entries =
                        tab.history.iter().enumerate().map(
                            |(index, url)| json!({ "id": index, "url": url }),
                        );
                    let entries = entries.collect::<Vec<_>>();
                    let at = tab.at;
                    result(json!({ "currentIndex": at, "entries": entries }))
                }
                None => error("Session with given id not found"),
            },
            "Page.navigateToHistoryEntry" => {
                let index = params["entryId"].as_u64().unwrap_or(u64::MAX);
                let url = self.tab_mut(session).and_then(|tab| {
                    let url = tab.history.get(index as usize)?.clone();
                    tab.at = index as usize;
                    Some(url)
                });
                let Some(url) = url else {
                    return (vec![error("No entry with passed id")], false);
                };
                let mut sent = vec![result(json!({}))];
                sent.extend(self.go(session, &url, false));
                return (sent, false);
            }
            "Page.reload" => {
                let url = self.tab_mut(session).map(|tab| tab.url.clone());
                let Some(url) = url else {
                    return (
                        vec![error("Session with given id not found")],
                        false,
                    );
                };
                let mut sent = vec![result(json!({}))];
                sent.extend(self.go(session, &url, false));
                return (sent, false);
            }
            "Page.setInterceptFileChooserDialog" => {
                self.catching = params["enabled"] == json!(true);
                result(json!({}))
            }
            "Accessibility.getFullAXTree" => {
                let url = self.url_in(session).unwrap_or_default();
                if self.crashing_reads.contains(&url) {
                    return (vec![self.crash_in(session)], false);
                }
                let tab = self.tab_mut(session);
                let loaded =
                    tab.is_none_or(|tab| tab.arrival == Arrival::Loaded);
                let url = self.url_in(session).filter(|_| loaded);
                let nodes =
                    url.and_then(|url| match params["frameId"].as_str() {
                        Some(id) =>
                            self.frame(&url, id).map(|(_, _, nodes)| nodes),
                        None => self.sites.get(&url).map(|site| &site.nodes),
                    });
                let mut nodes = nodes.cloned().unwrap_or(json!([]));
                if self.marking_focus {
                    Self::mark_focus_in(&mut nodes, self.focused);
                }
                result(json!({ "nodes": nodes }))
            }
            "Accessibility.getPartialAXTree" => {
                if self.holding_reads.contains(&node_id) {
                    return (Vec::new(), false);
                }
                let relatives = params["fetchRelatives"] == json!(true);
                match self.partial_in(session, node_id, relatives) {
                    Some(nodes) => result(json!({ "nodes": nodes })),
                    None => error("No node with given id found"),
                }
            }
            "Accessibility.queryAXTree" => {
                let role = params["role"].as_str().unwrap_or_default();
                let nodes = self.nodes(session);
                let nodes =
                    nodes.map(|nodes| Self::under(nodes, node_id, role));
                result(json!({ "nodes": nodes.unwrap_or_default() }))
            }
            "DOM.getFrameOwner" => {
                let url = self.tab_mut(session).map(|tab| tab.url.clone());
                let id = params["frameId"].as_str().unwrap_or_default();
                let owner = match self.remote_in(session) {
                    Some((frame, owner)) if frame == id => Some(owner),
                    _ => url
                        .and_then(|url| self.frame(&url, id))
                        .map(|&(owner, _, _)| owner),
                };
                match owner {
                    Some(owner) => result(json!({ "backendNodeId": owner })),
                    None => error("Frame with the given id was not found."),
                }
            }
            // Only the element of a frame of another process has a box here.
            "DOM.getBoxModel" => match self.remote_in(session) {
                Some((_, owner)) if owner == node_id => {
                    let (width, height) = FakeBrowser::VIEWPORT;
                    let (width, height) = (f64::from(width), f64::from(height));
                    let top = (20 * owner - self.scroll(session)) as f64;
                    let bottom = top + height;
                    let content =
                        [0.0, top, width, top, width, bottom, 0.0, bottom];
                    result(json!({ "model": { "content": content } }))
                }
                _ => error("Could not compute box model."),
            },
            "DOM.describeNode" => {
                let nodes = self.nodes(session).cloned().unwrap_or_default();
                let node = match params["depth"] == json!(-1) {
                    true => self.described_tree(&nodes, node_id),
                    false => self.described(&nodes, node_id),
                };
                result(json!({ "node": node }))
            }
            "DOM.scrollIntoViewIfNeeded" | "DOM.getContentQuads" => {
                let found = self
                    .nodes(session)
                    .is_some_and(|nodes| Self::node(nodes, node_id).is_some());
                // Each element is a row 10 high, its top 20 times its id
                // down the page, which scrolls a row out of view to show it
                // in the viewport's middle.
                let top = 20 * node_id;
                let scroll = self.scroll(session);
                match (found, method) {
                    (false, _) => error("No node with given id found"),
                    (true, "DOM.getContentQuads") => {
                        let (top, x) = ((top - scroll) as f64, 100.0);
                        let quad =
                            [0.0, top, x, top, x, top + 10.0, 0.0, top + 10.0];
                        result(json!({ "quads": [quad] }))
                    }
                    (true, _) => {
                        let height = i64::from(FakeBrowser::VIEWPORT.1);
                        let shown = scroll..scroll + height - 10;
                        if let Some(scroll) = self.scroll_mut(session)
                            && !shown.contains(&top)
                        {
                            *scroll = (top + 5 - height / 2).max(0);
                        }
                        result(json!({}))
                    }
                }
            }
            "DOM.getNodeForLocation" => {
                let x = params["x"].as_i64().unwrap_or_default();
                let y = params["y"].as_i64().unwrap_or_default();
                let hit = self.at(session, x, y);
                result(json!({ "backendNodeId": hit, "frameId": "f" }))
            }
            "DOM.focus" => {
                let moved = self.focus_moves.get(&node_id).copied();
                self.focused = Some(moved.unwrap_or(node_id));
                result(json!({}))
            }
            "DOM.setFileInputFiles" => {
                let files = params["files"].as_array().into_iter().flatten();
                let files = files.filter_map(Value::as_str).map(str::to_owned);
                self.files.push(files.collect());
                result(json!({}))
            }
            "Input.dispatchMouseEvent" => {
                let kind = params["type"].as_str().unwrap_or_default();
                self.inputs.push(kind.to_owned());
                if kind == "mousePressed" && self.holding_presses {
                    return (Vec::new(), false);
                }
                let x = params["x"].as_f64().unwrap_or_default();
                let y = params["y"].as_f64().unwrap_or_default();
                let (x, y) = (x.round() as i64, y.round() as i64);
                let y = y + self.scroll(session);
                let held = params["buttons"].as_u64().unwrap_or_default() > 0;
                match kind {
                    "mouseReleased" => (),
                    // The page scrolls, as far as it goes up.
                    "mouseWheel" => {
                        let dy = params["deltaY"].as_f64().unwrap_or_default();
                        if let Some(scroll) = self.scroll_mut(session) {
                            *scroll = (*scroll + dy.round() as i64).max(0);
                        }
                        return (vec![result(json!({}))], false);
                    }
                    "mouseMoved" if !held => {
                        let hovered = self.at(session, x, y);
                        let reactions = self.hovers.get(&hovered).cloned();
                        let reactions = reactions.unwrap_or_default();
                        let answer = result(json!({}));
                        let sent =
                            self.react(session, hovered, reactions, answer);
                        return (sent, false);
                    }
                    _ => return (vec![result(json!({}))], false),
                }
                let mut clicked = self.at(session, x, y);
                // A press on a frame of another process lands in its page.
                if let Some((frame, owner)) = self.remote_in(session)
                    && clicked == owner
                {
                    let y = y - 20 * owner + self.scroll(&frame);
                    clicked = self.at(&frame, x, y);
                }
                self.focused = Some(clicked);
                let reactions = self.clicks.get(&clicked).cloned();
                let reactions = reactions.unwrap_or_default();
                return (
                    self.react(session, clicked, reactions, result(json!({}))),
                    false,
                );
            }
            "Input.dispatchKeyEvent" => {
                let kind = params["type"].as_str().unwrap_or_default();
                self.inputs.push(kind.to_owned());
                if kind != "keyUp" && self.holding_presses {
                    return (Vec::new(), false);
                }
                if kind == "keyUp" {
                    return (vec![result(json!({}))], false);
                }
                let key = params["key"].as_str().unwrap_or_default();
                let commands = params["commands"].as_array();
                let select_all = commands.is_some_and(|commands| {
                    commands.contains(&json!("selectAll"))
                });
                if key == "Backspace" {
                    // What it typed then replaces the field's value.
                    self.set_value("");
                    return (vec![result(json!({}))], false);
                }
                // A select-all chooses no option: what it typed then
                // replaces the field's value.
                if !select_all {
                    self.choose_by_key(session, key);
                }
                let reactions = self.keys.get(key).cloned().unwrap_or_default();
                let focused = self.focused.unwrap_or_default();
                return (
                    self.react(session, focused, reactions, result(json!({}))),
                    false,
                );
            }
            "Input.insertText" => {
                let text = params["text"].as_str().unwrap_or_default();
                self.set_value(text);
                result(json!({}))
            }
            // As Chromium does, it says the download was canceled.
            "Browser.cancelDownload" => {
                let guid = params["guid"].as_str().unwrap_or_default();
                self.canceled.push(guid.to_owned());
                let progress = json!({
                    "guid": guid, "totalBytes": 0.0, "receivedBytes": 0.0,
                    "state": "canceled",
                });
                let canceled = json!({
                    "method": "Browser.downloadProgress",
                    "params": progress,
                });
                return (vec![result(json!({})), canceled], false);
            }
            "Browser.setDownloadBehavior" => {
                let behavior = params["behavior"].as_str().unwrap_or_default();
                self.behavior = behavior.to_owned();
                result(json!({}))
            }
            "Page.captureScreenshot" if self.undrawn => {
                return (Vec::new(), false);
            }
            "Page.captureScreenshot" =>
                result(json!({ "data": FakeBrowser::SCREENSHOT })),
            "DOM.getDocument" => result(json!({
                "root": { "nodeId": 1, "nodeType": 9, "nodeName": "#document" },
            })),
            "DOM.querySelector" => {
                let selector = params["selector"].as_str().unwrap_or_default();
                let matches = self.selected.contains(selector);
                match selector.contains("[[") {
                    true => error("DOM Error while querying"),
                    false =>
                        result(json!({ "nodeId": i64::from(matches) * 2 })),
                }
            }
            "Runtime.evaluate" => {
                let undefined = json!({ "result": { "type": "undefined" } });
                result(self.evaluated.clone().unwrap_or(undefined))
            }
            // Refused, it isn't found, as in a browser without it.
            "Memory.getDOMCounters" if !self.refusing_counts => {
                let url = self.url_in(session).unwrap_or_default();
                let tree = self.nodes(session).map(|nodes| nodes.len());
                let nodes = match self.counts.get(&url) {
                    Some(nodes) => nodes.clone(),
                    None => json!(tree.unwrap_or_default()),
                };
                result(json!({ "documents": 1, "nodes": nodes }))
            }
            // As Chromium does, a page that crashed before says so at once,
            // as does a tab not yet loaded.
            "Inspector.enable" => {
                let mut sent = Vec::new();
                if self.is_crashed(session) || self.is_unloaded(session) {
                    let crashed = "Inspector.targetCrashed";
                    sent.push(Self::inspector(session, crashed));
                }
                sent.push(result(json!({})));
                return (sent, false);
            }
            "Network.enable"
            | "Page.enable"
            | "Target.setAutoAttach"
            | "Target.setDiscoverTargets" => result(json!({})),
            method => error(&format!("'{method}' wasn't found")),
        };
        (vec![answer], false)
    }

    /// `tab`'s target's info as `Target.getTargets` lists it: not yet, or
    /// at a blank page, while a start that restored tabs lists them late
    /// (`FakeBrowser::list_restored_after`).
    fn listed(&self, tab: &Tab) -> Option<Value> {
        let since = self.restored_at.map_or(Duration::MAX, |at| at.elapsed());
        let late = self.listing_restored;
        if since < late / 2 {
            return None;
        }
        let mut info = self.info(tab);
        if since < late {
            info["title"] = json!("about:blank");
            info["url"] = json!("about:blank");
        }
        Some(info)
    }

    /// `tab`'s target's info.
    fn info(&self, tab: &Tab) -> Value {
        let site = self.sites.get(&tab.url);
        let site = site.filter(|_| tab.arrival == Arrival::Loaded);
        let title = site.map_or(tab.url.as_str(), |site| &site.title);
        json!({
            "targetId": tab.target,
            "type": "page",
            "title": title,
            "url": tab.url,
        })
    }

    /// The frame tree of `session`'s tab, or of its frame of another
    /// process: that frame alone, named as its session is.
    fn frame_tree(&mut self, session: &str) -> Option<Value> {
        let (tab, remote) = self.attached(session)?;
        let tab = tab.clone();
        if remote {
            let frame = json!({
                "id": session, "loaderId": "l",
                "url": self.url_in(session)?, "mimeType": "text/html",
            });
            return Some(json!({ "frame": frame, "childFrames": [] }));
        }
        let mime_type = match self.pdfs.contains(&tab.url) {
            true => "application/pdf",
            false => "text/html",
        };
        let url = match tab.arrival {
            Arrival::NotBegun => "",
            _ => &tab.url,
        };
        let frame = json!({
            "id": tab.target, "loaderId": tab.loader, "url": url,
            "mimeType": mime_type,
        });
        let frames = self.frames.get(&tab.url).into_iter().flatten();
        let children = frames.enumerate().map(|(index, (_, url, _))| {
            let frame = json!({
                "id": format!("{}.{index}", tab.target), "loaderId": "l",
                "url": url, "mimeType": "text/html",
            });
            json!({ "frame": frame })
        });
        let children = children.collect::<Vec<_>>();
        Some(json!({ "frame": frame, "childFrames": children }))
    }

    /// Frame `id` of the page at `url`, as its tree names it.
    fn frame(&self, url: &str, id: &str) -> Option<&(i64, String, Value)> {
        let (_, index) = id.rsplit_once('.')?;
        self.frames.get(url)?.get(index.parse::<usize>().ok()?)
    }

    /// The element a click at `(x, y)` of the document `session` shows
    /// lands on: what covers the row there at x, or else the element of a
    /// frame of another process that shows there, or else the row's, but at
    /// its hollow xs what holds it.
    fn at(&mut self, session: &str, x: i64, y: i64) -> i64 {
        let row = y.div_euclid(20);
        if let Some((over, xs)) = self.covers.get(&row)
            && xs.contains(&x)
        {
            return *over;
        }
        let (width, height) = FakeBrowser::VIEWPORT;
        if let Some((_, owner)) = self.remote_in(session)
            && (0..i64::from(width)).contains(&x)
            && (20 * owner..20 * owner + i64::from(height)).contains(&y)
        {
            return owner;
        }
        if !self.hollows.get(&row).is_some_and(|xs| xs.contains(&x)) {
            return row;
        }
        let nodes = self.nodes(session).map(|nodes| &*nodes);
        let chain = nodes.map(|nodes| Self::partial(nodes, row, true));
        let holder = chain.as_ref().and_then(|chain| chain.get(1));
        holder
            .and_then(|holder| holder["backendDOMNodeId"].as_i64())
            .unwrap_or(row)
    }

    /// How far down the page `session` shows.
    fn scroll(&mut self, session: &str) -> i64 {
        self.scroll_mut(session).map_or(0, |scroll| *scroll)
    }

    fn scroll_mut(&mut self, session: &str) -> Option<&mut i64> {
        let (tab, remote) = self.attached(session)?;
        Some(match remote {
            true => &mut tab.remote_scroll,
            false => &mut tab.scroll,
        })
    }

    /// Element `id` of `nodes`, as `DOM.describeNode` answers it: its tag
    /// and attributes as [`FakeBrowser::element`] set them, or else its tag
    /// as its role makes it, and a password field's type and value.
    fn described(&self, nodes: &[Value], id: i64) -> Value {
        let element = |tag, attributes| {
            json!({
                "backendNodeId": id, "nodeType": 1, "nodeName": tag,
                "attributes": attributes,
            })
        };
        if let Some((tag, attributes)) = self.elements.get(&id) {
            return element(tag.as_str(), json!(attributes));
        }
        let attributes = match self.passwords.contains(&id) {
            true => json!(["type", "password", "value", FakeBrowser::PASSWORD]),
            false => json!([]),
        };
        let role = Self::node(nodes, id).map(|node| &node["role"]["value"]);
        let tag = match role.and_then(Value::as_str) {
            Some("combobox" | "listbox") => "SELECT",
            Some("button") => "BUTTON",
            Some("form") => "FORM",
            Some("Iframe") => "IFRAME",
            Some("textbox") | None => "INPUT",
            Some(_) => "DIV",
        };
        element(tag, attributes)
    }

    /// Element `id` of `nodes` and all under it in their tree, as
    /// `DOM.describeNode` answers it to every depth: each as
    /// [`Self::described`] has it, a tree's root as its document.
    fn described_tree(&self, nodes: &[Value], id: i64) -> Value {
        let mut described = self.described(nodes, id);
        let node = Self::node(nodes, id);
        if node.is_some_and(|node| node["role"]["value"] == "RootWebArea") {
            described["nodeType"] = json!(9);
            described["nodeName"] = json!("#document");
        }
        let children = node.and_then(|node| node["childIds"].as_array());
        let children = children.into_iter().flatten().filter_map(|child| {
            let child = nodes.iter().find(|node| node["nodeId"] == *child)?;
            child["backendDOMNodeId"].as_i64()
        });
        let children = children.map(|child| self.described_tree(nodes, child));
        described["children"] = children.collect();
        described
    }

    /// Marks `focused` in `nodes`, a tree's, if it is there: it and the
    /// tree's root say they hold the focus.
    fn mark_focus_in(nodes: &mut Value, focused: Option<i64>) {
        let Some(nodes) = nodes.as_array_mut() else {
            return;
        };
        let focused = focused.filter(|id| Self::node(nodes, *id).is_some());
        let Some(focused) = focused else {
            return;
        };
        let focus = json!({ "name": "focused", "value": { "value": true } });
        for node in nodes {
            let root = node["role"]["value"] == "RootWebArea";
            if !root && node["backendDOMNodeId"].as_i64() != Some(focused) {
                continue;
            }
            match node["properties"].as_array_mut() {
                Some(properties) => properties.push(focus.clone()),
                None => node["properties"] = json!([focus.clone()]),
            }
        }
    }

    /// Element `id`'s node in `nodes`.
    fn node(nodes: &[Value], id: i64) -> Option<&Value> {
        nodes
            .iter()
            .find(|node| node["backendDOMNodeId"].as_i64() == Some(id))
    }

    /// Element `id`'s node in the page `session` shows, in its tree or a
    /// frame's, as `Accessibility.getPartialAXTree` answers it ([`partial`])
    /// with the focus: the element that holds it says so, and so does its
    /// tree's root, which names its frame and its address.
    ///
    /// [`partial`]: Self::partial
    fn partial_in(
        &mut self,
        session: &str,
        id: i64,
        relatives: bool,
    ) -> Option<Vec<Value>> {
        let (tab, remote) = self.attached(session)?;
        let target = tab.target.clone();
        let url = self.url_in(session)?;
        // A frame of another process is named as its target is, and holds
        // none of the frames served here.
        let (page_frame, frames) = match remote {
            true => (Self::remote_session(&target), None),
            false => (target.clone(), self.frames.get(&url)),
        };
        let page = self.sites.get(&url).map(|site| &site.nodes);
        let page = page.map(|nodes| (page_frame, &url, nodes));
        let frames = frames.into_iter().flatten();
        let frames = frames.enumerate().map(|(index, (_, url, nodes))| {
            (format!("{target}.{index}"), url, nodes)
        });
        let (frame, url, nodes) =
            page.into_iter().chain(frames).find(|(_, _, nodes)| {
                let nodes = nodes.as_array().map(Vec::as_slice);
                Self::node(nodes.unwrap_or_default(), id).is_some()
            })?;
        let nodes = nodes.as_array()?;
        let focused =
            self.focused.filter(|id| Self::node(nodes, *id).is_some());
        let focus = json!({ "name": "focused", "value": { "value": true } });
        let mut found = Self::partial(nodes, id, relatives);
        for node in &mut found {
            let properties = node["properties"].as_array().cloned();
            let mut properties = properties.unwrap_or_default();
            let holds_focus = focused.is_some()
                && node["backendDOMNodeId"].as_i64() == focused;
            if node["role"]["value"] == json!("RootWebArea") {
                node["frameId"] = json!(frame);
                let url = json!({ "value": url });
                properties.push(json!({ "name": "url", "value": url }));
                if focused.is_some() {
                    properties.push(focus.clone());
                }
            } else if holds_focus {
                properties.push(focus.clone());
            }
            node["properties"] = Value::Array(properties);
        }
        Some(found).filter(|found| !found.is_empty())
    }

    /// Element `id`'s node, as `Accessibility.getPartialAXTree` answers it:
    /// with its ancestors, each with its parent's id, if `relatives`.
    fn partial(nodes: &[Value], id: i64, relatives: bool) -> Vec<Value> {
        let parent = |node: &Value| {
            let id = &node["nodeId"];
            nodes.iter().find(|parent| {
                let children = parent["childIds"].as_array();
                children.is_some_and(|children| children.contains(id))
            })
        };
        let mut found = Vec::new();
        let mut at = Self::node(nodes, id);
        while let Some(node) = at {
            let mut node = node.clone();
            let above = parent(&node);
            if let Some(above) = above {
                node["parentId"] = above["nodeId"].clone();
            }
            found.push(node);
            at = above.filter(|_| relatives);
        }
        found
    }

    /// The nodes of `nodes` under element `id`'s whose role is `role`.
    fn under(nodes: &[Value], id: i64, role: &str) -> Vec<Value> {
        let mut found = Vec::new();
        let mut stack = Vec::from_iter(Self::node(nodes, id).cloned());
        while let Some(node) = stack.pop() {
            if node["role"]["value"] == json!(role) {
                found.push(node.clone());
            }
            let children = node["childIds"].as_array().cloned();
            for child in children.into_iter().flatten().rev() {
                let child = nodes.iter().find(|node| node["nodeId"] == child);
                stack.extend(child.cloned());
            }
        }
        found
    }

    /// Sets the value of the focused field to `text`, as the field makes
    /// it, which its echo, if it has one, shows.
    fn set_value(&mut self, text: &str) {
        let Some(focused) = self.focused else {
            return;
        };
        let reshaped = self.reshapes.get(&focused).map(|reshape| reshape(text));
        let text = reshaped.as_deref().unwrap_or(text);
        let echo = self.echoes.get(&focused).copied();
        for site in self.sites.values_mut() {
            let nodes = site.nodes.as_array_mut().into_iter().flatten();
            for node in nodes {
                let id = node["backendDOMNodeId"].as_i64();
                if id == Some(focused) {
                    node["value"] = json!({ "value": text });
                }
                if id.is_some() && id == echo {
                    node["name"] = json!({ "value": format!("Typed: {text}") });
                }
            }
        }
    }

    /// Moves the choice of the focused list, if it is one, as `key` does.
    fn choose_by_key(&mut self, session: &str, key: &str) {
        let Some(focused) = self.focused else {
            return;
        };
        let Some(nodes) = self.nodes(session) else {
            return;
        };
        let options = Self::under(nodes, focused, "option");
        let flag = |node: &Value, name: &str| {
            let properties =
                node["properties"].as_array().into_iter().flatten();
            properties.into_iter().any(|property| {
                property["name"] == json!(name)
                    && property["value"]["value"] == json!(true)
            })
        };
        let enabled = options.iter().filter(|option| !flag(option, "disabled"));
        let enabled = enabled.map(|option| option["nodeId"].clone());
        let enabled = enabled.collect::<Vec<_>>();
        let selected = options.iter().find(|option| flag(option, "selected"));
        let from = selected.and_then(|selected| {
            enabled.iter().position(|id| *id == selected["nodeId"])
        });
        let last = enabled.len().saturating_sub(1);
        let to = match (key, from) {
            ("Home", _) => 0,
            ("End", _) => last,
            ("ArrowDown", Some(from)) => (from + 1).min(last),
            ("ArrowUp", Some(from)) => from.saturating_sub(1),
            ("ArrowDown" | "ArrowUp", None) => 0,
            _ => return,
        };
        let Some(chosen) = enabled.get(to) else {
            return;
        };
        let option = options.iter().find(|option| option["nodeId"] == *chosen);
        let name = option.map(|option| option["name"].clone());
        if let Some(list) = nodes
            .iter_mut()
            .find(|node| node["backendDOMNodeId"].as_i64() == Some(focused))
        {
            list["value"] = name.unwrap_or_default();
        }
        let options = nodes
            .iter_mut()
            .filter(|node| node["role"]["value"] == json!("option"));
        for node in options {
            let is_chosen = node["nodeId"] == *chosen;
            let properties = node["properties"].as_array_mut();
            let Some(properties) = properties else {
                continue;
            };
            properties.retain(|property| property["name"] != json!("selected"));
            if is_chosen {
                let selected =
                    json!({ "name": "selected", "value": { "value": true } });
                properties.push(selected);
            }
        }
    }

    /// What `session`'s page sends as it does `reactions`, to element
    /// `id`, around `answer`, the command's.
    fn react(
        &mut self,
        session: &str,
        id: i64,
        reactions: Vec<Reaction>,
        answer: Value,
    ) -> Vec<Value> {
        let mut sent = Vec::new();
        let mut held = None;
        for reaction in reactions {
            let sending = match reaction {
                Reaction::Change(nodes) => {
                    if let Some(tab) = self.tab_mut(session) {
                        let url = tab.url.clone();
                        if let Some(site) = self.sites.get_mut(&url) {
                            site.nodes = nodes;
                        }
                    }
                    Vec::new()
                }
                Reaction::Go(url) => self.go(session, &url, true),
                Reaction::Push(url) => self.go_within(session, &url),
                Reaction::NewTab(url) => {
                    let opener = Self::target_of(session).unwrap_or_default();
                    let opener = opener.to_owned();
                    self.open_tab(&url);
                    let mut info = self.info(self.tabs.last().unwrap());
                    info["openerId"] = json!(opener);
                    vec![json!({
                        "method": "Target.targetCreated",
                        "params": { "targetInfo": info },
                    })]
                }
                Reaction::Dialog(kind, message) => {
                    held.get_or_insert(sent.len());
                    vec![Self::dialog(session, &kind, &message)]
                }
                Reaction::Download(name) =>
                    self.download(&name, 1234, 1234, true),
                Reaction::Coming {
                    name,
                    declared,
                    arrived,
                } => self.download(&name, declared, arrived, false),
                Reaction::Chooser if self.catching => vec![json!({
                    "method": "Page.fileChooserOpened",
                    "sessionId": session,
                    "params": {
                        "frameId": "f", "mode": "selectSingle",
                        "backendNodeId": id,
                    },
                })],
                Reaction::Chooser => Vec::new(),
            };
            sent.extend(sending);
        }
        sent.push(answer);
        // What follows a dialog waits for its answer.
        if let Some(at) = held {
            self.held = sent.split_off(at + 1);
        }
        sent
    }

    /// What `session`'s tab sends as its page's script gives it the address
    /// `url` in the same document, which keeps the page and its frames.
    fn go_within(&mut self, session: &str, url: &str) -> Vec<Value> {
        let Some(tab) = self.tab_mut(session) else {
            return Vec::new();
        };
        let from = tab.url.clone();
        tab.url = url.to_owned();
        tab.history.truncate(tab.at + 1);
        tab.history.push(url.to_owned());
        tab.at = tab.history.len() - 1;
        let frame = tab.target.clone();
        if let Some(site) = self.sites.get(&from).cloned() {
            self.sites.insert(url.to_owned(), site);
        }
        if let Some(frames) = self.frames.get(&from).cloned() {
            self.frames.insert(url.to_owned(), frames);
        }
        if let Some(remote) = self.remotes.get(&from).cloned() {
            self.remotes.insert(url.to_owned(), remote);
        }
        vec![json!({
            "method": "Page.navigatedWithinDocument",
            "sessionId": session,
            "params": { "frameId": frame, "url": url },
        })]
    }

    /// What `session`'s tab sends as it goes to `url`, as a link or its
    /// history does: a new document's load, if the page is known. Adds the
    /// address to its history if `new`.
    fn go(&mut self, session: &str, url: &str, new: bool) -> Vec<Value> {
        self.loads += 1;
        let loader = format!("l{}", self.loads);
        let Some(tab) = self.tab_mut(session) else {
            return Vec::new();
        };
        tab.url = url.to_owned();
        tab.loader = loader.clone();
        tab.arrival = Arrival::Loaded;
        tab.scroll = 0;
        tab.remote_scroll = 0;
        if new {
            tab.history.truncate(tab.at + 1);
            tab.history.push(url.to_owned());
            tab.at = tab.history.len() - 1;
        }
        let frame = tab.target.clone();
        let event = |method: &str| {
            json!({
                "method": method,
                "sessionId": session,
                "params": { "frameId": frame },
            })
        };
        let mut sent = vec![event("Page.frameStartedLoading")];
        if let Some((_, frame_url)) = self.remotes.get(url) {
            let remote = Self::remote_session(&frame);
            let info = json!({
                "targetId": remote, "type": "iframe", "title": "",
                "url": frame_url,
            });
            sent.push(json!({
                "method": "Target.attachedToTarget",
                "sessionId": session,
                "params": {
                    "sessionId": remote, "targetInfo": info,
                    "waitingForDebugger": false,
                },
            }));
        }
        sent.extend(Self::loading(session, &frame, &loader));
        sent.push(event("Page.frameStoppedLoading"));
        sent
    }

    /// The events of a download of a file named `name` that begins, of
    /// `declared` bytes, of which `arrived` came, and is done if `done`.
    /// Each has an id of its own, as in Chromium.
    fn download(
        &mut self,
        name: &str,
        declared: u64,
        arrived: u64,
        done: bool,
    ) -> Vec<Value> {
        let mut guid = FakeBrowser::download_id(name);
        if self.begun.contains(&guid) {
            let count = self.begun.len();
            guid = format!("{guid}-{count}");
        }
        self.begun.push(guid.clone());
        let begins = json!({
            "frameId": "f", "guid": guid, "url": "", "suggestedFilename": name,
        });
        let mut progress = json!({
            "guid": guid, "totalBytes": declared, "receivedBytes": arrived,
            "state": if done { "completed" } else { "inProgress" },
        });
        if self.behavior != "allowAndName" {
            progress["receivedBytes"] = json!(0);
            progress["state"] = json!("canceled");
        } else if done {
            let path = format!("{}/{guid}", FakeBrowser::DOWNLOADS);
            progress["filePath"] = json!(path);
        }
        let event =
            |method, params| json!({ "method": method, "params": params });
        vec![
            event("Browser.downloadWillBegin", begins),
            event("Browser.downloadProgress", progress),
        ]
    }

    /// What `target`'s tab sends as it paints: a frame to each screencast
    /// of it that has acknowledged the last, or else one once it does.
    fn paint(&mut self, target: &str) -> Vec<Value> {
        let sessions = self
            .screencasts
            .keys()
            .filter(|session| Self::target_of(session) == Some(target));
        let sessions = sessions.cloned().collect::<Vec<_>>();
        let mut sent = Vec::new();
        for session in sessions {
            let screencast = self.screencasts.get_mut(&session).unwrap();
            match screencast.unacked {
                true => screencast.painted = true,
                false => sent.extend(self.cast_frame(&session)),
            }
        }
        sent
    }

    /// A frame of `session`'s screencast: a JPEG of the viewport, as wide
    /// as the screencast takes. A heavy one has as many bytes past its
    /// picture as `4 * width * (quality + 100)`, so that only one at
    /// quality 15 and 480 wide fits in a frame of the live view.
    fn cast_frame(&mut self, session: &str) -> Option<Value> {
        let screencast = self.screencasts.get_mut(session)?;
        screencast.unacked = true;
        let (width, height) = FakeBrowser::VIEWPORT;
        let shown = screencast.max_width.min(width);
        let mut jpeg = helpers::jpeg(shown, shown * height / width);
        if self.heavy {
            let quality = screencast.quality as usize;
            jpeg.resize(4 * shown as usize * (quality + 100), 0);
        }
        self.frames_sent += 1;
        Some(json!({
            "method": "Page.screencastFrame",
            "sessionId": session,
            "params": {
                "data": STANDARD.encode(jpeg),
                "metadata": {
                    "deviceWidth": width, "deviceHeight": height,
                    "offsetTop": 0, "pageScaleFactor": 1,
                    "scrollOffsetX": 0, "scrollOffsetY": 0,
                    "timestamp": 1.0,
                },
                "sessionId": self.frames_sent,
            },
        }))
    }

    /// The event of `target`'s tab closing.
    fn destroyed(target: &str) -> Value {
        json!({
            "method": "Target.targetDestroyed",
            "params": { "targetId": target },
        })
    }

    /// The event of a dialog of `kind` that says `message`.
    fn dialog(session: &str, kind: &str, message: &str) -> Value {
        json!({
            "method": "Page.javascriptDialogOpening",
            "sessionId": session,
            "params": {
                "url": "", "message": message, "type": kind,
                "hasBrowserHandler": false, "defaultPrompt": "",
            },
        })
    }

    /// The steps of the load of `loader`'s document in `frame`.
    fn loading(session: &str, frame: &str, loader: &str) -> Vec<Value> {
        let steps = ["init", "DOMContentLoaded", "load", "networkAlmostIdle"];
        let step = |name: &str| {
            json!({
                "method": "Page.lifecycleEvent",
                "sessionId": session,
                "params": {
                    "frameId": frame,
                    "loaderId": loader,
                    "name": name,
                    "timestamp": 1.0,
                },
            })
        };
        steps.map(step).to_vec()
    }

    /// What a navigation of `session`'s tab sends: its answer, then the
    /// steps of the new document's load, which an alert holds.
    fn navigate(
        &mut self,
        id: Value,
        session: &str,
        params: &Value,
    ) -> Vec<Value> {
        let url = params["url"].as_str().unwrap_or_default().to_owned();
        if self.downloads.contains(&url) {
            let result = json!({
                "frameId": "f",
                "isDownload": true,
                "errorText": "net::ERR_ABORTED",
            });
            let answer = json!({ "id": id, "result": result });
            let download = Reaction::Download("report.pdf".to_owned());
            return self.react(session, 0, vec![download], answer);
        }
        let known = self.sites.contains_key(&url);
        if self.tab_mut(session).is_none() {
            let error = json!({
                "code": -32000,
                "message": "Session with given id not found",
            });
            return vec![json!({ "id": id, "error": error })];
        }
        if !known {
            self.loads += 1;
            let result = json!({
                "frameId": "f",
                "loaderId": format!("l{}", self.loads),
                "errorText": "net::ERR_NAME_NOT_RESOLVED",
            });
            return vec![json!({ "id": id, "result": result })];
        }

        if self.stalled.contains(&url) {
            self.loads += 1;
            let loader = format!("l{}", self.loads);
            let tab = self.tab_mut(session).unwrap();
            (tab.url, tab.arrival) = (url, Arrival::NotBegun);
            let result = json!({ "frameId": tab.target, "loaderId": loader });
            return vec![json!({ "id": id, "result": result })];
        }

        let mut steps = self.go(session, &url, true);
        let tab = self.tab_mut(session).unwrap();
        let (frame, loader) = (tab.target.clone(), tab.loader.clone());
        let result = json!({ "frameId": frame, "loaderId": loader });
        let mut sent = vec![json!({ "id": id, "result": result })];
        // It crashes its tab once it starts, as its script runs.
        if self.crashing_loads.contains(&url) {
            steps.truncate(2);
            sent.extend(steps);
            sent.push(self.crash_in(session));
            return sent;
        }
        // Its alert opens once it starts, as its script runs.
        if let Some(message) = self.alerts.get(&url) {
            let rest = steps.split_off(2);
            sent.extend(steps);
            sent.push(Self::dialog(session, "alert", message));
            self.held.extend(rest);
            return sent;
        }
        sent.extend(steps);
        sent
    }
}

impl MemoryMachine {
    /// Answers each command with `handler`, which runs under the machine's
    /// lock and so must not call it.
    pub fn on_exec(
        &self,
        handler: impl Fn(&Exec) -> ExecOutput + Send + 'static,
    ) {
        self.0.lock().unwrap().handler = Some(Box::new(handler));
    }

    /// Answers each connection to a port with `handler`, which runs under
    /// the machine's lock and so must not call it. Until then, nothing
    /// listens on any port.
    pub fn on_connect<H>(&self, handler: H)
    where
        H: Fn(u16) -> Result<Connection, MachineError> + Send + 'static,
    {
        self.0.lock().unwrap().connector = Some(Box::new(handler));
    }

    /// The commands run, in order.
    pub fn execs(&self) -> Vec<Exec> {
        self.0.lock().unwrap().execs.clone()
    }

    #[cfg(test)]
    pub(crate) fn file(&self, path: impl AsRef<Path>) -> Option<Vec<u8>> {
        self.0.lock().unwrap().files.get(path.as_ref()).cloned()
    }

    /// Fails each write while `failing`, as a full disk would.
    #[cfg(test)]
    pub(crate) fn fail_writes(&self, failing: bool) {
        self.0.lock().unwrap().failing_writes = failing;
    }
}

#[async_trait]
impl Machine for MemoryMachine {
    async fn ready(&self) -> Result<(), MachineError> {
        Ok(())
    }

    async fn exec(&self, exec: Exec) -> Result<ExecOutput, MachineError> {
        let mut memory = self.0.lock().unwrap();
        let output = match &memory.handler {
            Some(handler) => handler(&exec),
            None => ExecOutput {
                stdout: Vec::new(),
                stderr: Vec::new(),
                status: Some(ExitStatus::Code(0)),
            },
        };
        memory.execs.push(exec);
        Ok(output)
    }

    async fn read(
        &self,
        path: &Path,
        range: Option<Range<u64>>,
    ) -> Result<FileRead, MachineError> {
        let memory = self.0.lock().unwrap();
        let data = memory.files.get(path);
        let data =
            data.ok_or_else(|| MachineError::NotFound(path.to_owned()))?;
        let (len, size) = (data.len(), data.len() as u64);
        let Some(range) = range else {
            let data = data.clone();
            return Ok(FileRead { data, size });
        };
        let clamp = |at: u64| usize::try_from(at).unwrap_or(len).min(len);
        let (start, end) = (clamp(range.start), clamp(range.end));
        let data = data[start..end.max(start)].to_vec();
        Ok(FileRead { data, size })
    }

    async fn write(
        &self,
        path: &Path,
        data: &[u8],
    ) -> Result<(), MachineError> {
        let mut memory = self.0.lock().unwrap();
        if memory.failing_writes {
            let full = "No space left on device".to_owned();
            return Err(MachineError::Other(full));
        }
        memory.files.insert(path.to_owned(), data.to_vec());
        Ok(())
    }

    async fn rename(&self, from: &Path, to: &Path) -> Result<(), MachineError> {
        let mut memory = self.0.lock().unwrap();
        let data = memory.files.remove(from);
        let data =
            data.ok_or_else(|| MachineError::NotFound(from.to_owned()))?;
        memory.files.insert(to.to_owned(), data);
        Ok(())
    }

    async fn connect(&self, port: u16) -> Result<Connection, MachineError> {
        let memory = self.0.lock().unwrap();
        match &memory.connector {
            Some(handler) => handler(port),
            None => Err(MachineError::Other(format!(
                "Can't connect to port {port}: Connection refused"
            ))),
        }
    }
}

/// Element `id`'s node, `role "name"`, over the nodes `children`.
pub fn node(id: usize, role: &str, name: &str, children: &[usize]) -> Value {
    json!({
        "nodeId": id.to_string(),
        "ignored": false,
        "role": { "value": role },
        "name": { "value": name },
        "childIds": children.iter().map(usize::to_string).collect::<Vec<_>>(),
        "backendDOMNodeId": id,
    })
}

mod helpers {
    use super::*;

    /// A grey JPEG of `width` by `height`, made once for each size.
    pub(super) fn jpeg(width: u32, height: u32) -> Vec<u8> {
        static MADE: Mutex<Vec<((u32, u32), Vec<u8>)>> = Mutex::new(Vec::new());
        let mut made = MADE.lock().unwrap();
        if let Some((_, jpeg)) =
            made.iter().find(|(size, _)| *size == (width, height))
        {
            return jpeg.clone();
        }
        let pixels = vec![128; width as usize * height as usize * 3];
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 50)
            .write_image(&pixels, width, height, image::ExtendedColorType::Rgb8)
            .unwrap();
        made.push(((width, height), jpeg.clone()));
        jpeg
    }
}
