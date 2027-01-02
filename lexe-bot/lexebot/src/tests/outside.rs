//! A cloud home sends a chat on a model outside a TEE straight to the
//! model's provider, while the account's lock is off, and nothing else.

use std::path::Path;

use async_trait::async_trait;
use lexe_bot_agent::{
    provider::openai::OpenAi, test_utils::endpoint::Reply, tools::Tool,
};
use lexe_bot_core::{
    api::BotErrorKind,
    enclave::PrivacyLevel,
    log::{ModelTarget, Privacy, PrivacyChange},
    outside::{OutsideModel, OutsideProvider},
    session::{IncognitoOutcome, IncognitoRefusal, ToHome},
};
use reqwest::StatusCode;
use secrecy::SecretString;
use serde_json::{Value, json};

use super::{rollback::status, *};
use crate::{
    agent::{Site, Watch, Wiring},
    log::HomeLog,
    outside, privacy,
    run::ReleaseGates,
    sandbox::Walls,
    start::Search,
    tap::{Connect, Tap},
    test_utils::{Lines, backend::OutsideCall, search::FakeSearch},
};

const OUTSIDE: &str = OutsideModel::ALL[0].id;
const TEE: &str = "glm-5.3";

const NO_KEY: &str = "Couldn't get access to this model. Try again in a \
                      moment, or choose another model.";
const NOT_OFFERED: &str =
    "This model isn't available now. Choose another model.";

/// A cloud home's world, with a provider on each of its two routes.
struct TwoRoutes {
    world: World,
    /// The route to the enclaves.
    first: ScriptedEndpoint,
    outside: ScriptedEndpoint,
    gates: fn() -> ReleaseGates,
}

/// A [`TapWiring`] whose outside provider is the endpoint at the URL.
struct OutsideWiring(TapWiring, String);

impl TwoRoutes {
    /// An account whose lock is off, and whose outside provider answers with
    /// `replies`.
    async fn unlocked(replies: impl IntoIterator<Item = Reply>) -> Self {
        let mut home = Self::locked(replies).await;
        home.edit(PrivacyChange::TeeOnly(false));
        home
    }

    async fn locked(replies: impl IntoIterator<Item = Reply>) -> Self {
        let mut world = World::new(HomeKind::Cloud).await;
        let mut provider = models::provider(TEE, &[TEE]);
        provider.levels.insert(TEE.into(), PrivacyLevel::Tee);
        world.backend.set_provider(provider);
        let first = ScriptedEndpoint::start([]).await;
        first.set_aside(test_utils::is_title);
        world.account.provider_url = first.url().to_owned();
        Self {
            world,
            first,
            outside: ScriptedEndpoint::start(replies).await,
            gates: open_gates,
        }
    }

    async fn start(&self) -> Running {
        self.start_from(self.world.start_config().await).await
    }

    async fn start_from(&self, start: Start) -> Running {
        let gates = (self.gates)();
        Running::start_with_gates(start, &self.wiring(), gates, None)
            .await
            .unwrap()
    }

    fn wiring(&self) -> OutsideWiring {
        let tapped = TapWiring {
            computer: self.world.computer(),
            sites: Reach::Public,
        };
        OutsideWiring(tapped, self.outside.url().to_owned())
    }

    fn edit(&mut self, change: PrivacyChange) {
        let after = self.world.model().privacy().revision;
        let edit = Body::Privacy(Privacy::V1 { after, change });
        self.world.device.write(&self.world.backend, edit);
    }

    /// Asks for a new chat on `model`, which may go outside if `confirmed`.
    fn new_chat(
        &mut self,
        chat: ChatId,
        model: Option<&str>,
        confirmed: bool,
    ) -> RecordRef {
        let request = Request::NewChat {
            chat,
            text: "hi".to_owned(),
            attachments: Vec::new(),
            model: model.map(ModelId::from),
            effort: None,
            names_effort: false,
            tz: None,
            opening: None,
            outside_confirmed: confirmed,
        };
        self.world.request(None, request)
    }

    /// Asks for a new chat outside, as its person confirmed it.
    fn new_outside_chat(&mut self, chat: ChatId) -> RecordRef {
        self.new_chat(chat, Some(OUTSIDE), true)
    }

    async fn done(&self, re: RecordRef) {
        self.world.answered(re).await;
        assert_eq!(self.world.outcome(re), Some(Outcome::Done));
    }

    async fn refused(&self, re: RecordRef, why: &str) {
        self.world.answered(re).await;
        let message = why.to_owned();
        let refused = Outcome::Failed { message };
        assert_eq!(self.world.outcome(re), Some(refused));
    }

    /// Checks that nothing reached the outside provider, nor a key for it
    /// the home.
    fn assert_nothing_outside(&self) {
        assert_eq!(self.outside.requests(), [] as [Value; 0]);
        assert_eq!(self.world.backend.outside_calls(), []);
    }

    /// Checks that nothing but titles took the route to the enclaves.
    fn assert_nothing_first(&self) {
        assert_eq!(self.first.requests(), [] as [Value; 0]);
    }

    /// The calls for the outside route's key so far: whether each asked for
    /// it, or gave it back.
    fn asks(&self) -> Vec<bool> {
        let calls = self.world.backend.outside_calls();
        calls.iter().map(is_ask).collect()
    }

    /// Waits until the outside route's key was called for `calls` times.
    async fn until_asks(&self, calls: usize) -> Vec<bool> {
        let calls = self.world.backend.wait_outside_calls(calls);
        let calls = tokio::time::timeout(PATIENCE, calls).await.unwrap();
        calls.iter().map(is_ask).collect()
    }

    /// Waits until the outside provider got `count` requests.
    async fn until_sent(&self, count: usize) {
        let sent = || (self.outside.requests().len() >= count).then_some(());
        self.world.until("the outside request", |_| sent()).await;
    }
}

#[async_trait]
impl Wiring for OutsideWiring {
    fn connect(&self, url: &str) -> Connect {
        self.0.connect(url)
    }

    fn connect_outside(&self) -> outside::Connect {
        let url = self.1.clone();
        Arc::new(move |_: OutsideProvider, key: &str| {
            let key = SecretString::new(key.to_owned());
            Arc::new(OpenAi::new(&url, Some(key)))
        })
    }

    async fn walls(
        &self,
        dir: &Path,
        proxy: Option<&Path>,
    ) -> anyhow::Result<Walls> {
        self.0.walls(dir, proxy).await
    }

    fn harness(
        &self,
        tap: Arc<Tap>,
        tools: Vec<Arc<dyn Tool>>,
        site: &Site,
        bots: bool,
    ) -> Arc<dyn Agent> {
        self.0.harness(tap, tools, site, bots)
    }

    fn computer(&self, site: &Site) -> (Arc<dyn Computer>, Option<Watch>) {
        self.0.computer(site)
    }
}

fn open_gates() -> ReleaseGates {
    ReleaseGates {
        accept_choices: true,
        enforce_tee_only: true,
        ..ReleaseGates::default()
    }
}

fn is_ask(call: &OutsideCall) -> bool {
    matches!(call, OutsideCall::Ask(_))
}

/// Whether the home tells its clients that it reaches outside models.
fn reaches_outside_tee(running: &Running) -> bool {
    match status(running) {
        (
            ToClient::Status {
                reaches_outside_tee,
                ..
            },
            _,
        ) => reaches_outside_tee,
        (other, _) => panic!("{other:?}"),
    }
}

/// Waits until `watcher` is streamed some of an answer.
async fn answer_begins(watcher: &mut Watcher) {
    let begins = async {
        while watcher.streamed().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let begun = tokio::time::timeout(PATIENCE, begins).await;
    assert!(begun.is_ok(), "No answer began");
}

#[tokio::test]
async fn a_locked_account_sends_nothing_outside() {
    let mut home = TwoRoutes::locked([]).await;
    let running = home.start().await;
    assert!(reaches_outside_tee(&running));
    for confirmed in [false, true] {
        let asked = home.new_chat(chat_id(), Some(OUTSIDE), confirmed);
        home.refused(asked, privacy::TEE_ONLY).await;
    }
    running.stop().await;
    home.assert_nothing_outside();
    home.assert_nothing_first();
}

/// A closed gate leaves an outside model as unknown as it was.
#[tokio::test]
async fn a_closed_gate_has_no_outside_route() {
    let mut home = TwoRoutes::unlocked([]).await;
    home.gates = ReleaseGates::default;
    let running = home.start().await;
    assert!(!reaches_outside_tee(&running));
    let asked = home.new_outside_chat(chat_id());
    home.refused(asked, models::UNAVAILABLE).await;
    running.stop().await;
    home.assert_nothing_outside();
    home.assert_nothing_first();
}

/// A release opens the outside route, and takes a relock, only if its start
/// says so.
#[tokio::test]
async fn a_start_opens_the_outside_route() {
    for open in [false, true] {
        let mut home = TwoRoutes::unlocked([Reply::text("Hi")]).await;
        let mut start = home.world.start_config().await;
        start.outside_route = open;
        let running = Running::start(start, &home.wiring()).await.unwrap();
        assert_eq!(reaches_outside_tee(&running), open);

        let asked = home.new_outside_chat(chat_id());
        if open {
            home.done(asked).await;
            assert_eq!(home.outside.requests().len(), 1);
        } else {
            home.refused(asked, models::UNAVAILABLE).await;
            home.assert_nothing_outside();
        }
        home.assert_nothing_first();

        let (_, relock, _) = home.world.device.relock();
        relocks::send(&running, &relock);
        let waiting = Vec::from_iter(open.then_some(relock));
        assert_eq!(running.home.log.relocks().0, waiting);
        running.stop().await;
    }
}

/// Each request of an outside chat reaches the outside provider alone, with
/// what SPEC section 8 asks of it, and its key goes nowhere else.
#[tokio::test]
async fn an_outside_chat_takes_the_outside_route_alone() {
    const SAVED: &str = "The user keeps bees";
    let shell = [("c1", "shell", r#"{"command":"ls"}"#)];
    let replies = [Reply::calls("I'll look.", &shell), Reply::text("Done")];
    let mut home = TwoRoutes::unlocked(replies).await;
    routines::auto_settings(&mut home.world);
    memory::set_memory(&mut home.world, SAVED);
    let key = home.world.backend.outside().key;
    let (lines, _capture) = Lines::capture();
    let running = home.start().await;

    let chat = chat_id();
    let asked = home.new_outside_chat(chat);
    home.done(asked).await;
    let requests = home.outside.requests();
    assert_eq!(requests.len(), 2);
    for request in &requests {
        assert_eq!(request["model"], OUTSIDE);
        assert_eq!(request["max_tokens"], 16_384);
        let provider = json!({ "min_privacy": "zdr", "usage": "credits" });
        assert_eq!(request["provider"], provider);
        for name in ["prompt_cache_key", "user_cache_secret", "user"] {
            assert_eq!(request.get(name), None, "{name}");
        }
        let tools = request["tools"].as_array().unwrap();
        assert!(tools.iter().all(|tool| tool["type"] == "function"));
        let body = request.to_string();
        assert!(!body.contains("cache_control"));
        // The person didn't share the memory with such a model.
        assert!(!body.contains(SAVED));
    }
    assert_eq!(home.outside.keys(), vec![Some(key.clone()); 2]);
    assert_eq!(home.asks(), [true]);
    assert_eq!(home.world.chat_levels(chat), [Some(PrivacyLevel::Zdr)]);

    assert_ne!(running.home.tap.key(), key);
    let execs = home.world.computer.execs();
    let values = execs.iter().flat_map(|exec| &exec.env);
    assert!(!execs.is_empty());
    assert!(values.map(|(_, value)| value).all(|value| *value != key));
    running.stop().await;
    home.assert_nothing_first();
    let lines = lines.lines();
    assert!(!lines.is_empty());
    assert!(!lines.iter().any(|line| line.contains(&key)));
}

/// What isn't a turn of an outside chat goes to the enclaves with their
/// key: its title, its prefills and its web searches.
#[tokio::test]
async fn an_outside_chats_side_requests_stay_in_tees() {
    let query = r#"{"query":"quokka diet"}"#;
    let search = [("c1", "web_search", query)];
    let replies = [
        Reply::calls("I'll search.", &search),
        Reply::text("Leaves"),
        Reply::text("Grass"),
    ];
    let mut home = TwoRoutes::unlocked(replies).await;
    let key = home.world.backend.outside().key;
    let server = FakeSearch::start().await;
    let mut start = home.world.start_config().await;
    start.search = Some(Search::Host(Some(server.url.clone())));
    let running = home.start_from(start).await;
    home.first.push_aside([Reply::text("Quokkas")]);

    let chat = chat_id();
    let asked = home.new_outside_chat(chat);
    home.done(asked).await;
    let searches = server.searches();
    assert_eq!(searches.len(), 1);
    assert_eq!(searches[0].key, running.home.tap.key());
    assert_ne!(searches[0].key, key);

    home.world
        .until("the title", |model| {
            (model.chat(&chat)?.title == "Quokkas").then_some(())
        })
        .await;
    let titles = home.first.asides();
    assert_eq!(titles.len(), 1);
    assert_eq!(titles[0]["model"], TEE);

    let (_, client) = status(&running);
    running.home.take(client, ToHome::Typing { chat });
    let asked = home.world.send(chat, "And what else?");
    home.done(asked).await;
    running.stop().await;
    assert_eq!(home.outside.requests().len(), 3);
    let first = home.first.requests();
    assert!(first.iter().all(|request| request["model"] == TEE));
}

/// A chat too long for its outside host is compacted there.
#[tokio::test]
async fn an_outside_chat_too_long_for_its_host_is_compacted() {
    let too_long = json!({ "error": {
        "message": "prompt is too long: 1000001 tokens > 1000000 maximum",
    } });
    let replies = [
        Reply::text("Hello"),
        Reply::Status(400, too_long.to_string()),
        Reply::text("They greeted each other"),
        Reply::text("After compaction"),
    ];
    let mut home = TwoRoutes::unlocked(replies).await;
    let running = home.start().await;
    let chat = chat_id();
    let asked = home.new_outside_chat(chat);
    home.done(asked).await;
    let asked = home.world.send(chat, "Go on");
    home.done(asked).await;
    running.stop().await;
    let requests = home.outside.requests();
    assert_eq!(requests.len(), 4);
    assert!(requests.iter().all(|request| request["model"] == OUTSIDE));
    home.assert_nothing_first();
}

/// An answer that began when the lock turns on goes on to its end. Then the
/// home gives the key back, and sends nothing more.
#[tokio::test]
async fn a_lock_lets_an_answer_end_and_stops_the_next_request() {
    for by_relock in [false, true] {
        let replies = [Reply::held("First", " and last")];
        let mut home = TwoRoutes::unlocked(replies).await;
        let running = home.start().await;
        let chat = chat_id();
        let mut watcher = Watcher::new(&running, chat);
        let asked = home.new_outside_chat(chat);
        answer_begins(&mut watcher).await;

        if by_relock {
            let (_, relock, _) = home.world.device.relock();
            relocks::send(&running, &relock);
        } else {
            home.edit(PrivacyChange::TeeOnly(true));
            home.world.read_by(&running).await;
        }
        assert_eq!(home.asks(), [true]);
        home.outside.release();
        home.done(asked).await;
        let path = ["user: hi", "assistant: First and last"];
        home.world.path_is(chat, &path).await;
        assert_eq!(home.until_asks(2).await, [true, false]);

        let asked = home.world.send(chat, "Go on");
        home.refused(asked, privacy::TEE_ONLY).await;
        assert_eq!(home.outside.requests().len(), 1);
        running.stop().await;
        assert_eq!(home.asks(), [true, false]);
        home.assert_nothing_first();
    }
}

/// A lock cuts off a request that has no answer yet.
#[tokio::test]
async fn a_lock_cuts_off_a_request_without_an_answer() {
    let replies = [Reply::HeldStatus(503, "{}".to_owned())];
    let mut home = TwoRoutes::unlocked(replies).await;
    let running = home.start().await;
    let asked = home.new_outside_chat(chat_id());
    home.until_sent(1).await;
    home.edit(PrivacyChange::TeeOnly(true));
    home.refused(asked, privacy::TEE_ONLY).await;
    home.outside.release();
    running.stop().await;
    assert_eq!(home.outside.requests().len(), 1);
    assert_eq!(home.asks(), [true, false]);
}

/// A stop gives the key back, whether an answer ended or is cut off.
#[tokio::test]
async fn a_homes_stop_gives_the_key_back() {
    for reply in [Reply::text("Hello"), Reply::stall("Hel")] {
        let ends = matches!(reply, Reply::Stream(_));
        let mut home = TwoRoutes::unlocked([reply]).await;
        let running = home.start().await;
        let chat = chat_id();
        let mut watcher = Watcher::new(&running, chat);
        let asked = home.new_outside_chat(chat);
        answer_begins(&mut watcher).await;
        if ends {
            home.done(asked).await;
        }
        assert_eq!(home.asks(), [true]);
        running.stop().await;
        assert_eq!(home.asks(), [true, false]);
    }
}

/// A home killed just after it took a relock still waits for it, though the
/// log doesn't show it.
#[tokio::test]
async fn a_relock_outlasts_a_kill() {
    let mut home = TwoRoutes::unlocked([]).await;
    let running = home.start().await;
    let (re, relock, _) = home.world.device.relock();
    relocks::send(&running, &relock);
    relocks::acts_on(&home.world, &running, re).await;
    drop(running);

    let running = home.start().await;
    let asked = home.new_outside_chat(chat_id());
    home.refused(asked, privacy::TEE_ONLY).await;
    running.stop().await;
    home.assert_nothing_outside();
}

/// A server that takes back the record that turned the lock on gets nothing
/// for it.
#[tokio::test]
async fn a_log_rolled_back_past_the_lock_sends_nothing_outside() {
    let mut home = TwoRoutes::unlocked([]).await;
    let running = home.start().await;
    home.world.prompt_saved(&running).await;
    home.edit(PrivacyChange::TeeOnly(true));
    let lock = home.world.backend.log().len() as u64;
    home.world
        .until("the mark of the lock", |_| {
            (rollback::marked(&home.world) >= Some(lock)).then_some(())
        })
        .await;
    drop(running);

    let backend = &home.world.backend;
    backend.truncate(backend.log().len() - 1);
    assert!(!home.world.model().privacy().tee_only);
    home.new_outside_chat(chat_id());
    let running = home.start().await;
    let log = &running.home.log;
    let why = home.world.until("the halt", |_| log.halted()).await;
    assert_eq!(why, HomeLog::CHANGED_LOG);
    running.stop().await;
    home.assert_nothing_outside();
    home.assert_nothing_first();
}

/// The server may have withheld the record that is missing, and it may have
/// turned the lock on.
#[tokio::test]
async fn a_gap_in_a_devices_count_sends_nothing_outside() {
    let mut home = TwoRoutes::unlocked([]).await;
    let running = home.start().await;
    home.world.device.seal(Body::Delete { chat: chat_id() });
    let asked = home.new_outside_chat(chat_id());
    let why = "A change from one of your devices is missing from this \
               account's history, so lexe.bot can't use models outside a \
               TEE. Choose a TEE model.";
    home.refused(asked, why).await;
    running.stop().await;
    home.assert_nothing_outside();
}

/// A new chat goes outside only if its own request names the model and says
/// that its person confirmed it. The account's default never takes it there.
#[tokio::test]
async fn a_new_chat_goes_outside_only_if_its_request_says_so() {
    let mut home = TwoRoutes::unlocked([]).await;
    home.first.push([Reply::text("Hi"), Reply::text("Hi")]);
    let settings = models::settings(Some(OUTSIDE));
    home.world.device.write(&home.world.backend, settings);
    let running = home.start().await;
    for confirmed in [false, true] {
        let chat = chat_id();
        let asked = home.new_chat(chat, None, confirmed);
        home.done(asked).await;
        assert_eq!(home.world.chat_levels(chat), [Some(PrivacyLevel::Tee)]);
    }
    let asked = home.new_chat(chat_id(), Some(OUTSIDE), false);
    let why = "Confirm that this chat may go outside a TEE, then send it \
               again.";
    home.refused(asked, why).await;
    running.stop().await;
    home.assert_nothing_outside();
    let first = home.first.requests();
    assert_eq!(first.len(), 2);
    assert!(first.iter().all(|request| request["model"] == TEE));
}

/// No one confirms a routine's chat, so it stays in the enclaves.
#[tokio::test]
async fn a_routines_new_chat_stays_in_tees() {
    let mut home = TwoRoutes::unlocked([]).await;
    home.first.push([Reply::text("Watered")]);
    let settings = models::settings(Some(OUTSIDE));
    home.world.device.write(&home.world.backend, settings);
    let schedule = routines::daily_far_off();
    let routine = routines::routine(home.world.home, schedule, "Water");
    let id = routine.id;
    let body = Body::Routine { routine, re: None };
    home.world.write_as_home(vec![body]);
    let running = home.start().await;
    let run = Request::RunRoutine { routine: id };
    let asked = home.world.request(None, run);
    home.done(asked).await;
    let chat = home
        .world
        .until("the routine's chat", |model| {
            routines::chat_starting(model, "Water")
        })
        .await;
    home.world
        .path_is(chat, &["user: Water", "assistant: Watered"])
        .await;
    running.stop().await;
    home.assert_nothing_outside();
    assert_eq!(home.first.requests()[0]["model"], TEE);
}

/// A routine goes outside in a chat that its person took there, while the
/// lock is off.
#[tokio::test]
async fn a_routine_in_an_outside_chat_goes_there_until_the_lock() {
    let replies = [Reply::text("Hello"), Reply::text("Watered")];
    let mut home = TwoRoutes::unlocked(replies).await;
    let running = home.start().await;
    let chat = chat_id();
    let asked = home.new_outside_chat(chat);
    home.done(asked).await;
    let schedule = routines::daily_far_off();
    let mut routine = routines::routine(home.world.home, schedule, "Water");
    routine.chat = Some(chat);
    let save = Request::Routine(routine.clone());
    let saved = home.world.request(None, save);
    home.world.answered(saved).await;

    let run = routines::run_by_hand(&mut home.world, &routine).await;
    home.done(run.re).await;
    let path = [
        "user: hi",
        "assistant: Hello",
        "user: Water",
        "assistant: Watered",
    ];
    home.world.path_is(chat, &path).await;
    let requests = home.outside.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1]["model"], OUTSIDE);

    home.edit(PrivacyChange::TeeOnly(true));
    home.world.read_by(&running).await;
    let run = Request::RunRoutine {
        routine: routine.id,
    };
    let asked = home.world.request(None, run);
    home.refused(asked, privacy::TEE_ONLY).await;
    running.stop().await;
    assert_eq!(home.outside.requests().len(), 2);
    home.assert_nothing_first();
}

/// A server whose default is an outside model starts no chat on it.
#[tokio::test]
async fn the_servers_outside_default_starts_no_chat() {
    let mut home = TwoRoutes::unlocked([]).await;
    let mut provider = models::provider(OUTSIDE, &[TEE, OUTSIDE]);
    provider.levels.insert(TEE.into(), PrivacyLevel::Tee);
    provider.levels.insert(OUTSIDE.into(), PrivacyLevel::Zdr);
    home.world.backend.set_provider(provider);
    let running = home.start().await;
    for confirmed in [false, true] {
        let asked = home.new_chat(chat_id(), None, confirmed);
        home.refused(asked, NOT_OFFERED).await;
    }
    running.stop().await;
    home.assert_nothing_outside();
    home.assert_nothing_first();
}

/// A chat that stayed in the enclaves, as one without a level did, goes
/// outside only once its person chooses the model for it.
#[tokio::test]
async fn a_chat_from_the_enclaves_goes_outside_only_by_a_choice() {
    for level in [None, Some(PrivacyLevel::Tee)] {
        let mut home = TwoRoutes::unlocked([Reply::text("Outside")]).await;
        let chat = chat_id();
        let old = models::old_chat(&home.world, chat, OUTSIDE, level);
        home.world.write_as_home(vec![old]);
        let running = home.start().await;
        let asked = home.world.send(chat, "Go on");
        let why = "This chat has stayed in TEEs. To go on outside a TEE, \
                   choose the model for this chat again, or start a new chat.";
        home.refused(asked, why).await;
        home.assert_nothing_outside();

        let target = ModelTarget::ZdrConfirmed(OUTSIDE.into());
        let choice = selections::selection(&home.world, chat, target);
        let chosen = home.world.device.write(&home.world.backend, choice);
        home.done(chosen).await;
        let asked = home.world.send(chat, "Go on");
        home.done(asked).await;
        running.stop().await;
        assert_eq!(home.outside.requests().len(), 1);
        home.assert_nothing_first();
    }
}

/// A home without its computer keeps no mark of its log, so it has no
/// outside route.
#[tokio::test]
async fn a_home_without_its_computer_sends_nothing_outside() {
    let mut home = TwoRoutes::unlocked([]).await;
    home.world.has_computer = false;
    let running = home.start().await;
    assert!(!reaches_outside_tee(&running));
    chat_only::vouch(&running, None);
    let asked = home.new_outside_chat(chat_id());
    let why = "Models outside a TEE need the cloud computer, which isn't \
               running now. Choose a TEE model.";
    home.refused(asked, why).await;
    running.stop().await;
    home.assert_nothing_outside();
    home.assert_nothing_first();
}

/// The server's reason for giving no key reaches the person.
#[tokio::test]
async fn a_turn_without_a_key_says_why() {
    let no_credit = "The account's credit is too little for this model. Add \
                     credits, or choose another model.";
    let mut home = TwoRoutes::unlocked([]).await;
    let running = home.start().await;
    for (status, kind, why) in [
        (StatusCode::CONFLICT, BotErrorKind::NoCredit, no_credit),
        (StatusCode::NOT_FOUND, BotErrorKind::NotFound, NOT_OFFERED),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            BotErrorKind::Server,
            NO_KEY,
        ),
    ] {
        home.world.backend.set_outside(Err((status, kind)));
        let asked = home.new_outside_chat(chat_id());
        home.refused(asked, why).await;
    }
    running.stop().await;
    assert_eq!(home.outside.requests(), [] as [Value; 0]);
    home.assert_nothing_first();
}

/// An incognito chat stays on the enclaves' route, which never sees the id
/// of an outside model.
#[tokio::test]
async fn an_incognito_chat_takes_no_outside_model() {
    let mut home = TwoRoutes::unlocked([]).await;
    home.gates = || ReleaseGates {
        incognito: true,
        ..open_gates()
    };
    let running = home.start().await;
    home.world.prompt_saved(&running).await;
    home.world.read_by(&running).await;
    let mut device = incognito::connect(&home.world, true).await;
    assert!(incognito::capable(&mut device).await);
    let author = home.world.device.writer;
    let (mut run, user) = incognito::open_turn(&running.home, author);
    run.model = OUTSIDE.into();
    run.privacy.level = PrivacyLevel::Zdr;
    incognito::run_path(&mut device, &run, &[user]).await;
    let why = IncognitoRefusal::Model;
    incognito::finished(&mut device, IncognitoOutcome::Failed { why }).await;
    running.stop().await;
    home.assert_nothing_outside();
    home.assert_nothing_first();
}
