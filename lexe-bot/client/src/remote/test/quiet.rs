//! A turn whose model says nothing for a while: when its chat shows
//! `model_quiet`, and what clears it.

use lexe_bot_core::session::{DeltaField, Run, RunState};
use tokio::time::Instant;

use super::*;
use crate::account::AccountState;

/// How long a thinking run goes unheard of before its chat shows quiet.
const QUIET: Duration = Duration::from_millis(AccountState::MODEL_QUIET_MS);

/// How much later than due the tests let the quiet show: the test home
/// sends what it is given every 10 ms.
const LATE: Duration = Duration::from_millis(100);

/// A chat open on an online cloud home, on the test clock, paused.
struct Chat {
    client: Client,
    platform: Arc<TestPlatform>,
    watch: Watch,
    home: HomeId,
    id: ChatId,
    /// What the home sends.
    sends: Arc<Mutex<Vec<ToClient>>>,
}

impl Chat {
    async fn new() -> Self {
        let (client, platform, mut watch) = signed_up().await;
        let home = *platform.servers().homes.keys().next().unwrap();
        let id = a_chat(&client, &platform, &mut watch, home).await;
        let (_, sends) = lexebot_heard(&platform, &client, home);
        watch.until("online", online(home)).await;
        let mut chat = Self {
            client,
            platform,
            watch,
            home,
            id,
            sends,
        };
        chat.open();
        let id = id.to_string();
        let opened = |w: &Watch| w.chat.as_ref().is_some_and(|c| c.id == id);
        chat.watch.until("the chat open", opened).await;
        chat
    }

    fn open(&self) {
        self.client.dispatch(Intent::OpenChat {
            chat: Some(self.id.to_string()),
        });
    }

    /// Has the home send `message`.
    fn send(&self, message: ToClient) {
        self.sends.lock().unwrap().push(message);
    }

    /// Has the home report the chat's run as `state`.
    fn run(&self, state: RunState) {
        self.send(ToClient::Run(self.run_of(state)));
    }

    fn run_of(&self, state: RunState) -> Run {
        Run {
            chat: self.id,
            state,
            error: None,
        }
    }

    /// Has the home report its status, with the chat's run as `state`.
    fn status(&self, state: RunState) {
        self.send(ToClient::Status {
            computer: ComputerState::Ready,
            runs: vec![self.run_of(state)],
            sandbox: None,
            lexebot: None,
            update: None,
            halted: None,
            disk: None,
            changes_files: false,
            checks_writes: false,
            watches_files: false,
            has_trash: false,
            sets_secret_uses: false,
            stops_through: false,
            sets_effort: false,
            selects_model: false,
            shares_files: false,
            enforces_tee_only: false,
            incognito: false,
            no_computer: false,
            privacy_edit: None,
            reaches_outside_tee: false,
            enclaves: None,
        });
    }

    /// Has the home stream a piece of the chat's answer.
    fn delta(&self) {
        self.send(ToClient::Delta {
            chat: self.id,
            item: NodeId::from_array([7; 16]),
            field: DeltaField::Text,
            text: "Well".to_owned(),
        });
    }

    /// Waits until the chat shows quiet, or not, as `shown`.
    async fn until_quiet(&mut self, shown: bool) {
        let what = if shown { "quiet" } else { "not quiet" };
        self.watch.until(what, |w| quiet(w) == shown).await;
    }

    /// Waits until the chat shows quiet, and checks it did so 20 s after
    /// `since`.
    async fn quiet_after(&mut self, since: Instant) {
        self.until_quiet(true).await;
        let after = since.elapsed();
        assert!(QUIET <= after && after < QUIET + LATE, "{after:?}");
    }

    /// Watches the chat for `wait`: whether it showed quiet meanwhile.
    async fn quiet_within(&mut self, wait: Duration) -> bool {
        let shown = Cell::new(false);
        let watching = self.watch.until("nothing", |w| {
            shown.set(shown.get() || quiet(w));
            false
        });
        let _ = tokio::time::timeout(wait, watching).await;
        shown.get()
    }
}

/// Whether the open chat shows quiet.
fn quiet(w: &Watch) -> bool {
    w.chat.as_ref().is_some_and(|chat| chat.model_quiet)
}

/// A thinking run that its home says nothing of for 20 s shows quiet. A
/// status meanwhile, which lists it again, doesn't restart the count. The
/// run ending clears it.
#[tokio::test(start_paused = true)]
async fn shows_a_run_quiet_for_20s() {
    let mut chat = Chat::new().await;
    let thinking = Instant::now();
    chat.run(RunState::Thinking);
    assert!(!chat.quiet_within(QUIET / 2).await);
    chat.status(RunState::Thinking);
    chat.quiet_after(thinking).await;

    chat.run(RunState::Idle);
    chat.until_quiet(false).await;
}

/// A delta restarts the count: one 15 s in shows quiet at 35 s, and one
/// after clears it until 20 s later.
#[tokio::test(start_paused = true)]
async fn counts_from_the_last_delta() {
    let mut chat = Chat::new().await;
    chat.run(RunState::Thinking);
    assert!(!chat.quiet_within(Duration::from_secs(15)).await);
    let delta = Instant::now();
    chat.delta();
    chat.quiet_after(delta).await;

    let delta = Instant::now();
    chat.delta();
    chat.until_quiet(false).await;
    chat.quiet_after(delta).await;
}

/// A run that runs a tool, or waits for an approval, never shows quiet,
/// and clears it. Thinking again, it counts afresh.
#[tokio::test(start_paused = true)]
async fn shows_quiet_only_while_thinking() {
    let mut chat = Chat::new().await;
    chat.run(RunState::Thinking);
    chat.until_quiet(true).await;
    for state in [RunState::Tool, RunState::WaitingApproval] {
        chat.run(state);
        chat.until_quiet(false).await;
        assert!(!chat.quiet_within(2 * QUIET).await, "{state:?}");
    }

    let thinking = Instant::now();
    chat.run(RunState::Thinking);
    chat.quiet_after(thinking).await;
}

/// The session closing clears the quiet, and the status of the session
/// after counts afresh for each run it lists as thinking.
#[tokio::test(start_paused = true)]
async fn counts_afresh_once_the_session_closes() {
    let mut chat = Chat::new().await;
    chat.run(RunState::Thinking);
    chat.until_quiet(true).await;

    chat.platform.servers().lexebots.remove(&chat.home);
    chat.until_quiet(false).await;
    let (_, sends) = lexebot_heard(&chat.platform, &chat.client, chat.home);
    chat.sends = sends;
    chat.watch.until("online again", online(chat.home)).await;
    let status = Instant::now();
    chat.status(RunState::Thinking);
    chat.quiet_after(status).await;
}

/// A chat opened while its run thinks counts from the opening: until then,
/// its home streamed nothing of it to this device.
#[tokio::test(start_paused = true)]
async fn counts_from_the_chat_opening() {
    let mut chat = Chat::new().await;
    chat.client.dispatch(Intent::OpenChat { chat: None });
    chat.watch.until("closed", |w| w.chat.is_none()).await;
    chat.run(RunState::Thinking);
    tokio::time::sleep(QUIET / 2).await;

    let opened = Instant::now();
    chat.open();
    assert!(!chat.quiet_within(QUIET - LATE).await);
    chat.quiet_after(opened).await;
}

#[cfg(feature = "fake")]
mod fake {
    use super::*;
    use crate::fake::Scenario;

    /// In the fake's `model_quiet`, a turn's chat shows quiet once its model
    /// has said nothing for 20 s, until its answer streams, which ends the
    /// turn as usual.
    #[tokio::test(start_paused = true)]
    async fn fakes_a_quiet_model() {
        let scenario = Scenario::ModelQuiet;
        let client = Client::fake(device(), scenario, Pays::Here, false);
        let mut watch = Watch::new(&client);
        watch.until("ready", Watch::ready).await;
        let sent = Instant::now();
        client.dispatch(Intent::Send {
            chat: None,
            text: "A quick one".to_owned(),
            model: None,
            effort: None,
            names_effort: false,
            attachments: Vec::new(),
            bot: None,
        });
        watch.until("quiet", quiet).await;
        assert!(sent.elapsed() >= QUIET, "{:?}", sent.elapsed());

        let run = |w: &Watch| w.chat.as_ref().map(|chat| chat.run);
        watch.until("answering", |w| !quiet(w)).await;
        assert_eq!(run(&watch), Some(RunView::Thinking));
        watch
            .until("answered", |w| run(w) == Some(RunView::Idle))
            .await;
        assert!(!quiet(&watch));
    }
}
