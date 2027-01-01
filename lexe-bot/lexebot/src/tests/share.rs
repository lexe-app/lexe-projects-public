use std::{
    fs,
    io::{self, Write},
    os::unix::fs::symlink,
    path::Path,
    str,
    sync::atomic::{AtomicUsize, Ordering},
};

use async_trait::async_trait;
use lexe_bot_agent::{
    computer::local::{
        Bounds, Fence, LocalComputer,
        reach::{self, Place, PlaceKind, Whitelist},
    },
    test_utils::endpoint::Reply,
};
use lexe_bot_core::{
    ids::{BlobHash, ConnectorId, RoutineId},
    log::{
        AllowedTool, Connector, ConnectorState, ConnectorTool, Gate, StopShare,
        ToolAllow,
    },
    session::{ShareOutcome, ToClient, ToHome},
    share::{self, ShareId, ShareLink, ShareRecord},
};
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::SysRng;
use lexe_sha256::sha256;
use secrecy::ExposeSecret;
use serde_json::json;
use tokio::sync::Notify;

use super::{sessions::RelayClient, *};
use crate::{
    folders::{self, Folders},
    sandbox::Machine,
    share::{
        self as sharing, DeliveryFailed, NotPublished, Operation, PublishError,
        Published, Revision, RevokeFailed, ShareDelivery, ShareStore,
    },
};

const NAME: &str = "share_document";
const CONTENTS: &[u8] = b"Private wording only in the encrypted copy.";

#[derive(Clone, Copy, Eq, PartialEq)]
enum StopAt {
    Never,
    Reserve,
    Upload,
    Publish,
    Unknown,
    LostReply,
}

struct Store {
    stop_at: StopAt,
    state: Mutex<StoreState>,
    revoke_attempted: Notify,
}

#[derive(Default)]
struct StoreState {
    calls: Vec<&'static str>,
    fail_revoke: bool,
    pending: BTreeMap<NodeId, Pending>,
    live: BTreeMap<String, Vec<u8>>,
}

struct Pending {
    id: ShareId,
    hash: BlobHash,
    len: usize,
    sealed: Option<Vec<u8>>,
    revision: Revision,
    revoked: bool,
}

impl Store {
    fn new(stop_at: StopAt) -> Self {
        Self {
            stop_at,
            state: Mutex::new(StoreState::default()),
            revoke_attempted: Notify::new(),
        }
    }
}

#[async_trait]
impl ShareStore for Store {
    async fn reserve(
        &self,
        operation: Operation,
        len: usize,
        hash: BlobHash,
    ) -> Result<ShareId, NotPublished> {
        let mut state = self.state.lock().unwrap();
        state.calls.push("reserve");
        if self.stop_at == StopAt::Reserve {
            return Err(NotPublished);
        }
        let next = state.calls.len();
        let id = state
            .pending
            .entry(operation.id)
            .or_insert_with(|| Pending {
                id: format!("d9c7ae76246f45949bfd{next:012x}").parse().unwrap(),
                hash,
                len,
                sealed: None,
                revision: operation.revision,
                revoked: false,
            });
        if (id.hash, id.len, id.revision) != (hash, len, operation.revision)
            || id.revoked
        {
            return Err(NotPublished);
        }
        Ok(id.id.clone())
    }

    async fn upload(
        &self,
        operation: Operation,
        sealed: &[u8],
    ) -> Result<(), NotPublished> {
        let mut state = self.state.lock().unwrap();
        state.calls.push("upload");
        if self.stop_at == StopAt::Upload {
            return Err(NotPublished);
        }
        let pending =
            state.pending.get_mut(&operation.id).ok_or(NotPublished)?;
        if pending.revoked
            || pending.revision != operation.revision
            || pending.len != sealed.len()
            || pending.hash.as_array() != sha256::digest(sealed).as_array()
        {
            return Err(NotPublished);
        }
        pending.sealed = Some(sealed.to_vec());
        Ok(())
    }

    async fn publish(&self, operation: Operation) -> Result<u64, PublishError> {
        let mut state = self.state.lock().unwrap();
        state.calls.push("publish");
        let pending = state
            .pending
            .get_mut(&operation.id)
            .ok_or(PublishError::NotPublished)?;
        if pending.revoked || pending.revision != operation.revision {
            return Err(PublishError::NotPublished);
        }
        if self.stop_at == StopAt::Publish {
            pending.revoked = true;
            return Err(PublishError::NotPublished);
        }
        if self.stop_at == StopAt::Unknown {
            return Err(PublishError::Unknown);
        }
        let id = pending.id.as_str().to_owned();
        let sealed =
            pending.sealed.clone().ok_or(PublishError::NotPublished)?;
        state.live.entry(id).or_insert(sealed);
        if self.stop_at == StopAt::LostReply {
            return Err(PublishError::Unknown);
        }
        Ok(123)
    }

    async fn reconcile(
        &self,
        operation: Operation,
    ) -> Result<u64, PublishError> {
        let mut state = self.state.lock().unwrap();
        state.calls.push("reconcile");
        let pending = state
            .pending
            .get(&operation.id)
            .ok_or(PublishError::NotPublished)?;
        if pending.revoked || pending.revision != operation.revision {
            return Err(PublishError::NotPublished);
        }
        if state.live.contains_key(pending.id.as_str()) {
            return Ok(123);
        }
        Err(PublishError::Unknown)
    }

    async fn revoke(
        &self,
        id: &ShareId,
        revision: Revision,
    ) -> Result<(), RevokeFailed> {
        let mut state = self.state.lock().unwrap();
        self.revoke_attempted.notify_one();
        if state.fail_revoke {
            state.calls.push("revoke failed");
            return Err(RevokeFailed);
        }
        state.calls.push("revoke");
        let pending = state
            .pending
            .values_mut()
            .find(|pending| &pending.id == id)
            .filter(|pending| pending.revision == revision)
            .ok_or(RevokeFailed)?;
        pending.revoked = true;
        state.live.remove(id.as_str());
        Ok(())
    }
}

#[derive(Clone, Default)]
struct Trace(Arc<Mutex<Vec<u8>>>);

impl Write for Trace {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn an_auto_share_waits_and_returns_only_a_confirmation() {
    let trace = Trace::default();
    let writer = trace.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .finish();
    let _trace = tracing::subscriber::set_default(subscriber);

    let store = Arc::new(Store::new(StopAt::Never));
    let mut world = World::new(HomeKind::Cloud).await;
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    world.computer.on_read(move |_, data| {
        if data.as_slice() == CONTENTS {
            count.fetch_add(1, Ordering::Relaxed);
        }
    });
    world
        .computer
        .write(Path::new("notes.md"), CONTENTS)
        .await
        .unwrap();
    world
        .computer
        .write(Path::new("heading.md"), b"Public heading")
        .await
        .unwrap();
    world.device.write_json(
        &world.backend,
        json!({
            "kind": "settings", "model": null, "mode": "auto", "send": "auto",
            "unattended": true, "wallet_budget": null,
        }),
    );

    let input = r#"{"path":"~/notes.md"}"#;
    let reply = || Reply::calls("Sharing a copy.", &[("c1", NAME, input)]);
    let two_calls = Reply::calls(
        "Checking the heading and sharing a copy.",
        &[
            ("read", "read", r#"{"path":"~/heading.md"}"#),
            ("share", NAME, input),
        ],
    );
    let endpoint = ScriptedEndpoint::start([
        reply(),
        Reply::text("Denied."),
        reply(),
        Reply::text("No reader."),
        reply(),
        Reply::text("Shared."),
        two_calls,
        Reply::text("Shared again."),
    ])
    .await;
    endpoint.set_aside(test_utils::is_title);
    world.account.provider_url = endpoint.url().to_owned();

    let connector = ConnectorId::from_array([0x79; 16]);
    let hash = [1; 32];
    world.write_as_home(vec![Body::Connector {
        connector: Connector {
            id: connector,
            home: world.home,
            server: endpoint.url().to_owned(),
            name: "Test connector".to_owned(),
            listed: None,
            tools: vec![ConnectorTool {
                name: NAME.to_owned(),
                title: None,
                read_only: true,
                hash,
                always_asks: Some(false),
                sends: None,
            }],
            state: ConnectorState::Connected,
            rest: Default::default(),
        },
        re: None,
    }]);
    let wiring = TapWiring {
        computer: world.computer(),
        sites: Reach::Public,
    };
    let running = Running::start_with(
        world.start_config().await,
        &wiring,
        false,
        Some(store.clone()),
    )
    .await
    .unwrap();
    world.prompt_saved(&running).await;
    let mut client = RelayClient::admitted(&world).await;
    client
        .message(|message| {
            matches!(message, ToClient::Status { .. }).then_some(())
        })
        .await;
    assert!(!running.home.hub.has_share_receiver(None));

    let chat = ChatId::from_array([1; 16]);
    let mut delivered = Vec::new();
    for (index, (allow, said)) in [
        (false, "Denied."),
        (true, "No reader."),
        (true, "Shared."),
        (true, "Shared again."),
    ]
    .into_iter()
    .enumerate()
    {
        if index == 2 {
            client.send(ToHome::ShareReceiver).await;
            world
                .until("the share receiver", |_| {
                    running.home.hub.has_share_receiver(None).then_some(())
                })
                .await;
        }
        let new = if index == 0 {
            world.new_chat(chat, "Share my notes.")
        } else {
            world.send(chat, "Share my notes.")
        };
        let call = world
            .until("the share approval card", |model| {
                let call = model.node(&head(model, &chat)?)?;
                match &call.node.payload {
                    Payload::ToolCall {
                        name,
                        gate: Some(Gate::Approval),
                        preview: Some(preview),
                        ..
                    } if name == NAME => {
                        assert!(preview.contains("notes.md"));
                        assert!(
                            preview.contains("Anyone with the link can read")
                        );
                        Some(call.node.id)
                    }
                    _ => None,
                }
            })
            .await;

        if index == 0 {
            // A connector with an allowance of the same name cannot answer a
            // waiting native tool. It must remain at its call after the record.
            world.device.write(
                &world.backend,
                Body::ToolAllow(ToolAllow {
                    home: world.home,
                    connector,
                    tools: vec![AllowedTool {
                        name: NAME.to_owned(),
                        hash,
                    }],
                    rest: Default::default(),
                }),
            );
            world.read_by(&running).await;
            let model = world.model();
            assert!(model.tool_allow(world.home, connector).is_some());
            assert_eq!(head(&model, &chat), Some(call));
            let machine = Machine::of(world.dir.path(), world.dir.path());
            let folders =
                Folders::new(&machine, Vec::new(), Vec::new(), false).unwrap();
            assert!(
                folders::request::approval(&model, chat, &folders).is_none()
            );
            assert!(
                crate::connectors::tools::offer_approval(
                    &model,
                    &world.home,
                    chat
                )
                .is_none()
            );
            assert!(
                crate::connections::tools::offer_approval(
                    &model,
                    &world.home,
                    chat
                )
                .is_none()
            );
            assert!(store.state.lock().unwrap().calls.is_empty());
            assert_eq!(reads.load(Ordering::Relaxed), 0);
        }

        if index == 3 {
            let model = world.model();
            let parent = model.node(&call).unwrap().node.parent.unwrap();
            let read = model.node(&parent).unwrap();
            assert!(matches!(
                &read.node.payload,
                Payload::ToolResult { call, is_error: false, .. }
                    if call == "read"
            ));
        }

        let approved = world.approve(chat, call, allow);
        world.answered(approved).await;
        world.answered(new).await;
        if index < 2 {
            assert!(store.state.lock().unwrap().calls.is_empty());
            assert!(world.model().shares().next().is_none());
            assert_eq!(reads.load(Ordering::Relaxed), 0);
        } else {
            let model = world.model();
            let share = model
                .shares()
                .find(|share| {
                    share.source.is_some_and(|source| {
                        source.chat == chat && source.call == call
                    })
                })
                .expect("The committed approval's share");
            delivered.push((share.id.clone(), share.link().to_url()));
        }
        world
            .until("the turn's final reply", |model| {
                let entry = model.node(&head(model, &chat)?)?;
                let Payload::Assistant { text, .. } = &entry.node.payload
                else {
                    return None;
                };
                (text == said).then_some(())
            })
            .await;
    }

    world.assert_clean().await;
    let timing = serde_json::to_string(&running.home.clock.timings()).unwrap();
    running.stop().await;

    let model = world.model();
    let other = HomeId::from_rng(&mut SysRng::new());
    world
        .device
        .add_home(&world.backend, other, HomeKind::Cloud, "Other");
    world.home = other;
    world.account.write_credentials(
        world.dir.path(),
        &world.backend.url,
        other,
    );
    let second = ScriptedEndpoint::start([Reply::text("Here.")]).await;
    second.set_aside(test_utils::is_title);
    world.account.provider_url = second.url().to_owned();
    let running = Running::start_with(
        world.start_config().await,
        &wiring,
        false,
        Some(store.clone()),
    )
    .await
    .unwrap();
    let other_chat = ChatId::from_array([2; 16]);
    let new = world.new_chat(other_chat, "What can you see?");
    world.answered(new).await;
    world
        .path_is(other_chat, &["user: What can you see?", "assistant: Here."])
        .await;
    assert_eq!(running.home.log.read(|m| m.shares().count()), 2);
    running.stop().await;

    let store = store.state.lock().unwrap();
    assert_eq!(
        store.calls,
        [
            "reserve", "upload", "publish", "reserve", "upload", "publish"
        ]
    );
    assert_eq!(store.live.len(), 2);
    assert_eq!(delivered.len(), 2);
    assert_eq!(reads.load(Ordering::Relaxed), 2);
    assert_eq!(model.shares().count(), 2);
    assert_ne!(delivered[0].0, delivered[1].0);

    let records = test_utils::records(&world.backend, &world.account);
    let debug_records = format!("{records:?}");
    let records = serde_json::to_string(
        &records
            .iter()
            .filter(|record| !matches!(record.body, Body::Share(_)))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let requests = serde_json::to_string(&endpoint.requests()).unwrap();
    let replay_requests = serde_json::to_string(&second.requests()).unwrap();
    assert!(
        requests.contains("The copy was shared and the person has the link.")
    );
    assert!(requests.contains("The copy was not shared."));
    let trace = trace.0.lock().unwrap();
    let trace = str::from_utf8(&trace).unwrap();
    assert!(trace.contains("Timed a model request"));
    let key = |url: &str| url.split_once("#k=").unwrap().1.to_owned();
    assert_ne!(
        key(delivered[0].1.expose_secret()),
        key(delivered[1].1.expose_secret())
    );
    for (id, url) in &delivered {
        let url = url.expose_secret();
        let parsed = url.parse::<ShareLink>().unwrap();
        let doc = share::open(&parsed.key, &store.live[id.as_str()]).unwrap();
        assert!(doc.data == CONTENTS);
        assert_eq!(doc.metadata.file_name, "notes.md");
        assert_eq!(doc.metadata.title, "notes.md");
        assert_eq!(doc.metadata.media_type, "text/markdown");
        for output in [
            &*records,
            &*debug_records,
            &*requests,
            &*replay_requests,
            trace,
            &*timing,
        ] {
            assert!(!output.contains(url));
            assert!(!output.contains(&key(url)));
            assert!(!output.contains(id.as_str()));
            assert!(!output.contains(str::from_utf8(CONTENTS).unwrap()));
        }
    }
}

#[tokio::test]
async fn a_stop_waits_for_the_creator_and_matches_the_revision() {
    let mut world = World::new(HomeKind::Cloud).await;
    let store = Arc::new(Store::new(StopAt::Never));
    let path = Path::new("notes.md");
    world.computer.write(path, CONTENTS).await.unwrap();
    let copy = sharing::publish_file(
        &*world.computer(),
        path,
        &*store,
        0,
        &mut SysRng::new(),
        || true,
    )
    .await
    .unwrap();
    let ShareLink { id, key } = copy.link;
    world.write_as_home(vec![Body::Share(ShareRecord {
        home: world.home,
        id: id.clone(),
        key,
        file_name: "notes.md".to_owned(),
        published_at: 1,
        revision: 1,
        source: None,
    })]);
    let stop = |revision| Request::StopShare {
        intent: Some(StopShare {
            id: id.clone(),
            revision,
        }),
    };
    let stale = world.request(None, stop(2));
    let re = world.request(None, stop(1));
    assert!(world.outcome(re).is_none());
    assert!(world.model().share(&id).is_some());
    assert!(store.state.lock().unwrap().live.contains_key(id.as_str()));
    store.state.lock().unwrap().fail_revoke = true;

    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let running = Running::start_with(
        world.start_config().await,
        &wiring,
        false,
        Some(store.clone()),
    )
    .await
    .unwrap();
    world.answered(stale).await;
    tokio::time::timeout(world.patience, store.revoke_attempted.notified())
        .await
        .expect("The home attempted to stop the share");
    let routine = RoutineId::from_rng(&mut SysRng::new());
    let later = world.request(None, Request::RunRoutine { routine });
    world.answered(later).await;
    assert!(world.outcome(re).is_none());
    assert!(world.model().share(&id).is_some());
    assert!(store.state.lock().unwrap().live.contains_key(id.as_str()));

    store.state.lock().unwrap().fail_revoke = false;
    world.answered(re).await;
    let again = world.request(None, stop(1));
    world.answered(again).await;
    assert!(matches!(world.outcome(stale), Some(Outcome::Failed { .. })));
    assert_eq!(world.outcome(re), Some(Outcome::Done));
    assert_eq!(world.outcome(again), Some(Outcome::Done));
    assert!(world.model().share(&id).is_none());
    assert!(world.model().share_stopped(&id, world.home, 1));
    running.stop().await;
    let state = store.state.lock().unwrap();
    assert!(state.live.is_empty());
    assert!(state.calls.contains(&"revoke failed"));
    let successful = state
        .calls
        .iter()
        .copied()
        .filter(|call| *call != "revoke failed");
    assert!(successful.eq(["reserve", "upload", "publish", "revoke"]));
}

#[tokio::test]
async fn files_shares_only_for_an_admitted_reader_without_a_turn() {
    let world = World::new(HomeKind::Cloud).await;
    let store = Arc::new(Store::new(StopAt::Never));
    world
        .computer
        .write(Path::new("notes.md"), CONTENTS)
        .await
        .unwrap();
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let running = Running::start_with(
        world.start_config().await,
        &wiring,
        false,
        Some(store.clone()),
    )
    .await
    .unwrap();
    let mut device = RelayClient::admitted(&world).await;
    device
        .message(|message| {
            matches!(
                message,
                ToClient::Status {
                    shares_files: true,
                    ..
                }
            )
            .then_some(())
        })
        .await;
    let legacy = share_in_files(&mut device, "notes.md").await;
    assert!(matches!(legacy, ShareOutcome::Failed { .. }));
    device.send(ToHome::ShareReceiver).await;
    let traversal = share_in_files(&mut device, "folder/../notes.md").await;
    assert!(matches!(traversal, ShareOutcome::Failed { .. }));
    assert!(store.state.lock().unwrap().calls.is_empty());

    let ShareOutcome::Done { id } =
        share_in_files(&mut device, "notes.md").await
    else {
        panic!("Expected a share");
    };
    let model = world.model();
    let record = model.share(&id).expect("Published record");
    assert_eq!(record.home, world.home);
    assert_eq!(record.file_name, "notes.md");
    assert!(record.source.is_none());
    let records = test_utils::records(&world.backend, &world.account);
    assert!(!records.iter().any(|record| matches!(
        record.body,
        Body::Request { .. } | Body::Node(_)
    )));
    running.stop().await;
}

async fn share_in_files(device: &mut RelayClient, path: &str) -> ShareOutcome {
    let request = NodeId::from_rng(&mut SysRng::new());
    let path = path.to_owned();
    device.send(ToHome::ShareFile { request, path }).await;
    device
        .message(|message| match message {
            ToClient::ShareFinished {
                request: answered,
                outcome,
            } if *answered == request => Some(outcome.clone()),
            _ => None,
        })
        .await
}

#[tokio::test]
async fn every_failed_store_step_leaves_no_live_share() {
    let computer = MemoryComputer::new(ComputerState::Ready);
    let path = Path::new("notes.md");
    computer.write(path, CONTENTS).await.unwrap();
    let mut rng = SysRng::new();
    for (step, calls) in [
        (StopAt::Reserve, &["reserve"][..]),
        (StopAt::Upload, &["reserve", "upload"][..]),
        (StopAt::Publish, &["reserve", "upload", "publish"][..]),
        (
            StopAt::Unknown,
            &["reserve", "upload", "publish", "reconcile"][..],
        ),
    ] {
        let store = Store::new(step);
        let why =
            sharing::publish_file(&computer, path, &store, 0, &mut rng, || {
                true
            })
            .await
            .unwrap_err();
        let expected = if step == StopAt::Unknown {
            "Could not confirm whether the copy was shared."
        } else {
            "The copy was not shared."
        };
        assert_eq!(why.to_string(), expected);
        let state = store.state.lock().unwrap();
        assert_eq!(state.calls, calls);
        assert!(state.live.is_empty());
    }
}

#[tokio::test]
async fn a_lost_publish_reply_recovers_only_the_exact_live_copy() {
    let computer = MemoryComputer::new(ComputerState::Ready);
    let path = Path::new("notes.md");
    computer.write(path, CONTENTS).await.unwrap();
    let store = Store::new(StopAt::LostReply);
    let copy = sharing::publish_file(
        &computer,
        path,
        &store,
        7,
        &mut SysRng::new(),
        || true,
    )
    .await
    .unwrap();
    let (id, revision) = {
        let state = store.state.lock().unwrap();
        assert_eq!(state.calls, ["reserve", "upload", "publish", "reconcile"]);
        assert_eq!(state.live.len(), 1);
        let sealed = &state.live[copy.link.id.as_str()];
        let doc = share::open(&copy.link.key, sealed).unwrap();
        assert_eq!(doc.data, CONTENTS);
        let (&id, pending) = state.pending.first_key_value().unwrap();
        (id, pending.revision)
    };

    let exact = Operation { id, revision };
    for stale in [
        Revision {
            epoch: 6,
            ..revision
        },
        Revision {
            number: 2,
            ..revision
        },
    ] {
        let operation = Operation {
            id,
            revision: stale,
        };
        assert!(store.upload(operation, &[]).await.is_err());
        assert!(matches!(
            store.publish(operation).await,
            Err(PublishError::NotPublished)
        ));
        assert!(matches!(
            store.reconcile(operation).await,
            Err(PublishError::NotPublished)
        ));
        assert!(store.revoke(&copy.link.id, stale).await.is_err());
    }
    assert_eq!(store.reconcile(exact).await.ok(), Some(123));
    assert!(store.revoke(&copy.link.id, revision).await.is_ok());
    assert!(store.revoke(&copy.link.id, revision).await.is_ok());
    assert!(matches!(
        store.publish(exact).await,
        Err(PublishError::NotPublished)
    ));
    assert!(matches!(
        store.reconcile(exact).await,
        Err(PublishError::NotPublished)
    ));
    assert!(store.state.lock().unwrap().live.is_empty());
}

#[tokio::test]
async fn only_a_definite_append_failure_revokes_the_copy() {
    struct Undelivered {
        refused: bool,
    }

    #[async_trait]
    impl ShareDelivery for Undelivered {
        fn can_deliver(&self) -> bool {
            true
        }

        fn epoch(&self) -> u32 {
            0
        }

        fn approved_call(&self, _: ChatId) -> Option<share::ShareCall> {
            None
        }

        async fn deliver(
            &self,
            _: Published,
            _: Option<share::ShareCall>,
        ) -> Result<(), DeliveryFailed> {
            Err(if self.refused {
                DeliveryFailed::Refused
            } else {
                DeliveryFailed::Unconfirmed
            })
        }
    }

    let computer = MemoryComputer::new(ComputerState::Ready);
    let path = Path::new("notes.md");
    computer.write(path, CONTENTS).await.unwrap();

    for (refused, count, message) in [
        (true, 0, "The copy was not shared."),
        (false, 1, "Could not confirm whether the copy was shared."),
    ] {
        let store = Store::new(StopAt::Never);
        let why = sharing::share_file(
            &computer,
            path,
            &store,
            &Undelivered { refused },
            None,
            &mut SysRng::new(),
        )
        .await
        .unwrap_err();
        assert_eq!(why.to_string(), message);
        let state = store.state.lock().unwrap();
        assert_eq!(state.calls.contains(&"revoke"), refused);
        assert_eq!(state.live.len(), count);
    }
}

#[tokio::test]
async fn a_share_only_reads_a_regular_readable_file_that_fits() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    let shared = home.join("shared");
    let closed = home.join("closed");
    fs::create_dir(&shared).unwrap();
    fs::create_dir(&closed).unwrap();
    let private = closed.join("private.txt");
    fs::write(&private, CONTENTS).unwrap();
    symlink(&private, shared.join("link.txt")).unwrap();

    let large = shared.join("large.txt");
    let size = share::MAX_SEALED_LEN as u64 + 1;
    fs::File::create(&large).unwrap().set_len(size).unwrap();

    let whitelist = Whitelist {
        roots: vec![home.clone()],
        places: vec![Place {
            path: shared,
            kind: PlaceKind::Shared(reach::Reach::Read),
        }],
    };
    let fence = Fence {
        bounds: Bounds {
            whitelist: Some(Arc::new(whitelist)),
            ..Bounds::default()
        }
        .fixed(),
        ..Fence::default()
    };
    let computer = LocalComputer::fenced(home, fence);
    let store = Store::new(StopAt::Never);
    let mut rng = SysRng::new();
    let unreadable = "The copy was not shared. The file could not be read.";
    let too_large = format!(
        "The copy was not shared. The file is too large ({size} bytes)."
    );
    for (path, expected) in [
        ("~/closed/private.txt", unreadable),
        ("~/shared/link.txt", unreadable),
        ("~/shared/missing.txt", unreadable),
        ("~/shared", unreadable),
        ("~/shared/large.txt", too_large.as_str()),
    ] {
        let why = sharing::publish_file(
            &computer,
            Path::new(path),
            &store,
            0,
            &mut rng,
            || true,
        )
        .await
        .unwrap_err();
        assert_eq!(why.to_string(), expected, "{path}");
    }
    assert!(store.state.lock().unwrap().calls.is_empty());
}

#[tokio::test]
async fn a_share_needs_both_services_to_be_offered() {
    let store = Arc::new(Store::new(StopAt::Never));
    assert!(sharing::tool(Some(store), None).is_none());

    let world = World::new(HomeKind::Cloud).await;
    let endpoint = ScriptedEndpoint::start([]).await;
    let running = world.start_agent(&endpoint).await;
    let tools = &running.home.prompt.tools;
    let offered =
        |name: &str| tools.iter().any(|tool| tool["function"]["name"] == name);
    assert!(offered("read"));
    assert!(!offered(NAME));
    running.stop().await;
}
