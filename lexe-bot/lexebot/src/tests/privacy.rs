//! Account privacy at the planner and the provider boundary.

use async_trait::async_trait;
use lexe_bot_agent::{
    provider::{Provider, ProviderError, ResponseStream},
    test_utils::endpoint::Reply,
    tools::Tool,
};
use lexe_bot_core::{
    api,
    enclave::PrivacyLevel,
    log::{Mode, Privacy, PrivacyChange, Schedule, Settings},
};
use serde_json::Value;
use tokio::sync::Semaphore;

use super::{
    folders::MachineHome, memory, models, rollback::status, routines, *,
};
use crate::{
    agent::{Site, Watch, Wiring},
    agent_memory,
    folders::Access,
    local::LocalRequest,
    plan::Rules,
    privacy,
    run::ReleaseGates,
    sandbox::Walls,
    tap::{Connect, Tap},
    time, title,
};

async fn start(
    world: &mut World,
    endpoint: &ScriptedEndpoint,
    gate: bool,
) -> Running {
    endpoint.set_aside(test_utils::is_title);
    world.account.provider_url = endpoint.url().to_owned();
    if world.kind == HomeKind::Machine {
        world.account.write_state_dir(
            world.dir.path(),
            &world.backend.url,
            world.home,
        );
    }
    let wiring = TapWiring {
        computer: world.computer(),
        sites: Reach::Public,
    };
    let config = world.start_config().await;
    if gate {
        Running::start_with_gates(config, &wiring, gates(), None)
            .await
            .unwrap()
    } else {
        Running::start(config, &wiring).await.unwrap()
    }
}

fn gates() -> ReleaseGates {
    ReleaseGates {
        enforce_tee_only: true,
        ..ReleaseGates::default()
    }
}

fn edit_from(
    world: &mut World,
    change: PrivacyChange,
    current: bool,
) -> RecordRef {
    let after = current.then(|| world.model().privacy().revision).flatten();
    world
        .device
        .write(&world.backend, Body::Privacy(Privacy::V1 { after, change }))
}

async fn edit(world: &mut World, running: &Running, change: PrivacyChange) {
    edit_from(world, change, true);
    world.read_by(running).await;
}

async fn outcome(world: &World, re: RecordRef, expected: Outcome) {
    world.answered(re).await;
    assert_eq!(world.outcome(re), Some(expected));
}

fn refused() -> Outcome {
    Outcome::Failed {
        message: privacy::TEE_ONLY.to_owned(),
    }
}

async fn requested(world: &World, endpoint: &ScriptedEndpoint, count: usize) {
    world
        .until("the provider request", |_| {
            (endpoint.requests().len() >= count).then_some(())
        })
        .await;
}

fn assert_status(running: &Running, enabled: bool) {
    let (status, _) = status(running);
    let json = serde_json::to_value(&status).unwrap();
    assert_eq!(
        json.get("enforces_tee_only"),
        enabled.then_some(&Value::Bool(true))
    );
    assert!(json.get("selects_model").is_none());
    assert!(
        matches!(status, ToClient::Status { enforces_tee_only, .. } if enforces_tee_only == enabled)
    );
}

#[tokio::test]
async fn closed_gate_preserves_direct_turns_and_omits_the_flag() {
    let mut world = World::new(HomeKind::Machine).await;
    memory::set_memory(&mut world, "A saved note");
    let endpoint = ScriptedEndpoint::start([Reply::text("Local reply")]).await;
    let running = start(&mut world, &endpoint, false).await;
    assert_status(&running, false);
    assert!(world.model().privacy().tee_only);

    let chat = chat_id();
    let re = world.new_chat(chat, "Local question");
    outcome(&world, re, Outcome::Done).await;
    let requests = endpoint.requests();
    assert_eq!(requests.len(), 1);
    assert!(memory::system(&requests[0]).contains("A saved note"));
    assert_eq!(
        world.model().chat(&chat).unwrap().level,
        Some(PrivacyLevel::Unchecked)
    );
    running.stop().await;
}

#[tokio::test]
async fn a_direct_turn_obeys_the_folded_lock_across_restart() {
    let mut world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start([Reply::text("Unlocked")]).await;
    let running = start(&mut world, &endpoint, true).await;
    assert_status(&running, true);

    // A restriction beats a grant whose predecessor has gone stale.
    edit(&mut world, &running, PrivacyChange::TeeOnly(true)).await;
    edit_from(&mut world, PrivacyChange::TeeOnly(false), false);
    let chat = chat_id();
    let first = world.new_chat(chat, "Private question");
    outcome(&world, first, refused()).await;
    assert!(endpoint.requests().is_empty());
    running.stop().await;

    let running = start(&mut world, &endpoint, true).await;
    assert_eq!(world.outcome(first), Some(refused()));
    let still_locked = world.new_chat(chat_id(), "Still private");
    outcome(&world, still_locked, refused()).await;
    assert!(endpoint.requests().is_empty());

    edit(&mut world, &running, PrivacyChange::TeeOnly(false)).await;
    let second = world.new_chat(chat, "Private question");
    outcome(&world, second, Outcome::Done).await;
    assert_eq!(endpoint.requests().len(), 1);
    running.stop().await;
}

#[tokio::test]
async fn checked_cloud_routes_keep_their_listing_guard() {
    for (gate, locked) in [(false, true), (true, true), (true, false)] {
        let mut world = World::new(HomeKind::Cloud).await;
        let mut provider = models::provider("tee", &["tee", "zdr", "outside"]);
        provider.levels = BTreeMap::from([
            ("tee".into(), PrivacyLevel::Tee),
            ("zdr".into(), PrivacyLevel::Zdr),
            ("outside".into(), PrivacyLevel::Unchecked),
        ]);
        world.backend.set_provider(provider);
        let endpoint =
            ScriptedEndpoint::start([Reply::text("In an enclave")]).await;
        let chats = ["tee", "zdr", "outside"].map(|model| (chat_id(), model));
        let records = chats
            .iter()
            .map(|(chat, model)| models::old_chat(&world, *chat, model, None))
            .collect();
        world.write_as_home(records);
        let running = start(&mut world, &endpoint, gate).await;
        if !locked {
            edit(&mut world, &running, PrivacyChange::TeeOnly(false)).await;
        }
        for (chat, model) in chats {
            let re = world.send(chat, model);
            let expected = if model == "tee" {
                Outcome::Done
            } else {
                Outcome::Failed {
                    message: "Choose a model that runs in an enclave."
                        .to_owned(),
                }
            };
            outcome(&world, re, expected).await;
        }
        assert_eq!(endpoint.requests().len(), 1);
        running.stop().await;
    }
}

#[tokio::test]
async fn locking_during_a_turn_stops_its_next_request() {
    let mut world = World::new(HomeKind::Machine).await;
    let Reply::Stream(calls) =
        Reply::calls("", &[("c1", "list_routines", "{}")])
    else {
        unreachable!()
    };
    let endpoint =
        ScriptedEndpoint::start([Reply::Held(Vec::new(), calls)]).await;
    let running = start(&mut world, &endpoint, true).await;
    edit(&mut world, &running, PrivacyChange::TeeOnly(false)).await;

    let re = world.new_chat(chat_id(), "What are my routines?");
    requested(&world, &endpoint, 1).await;
    edit(&mut world, &running, PrivacyChange::TeeOnly(true)).await;
    endpoint.release();
    outcome(&world, re, refused()).await;
    assert_eq!(endpoint.requests().len(), 1);
    running.stop().await;
}

#[tokio::test]
async fn a_resumed_approval_rechecks_the_lock() {
    let mut world = World::new(HomeKind::Machine).await;
    world.device.write(
        &world.backend,
        Body::Settings(Settings {
            model: None,
            model_fixed: false,
            effort: None,
            effort_fixed: false,
            mode: Mode::Ask.into(),
            send: Default::default(),
            unattended: true,
            wallet_budget: None,
            memory: true,
            rest: Default::default(),
        }),
    );
    let endpoint = ScriptedEndpoint::start(approvals::lists()).await;
    let running = start(&mut world, &endpoint, true).await;
    edit(&mut world, &running, PrivacyChange::TeeOnly(false)).await;
    let chat = chat_id();
    let re = world.new_chat(chat, "List my files");
    let call = world
        .until("the call awaiting approval", |model| {
            Some(model.awaited(&chat)?.id)
        })
        .await;

    edit(&mut world, &running, PrivacyChange::TeeOnly(true)).await;
    let approval = world.approve(chat, call, true);
    outcome(&world, approval, refused()).await;
    let send = world.send(chat, "List my files now");
    outcome(&world, send, refused()).await;
    assert_eq!(world.outcome(re), None);
    assert_eq!(endpoint.requests().len(), 1);
    assert_eq!(world.model().awaited(&chat).map(|call| call.id), Some(call));
    assert!(world.computer.execs().is_empty());

    edit(&mut world, &running, PrivacyChange::TeeOnly(false)).await;
    let approval = world.approve(chat, call, true);
    outcome(&world, re, Outcome::Done).await;
    let records = test_utils::records(&world.backend, &world.account);
    assert!(records.iter().any(|record| matches!(
        &record.body,
        Body::Node(Node {
            re: Some(re),
            payload: Payload::Approval { call: approved, allow: true, .. },
            ..
        }) if *re == approval && *approved == call
    )));
    assert_eq!(endpoint.requests().len(), 2);
    assert_eq!(world.computer.execs().len(), 1);
    running.stop().await;
}

#[tokio::test]
async fn unlocking_wakes_a_turn_that_waits_for_automatic_approval() {
    let mut world = World::new(HomeKind::Machine).await;
    routines::auto_settings(&mut world);
    let endpoint = ScriptedEndpoint::start(folders::asking("Read it")).await;
    endpoint.set_aside(test_utils::is_title);
    let mut machine =
        MachineHome::start_with_gates(&world, &endpoint, gates()).await;
    edit(&mut world, &machine.running, PrivacyChange::TeeOnly(false)).await;
    let chat = chat_id();
    let opener = world.new_chat(chat, "Read my notes");
    let call = world
        .until("the call awaiting approval", |model| {
            Some(model.awaited(&chat)?.id)
        })
        .await;

    // Sharing the requested folder makes the call eligible for approval.
    edit(&mut world, &machine.running, PrivacyChange::TeeOnly(true)).await;
    let share = machine.share("docs", Access::Read);
    machine
        .folders(LocalRequest::Share {
            path: share.path,
            access: share.access,
        })
        .await
        .unwrap();
    let send = world.send(chat, "Read it now");
    outcome(&world, send, refused()).await;

    let approvals = |world: &World| {
        test_utils::records(&world.backend, &world.account)
            .iter()
            .filter(|record| {
                matches!(
                    &record.body,
                    Body::Request {
                        request: Request::Approve { call: approved, .. },
                        ..
                    } if *approved == call
                )
            })
            .count()
    };
    assert_eq!(approvals(&world), 0);
    assert_eq!(path(&world.model(), &chat), folders::asked(&[]));
    assert_eq!(world.outcome(opener), None);
    assert_eq!(endpoint.requests().len(), 1);

    edit(&mut world, &machine.running, PrivacyChange::TeeOnly(false)).await;
    outcome(&world, opener, Outcome::Done).await;
    let shared = "result r1: The user shares ~/docs with you now, to read.";
    let expected = folders::asked(&["allowed", shared, "assistant: Read it"]);
    world.path_is(chat, &expected).await;
    assert_eq!(approvals(&world), 1);
    assert_eq!(endpoint.requests().len(), 2);
    world.assert_clean().await;
    machine.running.stop().await;
}

#[tokio::test]
async fn a_title_keeps_the_first_line_if_the_lock_turns_on() {
    let mut world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start([Reply::held("A", " reply")]).await;
    let running = start(&mut world, &endpoint, true).await;
    edit(&mut world, &running, PrivacyChange::TeeOnly(false)).await;
    let chat = chat_id();
    let re = world.new_chat(chat, "First line\nSecond line");
    requested(&world, &endpoint, 1).await;
    edit(&mut world, &running, PrivacyChange::TeeOnly(true)).await;
    endpoint.release();
    outcome(&world, re, Outcome::Done).await;
    running.home.log.read(|model| {
        let found = model.chat(&chat).unwrap();
        assert_eq!(found.title, "First line");
        assert_eq!(
            title::writer(&Rules::of(&running.home), model, found),
            None
        );
    });
    running.stop().await;
    assert!(endpoint.asides().is_empty());
}

#[tokio::test]
async fn a_blocked_routine_leaves_a_failed_occurrence_and_keeps_its_schedule() {
    let mut world = World::new(HomeKind::Machine).await;
    let endpoint =
        ScriptedEndpoint::start([Reply::text("Ran after unlocking")]).await;
    let at = time::now_ms() - 1_000;
    let scheduled =
        routines::routine(world.home, Schedule::At { at }, "Scheduled");
    let mut off =
        routines::routine(world.home, routines::daily_far_off(), "Try");
    off.enabled = false;
    world.write_as_home(vec![
        Body::Routine {
            routine: scheduled.clone(),
            re: None,
        },
        Body::Routine {
            routine: off.clone(),
            re: None,
        },
    ]);
    let running = start(&mut world, &endpoint, true).await;

    let run = world
        .until("the occurrence and its chat message", |model| {
            let chat = model.last_run_chat(&scheduled.id)?;
            let root = model.path(&chat).first().copied()?;
            match &root.payload {
                Payload::User { from, .. } => *from,
                _ => None,
            }
        })
        .await;
    outcome(&world, run, refused()).await;
    let tried = world.request(None, Request::RunRoutine { routine: off.id });
    outcome(&world, tried, refused()).await;
    assert!(endpoint.requests().is_empty());
    assert_eq!(world.model().routine(&scheduled.id), Some(&scheduled));

    edit(&mut world, &running, PrivacyChange::TeeOnly(false)).await;
    let asked = world.request(None, Request::RunRoutine { routine: off.id });
    outcome(&world, asked, Outcome::Done).await;
    requested(&world, &endpoint, 1).await;
    world.assert_clean().await;
    running.stop().await;
}

#[tokio::test]
async fn a_revoked_memory_grant_redacts_the_pinned_prompt_and_tool_pair() {
    const SAVED: &str = "An earlier preference for green tea";
    const NEW: &str = "A later preference for white tea";
    let mut world = World::new(HomeKind::Machine).await;
    memory::set_memory(&mut world, SAVED);
    let remember = format!(r#"{{"note":"{NEW}"}}"#);
    let call = || Reply::calls("", &[("m1", "remember", &remember)]);
    let endpoint = ScriptedEndpoint::start([
        call(),
        Reply::text("Without memory"),
        call(),
        Reply::text("With memory"),
        Reply::text("After revocation"),
        Reply::text("After reinstatement"),
        Reply::too_long(),
        Reply::text("A compacted conversation"),
        Reply::text("After compaction"),
    ])
    .await;
    let running = start(&mut world, &endpoint, true).await;
    let home = &running.home;
    for tool in
        agent_memory::tools(home.log.clone(), home.id(), home.tap.clone())
    {
        let name = tool.name();
        assert!(privacy::withhold_tool(name).is_some(), "{name}");
    }
    edit(&mut world, &running, PrivacyChange::TeeOnly(false)).await;

    // Entering legacy lines is local maintenance and needs no model grant.
    assert_eq!(memory::entered(&world).await[0].1, SAVED);
    let no_grant =
        world.new_chat(chat_id(), "Try with memory off for this route");
    outcome(&world, no_grant, Outcome::Done).await;
    let requests = endpoint.requests();
    assert!(!memory::system(&requests[0]).contains("<memory>"));
    assert!(!memory::system(&requests[0]).contains(SAVED));
    assert!(!requests[1].to_string().contains(NEW));
    assert_eq!(memory::entered(&world).await.len(), 1);

    edit(&mut world, &running, PrivacyChange::NonTeeMemory(true)).await;
    let chat = chat_id();
    let with_grant = world.new_chat(chat, "Try with the memory grant");
    outcome(&world, with_grant, Outcome::Done).await;
    let requests = endpoint.requests();
    assert!(memory::system(&requests[2]).contains(SAVED));
    assert!(memory::last(&requests[3]).contains(NEW));
    assert_eq!(memory::entered(&world).await.len(), 2);

    edit(&mut world, &running, PrivacyChange::NonTeeMemory(false)).await;
    let revoked = world.send(chat, "Try now");
    outcome(&world, revoked, Outcome::Done).await;
    let requests = endpoint.requests();
    let request = &requests[4];
    assert!(!memory::system(request).contains("<memory>"));
    assert!(!request.to_string().contains(SAVED));
    assert!(!request.to_string().contains(NEW));
    let messages = request["messages"].as_array().unwrap();
    let assistant = messages
        .iter()
        .find(|m| m["tool_calls"].is_array())
        .unwrap();
    let call = &assistant["tool_calls"][0];
    let result = messages.iter().find(|m| m["role"] == "tool").unwrap();
    assert_eq!(call["id"], result["tool_call_id"]);
    assert_eq!(call["function"]["arguments"], "{}");
    assert_eq!(result["content"], "[Shared memory was withheld.]");

    edit(&mut world, &running, PrivacyChange::NonTeeMemory(true)).await;
    let reinstated = world.send(chat, "Try once more");
    outcome(&world, reinstated, Outcome::Done).await;
    let requests = endpoint.requests();
    assert!(memory::system(&requests[5]).contains(SAVED));
    assert!(requests[5].to_string().contains(NEW));

    edit(&mut world, &running, PrivacyChange::NonTeeMemory(false)).await;
    let compacted = world.send(chat, "Use the compacted history");
    outcome(&world, compacted, Outcome::Done).await;
    let requests = endpoint.requests();
    let summary = memory::last(&requests[7]);
    assert!(summary.contains("[Assistant tool calls]: remember({})"));
    assert!(summary.contains("[Tool result]: [Shared memory was withheld.]"));
    assert!(
        !summary.contains(SAVED) && !summary.contains(NEW),
        "{summary}"
    );
    assert!(requests[8].to_string().contains("A compacted conversation"));
    assert!(world.model().path(&chat).iter().any(|node| {
        matches!(&node.payload, Payload::Summary { text }
            if text.starts_with("A compacted conversation"))
    }));
    running.stop().await;
}

/// The first attempt holds its failure until the test has replayed an edit.
struct RetryProvider {
    attempted: Semaphore,
    release: Semaphore,
    requests: Mutex<Vec<ProviderRequest>>,
}

#[async_trait]
impl Provider for RetryProvider {
    async fn stream(
        &self,
        request: ProviderRequest,
    ) -> Result<ResponseStream, ProviderError> {
        let first = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(request);
            requests.len() == 1
        };
        if first {
            self.attempted.add_permits(1);
            self.release.acquire().await.unwrap().forget();
        }
        Err(ProviderError::Status {
            status: if first { 503 } else { 400 },
            message: "Test refusal".to_owned(),
            retry_after: Some(Duration::ZERO),
        })
    }
}

struct RetryWiring(TapWiring, Arc<RetryProvider>);

#[async_trait]
impl Wiring for RetryWiring {
    fn connect(&self, _: &str) -> Connect {
        let provider = self.1.clone();
        Arc::new(move |_: &api::Provider| provider.clone())
    }

    async fn walls(
        &self,
        dir: &std::path::Path,
        proxy: Option<&std::path::Path>,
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

#[tokio::test]
async fn retries_check_the_lock_without_rebuilding_the_body() {
    for change in [
        PrivacyChange::NonTeeMemory(true),
        PrivacyChange::TeeOnly(true),
        PrivacyChange::NonTeeMemory(false),
    ] {
        let mut world = World::new(HomeKind::Machine).await;
        // Use a direct route and a held provider, with no external request.
        world.account.provider_url = "http://127.0.0.1:1/v1".to_owned();
        world.account.write_state_dir(
            world.dir.path(),
            &world.backend.url,
            world.home,
        );
        memory::set_memory(&mut world, "A private note");
        let provider = Arc::new(RetryProvider {
            attempted: Semaphore::new(0),
            release: Semaphore::new(0),
            requests: Mutex::new(Vec::new()),
        });
        let wiring = RetryWiring(
            TapWiring {
                computer: world.computer(),
                sites: Reach::Public,
            },
            provider.clone(),
        );
        let running = Running::start_with_gates(
            world.start_config().await,
            &wiring,
            gates(),
            None,
        )
        .await
        .unwrap();
        edit(&mut world, &running, PrivacyChange::TeeOnly(false)).await;
        if matches!(change, PrivacyChange::NonTeeMemory(false)) {
            edit(&mut world, &running, PrivacyChange::NonTeeMemory(true)).await;
        }
        let re = world.new_chat(chat_id(), "A retrying request");
        tokio::time::timeout(PATIENCE, provider.attempted.acquire())
            .await
            .unwrap()
            .unwrap()
            .forget();
        edit(&mut world, &running, change.clone()).await;
        provider.release.add_permits(1);
        world.answered(re).await;
        let requests = provider.requests.lock().unwrap().clone();
        match change {
            PrivacyChange::TeeOnly(true) => {
                assert_eq!(world.outcome(re), Some(refused()));
                assert_eq!(requests.len(), 1);
            }
            PrivacyChange::NonTeeMemory(true) => {
                assert_eq!(requests.len(), 2);
                assert_eq!(requests[0], requests[1]);
            }
            PrivacyChange::NonTeeMemory(false) => {
                assert_eq!(requests.len(), 1);
                assert_eq!(
                    world.outcome(re),
                    Some(Outcome::Failed {
                        message: privacy::MEMORY_OFF.to_owned(),
                    })
                );
            }
            _ => unreachable!(),
        }
        running.stop().await;
    }
}
