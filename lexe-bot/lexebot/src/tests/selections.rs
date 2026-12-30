//! Signed selections, the HomeLog writer and closed-gate home startup.

use std::fs;

use lexe_bot_core::{
    api::{BotErrorKind, Provider},
    enclave::PrivacyLevel,
    ids::RoutineId,
    log::{
        Gate, ModelSelection, ModelTarget, Privacy, PrivacyChange, RoutineRun,
    },
};
use reqwest::StatusCode;

use super::{paired::refused, refusals::ack, rollback::status, *};
use crate::{
    backend::Backend,
    log::{self, HomeLog, Reader, Replica},
    pairing::Pairing,
    start::{Limits, MachineFiles},
};

fn open(world: &World) -> Arc<HomeLog> {
    let account = &world.account;
    let agent = account.agent_secret().derive_agent_key_pair();
    let backend = Backend::new(&world.backend.url, agent);
    let key = account.log_key();
    let pk = *account.account_key().public_key();
    let reader = match world.kind {
        HomeKind::Cloud => Reader::Cloud(log::Gate::Devices),
        HomeKind::Machine => {
            let dir = world.dir.path();
            let replica =
                Replica::open(&dir.join(MachineFiles::REPLICA), &key, &pk);
            let pairing = Pairing::open(&dir.join(MachineFiles::PAIRED));
            Reader::Machine(
                replica.unwrap(),
                Arc::new(Mutex::new(pairing.unwrap())),
            )
        }
        HomeKind::Unknown => unreachable!(),
    };
    HomeLog::new(
        world.home.into(),
        account.home_key(&world.home, world.kind),
        key,
        pk,
        Arc::new(backend),
        reader,
        Limits::default(),
    )
}

fn selection(world: &World, chat: ChatId, target: ModelTarget) -> Body {
    let model = world.model();
    let context = model.selection_context(&chat).unwrap();
    Body::Request {
        home: model.chat(&chat).unwrap().home,
        chat: Some(chat),
        request: Request::SelectModel {
            intent: Some(ModelSelection {
                target,
                selection: context.selection,
                history: context.history,
                privacy: context.privacy,
            }),
        },
        run: None,
        trial: None,
    }
}

/// Lists an exact TEE model through the cloud fixture's loopback route.
fn offered() -> Provider {
    let mut listing = models::provider("a", &["a", "b"]);
    listing.levels.insert(ModelId::from("b"), PrivacyLevel::Tee);
    listing
}

/// Waits for the home to apply the exact log position.
async fn replayed(running: &Running, seq: u64) {
    let mut applied = running.home.log.subscribe();
    tokio::time::timeout(PATIENCE, applied.wait_for(|end| *end >= seq))
        .await
        .unwrap()
        .unwrap();
}

/// Gives a computerless home a mark and waits for its prompt to replay.
async fn checked_start(world: &World, running: &Running) {
    let log = &running.home.log;
    let seq = log.read(Model::seq);
    log.vouch(Some(test_utils::seen(&world.backend, &world.account, seq)));
    if !log.read(|model| model.prompt(&world.home).is_some()) {
        replayed(running, seq + 1).await;
        assert!(log.read(|model| model.prompt(&world.home).is_some()));
    }
}

/// Starts the real dispatch and writer with the model choice gate open.
pub(super) async fn start_accepting(
    world: &World,
    harness: Arc<ScriptedHarness>,
) -> Running {
    let wiring = world.wiring(harness);
    Running::start_with_choices(world.start_config().await, &wiring, true)
        .await
        .unwrap()
}

/// Only an open gate with a conditional writer advertises model choices.
#[tokio::test]
async fn status_advertises_a_conditional_choice_writer() {
    for (gate, backend) in [(false, true), (true, false), (true, true)] {
        let world = World::without_computer().await;
        if !backend {
            world.backend.lack_append_if();
        }
        let running = if gate {
            let harness = Arc::new(ScriptedHarness::new(Vec::new()));
            start_accepting(&world, harness).await
        } else {
            world.start(Vec::new()).await.0
        };
        let (status, _) = status(&running);
        let ToClient::Status { selects_model, .. } = status else {
            panic!("Expected a status");
        };
        assert_eq!(selects_model, gate && backend);
        running.stop().await;
    }
}

/// A device can write ahead of a closed gate's ordinary refusal.
#[tokio::test]
async fn a_closed_gate_refuses_without_probing_or_guarding() {
    let mut world = World::without_computer().await;
    world.backend.set_provider(offered());
    let chat = chat_id();
    world.write_as_home(vec![models::old_chat(&world, chat, "a", None)]);
    let (running, harness) = world.start(Vec::new()).await;
    checked_start(&world, &running).await;

    let fake = &world.backend;
    let ordinary = fake.ordinary_calls();
    fake.hold_after(fake.appended());
    let re = choose_b(&mut world, chat);
    let seq = world.model().seq();
    tokio::time::timeout(PATIENCE, world.backend.wait_held())
        .await
        .unwrap();

    let mut prompt = running.home.prompt.clone();
    prompt.system.push_str("Queued behind the refusal.");
    let queued = running
        .home
        .log
        .queue(vec![Body::Prompt(prompt.clone())])
        .await
        .unwrap();
    assert_eq!(running.home.log.waiting(), 1);
    world.device.write(
        &world.backend,
        Body::Privacy(Privacy::V1 {
            after: None,
            change: PrivacyChange::TeeOnly(false),
        }),
    );
    replayed(&running, seq + 1).await;
    world.backend.release();

    tokio::time::timeout(PATIENCE, queued)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(ack(&world, re), refused(running.home.too_old()));
    assert_eq!(world.model().prompt(&world.home), Some(&prompt));
    assert_eq!(world.chat_records(chat).len(), 1);
    assert!(harness.turns().is_empty());
    assert!(running.home.log.halted().is_none());
    assert_eq!(world.backend.append_if_probes(), 0);
    assert!(world.backend.guarded_calls().is_empty());
    assert_eq!(world.backend.ordinary_calls(), ordinary + 2);
    world.assert_clean().await;
    running.stop().await;
}

/// The idle lane commits and replays a pair without starting a turn.
#[tokio::test]
async fn a_running_home_applies_the_exact_tee_choice() {
    let mut world = World::without_computer().await;
    world.backend.set_provider(offered());
    let chat = chat_id();
    world.write_as_home(vec![models::old_chat(&world, chat, "a", None)]);
    let harness = Arc::new(ScriptedHarness::new(vec![vec![say("Done")]]));
    let running = start_accepting(&world, harness.clone()).await;
    checked_start(&world, &running).await;
    tokio::time::pause();

    let body = selection(&world, chat, ModelTarget::Tee("b".into()));
    let re = world.device.write(&world.backend, body);
    let seq = world.model().seq();
    replayed(&running, seq + 2).await;
    let posts = world.backend.guarded_calls();
    assert_eq!(posts.len(), 1);
    assert_eq!((posts[0].after, posts[0].records.len()), (seq, 2));
    assert_eq!(ack(&world, re), Some(Outcome::Done));
    let revision = world.chat_records(chat).last().unwrap().as_ref();
    running.home.log.read(|model| {
        let (request, intent) =
            model.selection_result(&chat, &revision).unwrap();
        assert_eq!(request, re);
        assert_eq!(intent.target, ModelTarget::Tee("b".into()));
    });
    assert!(harness.turns().is_empty());
    let send = world.send(chat, "Continue");
    world.answered(send).await;
    assert_eq!(ack(&world, send), Some(Outcome::Done));
    let turns = harness.turns();
    let [turn] = turns.as_slice() else {
        panic!("Expected only the requested turn");
    };
    assert_eq!(turn.model, ModelId::from("b"));
    world.assert_clean().await;
    running.stop().await;
}

/// Two home versions keep their refusals across either backend version.
#[tokio::test]
async fn older_writers_and_backends_keep_the_refusal() {
    for capable in [false, true] {
        let mut world = World::without_computer().await;
        if !capable {
            world.backend.lack_append_if();
        }
        world.backend.set_provider(offered());
        let chat = chat_id();
        world.write_as_home(vec![models::old_chat(&world, chat, "a", None)]);
        let re = choose_b(&mut world, chat);
        let log = open(&world);
        log.catch_up().await.unwrap();
        let task = tokio::spawn(log.clone().write());
        log.vouch(None);
        tokio::time::pause();
        let acked = Body::Ack {
            re,
            outcome: Outcome::Failed {
                message: "Update lexebot".into(),
            },
            cut: false,
        };
        let written = log.queue(vec![acked]).await.unwrap();
        world.answered(re).await;
        tokio::time::resume();
        log.catch_up().await.unwrap();
        tokio::time::timeout(PATIENCE, written)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(ack(&world, re), refused("Update lexebot"));
        log.close();
        task.await.unwrap();
        assert_eq!(world.backend.ordinary_calls(), 1);
        assert!(world.backend.guarded_calls().is_empty());

        if !capable {
            let harness = Arc::new(ScriptedHarness::new(vec![]));
            let running = start_accepting(&world, harness.clone()).await;
            checked_start(&world, &running).await;
            tokio::time::pause();
            let ordinary = world.backend.ordinary_calls();
            let re = choose_b(&mut world, chat);
            replayed(&running, world.model().seq() + 1).await;
            assert_eq!(ack(&world, re), refused(running.home.too_old()));
            assert_eq!(world.backend.ordinary_calls(), ordinary + 1);
            assert!(world.backend.guarded_calls().is_empty());
            assert!(harness.turns().is_empty());
            running.stop().await;
            tokio::time::resume();
        }
        assert_eq!(world.chat_records(chat).len(), 1);
        world.assert_clean().await;
    }
}

/// A device can win both a choice's position and its refusal's position.
#[tokio::test]
async fn a_running_home_replans_after_two_displacements() {
    let mut world = World::without_computer().await;
    world.backend.set_provider(offered());
    let chat = chat_id();
    world.write_as_home(vec![models::old_chat(&world, chat, "a", None)]);
    let harness = Arc::new(ScriptedHarness::new(vec![]));
    let running = start_accepting(&world, harness.clone()).await;
    checked_start(&world, &running).await;

    let (choice, release_choice) = world.backend.hold_next_append();
    let re = choose_b(&mut world, chat);
    let seq = world.model().seq();
    tokio::time::timeout(PATIENCE, choice)
        .await
        .unwrap()
        .unwrap();
    world.device.write(
        &world.backend,
        Body::Privacy(Privacy::V1 {
            after: None,
            change: PrivacyChange::TeeOnly(false),
        }),
    );
    replayed(&running, seq + 1).await;

    let (refusal, release_refusal) = world.backend.hold_next_append();
    release_choice.send(()).unwrap();
    tokio::time::timeout(PATIENCE, refusal)
        .await
        .unwrap()
        .unwrap();
    let mut prompt = running.home.prompt.clone();
    prompt
        .system
        .push_str("Queued behind the displaced refusal.");
    let queued = running
        .home
        .log
        .queue(vec![Body::Prompt(prompt.clone())])
        .await
        .unwrap();
    assert_eq!(running.home.log.waiting(), 1);

    world.device.write(&world.backend, models::settings(None));
    replayed(&running, seq + 2).await;
    release_refusal.send(()).unwrap();
    tokio::time::timeout(PATIENCE, queued)
        .await
        .unwrap()
        .unwrap();
    replayed(&running, seq + 4).await;

    let posts = world.backend.guarded_calls();
    assert_eq!(posts.len(), 3);
    assert_eq!((posts[0].after, posts[0].records.len()), (seq, 2));
    assert_eq!((posts[1].after, posts[1].records.len()), (seq + 1, 1));
    assert_eq!((posts[2].after, posts[2].records.len()), (seq + 3, 1));
    assert_eq!(
        ack(&world, re),
        refused("This model choice is unavailable. Choose a model again.")
    );
    assert_eq!(world.model().prompt(&world.home), Some(&prompt));
    assert_eq!(world.chat_records(chat).len(), 1);
    assert!(running.home.log.halted().is_none());
    assert!(harness.turns().is_empty());
    world.assert_clean().await;
    running.stop().await;
}

/// A Stop received during the POST stops its send and leaves the choice Done.
#[tokio::test]
async fn a_stop_during_commit_does_not_hide_the_done_choice() {
    let mut world = World::without_computer().await;
    world.backend.set_provider(offered());
    let chat = chat_id();
    world.write_as_home(vec![models::old_chat(&world, chat, "a", None)]);
    let harness =
        Arc::new(ScriptedHarness::new(vec![vec![say("Not stopped")]]));
    let running = start_accepting(&world, harness.clone()).await;
    checked_start(&world, &running).await;
    let home = &running.home;
    let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
    let client = home.hub.connect(tx);

    let (held, release) = world.backend.hold_next_append();
    let re = choose_b(&mut world, chat);
    let seq = world.model().seq();
    home.hub.submitted(client, re);
    tokio::time::timeout(PATIENCE, held).await.unwrap().unwrap();

    let send = RecordRef {
        writer: re.writer,
        n: re.n + 1,
    };
    home.stop(chat, Some(send));
    assert!(home.log.stop_pending(chat));
    assert_eq!(world.model().seq(), seq);
    release.send(()).unwrap();

    let notice = async {
        while let Some((_, message)) = rx.recv().await {
            if let Outbound::Answered { re, outcome } = message {
                return (re, outcome);
            }
        }
        panic!("The submitting device disconnected");
    };
    assert_eq!(
        tokio::time::timeout(PATIENCE, notice).await.unwrap(),
        (re, Outcome::Done)
    );
    let records = test_utils::records(&world.backend, &world.account);
    let [change, done] = &records[seq as usize..] else {
        panic!("Expected only the choice pair");
    };
    assert!(
        matches!(&change.body, Body::Chat { chat: changed, model, .. }
        if *changed == chat && model.as_ref() == Some(&ModelId::from("b")))
    );
    assert_eq!(
        done.body,
        Body::Ack {
            re,
            outcome: Outcome::Done,
            cut: false
        }
    );
    assert_eq!(world.backend.guarded_calls().len(), 1);
    assert!(home.log.stop_pending(chat));

    assert_eq!(world.send(chat, "Do not run"), send);
    world.answered(send).await;
    assert_eq!(ack(&world, send), Some(Outcome::Stopped));
    assert_eq!(path(&world.model(), &chat), ["user: Do not run"]);
    assert!(home.log.halted().is_none());
    world.assert_clean().await;
    running.stop().await;
}

/// The open gate still refuses a chat with an unread Stop or a live turn.
#[tokio::test]
async fn a_stop_or_pending_turn_blocks_the_running_choice_lane() {
    for active in [false, true] {
        let mut world = World::without_computer().await;
        let mut listing = offered();
        listing.levels.insert(ModelId::from("a"), PrivacyLevel::Tee);
        world.backend.set_provider(listing);
        let chat = chat_id();
        world.write_as_home(vec![models::old_chat(&world, chat, "a", None)]);
        let harness = Arc::new(ScriptedHarness::new(vec![vec![Step::Wait]]));
        let running = start_accepting(&world, harness.clone()).await;
        checked_start(&world, &running).await;
        tokio::time::pause();
        let send = if active {
            let send = world.send(chat, "Keep going");
            world
                .until(
                    "the home to open the turn and call the model",
                    |model| {
                        let open =
                            model.open_turn(&chat).any(|turn| turn.re == send);
                        (open && harness.turns().len() == 1).then_some(())
                    },
                )
                .await;
            world.read_by(&running).await;
            Some(send)
        } else {
            let through = RecordRef {
                writer: world.device.writer,
                n: 1_000,
            };
            running.home.stop(chat, Some(through));
            assert!(running.home.log.stop_pending(chat));
            None
        };
        let held = active.then(|| world.backend.hold_next_append());
        let re = choose_b(&mut world, chat);
        if let Some((arrival, release)) = held {
            tokio::time::timeout(PATIENCE, arrival)
                .await
                .unwrap()
                .unwrap();
            world.device.write(&world.backend, models::settings(None));
            replayed(&running, world.model().seq()).await;
            release.send(()).unwrap();
        }
        world.answered(re).await;
        assert!(matches!(ack(&world, re), Some(Outcome::Failed { .. })));
        assert_eq!(harness.turns().len(), usize::from(active));
        let posts = world.backend.guarded_calls();
        assert!(!posts.is_empty());
        assert!(posts.iter().all(|p| p.records.len() == 1));
        assert_eq!(
            world.model().chat(&chat).unwrap().model,
            Some(ModelId::from("a"))
        );
        if let Some(send) = send {
            assert_eq!(ack(&world, send), None);
            running.home.stop(chat, Some(send));
            world.answered(send).await;
            assert_eq!(ack(&world, send), Some(Outcome::Stopped));
        }
        world.assert_clean().await;
        running.stop().await;
        tokio::time::resume();
    }
}

/// A late POST can win after its home stops. Restart waits for both records.
#[tokio::test]
async fn a_replacement_checks_the_pair_after_interrupted_replay() {
    let mut world = World::without_computer().await;
    world.backend.set_provider(offered());
    let chat = chat_id();
    world.write_as_home(vec![models::old_chat(&world, chat, "a", None)]);
    let harness = Arc::new(ScriptedHarness::new(vec![]));
    let first = start_accepting(&world, harness.clone()).await;
    checked_start(&world, &first).await;
    tokio::time::pause();
    let body = selection(&world, chat, ModelTarget::Tee("b".into()));
    let fake = &world.backend;
    let late = fake.delay_append_if();
    fake.hold_after(fake.appended());
    let re = world.device.write(fake, body);
    let seq = world.model().seq();
    tokio::time::timeout(PATIENCE, fake.wait_held())
        .await
        .unwrap();
    let posted = fake.guarded_calls();
    assert_eq!(posted.len(), 2);
    assert_eq!(posted[0], posted[1]);
    assert_eq!(ack(&world, re), None);
    first.stop().await;
    assert_eq!(
        tokio::time::timeout(PATIENCE, late).await.unwrap().unwrap(),
        seq + 1
    );
    fake.drop_held();
    tokio::time::resume();
    let committed = fake.log();
    assert_eq!(
        [
            &committed[seq as usize].data,
            &committed[seq as usize + 1].data
        ],
        [&posted[0].records[0], &posted[0].records[1]],
    );

    fake.page_reads(usize::try_from(seq + 1).unwrap());
    fake.refuse_reads(
        seq,
        StatusCode::SERVICE_UNAVAILABLE,
        BotErrorKind::Server,
    );
    {
        let start = start_accepting(&world, harness.clone());
        tokio::pin!(start);
        tokio::select! {
            biased;
            _ = &mut start => panic!("Started without reading the Done Ack"),
            seen = tokio::time::timeout(PATIENCE, fake.wait_refused_reads(1)) => seen.unwrap(),
        }
    }
    fake.let_reads_through();
    let reads_before = fake.answered_reads().len();
    let second = start_accepting(&world, harness.clone()).await;
    assert!(fake.answered_reads()[reads_before..].contains(&seq));
    checked_start(&world, &second).await;
    replayed(&second, seq + 2).await;
    let revision = world.chat_records(chat).last().unwrap().as_ref();
    assert_eq!(
        second.home.log.read(|model| {
            model
                .selection_result(&chat, &revision)
                .map(|(request, _)| request)
        }),
        Some(re)
    );
    assert_eq!(ack(&world, re), Some(Outcome::Done));
    assert_eq!(fake.guarded_calls(), posted);
    assert!(harness.turns().is_empty());
    world.assert_clean().await;
    second.stop().await;
}

/// A replacement retries discovery and saves its prompt past a late pair.
#[tokio::test]
async fn a_timed_out_probe_keeps_the_replacement_write_guarded() {
    let mut world = World::without_computer().await;
    world.backend.set_provider(offered());
    let chat = chat_id();
    world.write_as_home(vec![models::old_chat(&world, chat, "a", None)]);
    let harness = Arc::new(ScriptedHarness::new(vec![]));
    let first = start_accepting(&world, harness.clone()).await;
    checked_start(&world, &first).await;
    let prompt = first.home.prompt.clone();
    let mut outdated = prompt.clone();
    outdated.system.push_str("An earlier opening prompt.");
    first
        .home
        .log
        .append(vec![Body::Prompt(outdated)])
        .await
        .unwrap();

    let body = selection(&world, chat, ModelTarget::Tee("b".into()));
    let fake = &world.backend;
    let late = fake.delay_append_if();
    fake.hold_after(fake.appended());
    let re = world.device.write(fake, body);
    let seq = world.model().seq();
    tokio::time::timeout(PATIENCE, fake.wait_held())
        .await
        .unwrap();
    let earlier = fake.guarded_calls();
    assert_eq!(earlier.len(), 2);
    assert_eq!(earlier[0], earlier[1]);
    first.stop().await;
    fake.drop_held();

    let stalled = fake.hold_append_if_probe();
    let replacement = start_accepting(&world, harness.clone());
    tokio::pin!(replacement);
    tokio::select! {
        result = &mut replacement => {
            result.stop().await;
            panic!("Replacement started before the held HEAD arrived");
        }
        arrival = tokio::time::timeout(PATIENCE, stalled) => arrival.unwrap().unwrap(),
    }
    let second = tokio::time::timeout(PATIENCE, replacement).await.unwrap();
    assert_eq!(second.home.log.read(Model::seq), seq);
    assert_eq!(ack(&world, re), None);

    let ordinary = fake.ordinary_calls();
    let (first_write, release) = fake.hold_next_append();
    checked_start(&world, &second).await;
    tokio::time::timeout(PATIENCE, first_write)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        tokio::time::timeout(PATIENCE, late).await.unwrap().unwrap(),
        seq + 1
    );
    replayed(&second, seq + 2).await;
    release.send(()).unwrap();

    world.prompt_saved(&second).await;
    replayed(&second, seq + 3).await;
    assert_eq!(ack(&world, re), Some(Outcome::Done));
    let records = test_utils::records(fake, &world.account);
    let [change, done, saved] = &records[seq as usize..] else {
        panic!("Expected the earlier pair and the replacement's prompt");
    };
    assert_eq!(saved.body, Body::Prompt(prompt));
    assert_eq!(done.n, change.n + 1);
    assert_eq!(saved.n, done.n + 1);
    assert_eq!(change.writer, saved.writer);
    assert_eq!(done.writer, saved.writer);
    assert_eq!(fake.append_if_probes(), 3);
    let attempts = fake.guarded_calls();
    assert_eq!(attempts.len(), 3);
    assert_eq!((attempts[2].after, attempts[2].records.len()), (seq, 1));
    assert_eq!(fake.ordinary_calls(), ordinary + 1);
    assert!(second.home.log.halted().is_none());
    assert!(harness.turns().is_empty());
    world.assert_clean().await;
    second.stop().await;
}

/// Asks for the listed TEE model using the device's checked revisions.
fn choose_b(world: &mut World, chat: ChatId) -> RecordRef {
    let body = selection(world, chat, ModelTarget::Tee(ModelId::from("b")));
    world.device.write(&world.backend, body)
}

fn send_from_another_device(world: &World, chat: ChatId) -> RecordRef {
    let body = world.asks(
        Some(chat),
        Request::Send {
            text: "for a".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        },
    );
    Device::new(&world.account).write(&world.backend, body)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tee_request_needs_a_checked_current_log() {
    let mut world = World::new(HomeKind::Cloud).await;
    let chat = chat_id();
    models::before_levels(&world, chat, "a");
    let target = ModelId::from("b");
    let body = selection(&world, chat, ModelTarget::Tee(target.clone()));
    let re = world.device.write(&world.backend, body);
    let log = open(&world);
    log.catch_up().await.unwrap();
    let read = || log.idle_tee_request(chat, re);
    assert_eq!(read().await.unwrap(), None);
    let seq = world.model().seq();
    log.vouch(Some(test_utils::seen(&world.backend, &world.account, seq)));
    assert_eq!(read().await.unwrap(), Some((seq, target)));
    assert_eq!(log.idle_tee_request(chat_id(), re).await.unwrap(), None);

    let failing = StatusCode::SERVICE_UNAVAILABLE;
    world.backend.refuse_reads(0, failing, BotErrorKind::Server);
    assert!(read().await.is_err());
    world.backend.let_reads_through();

    // A shorter log halts the reader even when catch_up returns Ok.
    let behind = open(&world);
    behind.vouch(None);
    behind.catch_up().await.unwrap();
    let mut ahead = test_utils::seen(&world.backend, &world.account, seq);
    ahead.seq += 1;
    behind.vouch(Some(ahead));
    assert_eq!(behind.idle_tee_request(chat, re).await.unwrap(), None);
    assert!(behind.halted().is_some());

    // The second device's send changes none of the three references.
    send_from_another_device(&world, chat);
    assert!(world.model().selection_candidate(&re).is_some());
    assert_eq!(read().await.unwrap(), None);
    assert_eq!(log.read(Model::seq), seq + 1);
    assert!(world.outcome(re).is_none());
}

/// A pending Stop keeps the home from accepting a model choice.
#[tokio::test]
async fn an_unconfirmed_stop_keeps_a_chat_busy() {
    let mut world = World::new(HomeKind::Cloud).await;
    let chat = chat_id();
    models::before_levels(&world, chat, "a");
    let id = ModelId::from("b");
    let body = selection(&world, chat, ModelTarget::Tee(id.clone()));
    let choice = world.device.write(&world.backend, body);
    let log = open(&world);
    log.catch_up().await.unwrap();
    let seq = world.model().seq();
    log.vouch(Some(test_utils::seen(&world.backend, &world.account, seq)));
    assert_eq!(
        log.idle_tee_request(chat, choice).await.unwrap(),
        Some((seq, id))
    );

    let re = RecordRef {
        writer: world.device.writer,
        n: world.model().next_n(&world.device.writer),
    };
    // A fresh Stop can replace an expired note before any log read.
    tokio::time::pause();
    assert!(log.note_stop(chat, Some(re)));
    assert!(log.stop_pending(chat));
    let elapsed = HomeLog::UNREAD_STOP_LASTS + Duration::from_secs(1);
    tokio::time::advance(elapsed).await;
    assert!(!log.stop_pending(chat));
    assert!(log.note_stop(chat, Some(re)));
    assert!(log.stop_pending(chat));
    tokio::time::resume();
    assert_eq!(log.idle_tee_request(chat, choice).await.unwrap(), None);

    let send = world.send(chat, "next");
    assert_eq!(send, re);
    assert_eq!(log.idle_tee_request(chat, choice).await.unwrap(), None);
    world.write_as_home(vec![Body::Ack {
        re,
        outcome: Outcome::Stopped,
        cut: false,
    }]);
    log.catch_up().await.unwrap();
    assert!(!log.stop_pending(chat));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_withheld_send_blocks_only_its_own_chat_even_on_replay() {
    for same_chat in [true, false] {
        let mut world = World::new(HomeKind::Machine).await;
        let (chat, other) = (chat_id(), chat_id());
        world.write_as_home(vec![
            models::old_chat(&world, chat, "a", None),
            models::old_chat(&world, other, "a", None),
        ]);
        let sent_to = if same_chat { chat } else { other };
        let send = send_from_another_device(&world, sent_to);
        let id = ModelId::from("b");
        let target = ModelTarget::Tee(id.clone());
        let body = selection(&world, chat, target.clone());
        let re = world.device.write(&world.backend, body);
        let seq = world.model().seq();
        let expected = (!same_chat).then_some((seq, id));

        for replay in [false, true] {
            let log = open(&world);
            if !replay {
                log.catch_up().await.unwrap();
            }
            // On restart the replica must already have both requests.
            assert_eq!(log.withheld(), [(send, Pairing::UNPAIRED)]);
            log.read(|model| {
                assert_eq!(model.seq(), seq);
                let mut pending = model.pending(&world.home);
                let only = pending.next().unwrap();
                assert!(pending.next().is_none());
                assert_eq!(
                    (only.re, only.seq, only.chat),
                    (re, seq, Some(chat))
                );
                assert!(only.user_node.is_none());
                let candidate = model.selection_candidate(&re).unwrap();
                assert_eq!(candidate.target, target);
            });
            let found = log.idle_tee_request(chat, re).await.unwrap();
            assert_eq!(
                found, expected,
                "same_chat={same_chat} replay={replay}"
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_during_catch_up_blocks_an_eligible_selection() {
    let mut world = World::new(HomeKind::Machine).await;
    let chat = chat_id();
    world.write_as_home(vec![models::old_chat(&world, chat, "a", None)]);
    let id = ModelId::from("b");
    let body = selection(&world, chat, ModelTarget::Tee(id.clone()));
    let re = world.device.write(&world.backend, body);
    let log = open(&world);
    let read = || log.idle_tee_request(chat, re);
    assert_eq!(read().await.unwrap(), Some((world.model().seq(), id)));

    // Only this read can reach the hold. A machine has no device marks.
    world.backend.hold_reads(2);
    let close = async {
        world.backend.wait_reads_left(1).await;
        log.close();
        world.backend.hold_reads(0);
    };
    let both = async { tokio::join!(read(), close) };
    let (result, ()) = tokio::time::timeout(PATIENCE, both).await.unwrap();
    assert_eq!(result.unwrap(), None);
    assert!(log.read(|model| model.selection_candidate(&re).is_some()));
    assert!(log.halted().is_none());
    assert!(log.unavailable().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_machine_checks_pairing_again_on_replay() {
    let mut world = World::new(HomeKind::Machine).await;
    let chat = chat_id();
    let old =
        models::old_chat(&world, chat, "a", Some(PrivacyLevel::Unchecked));
    world.write_as_home(vec![old]);
    let target = ModelId::from("a");
    let body = selection(&world, chat, ModelTarget::Tee(target.clone()));
    let re = world.device.write(&world.backend, body);
    let seq = world.model().seq();
    let log = open(&world);
    assert_eq!(
        log.idle_tee_request(chat, re).await.unwrap(),
        Some((seq, target))
    );
    log.close();
    assert_eq!(log.idle_tee_request(chat, re).await.unwrap(), None);
    drop(log);

    fs::remove_file(world.dir.path().join(MachineFiles::PAIRED)).unwrap();
    let log = open(&world);
    assert_eq!(log.read(Model::seq), seq);
    assert_eq!(log.withheld(), [(re, Pairing::UNPAIRED)]);
    assert_eq!(log.idle_tee_request(chat, re).await.unwrap(), None);
    drop(log);

    let (running, harness) = world.start(Vec::new()).await;
    world.answered(re).await;
    assert_eq!(ack(&world, re), refused(Pairing::UNPAIRED));
    assert!(harness.turns().is_empty());
    assert_eq!(world.chat_records(chat).len(), 1);
    running.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn ending_a_turn_cannot_reenable_a_busy_selection() {
    let mut world = World::new(HomeKind::Cloud).await;
    let chat = chat_id();
    models::before_levels(&world, chat, "a");
    let turn = world.send(chat, "for a");
    let steer = world.send(chat, "also for a");
    let body = selection(&world, chat, ModelTarget::Tee(ModelId::from("b")));
    let re = world.device.write(&world.backend, body);
    assert_eq!(world.model().open_turn(&chat).count(), 2);
    let log = open(&world);
    log.vouch(None);
    let read = || log.idle_tee_request(chat, re);
    assert_eq!(read().await.unwrap(), None);
    world.write_as_home(
        [turn, steer]
            .map(|re| Body::Ack {
                re,
                outcome: Outcome::Stopped,
                cut: false,
            })
            .into(),
    );
    let model = world.model();
    assert!(!model.running(&chat));
    assert!(model.selection_candidate(&re).is_some());
    assert_eq!(read().await.unwrap(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_idle_original_tee_request_for_this_home_qualifies() {
    let mut world = World::new(HomeKind::Cloud).await;
    let log = open(&world);
    log.vouch(None);
    let id = ModelId::from("a");
    let tee = ModelTarget::Tee(id.clone());
    let other = chat_id();
    models::write_their_chat(&mut world, other);
    let [call, approval, confirmed, suppressed, blank] =
        std::array::from_fn(|_| chat_id());
    for chat in [call, approval, confirmed, suppressed, blank] {
        world.write_as_home(vec![models::old_chat(&world, chat, "a", None)]);
    }
    world.write_node(call, plans::call(Some(Gate::Approval)));
    let gated = world.write_node(approval, plans::call(Some(Gate::Approval)));
    // A late approval waits even though the result already arrived.
    world.write_node(
        approval,
        Payload::ToolResult {
            call: "c1".to_owned(),
            output: Vec::new(),
            is_error: false,
        },
    );
    world.approve(approval, gated, true);

    for (chat, target) in [
        (other, tee.clone()),
        (call, tee.clone()),
        (approval, tee),
        (confirmed, ModelTarget::ZdrConfirmed(id.clone())),
        (suppressed, ModelTarget::ZdrWarningOff(id)),
        (blank, ModelTarget::Tee(ModelId::from(""))),
    ] {
        let body = selection(&world, chat, target);
        let re = world.device.write(&world.backend, body);
        assert!(world.model().selection_candidate(&re).is_some());
        assert_eq!(log.idle_tee_request(chat, re).await.unwrap(), None);
        assert_eq!(log.read(Model::seq), world.model().seq());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stale_or_routine_selection_has_no_original_candidate() {
    let mut world = World::new(HomeKind::Cloud).await;
    let log = open(&world);
    log.vouch(None);
    let routine = RoutineId::from_rng(&mut SysRng::new());
    let scheduled = RoutineRun { routine, at: 1 };
    for (run, trial) in
        [(None, Some(routine)), (Some(scheduled), None), (None, None)]
    {
        let chat = chat_id();
        let old = models::old_chat(&world, chat, "a", None);
        world.write_as_home(vec![old.clone()]);
        let target = ModelTarget::Tee(ModelId::from("b"));
        let mut body = selection(&world, chat, target);
        if run.is_none() && trial.is_none() {
            // Even an identical chat rewrite changes the selection revision.
            world.write_as_home(vec![old]);
        }
        let Body::Request {
            run: schedule,
            trial: attempt,
            ..
        } = &mut body
        else {
            unreachable!();
        };
        *schedule = run;
        *attempt = trial;
        let re = world.device.write(&world.backend, body);
        assert!(world.model().selection_candidate(&re).is_none());
        assert_eq!(log.idle_tee_request(chat, re).await.unwrap(), None);
        assert_eq!(log.read(Model::seq), world.model().seq());
    }
}

mod recovery {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use futures_util::FutureExt;
    use lexe_bot_core::{api::Provider, ids::Effort, log::model::Rejection};
    use tokio::sync::Notify;

    use super::*;
    use crate::{
        backend::BackendError,
        log::AppendError,
        tap::{Funding, Probe, Tap},
    };

    async fn within<T>(wait: impl Future<Output = T>) -> T {
        tokio::time::timeout(PATIENCE, wait).await.unwrap()
    }

    fn choice(world: &mut World) -> (ChatId, RecordRef) {
        let chat = chat_id();
        world.write_as_home(vec![models::old_chat(world, chat, "a", None)]);
        let re = choose_b(world, chat);
        assert_eq!(world.model().seq(), 3);
        (chat, re)
    }

    fn name(world: &World, n: u64) -> RecordRef {
        RecordRef {
            writer: world.home.into(),
            n,
        }
    }

    fn answer(re: RecordRef, outcome: Outcome) -> Body {
        Body::Ack {
            re,
            outcome,
            cut: false,
        }
    }

    fn refusal(re: RecordRef) -> Body {
        let message = "Unavailable".to_owned();
        answer(re, Outcome::Failed { message })
    }

    fn pair(world: &World, chat: ChatId, re: RecordRef) -> Vec<Body> {
        vec![
            models::old_chat(world, chat, "b", None),
            answer(re, Outcome::Done),
        ]
    }

    async fn restart(world: &World) -> Arc<HomeLog> {
        let log = open(world);
        within(log.catch_up()).await.unwrap();
        tokio::spawn(log.clone().write_after_restart());
        log.vouch(Some(test_utils::seen(
            &world.backend,
            &world.account,
            log.read(Model::seq),
        )));
        log
    }

    // The fake keeps the delayed POST. Stop during the read after its
    // timeout, before the writer can retry.
    async fn interrupt(world: &World, bodies: Vec<Body>) {
        interrupt_at(world, restart(world).await, bodies, 3).await;
    }

    async fn interrupt_at(
        world: &World,
        log: Arc<HomeLog>,
        bodies: Vec<Body>,
        end: usize,
    ) {
        let fake = &world.backend;
        fake.hold_reads(2);
        let wait = log.queue(bodies).await.unwrap();
        within(fake.wait_reads_left(1)).await;
        log.close();
        assert!(matches!(within(wait).await, Err(AppendError::Stopped)));
        fake.hold_reads(0);
        assert_eq!(fake.log().len(), end);
    }

    fn calls(world: &World, sizes: &[usize], ordinary: usize) {
        let expected = sizes.iter().map(|&size| (3, size)).collect::<Vec<_>>();
        calls_at(world, &expected, ordinary);
    }

    fn calls_at(world: &World, expected: &[(u64, usize)], ordinary: usize) {
        let fake = &world.backend;
        let calls = fake.guarded_calls();
        assert_eq!(calls.len(), expected.len());
        for (call, &(after, size)) in calls.iter().zip(expected) {
            assert_eq!(
                (call.epoch, call.after, call.records.len()),
                (0, after, size)
            );
        }
        assert_eq!(fake.ordinary_calls(), ordinary);
        let model = world.model();
        assert!(model.rejected().is_empty());
        assert!(model.skips().is_empty());
    }

    // Keep the writer unpolled until the competitors are in FIFO order.
    async fn decisions(
        world: &World,
    ) -> (Arc<HomeLog>, impl Future<Output = ()> + use<>) {
        let log = open(world);
        within(log.catch_up()).await.unwrap();
        let writer = log.clone().write_choices();
        log.vouch(None);
        (log, writer)
    }

    async fn queue_choice<'a>(
        world: &'a World,
        log: &'a HomeLog,
        tap: &'a Arc<Tap>,
        chat: ChatId,
        re: RecordRef,
    ) -> impl Future<Output = Result<Option<RecordRef>, AppendError>> + 'a {
        let depth = log.waiting() + 1;
        let mut choice = Box::pin(log.tee_choice(tap, chat, re));
        tokio::select! {
            result = &mut choice => panic!("Early result {result:?}"),
            () = world.until("queued choice", |_| {
                (log.waiting() == depth).then_some(())
            }) => (),
        }
        choice
    }

    fn stale<T>(result: Result<T, AppendError>, expected: &[Body]) {
        let Err(AppendError::Stale(batch)) = result else {
            panic!("Expected an unsent batch");
        };
        assert_eq!(batch.0, expected);
    }

    #[tokio::test]
    async fn a_dropped_choice_excludes_queued_answers_and_mixed_batches() {
        let mut world = World::without_computer().await;
        let (chat, re) = choice(&mut world);
        let (log, writer) = decisions(&world).await;
        let (tap, sent) = Tap::for_choice(&offered());
        let intent = world.model().selection_candidate(&re).unwrap().clone();
        drop(queue_choice(&world, &log, &tap, chat, re).await);
        let refused = log.queue(vec![refusal(re)]).await.unwrap();
        let again = queue_choice(&world, &log, &tap, chat, re).await;
        let other = models::old_chat(&world, chat_id(), "a", None);
        let mixed = vec![other.clone(), refusal(re)];
        let cleanup = log.queue(mixed.clone()).await.unwrap();
        log.hand(vec![refusal(re)]).await.unwrap();
        let next = log.queue(vec![other.clone()]).await.unwrap();

        tokio::spawn(writer);
        stale(within(refused).await, &[refusal(re)]);
        stale(within(again).await, &pair(&world, chat, re));
        stale(within(cleanup).await, &mixed);
        assert_eq!(within(next).await.unwrap(), [name(&world, 3)]);
        let records = test_utils::records(&world.backend, &world.account);
        assert_eq!(records.len(), 6);
        let mut expected = pair(&world, chat, re);
        expected.push(other);
        for (i, body) in expected.into_iter().enumerate() {
            assert_eq!(records[i + 3].as_ref(), name(&world, i as u64 + 1));
            assert_eq!(records[i + 3].body, body);
        }
        log.read(|model| {
            assert_eq!(
                model.selection_result(&chat, &name(&world, 1)),
                Some((re, &intent))
            );
            assert_eq!(model.next_n(&world.home.into()), 4);
        });
        assert!(tap.can_select_tee(&ModelId::from("b")));
        assert_eq!(ack(&world, re), Some(Outcome::Done));
        assert_eq!(sent(), 0);
        calls(&world, &[2], 1);
        world.assert_clean().await;
        log.close();
    }

    #[tokio::test]
    async fn a_dropped_refusal_owns_the_queue_through_replay() {
        let mut world = World::without_computer().await;
        let (log, writer) = decisions(&world).await;
        // No startup guard covers this request.
        let (chat, re) = choice(&mut world);
        within(log.catch_up()).await.unwrap();
        let (tap, sent) = Tap::for_choice(&offered());
        drop(log.queue(vec![refusal(re)]).await.unwrap());
        let success = queue_choice(&world, &log, &tap, chat, re).await;
        let again = log.queue(vec![refusal(re)]).await.unwrap();
        let other = models::old_chat(&world, chat_id(), "a", None);
        let next = log.queue(vec![other]).await.unwrap();

        let fake = &world.backend;
        fake.hold_append_replies();
        tokio::spawn(writer);
        within(fake.wait_held()).await;
        assert_eq!(ack(&world, re), refused("Unavailable"));
        fake.hold_reads(2);
        fake.release();
        within(fake.wait_reads_left(1)).await;
        assert_eq!(log.waiting(), 3);
        assert_eq!(log.read(Model::seq), 3);
        assert!(log.read(|m| m.selection_candidate(&re).is_some()));
        calls(&world, &[1], 0);

        fake.hold_reads(0);
        stale(within(success).await, &pair(&world, chat, re));
        stale(within(again).await, &[refusal(re)]);
        assert_eq!(within(next).await.unwrap(), [name(&world, 2)]);
        assert_eq!(ack(&world, re), refused("Unavailable"));
        assert_eq!(world.chat_records(chat).len(), 1);
        assert_eq!(fake.log().len(), 5);
        assert_eq!(sent(), 0);
        calls(&world, &[1], 1);
        world.assert_clean().await;
        log.close();
    }

    #[tokio::test]
    async fn an_unread_ordinary_write_displaces_only_the_success() {
        let mut world = World::without_computer().await;
        let (log, writer) = decisions(&world).await;
        let (chat, re) = choice(&mut world);
        let (tap, sent) = Tap::for_choice(&offered());
        let other = models::old_chat(&world, chat_id(), "a", None);
        log.hand(vec![other]).await.unwrap();
        let success = queue_choice(&world, &log, &tap, chat, re).await;
        let failed = log.queue(vec![refusal(re)]).await.unwrap();
        let fake = &world.backend;
        fake.hold_reads(2);
        tokio::spawn(writer);
        within(fake.wait_reads_left(1)).await;
        assert_eq!(fake.log().len(), 4);
        assert_eq!(log.read(Model::seq), 3);
        assert_eq!(log.waiting(), 1);
        calls(&world, &[], 1);
        // Replay can still prove the older refusal after a lost reply.
        fake.lose_responses(1);
        fake.hold_reads(0);

        stale(within(success).await, &pair(&world, chat, re));
        assert_eq!(within(failed).await.unwrap(), [name(&world, 2)]);
        assert_eq!(ack(&world, re), refused("Unavailable"));
        assert_eq!(world.chat_records(chat).len(), 1);
        assert_eq!(sent(), 0);
        calls_at(&world, &[(4, 1)], 1);
        world.assert_clean().await;
        log.close();
    }

    /// Losing the whole batch leaves its writer numbers free for later work.
    #[tokio::test]
    async fn a_device_can_displace_an_older_refusal_and_its_sibling() {
        let mut world = World::without_computer().await;
        let (chat, re) = choice(&mut world);
        let fake = &world.backend;
        world.device.write(fake, models::settings(None));
        let (log, writer) = decisions(&world).await;
        let other = chat_id();
        let sibling = models::old_chat(&world, other, "a", None);
        let mixed =
            log.queue(vec![sibling.clone(), refusal(re)]).await.unwrap();
        let next = log.queue(vec![sibling]).await.unwrap();
        fake.hold_after(0);
        tokio::spawn(writer);
        within(fake.wait_held()).await;
        assert_eq!(log.read(Model::seq), 4);
        calls_at(&world, &[(4, 2)], 0);

        // Delete after the check, before commit. An unconditional POST
        // would still create the other chat with an Ack that answers nothing.
        world.device.write(fake, Body::Delete { chat });
        fake.release();
        assert!(matches!(within(mixed).await, Err(AppendError::Displaced)));
        assert_eq!(within(next).await.unwrap(), [name(&world, 1)]);
        assert!(log.halted().is_none());
        assert_eq!(log.read(Model::seq), 6);
        assert_eq!(world.chat_records(other).len(), 1);
        assert_eq!(ack(&world, re), None);
        calls_at(&world, &[(4, 2)], 1);
        world.assert_clean().await;
        log.close();
    }

    async fn delay_refusal(
        world: &World,
        bodies: Vec<Body>,
    ) -> impl Future<Output = Result<u64, BotErrorKind>> + '_ {
        let fake = &world.backend;
        Device::new(&world.account).write(fake, models::settings(None));
        let (log, writer) = decisions(world).await;
        let end = log.read(Model::seq);
        let old = fake.delay_append_if();
        let batch = log.queue(bodies).await.unwrap();

        // The fake checks for refusal before holding a read. Let the
        // decision read through and deny readback after the POST times out.
        fake.hold_reads(2);
        tokio::spawn(writer);
        within(fake.wait_reads_left(1)).await;
        fake.refuse_reads(0, StatusCode::BAD_REQUEST, BotErrorKind::Rejection);
        fake.hold_reads(0);
        within(fake.wait_refused_reads(1)).await;
        assert!(matches!(within(batch).await, Err(AppendError::Stopped)));
        assert!(log.halted().is_some());
        fake.let_reads_through();
        assert_eq!(fake.log().len() as u64, end);
        calls_at(world, &[(end, 2)], 0);
        old
    }

    /// A known loss reads the whole winning batch before the queue advances.
    #[tokio::test]
    async fn an_older_refusal_wins_after_only_its_sibling_arrives_live() {
        let mut world = World::without_computer().await;
        let (_, re) = choice(&mut world);
        let fake = &world.backend;
        let sibling = models::old_chat(&world, chat_id(), "a", None);
        let batch = vec![sibling.clone(), refusal(re)];
        let old = delay_refusal(&world, batch).await;

        let (log, writer) = decisions(&world).await;
        let other = models::old_chat(&world, chat_id(), "a", None);
        let first = log.queue(vec![other.clone()]).await.unwrap();
        let next = log.queue(vec![refusal(re)]).await.unwrap();
        fake.hold_after(0);
        tokio::spawn(writer);
        within(fake.wait_held()).await;
        calls_at(&world, &[(4, 2), (4, 1)], 0);
        assert_eq!(within(old).await.unwrap(), 5);
        log.apply_live(5, &fake.log()[4].data);
        log.read(|model| {
            assert_eq!(model.seq(), 5);
            assert_eq!(model.next_n(&world.home.into()), 2);
            assert!(model.pending(&world.home).any(|p| p.re == re));
        });
        fake.release();

        assert!(matches!(within(first).await, Err(AppendError::Displaced)));
        stale(within(next).await, &[refusal(re)]);
        assert!(log.halted().is_none());
        log.read(|model| {
            assert_eq!(model.seq(), 6);
            assert_eq!(model.next_n(&world.home.into()), 3);
            assert!(model.pending(&world.home).next().is_none());
        });
        assert_eq!(ack(&world, re), refused("Unavailable"));

        assert_eq!(
            within(log.append(vec![other.clone()])).await.unwrap(),
            [name(&world, 3)]
        );
        let records = test_utils::records(fake, &world.account);
        assert_eq!(records.len(), 7);
        let expected = [sibling, refusal(re), other];
        for (i, body) in expected.into_iter().enumerate() {
            assert_eq!(records[i + 4].as_ref(), name(&world, i as u64 + 1));
            assert_eq!(records[i + 4].body, body);
        }
        calls_at(&world, &[(4, 2), (4, 1)], 1);
        world.assert_clean().await;
        log.close();
    }

    #[tokio::test]
    async fn a_third_start_fences_an_older_withheld_refusal() {
        let mut world = World::new(HomeKind::Machine).await;
        let (_, re) = choice(&mut world);
        let fake = &world.backend;
        let sibling = models::old_chat(&world, chat_id(), "a", None);
        let old = delay_refusal(&world, vec![sibling, refusal(re)]).await;
        fs::remove_file(world.dir.path().join(MachineFiles::PAIRED)).unwrap();

        // The second writer loses its reply to an unrelated first write.
        let (log, writer) = decisions(&world).await;
        assert_eq!(log.withheld(), [(re, Pairing::UNPAIRED)]);
        let second = fake.delay_append_if();
        let other = models::old_chat(&world, chat_id(), "a", None);
        tokio::spawn(writer);
        interrupt_at(&world, log, vec![other], 4).await;
        calls_at(&world, &[(4, 2), (4, 1)], 0);

        let (third, writer) = decisions(&world).await;
        assert_eq!(third.withheld(), [(re, Pairing::UNPAIRED)]);
        let duplicate = vec![refusal(re), refusal(re)];
        let queued = third.queue(duplicate.clone()).await.unwrap();
        let winner = models::old_chat(&world, chat_id(), "a", None);
        let first = third.queue(vec![winner.clone()]).await.unwrap();
        tokio::spawn(writer);
        stale(within(queued).await, &duplicate);
        assert_eq!(within(first).await.unwrap(), [name(&world, 1)]);
        assert_eq!(within(old).await, Err(BotErrorKind::LogMoved));
        assert_eq!(within(second).await, Err(BotErrorKind::LogMoved));
        assert_eq!(third.read(Model::seq), 5);
        assert_eq!(test_utils::records(fake, &world.account)[4].body, winner);
        assert_eq!(ack(&world, re), None);
        assert_eq!(third.withheld(), [(re, Pairing::UNPAIRED)]);
        calls_at(&world, &[(4, 2), (4, 1), (4, 1)], 0);

        assert_eq!(
            within(third.append(vec![refusal(re)])).await.unwrap(),
            [name(&world, 2)]
        );
        assert_eq!(third.read(Model::seq), 6);
        assert!(third.withheld().is_empty());
        assert_eq!(ack(&world, re), refused("Unavailable"));
        calls_at(&world, &[(4, 2), (4, 1), (4, 1), (5, 1)], 0);
        world.assert_clean().await;
        third.close();
    }

    /// A live Ack alone cannot release the startup guard.
    #[tokio::test]
    async fn a_live_refusal_before_first_poll_cannot_erase_the_guard() {
        let mut world = World::without_computer().await;
        let re = world.request(None, Request::SelectModel { intent: None });
        let fake = &world.backend;
        let sibling = models::old_chat(&world, chat_id(), "a", None);
        let old = delay_refusal(&world, vec![refusal(re), sibling]).await;
        let (log, writer) = decisions(&world).await;

        // Only the Ack of the winning batch arrives before the first poll.
        assert_eq!(within(old).await.unwrap(), 4);
        log.apply_live(4, &fake.log()[3].data);
        assert!(log.read(|m| m.pending(&world.home).next().is_none()));
        let other = models::old_chat(&world, chat_id(), "a", None);
        tokio::spawn(writer);
        assert!(matches!(
            within(log.append(vec![other])).await,
            Err(AppendError::Displaced)
        ));
        assert!(log.halted().is_none());
        assert_eq!(log.read(|m| m.next_n(&world.home.into())), 2);
        assert_eq!(world.model().next_n(&world.home.into()), 2);
        calls(&world, &[2], 0);
        world.assert_clean().await;
        log.close();
    }

    /// A queued refusal reads through the Ack of the batch that beat it.
    #[tokio::test]
    async fn a_queued_refusal_reads_past_the_winning_chat() {
        let mut world = World::without_computer().await;
        let (chat, re) = choice(&mut world);
        let fake = &world.backend;
        let old = fake.delay_append_if();
        interrupt(&world, pair(&world, chat, re)).await;
        let (log, writer) = decisions(&world).await;
        let failed = log.queue(vec![refusal(re)]).await.unwrap();
        assert_eq!(within(old).await.unwrap(), 4);
        log.apply_live(4, &fake.log()[3].data);
        fake.hold_reads(2);
        tokio::spawn(writer);
        within(fake.wait_reads_left(1)).await;
        assert_eq!(log.waiting(), 0);
        log.read(|model| {
            assert_eq!(model.seq(), 4);
            assert_eq!(model.next_n(&world.home.into()), 2);
            assert!(model.pending(&world.home).any(|p| p.re == re));
        });
        calls(&world, &[2], 0);

        fake.hold_reads(0);
        stale(within(failed).await, &[refusal(re)]);
        assert!(log.halted().is_none());
        log.read(|model| {
            assert_eq!(model.seq(), 5);
            assert_eq!(model.next_n(&world.home.into()), 3);
            let result = model.selection_result(&chat, &name(&world, 1));
            assert_eq!(result.map(|(request, _)| request), Some(re));
        });
        assert_eq!(ack(&world, re), Some(Outcome::Done));
        calls(&world, &[2], 0);

        // Stale work left the original startup guard intact.
        let other = models::old_chat(&world, chat_id(), "a", None);
        assert!(matches!(
            within(log.append(vec![other.clone()])).await,
            Err(AppendError::Displaced)
        ));
        assert!(log.halted().is_none());
        calls(&world, &[2], 0);
        assert_eq!(
            within(log.append(vec![other])).await.unwrap(),
            [name(&world, 3)]
        );
        calls(&world, &[2], 1);
        world.assert_clean().await;
        log.close();
    }

    #[tokio::test]
    async fn stale_work_leaves_the_first_write_guard_for_another_batch() {
        let mut world = World::without_computer().await;
        let (chat, re) = choice(&mut world);
        let fake = &world.backend;
        let old = fake.delay_append_if();
        interrupt(&world, pair(&world, chat, re)).await;
        let (log, writer) = decisions(&world).await;
        let mut listing = offered();
        let (tap, sent) = Tap::for_choice(&listing);
        let withdrawn = queue_choice(&world, &log, &tap, chat, re).await;
        listing.levels.clear();
        tap.refill(&listing);
        let duplicate = vec![refusal(re), refusal(re)];
        let mixed = log.queue(duplicate.clone()).await.unwrap();
        let raw = log.queue(pair(&world, chat, re)).await.unwrap();
        let other = models::old_chat(&world, chat_id(), "a", None);
        let first = log.queue(vec![other]).await.unwrap();
        tokio::spawn(writer);
        stale(within(withdrawn).await, &pair(&world, chat, re));
        stale(within(mixed).await, &duplicate);
        stale(within(raw).await, &pair(&world, chat, re));
        assert_eq!(within(first).await.unwrap(), [name(&world, 1)]);
        assert_eq!(within(old).await, Err(BotErrorKind::LogMoved));
        assert_eq!(sent(), 0);
        calls(&world, &[2, 1], 0);
        assert_eq!(ack(&world, re), None);

        // Lose the reply and deny readback. Even without a waiter,
        // the writer cannot release the number on uncertain delivery.
        fake.lose_responses(1);
        fake.hold_append_replies();
        drop(log.queue(vec![refusal(re)]).await.unwrap());
        within(fake.wait_held()).await;
        let next = log.queue(vec![refusal(re)]).await.unwrap();
        fake.refuse_reads(0, StatusCode::BAD_REQUEST, BotErrorKind::Rejection);
        fake.release();
        within(fake.wait_refused_reads(1)).await;
        assert!(matches!(within(next).await, Err(AppendError::Stopped)));
        assert!(log.halted().is_some());
        assert_eq!(log.read(Model::seq), 4);
        assert_eq!(log.read(|m| m.next_n(&world.home.into())), 2);
        assert_eq!(ack(&world, re), refused("Unavailable"));
        calls_at(&world, &[(3, 2), (3, 1), (4, 1)], 0);
        world.assert_clean().await;
    }

    #[tokio::test]
    async fn deletion_invalidates_the_whole_refusal_before_sealing() {
        let mut world = World::without_computer().await;
        let (log, writer) = decisions(&world).await;
        let (chat, re) = choice(&mut world);
        let other = chat_id();
        world.write_as_home(vec![models::old_chat(&world, other, "a", None)]);
        let send = world.send(other, "for a");
        within(log.catch_up()).await.unwrap();
        let mixed = vec![refusal(send), refusal(re)];
        let cleanup = log.queue(mixed.clone()).await.unwrap();
        world.device.write(&world.backend, Body::Delete { chat });
        tokio::spawn(writer);
        stale(within(cleanup).await, &mixed);
        calls(&world, &[], 0);
        assert_eq!(ack(&world, re), None);
        assert_eq!(ack(&world, send), None);
        // Late cleanup has lost the request kind. Only the still-pending
        // send can be refused as ordinary work.
        stale(within(log.append(vec![refusal(re)])).await, &[refusal(re)]);
        assert_eq!(
            within(log.append(vec![refusal(send)])).await.unwrap(),
            [name(&world, 2)]
        );
        calls(&world, &[], 1);
        assert_eq!(ack(&world, send), refused("Unavailable"));
        world.assert_clean().await;
        log.close();
    }

    #[tokio::test]
    async fn a_withheld_chatless_choice_can_only_be_refused_once() {
        let world = World::new(HomeKind::Machine).await;
        let body = world.asks(None, Request::SelectModel { intent: None });
        let re = Device::new(&world.account).write(&world.backend, body);
        let (log, writer) = decisions(&world).await;
        assert_eq!(log.withheld(), [(re, Pairing::UNPAIRED)]);
        let first = log.queue(vec![refusal(re)]).await.unwrap();
        assert!(log.try_hand(vec![refusal(re)]));
        let mut again = Box::pin(log.append_if(|_| vec![refusal(re)]));
        assert!(again.as_mut().now_or_never().is_none());
        assert_eq!(log.waiting(), 3);
        tokio::spawn(writer);
        assert_eq!(within(first).await.unwrap(), [name(&world, 0)]);
        stale(within(again).await, &[refusal(re)]);
        assert!(log.withheld().is_empty());
        assert_eq!(ack(&world, re), refused("Unavailable"));
        assert_eq!(world.backend.guarded_calls().len(), 1);
        assert_eq!(world.backend.ordinary_calls(), 0);
        world.assert_clean().await;
        log.close();
    }

    struct Refill {
        listing: Provider,
        probes: AtomicUsize,
        release: Notify,
    }

    impl Refill {
        fn new(withdraw: bool) -> Arc<Self> {
            let mut listing = offered();
            if withdraw {
                listing.levels.clear();
            }
            Arc::new(Self {
                listing,
                probes: AtomicUsize::new(0),
                release: Notify::new(),
            })
        }

        fn probes(&self) -> usize {
            self.probes.load(Ordering::SeqCst)
        }
    }

    #[async_trait]
    impl Funding for Refill {
        async fn probe(&self) -> Probe {
            self.probes.fetch_add(1, Ordering::SeqCst);
            self.release.notified().await;
            Probe::Funded(self.listing.clone())
        }
    }

    #[tokio::test]
    async fn a_queued_choice_rechecks_the_log_and_listing_after_a_probe() {
        enum End {
            Withdraw,
            Keep,
            Moved,
            Close,
        }
        for end in [End::Withdraw, End::Keep, End::Moved, End::Close] {
            let mut world = World::without_computer().await;
            let (chat, re) = choice(&mut world);
            let log = open(&world);
            within(log.catch_up()).await.unwrap();
            log.vouch(None);
            let withdraw = matches!(end, End::Withdraw);
            let refill = Refill::new(withdraw);
            let (tap, sent) = Tap::with_cap(&offered(), 3, refill.clone());
            let b = ModelId::from("b");
            tokio::select! {
                result = log.tee_choice(&tap, chat, re) =>
                    panic!("Early result {result:?}"),
                () = world.until("queued choice", |_| {
                    (log.waiting() == 1).then_some(())
                }) => (),
            }

            // The queued choice excludes neither probe. Cancel the second.
            let turn = tap.test_turn("b");
            tokio::pin!(turn);
            // The first poll starts the cap deadline. Freeze it while
            // we control the probe and writer by hand.
            tokio::time::pause();
            assert!(turn.as_mut().now_or_never().is_none());
            assert!(tap.test_turn("b").now_or_never().is_none());
            assert_eq!((sent(), refill.probes()), (2, 2));

            let mut writer = Box::pin(log.clone().write());
            assert!(writer.as_mut().now_or_never().is_none());
            assert_eq!(log.waiting(), 0);
            // A later probe queues behind the waiting writer.
            assert!(tap.test_turn("b").now_or_never().is_none());
            assert_eq!((sent(), refill.probes()), (3, 2));
            assert!(tap.can_select_tee(&b));
            assert!(log.halted().is_none());
            calls(&world, &[], 0);

            let moved = matches!(end, End::Moved);
            if moved {
                send_from_another_device(&world, chat);
                log.apply_live(4, &world.backend.log()[3].data);
                assert_eq!(log.read(Model::seq), 4);
            }
            let body = models::old_chat(&world, chat_id(), "a", None);
            let next = log.queue(vec![body]).await.unwrap();
            if matches!(end, End::Close) {
                log.close();
                assert!(writer.as_mut().now_or_never().is_some());
                tokio::time::resume();
                assert!(matches!(
                    within(next).await,
                    Err(AppendError::Stopped)
                ));
                calls(&world, &[], 0);
                assert_eq!(world.backend.log().len(), 3);
                continue;
            }

            refill.release.notify_one();
            assert!(turn.as_mut().now_or_never().is_none());
            tokio::time::resume();
            assert_eq!(tap.can_select_tee(&b), !withdraw);
            assert_eq!(tap.authorize(&b), Ok(PrivacyLevel::Tee));
            tokio::spawn(writer);
            within(turn).await.unwrap();
            assert_eq!((sent(), refill.probes()), (4, 2));
            if withdraw || moved {
                assert!(matches!(
                    within(next).await,
                    Err(AppendError::Stopped)
                ));
                assert!(log.halted().is_some());
                calls(&world, &[], 0);
                assert_eq!(
                    world.backend.log().len(),
                    if moved { 4 } else { 3 }
                );
                assert_eq!(ack(&world, re), None);
            } else {
                assert_eq!(within(next).await.unwrap(), [name(&world, 3)]);
                calls(&world, &[2], 1);
                assert_eq!(world.backend.log().len(), 6);
                assert_eq!(ack(&world, re), Some(Outcome::Done));
                world.assert_clean().await;
            }
            log.close();
        }
    }

    #[tokio::test]
    async fn a_refill_waits_for_the_pair_after_the_waiter_leaves() {
        enum Hold {
            Post,
            Refresh,
            LostReply,
        }
        for hold in [Hold::Post, Hold::Refresh, Hold::LostReply] {
            let mut world = World::without_computer().await;
            let (chat, re) = choice(&mut world);
            let log = restart(&world).await;
            let fake = &world.backend;
            let b = ModelId::from("b");
            let refill = Refill::new(true);
            let (tap, sent) = Tap::with_cap(&offered(), 3, refill.clone());
            match hold {
                Hold::Post => fake.hold_after(0),
                Hold::Refresh => fake.hold_append_refresh(),
                Hold::LostReply => {
                    fake.hold_append_replies();
                    fake.lose_responses(1);
                }
            }
            tokio::select! {
                result = log.tee_choice(&tap, chat, re) =>
                    panic!("Early result {result:?}"),
                () = within(fake.wait_held()) => (),
            }
            calls(&world, &[2], 0);
            let committed = matches!(hold, Hold::LostReply);
            assert_eq!(fake.log().len(), if committed { 5 } else { 3 });
            // Keep a probe queued while the writer retries or reads back.
            let mut waiting = Box::pin(tap.test_turn("b"));
            assert!(waiting.as_mut().now_or_never().is_none());
            assert_eq!((sent(), refill.probes()), (1, 0));

            let (other, other_sent) =
                Tap::with_cap(&offered(), 1, refill.clone());
            assert!(other.test_turn("b").now_or_never().is_none());
            assert_eq!((other_sent(), refill.probes()), (1, 1));

            fake.hold_reads(2);
            fake.release();
            within(fake.wait_reads_left(1)).await;
            assert_eq!(log.read(Model::seq), 3);
            assert_eq!(fake.log().len(), 5);
            assert!(tap.test_turn("b").now_or_never().is_none());
            assert_eq!((sent(), refill.probes()), (2, 1));
            assert!(tap.can_select_tee(&b));

            // Reaching the next ordinary POST proves the writer confirmed
            // the pair. That POST must let a real refill through.
            fake.hold_after(2);
            let body = models::old_chat(&world, chat_id(), "a", None);
            let next = log.queue(vec![body]).await.unwrap();
            fake.hold_reads(0);
            within(fake.wait_held()).await;
            drop(waiting);
            assert_eq!(log.read(Model::seq), 5);
            log.read(|model| {
                let result = model.selection_result(&chat, &name(&world, 1));
                assert_eq!(result.map(|(request, _)| request), Some(re));
            });
            let records = test_utils::records(fake, &world.account);
            assert_eq!(records.len(), 5);
            for (record, body) in
                records[3..].iter().zip(pair(&world, chat, re))
            {
                assert_eq!(record.body, body);
            }

            refill.release.notify_one();
            within(tap.test_turn("b")).await.unwrap();
            assert_eq!((sent(), refill.probes()), (4, 2));
            assert!(!tap.can_select_tee(&b));
            assert_eq!(tap.authorize(&b), Ok(PrivacyLevel::Tee));
            assert!(other.can_select_tee(&b));
            fake.release();
            assert_eq!(within(next).await.unwrap(), [name(&world, 3)]);
            let refresh = matches!(hold, Hold::Refresh);
            calls(&world, if refresh { &[2, 2] } else { &[2] }, 1);
            assert_eq!(fake.log().len(), 6);
            world.assert_clean().await;
            log.close();
        }
    }

    #[tokio::test]
    async fn a_lost_reply_needs_this_exact_pair_even_for_the_same_model() {
        let mut world = World::without_computer().await;
        let (chat, re) = choice(&mut world);
        let log = restart(&world).await;
        let mut listing = offered();
        let (tap, sent) = Tap::for_choice(&listing);
        let before = world.model();
        let intent = before.selection_candidate(&re).unwrap();
        world.backend.lose_responses(1);
        let revision = name(&world, 1);
        assert_eq!(
            within(log.tee_choice(&tap, chat, re)).await.unwrap(),
            Some(revision)
        );
        calls(&world, &[2], 0);
        let records = test_utils::records(&world.backend, &world.account);
        assert_eq!(records.len(), 5);
        assert_eq!(records[2].as_ref(), re);
        let request = &world.backend.guarded_calls()[0];
        let entries = world.backend.log();
        for (i, body) in pair(&world, chat, re).into_iter().enumerate() {
            assert_eq!(request.records[i], entries[i + 3].data);
            assert_eq!(records[i + 3].as_ref(), name(&world, i as u64 + 1));
            assert_eq!(records[i + 3].body, body);
        }
        log.read(|model| {
            assert_eq!(
                model.selection_result(&chat, &revision),
                Some((re, intent))
            );
            assert!(!model.running(&chat));
            assert_eq!(model.privacy(), before.privacy());
        });

        // A second click on b must earn its own revision.
        let again = choose_b(&mut world, chat);
        let second = name(&world, 3);
        assert_eq!(
            within(log.tee_choice(&tap, chat, again)).await.unwrap(),
            Some(second)
        );
        let applied = world.model();
        assert!(applied.selection_result(&chat, &revision).is_none());
        let result = applied.selection_result(&chat, &second).unwrap();
        assert_eq!(result.0, again);
        assert_eq!(result.1.selection, revision);

        // Losing positive evidence leaves ordinary authorization intact.
        // An earlier success survives refusal but cannot answer this click.
        listing.levels.clear();
        tap.refill(&listing);
        assert_eq!(tap.authorize(&ModelId::from("b")), Ok(PrivacyLevel::Tee));
        let refused = choose_b(&mut world, chat);
        assert_eq!(
            within(log.tee_choice(&tap, chat, refused)).await.unwrap(),
            None
        );
        within(log.append(vec![refusal(refused)])).await.unwrap();
        let model = world.model();
        assert_eq!(model.selection_result(&chat, &second), Some(result));
        assert_eq!(model.privacy(), before.privacy());
        assert_eq!(world.backend.guarded_calls().len(), 2);
        assert_eq!(world.backend.ordinary_calls(), 1);
        world.assert_clean().await;
        world.write_node(
            chat,
            Payload::Summary {
                text: "later".into(),
            },
        );
        assert!(world.model().selection_result(&chat, &second).is_none());
        assert_eq!(sent(), 0);
        log.close();
    }

    fn fork(
        world: &World,
        source: ChatId,
        payload: Payload,
        level: Option<PrivacyLevel>,
    ) -> ChatId {
        let parent = world.write_node(source, payload);
        let chat = chat_id();
        world.write_as_home(vec![
            Body::Chat {
                chat,
                home: world.home,
                title: "Copy".into(),
                model: Some(ModelId::from("b")),
                effort: Some(Effort::from("high")),
                level,
                re: None,
            },
            Body::Head {
                chat,
                head: Some(parent),
                re: None,
            },
        ]);
        chat
    }

    fn summary() -> Payload {
        Payload::Summary {
            text: "known".into(),
        }
    }

    #[tokio::test]
    async fn a_choice_keeps_the_forks_exposure_and_effort() {
        use PrivacyLevel::{Unchecked, Zdr};
        for (kind, prior, own, expected) in [
            (HomeKind::Cloud, Some(Zdr), None, Some(Zdr)),
            (HomeKind::Cloud, None, None, None),
            (HomeKind::Machine, None, None, Some(Unchecked)),
            (
                HomeKind::Machine,
                Some(Zdr),
                Some(Unchecked),
                Some(Unchecked),
            ),
        ] {
            let mut world = World::new(kind).await;
            let source = chat_id();
            world.write_as_home(vec![models::old_chat(
                &world, source, "a", prior,
            )]);
            let chat = fork(&world, source, summary(), own);
            let head = world.model().chat(&chat).unwrap().head;
            let re = choose_b(&mut world, chat);
            let log = restart(&world).await;
            let (tap, sent) = Tap::for_choice(&offered());
            let revision = within(log.tee_choice(&tap, chat, re))
                .await
                .unwrap()
                .unwrap();
            log.read(|model| {
                let kept = model.chat(&chat).unwrap();
                assert_eq!(kept.head, head);
                assert_eq!(kept.title, "Copy");
                assert_eq!(kept.effort, Some(Effort::from("high")));
                assert_eq!(log.level(kept), expected);
                assert!(model.selection_result(&chat, &revision).is_some());
            });
            assert_eq!(world.chat_levels(chat), [own, expected]);
            assert_eq!(sent(), 0);
            log.close();
        }
    }

    #[tokio::test]
    async fn a_summary_cannot_hide_an_uncertain_parent() {
        let unknown_part = Payload::ToolResult {
            call: "c1".into(),
            output: vec![Part::Unknown],
            is_error: false,
        };
        for (parent, level, deleted) in [
            (Payload::Unknown, None, false),
            (unknown_part, None, false),
            (summary(), Some(PrivacyLevel::Tee), false),
            (summary(), None, true),
        ] {
            let mut world = World::without_computer().await;
            let source = chat_id();
            world.write_as_home(vec![models::old_chat(
                &world,
                source,
                "a",
                Some(PrivacyLevel::Zdr),
            )]);
            let chat = fork(&world, source, parent, level);
            world.write_node(chat, summary());
            if deleted {
                world
                    .device
                    .write(&world.backend, Body::Delete { chat: source });
            }
            let re = choose_b(&mut world, chat);
            let log = restart(&world).await;
            let (tap, sent) = Tap::for_choice(&offered());
            assert!(log.idle_tee_request(chat, re).await.unwrap().is_some());
            assert_eq!(
                within(log.tee_choice(&tap, chat, re)).await.unwrap(),
                None
            );
            assert_eq!(ack(&world, re), None);
            calls(&world, &[], 0);
            assert_eq!(sent(), 0);
            log.close();
        }
    }

    #[tokio::test]
    async fn a_title_already_handed_off_takes_the_position() {
        let mut world = World::without_computer().await;
        let chat = chat_id();
        let mut title = models::old_chat(&world, chat, "a", None);
        world.write_as_home(vec![title.clone()]);
        let log = open(&world);
        log.catch_up().await.unwrap();
        log.vouch(None);
        tokio::spawn(log.clone().write());
        world.backend.hold_after(0);
        if let Body::Chat { title, .. } = &mut title {
            *title = "Late".into();
        }
        log.hand(vec![title]).await.unwrap();
        within(world.backend.wait_held()).await;
        let re = choose_b(&mut world, chat);
        let (tap, sent) = Tap::for_choice(&offered());
        let release = async {
            world
                .until("choice behind title", |_| {
                    (log.waiting() == 1).then_some(())
                })
                .await;
            world.backend.release();
        };
        let (result, ()) =
            tokio::join!(within(log.tee_choice(&tap, chat, re)), release);
        assert!(result.is_err());
        let fresh = restart(&world).await;
        assert_eq!(
            fresh.read(|m| m.chat(&chat).unwrap().title.clone()),
            "Late"
        );
        assert_eq!(
            within(fresh.tee_choice(&tap, chat, re)).await.unwrap(),
            None
        );
        assert_eq!(ack(&world, re), None);
        calls(&world, &[], 1);
        assert_eq!(sent(), 0);
        fresh.close();
    }

    #[tokio::test]
    async fn a_choice_rechecks_the_listing_after_a_401() {
        for withdraw in [true, false] {
            let mut world = World::without_computer().await;
            let (chat, re) = choice(&mut world);
            let log = restart(&world).await;
            let fake = &world.backend;
            let mut listing = offered();
            let (tap, sent) = Tap::for_choice(&listing);
            fake.hold_append_refresh();
            let refresh = async {
                within(fake.wait_held()).await;
                calls(&world, &[2], 0);
                if withdraw {
                    listing.levels.clear();
                }
                tap.refill(&listing);
                fake.release();
            };
            let (result, ()) =
                tokio::join!(within(log.tee_choice(&tap, chat, re)), refresh);
            if withdraw {
                assert!(result.is_err());
                assert!(log.halted().is_some());
                calls(&world, &[2], 0);
                assert_eq!(fake.log().len(), 3);
                assert_eq!(ack(&world, re), None);
            } else {
                assert_eq!(result.unwrap(), Some(name(&world, 1)));
                calls(&world, &[2, 2], 0);
                let posts = fake.guarded_calls();
                assert_eq!(posts[0], posts[1]);
                assert_eq!(ack(&world, re), Some(Outcome::Done));
                world.assert_clean().await;
            }
            assert_eq!(sent(), 0);
            log.close();
        }
    }

    #[tokio::test]
    async fn a_veto_after_refresh_cannot_rule_out_a_timed_out_post() {
        let mut world = World::without_computer().await;
        let (chat, re) = choice(&mut world);
        let log = restart(&world).await;
        let fake = &world.backend;
        let mut listing = offered();
        let (tap, sent) = Tap::for_choice(&listing);
        let old = fake.delay_append_if();
        fake.hold_append_refresh();
        // Drop the waiter during token refresh after the second POST.
        tokio::select! {
            result = log.tee_choice(&tap, chat, re) => panic!("Early result {result:?}"),
            () = within(fake.wait_held()) => (),
        }
        calls(&world, &[2, 2], 0);
        let reads = fake.answered_reads().len();
        let next = log.queue(vec![refusal(re)]).await.unwrap();
        listing.levels.clear();
        tap.refill(&listing);
        fake.release();
        assert!(matches!(within(next).await, Err(AppendError::Stopped)));
        assert!(log.halted().is_some());
        assert_eq!(fake.answered_reads().len(), reads + 1);
        calls(&world, &[2, 2], 0);
        assert_eq!(ack(&world, re), None);

        assert_eq!(within(old).await.unwrap(), 4);
        assert_eq!(ack(&world, re), Some(Outcome::Done));
        world.assert_clean().await;
        assert_eq!(sent(), 0);
    }

    /// The listing can veto an unsent choice. A confirmed pair wins.
    #[tokio::test]
    async fn the_writer_keeps_the_listing_check_without_a_waiter() {
        enum Post {
            Queued,
            Lost,
            Committed,
        }
        for post in [Post::Queued, Post::Lost, Post::Committed] {
            let mut world = World::without_computer().await;
            let (chat, re) = choice(&mut world);
            let (log, writer) = decisions(&world).await;
            let fake = &world.backend;
            let mut listing = offered();
            let (tap, sent) = Tap::for_choice(&listing);
            drop(queue_choice(&world, &log, &tap, chat, re).await);
            let next = log.queue(vec![refusal(re)]).await.unwrap();
            listing.levels.clear();
            let queued = matches!(post, Post::Queued);
            if queued {
                tap.refill(&listing);
                tokio::spawn(writer);
            } else {
                fake.hold_after(0);
                tokio::spawn(writer);
                within(fake.wait_held()).await;
                tap.refill(&listing);
                if matches!(post, Post::Lost) {
                    fake.drop_held();
                } else {
                    fake.release();
                }
            }
            let answer = within(next).await;
            match post {
                Post::Queued => {
                    answer.unwrap();
                    assert_eq!(ack(&world, re), refused("Unavailable"));
                    calls(&world, &[1], 0);
                    assert!(log.halted().is_none());
                }
                Post::Lost => {
                    assert!(matches!(answer, Err(AppendError::Stopped)));
                    assert_eq!(ack(&world, re), None);
                    calls(&world, &[2], 0);
                    assert!(log.halted().is_some());
                }
                Post::Committed => {
                    stale(answer, &[refusal(re)]);
                    assert_eq!(ack(&world, re), Some(Outcome::Done));
                    calls(&world, &[2], 0);
                    assert!(log.halted().is_none());
                }
            }
            assert_eq!(sent(), 0);
            log.close();
        }
    }

    #[tokio::test]
    async fn a_relock_can_win_before_the_pair_or_stop_can_hide_its_reply() {
        for stop in [false, true] {
            let mut world = World::without_computer().await;
            let edit = |on| {
                Body::Privacy(Privacy::V1 {
                    after: None,
                    change: PrivacyChange::TeeOnly(on),
                })
            };
            if !stop {
                world.device.write(&world.backend, edit(false));
            }
            let chat = chat_id();
            world
                .write_as_home(vec![models::old_chat(&world, chat, "a", None)]);
            let re = choose_b(&mut world, chat);
            let log = restart(&world).await;
            let (tap, sent) = Tap::for_choice(&offered());
            let fake = &world.backend;
            if stop {
                fake.hold_append_replies();
            } else {
                fake.hold_after(0);
            }
            let interrupt = async {
                within(fake.wait_held()).await;
                if stop {
                    log.close();
                } else {
                    world.device.write(fake, edit(true));
                }
                fake.release();
            };
            let (result, ()) =
                tokio::join!(within(log.tee_choice(&tap, chat, re)), interrupt);
            assert!(result.is_err());
            let fresh = restart(&world).await;
            assert_eq!(
                within(fresh.tee_choice(&tap, chat, re)).await.unwrap(),
                None
            );
            assert!(fresh.read(|m| m.privacy().tee_only));
            assert_eq!(ack(&world, re), stop.then_some(Outcome::Done));
            assert_eq!(fake.guarded_calls().len(), 1);
            assert_eq!(fake.ordinary_calls(), 0);
            assert_eq!(sent(), 0);
            fresh.close();
        }
    }

    /// The next write counts both records of the winning pair.
    #[tokio::test]
    async fn old_pair_wins_after_only_its_chat_arrived_live() {
        let mut world = World::without_computer().await;
        let (chat, re) = choice(&mut world);
        let fake = &world.backend;
        let old = fake.delay_append_if();
        interrupt(&world, pair(&world, chat, re)).await;

        let log = restart(&world).await;
        fake.hold_after(0);
        let first = log.queue(vec![refusal(re)]).await.unwrap();
        within(fake.wait_held()).await;
        let other = models::old_chat(&world, chat_id(), "a", None);
        let next = log.queue(vec![other]).await.unwrap();
        assert_eq!(within(old).await.unwrap(), 4);
        log.apply_live(4, &fake.log()[3].data);
        assert_eq!(log.read(Model::seq), 4);
        fake.release();
        assert!(matches!(within(first).await, Err(AppendError::Displaced)));
        assert_eq!(within(next).await.unwrap(), [name(&world, 3)]);
        assert!(log.halted().is_none());
        log.read(|model| {
            assert_eq!(model.seq(), 6);
            assert_eq!(model.next_n(&world.home.into()), 4);
            let result = model.selection_result(&chat, &name(&world, 1));
            assert_eq!(result.map(|(request, _)| request), Some(re));
        });
        assert_eq!(ack(&world, re), Some(Outcome::Done));
        calls(&world, &[2, 1], 1);
        log.close();
    }

    #[tokio::test]
    async fn new_refusal_wins_even_if_the_choice_is_now_withheld() {
        for kind in [HomeKind::Cloud, HomeKind::Machine] {
            let mut world = World::new(kind).await;
            let (chat, re) = choice(&mut world);
            let fake = &world.backend;
            let old = fake.delay_append_if();
            interrupt(&world, pair(&world, chat, re)).await;
            if kind == HomeKind::Machine {
                fs::remove_file(world.dir.path().join(MachineFiles::PAIRED))
                    .unwrap();
            }
            let log = open(&world);
            within(log.catch_up()).await.unwrap();
            let mut writer = Box::pin(log.clone().write_after_restart());
            fake.lose_responses(1);
            let first = log.queue(vec![refusal(re)]).await.unwrap();
            if kind == HomeKind::Cloud {
                assert!(!log.is_checked());
                // The writer must wait for the mark before dequeueing.
                assert!(writer.as_mut().now_or_never().is_none());
                assert_eq!(log.waiting(), 1);
                calls(&world, &[2], 0);
                log.vouch(Some(test_utils::seen(fake, &world.account, 3)));
            } else {
                assert_eq!(log.withheld(), [(re, Pairing::UNPAIRED)]);
            }
            tokio::spawn(writer);
            assert_eq!(within(first).await.unwrap(), [name(&world, 1)]);
            assert_eq!(within(old).await, Err(BotErrorKind::LogMoved));
            assert_eq!(fake.guarded_calls()[1].records[0], fake.log()[3].data);
            assert_eq!(ack(&world, re), refused("Unavailable"));
            let body = models::old_chat(&world, chat, "a", None);
            assert_eq!(
                within(log.append(vec![body])).await.unwrap(),
                [name(&world, 2)]
            );
            assert_eq!(log.read(Model::seq), 5);
            calls(&world, &[2, 1], 1);
            log.close();
        }
    }

    /// A third writer reads the exact earlier winner before sending later work.
    #[tokio::test]
    async fn third_start_fences_an_interrupted_recovery_at_the_same_end() {
        let mut world = World::without_computer().await;
        let (chat, re) = choice(&mut world);
        let fake = &world.backend;
        let old = fake.delay_append_if();
        interrupt(&world, pair(&world, chat, re)).await;
        let batch =
            || vec![models::old_chat(&world, chat, "a", None), refusal(re)];
        let second = fake.delay_append_if();
        interrupt(&world, batch()).await;

        // Identical bodies and writer numbers cannot confirm the third
        // start's handoff, even without a waiter to check its hashes.
        let log = restart(&world).await;
        fake.hold_after(0);
        log.hand(batch()).await.unwrap();
        within(fake.wait_held()).await;
        let other = models::old_chat(&world, chat_id(), "a", None);
        let next = log.queue(vec![other]).await.unwrap();
        assert_eq!(within(second).await.unwrap(), 4);
        fake.release();
        assert_eq!(within(next).await.unwrap(), [name(&world, 3)]);
        assert!(log.halted().is_none());
        assert_eq!(within(old).await, Err(BotErrorKind::LogMoved));
        let sent = fake.guarded_calls();
        let entries = fake.log();
        assert_eq!(sent[1].records[0], entries[3].data);
        assert_eq!(sent[1].records[1], entries[4].data);
        assert_eq!(log.read(Model::seq), 6);
        assert_eq!(log.read(|m| m.next_n(&world.home.into())), 4);
        assert_eq!(ack(&world, re), refused("Unavailable"));
        calls(&world, &[2, 2, 2], 1);
        log.close();
    }

    /// After a known loss the same writer can replan the pending refusal.
    #[tokio::test]
    async fn device_wins_and_the_same_writer_can_answer() {
        let mut world = World::without_computer().await;
        let (chat, re) = choice(&mut world);
        let fake = &world.backend;
        let old = fake.delay_append_if();
        interrupt(&world, pair(&world, chat, re)).await;
        let log = restart(&world).await;
        fake.hold_after(0);
        let first = log.queue(vec![refusal(re)]).await.unwrap();
        within(fake.wait_held()).await;
        Device::new(&world.account).write(fake, models::settings(None));
        fake.release();
        assert!(matches!(within(first).await, Err(AppendError::Displaced)));
        assert!(log.halted().is_none());
        assert_eq!(within(old).await, Err(BotErrorKind::LogMoved));
        assert_eq!(log.read(Model::seq), 4);
        assert_eq!(ack(&world, re), None);
        calls(&world, &[2, 1], 0);

        fake.lack_append_if();
        assert_eq!(
            within(log.append(vec![refusal(re)])).await.unwrap(),
            [name(&world, 1)]
        );
        assert_eq!(ack(&world, re), refused("Unavailable"));
        calls(&world, &[2, 1], 1);
        log.close();
    }

    #[tokio::test]
    async fn unsupported_recovery_cannot_release_the_number() {
        let mut world = World::without_computer().await;
        let (chat, re) = choice(&mut world);
        let fake = &world.backend;
        let old = fake.delay_append_if();
        interrupt(&world, pair(&world, chat, re)).await;
        let log = restart(&world).await;
        fake.lack_append_if();
        fake.hold_after(0);
        let first = log.queue(vec![refusal(re)]).await.unwrap();
        within(fake.wait_held()).await;
        let next = log.queue(vec![refusal(re)]).await.unwrap();
        fake.release();
        assert!(matches!(
            within(first).await,
            Err(AppendError::Backend(BackendError::Api {
                status: StatusCode::NOT_FOUND,
                ..
            }))
        ));
        assert!(matches!(within(next).await, Err(AppendError::Stopped)));
        assert!(log.halted().is_some());
        assert_eq!(log.read(Model::seq), 3);
        assert_eq!(within(old).await.unwrap(), 4);
        assert_eq!(ack(&world, re), Some(Outcome::Done));
        calls(&world, &[2, 1], 0);
    }

    #[tokio::test]
    async fn dropped_waiter_cannot_hide_a_rejected_second_record() {
        let mut world = World::without_computer().await;
        let (chat, re) = choice(&mut world);
        let fake = &world.backend;
        let log = restart(&world).await;
        fake.hold_after(0);
        let batch = vec![refusal(re), Body::Delete { chat }];
        drop(log.queue(batch).await.unwrap());
        within(fake.wait_held()).await;
        let next = log.queue(vec![refusal(re)]).await.unwrap();
        fake.release();
        assert!(matches!(within(next).await, Err(AppendError::Stopped)));
        assert!(log.halted().is_some());
        assert_eq!(ack(&world, re), refused("Unavailable"));
        log.read(|model| {
            assert_eq!(model.rejected(), &[(5, Rejection::NotDevice)]);
            assert_eq!(model.next_n(&world.home.into()), 3);
        });
        assert_eq!(fake.guarded_calls().len(), 1);
        assert_eq!(fake.guarded_calls()[0].records.len(), 2);
        assert_eq!(fake.ordinary_calls(), 0);
    }

    #[tokio::test]
    async fn a_pending_device_mark_blocks_the_first_batch() {
        let mut world = World::without_computer().await;
        let (_, re) = choice(&mut world);
        let log = restart(&world).await;
        let fake = &world.backend;
        Device::new(&world.account).write(fake, models::settings(None));
        fake.hold_reads(2);
        log.vouch(Some(test_utils::seen(fake, &world.account, 4)));
        within(fake.wait_reads_left(1)).await;
        assert!(matches!(
            within(log.append(vec![refusal(re)])).await,
            Err(AppendError::Refused(_))
        ));
        fake.hold_reads(0);
        assert!(log.halted().is_some());
        assert_eq!(ack(&world, re), None);
        calls(&world, &[], 0);
    }

    /// A partial live pair cannot clear the startup guard before readback.
    #[tokio::test]
    async fn live_chat_before_the_writer_runs_cannot_erase_the_guard() {
        let mut world = World::without_computer().await;
        let (chat, re) = choice(&mut world);
        let fake = &world.backend;
        let old = fake.delay_append_if();
        interrupt(&world, pair(&world, chat, re)).await;
        let log = open(&world);
        within(log.catch_up()).await.unwrap();
        let writer = log.clone().write_after_restart();
        assert_eq!(within(old).await.unwrap(), 4);
        log.apply_live(4, &fake.log()[3].data);
        log.vouch(None);
        tokio::spawn(writer);
        assert!(matches!(
            within(log.append(vec![refusal(re)])).await,
            Err(AppendError::Displaced)
        ));
        assert!(log.halted().is_none());
        assert_eq!(log.read(Model::seq), 5);
        assert_eq!(ack(&world, re), Some(Outcome::Done));
        calls(&world, &[2], 0);
        log.close();
    }

    #[tokio::test]
    async fn no_pending_choice_needs_no_guard() {
        let world = World::without_computer().await;
        world.backend.lack_append_if();
        let log = restart(&world).await;
        let body = models::old_chat(&world, chat_id(), "a", None);
        assert_eq!(
            within(log.append(vec![body])).await.unwrap(),
            [name(&world, 0)]
        );
        assert_eq!(log.read(Model::seq), 2);
        calls(&world, &[], 1);
        log.close();
    }
}
