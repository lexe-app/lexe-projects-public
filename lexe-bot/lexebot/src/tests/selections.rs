//! Inspect signed selections before the home refuses them.

use std::fs;

use lexe_bot_core::{
    api::BotErrorKind,
    enclave::PrivacyLevel,
    ids::RoutineId,
    log::{Gate, ModelSelection, ModelTarget, RoutineRun},
};
use reqwest::StatusCode;

use super::{paired::refused, refusals::ack, *};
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

fn send_from_another_device(world: &World, chat: ChatId) -> RecordRef {
    let body = world.asks(
        Some(chat),
        Request::Send {
            text: "for a".to_owned(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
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
    use futures_util::FutureExt;
    use lexe_bot_core::log::model::Rejection;

    use super::*;
    use crate::{backend::BackendError, log::AppendError};

    async fn within<T>(wait: impl Future<Output = T>) -> T {
        tokio::time::timeout(PATIENCE, wait).await.unwrap()
    }

    fn choice(world: &mut World) -> (ChatId, RecordRef) {
        let chat = chat_id();
        world.write_as_home(vec![models::old_chat(world, chat, "a", None)]);
        let target = ModelTarget::Tee(ModelId::from("b"));
        let body = selection(world, chat, target);
        let re = world.device.write(&world.backend, body);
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
        let log = restart(world).await;
        let fake = &world.backend;
        fake.hold_reads(2);
        let wait = log.queue(bodies).await.unwrap();
        within(fake.wait_reads_left(1)).await;
        log.close();
        assert!(matches!(within(wait).await, Err(AppendError::Stopped)));
        fake.hold_reads(0);
        assert_eq!(fake.log().len(), 3);
    }

    fn calls(world: &World, sizes: &[usize], ordinary: usize) {
        let fake = &world.backend;
        let calls = fake.guarded_calls();
        assert_eq!(calls.len(), sizes.len());
        for (call, &size) in calls.iter().zip(sizes) {
            assert_eq!(
                (call.epoch, call.after, call.records.len()),
                (0, 3, size)
            );
        }
        assert_eq!(fake.ordinary_calls(), ordinary);
        let model = world.model();
        assert!(model.rejected().is_empty());
        assert!(model.skips().is_empty());
    }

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
        let stale = models::old_chat(&world, chat, "a", None);
        let next = log.queue(vec![stale]).await.unwrap();
        assert_eq!(within(old).await.unwrap(), 4);
        log.apply_live(4, &fake.log()[3].data);
        assert_eq!(log.read(Model::seq), 4);
        fake.release();
        assert!(matches!(within(first).await, Err(AppendError::Refused(_))));
        assert!(matches!(within(next).await, Err(AppendError::Stopped)));
        assert!(log.halted().is_some());
        log.read(|model| {
            assert_eq!(model.seq(), 5);
            assert_eq!(model.next_n(&world.home.into()), 3);
            let result = model.selection_result(&chat, &name(&world, 1));
            assert_eq!(result.map(|(request, _)| request), Some(re));
        });
        assert_eq!(ack(&world, re), Some(Outcome::Done));
        calls(&world, &[2, 1], 0);

        let fresh = restart(&world).await;
        let body = models::old_chat(&world, chat_id(), "a", None);
        assert_eq!(
            within(fresh.append(vec![body])).await.unwrap(),
            [name(&world, 3)]
        );
        assert_eq!(fresh.read(Model::seq), 6);
        calls(&world, &[2, 1], 1);
        fresh.close();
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
        let next = log.queue(vec![refusal(re)]).await.unwrap();
        assert_eq!(within(second).await.unwrap(), 4);
        fake.release();
        assert!(matches!(within(next).await, Err(AppendError::Stopped)));
        assert!(log.halted().is_some());
        assert_eq!(within(old).await, Err(BotErrorKind::LogMoved));
        let sent = fake.guarded_calls();
        let entries = fake.log();
        assert_eq!(sent[1].records[0], entries[3].data);
        assert_eq!(sent[1].records[1], entries[4].data);
        assert_eq!(log.read(Model::seq), 5);
        assert_eq!(log.read(|m| m.next_n(&world.home.into())), 3);
        assert_eq!(ack(&world, re), refused("Unavailable"));
        calls(&world, &[2, 2, 2], 0);
    }

    #[tokio::test]
    async fn device_wins_and_a_fresh_start_can_answer_normally() {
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
        assert!(matches!(within(first).await, Err(AppendError::Refused(_))));
        assert!(log.halted().is_some());
        assert_eq!(within(old).await, Err(BotErrorKind::LogMoved));
        assert_eq!(log.read(Model::seq), 4);
        assert_eq!(ack(&world, re), None);
        calls(&world, &[2, 1], 0);

        fake.lack_append_if();
        let fresh = restart(&world).await;
        assert_eq!(
            within(fresh.append(vec![refusal(re)])).await.unwrap(),
            [name(&world, 1)]
        );
        assert_eq!(ack(&world, re), refused("Unavailable"));
        calls(&world, &[2, 1], 1);
        fresh.close();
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
            Err(AppendError::Refused(_))
        ));
        assert!(log.halted().is_some());
        calls(&world, &[2], 0);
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
