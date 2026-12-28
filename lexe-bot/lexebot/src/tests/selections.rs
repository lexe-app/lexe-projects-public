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
