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
    tools::Tool,
};
use lexe_bot_core::{
    ids::{BlobHash, ConnectorId},
    log::{
        AllowedTool, Connector, ConnectorState, ConnectorTool, Gate, Mode,
        ToolAllow,
    },
    share::{self, ShareId, ShareLink},
};
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::FastRng;
use lexe_sha256::sha256;
use secrecy::ExposeSecret;
use serde_json::json;

use super::*;
use crate::{
    agent::{Site, Watch, Wiring},
    folders::{self, Folders},
    sandbox::{Machine, Walls},
    share::{
        self as sharing, DeliveryFailed, NotPublished, PublishError,
        ShareDelivery, ShareStore,
    },
    tap::{Connect, Tap},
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
}

struct Store {
    stop_at: StopAt,
    state: Mutex<StoreState>,
}

#[derive(Default)]
struct StoreState {
    calls: Vec<&'static str>,
    pending: BTreeMap<NodeId, Pending>,
    live: BTreeMap<String, Vec<u8>>,
}

struct Pending {
    id: ShareId,
    hash: BlobHash,
    len: usize,
    sealed: Option<Vec<u8>>,
}

impl Store {
    fn new(stop_at: StopAt) -> Self {
        Self {
            stop_at,
            state: Mutex::new(StoreState::default()),
        }
    }
}

#[async_trait]
impl ShareStore for Store {
    async fn reserve(
        &self,
        operation: NodeId,
        len: usize,
        hash: BlobHash,
    ) -> Result<ShareId, NotPublished> {
        let mut state = self.state.lock().unwrap();
        state.calls.push("reserve");
        if self.stop_at == StopAt::Reserve {
            return Err(NotPublished);
        }
        let next = state.calls.len();
        let id = state.pending.entry(operation).or_insert_with(|| Pending {
            id: format!("d9c7ae76246f45949bfd{next:012x}").parse().unwrap(),
            hash,
            len,
            sealed: None,
        });
        assert_eq!((id.hash, id.len), (hash, len));
        Ok(id.id.clone())
    }

    async fn upload(
        &self,
        operation: NodeId,
        sealed: &[u8],
    ) -> Result<(), NotPublished> {
        let mut state = self.state.lock().unwrap();
        state.calls.push("upload");
        if self.stop_at == StopAt::Upload {
            return Err(NotPublished);
        }
        let pending = state.pending.get_mut(&operation).unwrap();
        assert_eq!(pending.len, sealed.len());
        assert_eq!(pending.hash.as_array(), sha256::digest(sealed).as_array());
        pending.sealed = Some(sealed.to_vec());
        Ok(())
    }

    async fn publish(&self, operation: NodeId) -> Result<(), PublishError> {
        let mut state = self.state.lock().unwrap();
        state.calls.push("publish");
        if self.stop_at == StopAt::Publish {
            return Err(PublishError::NotPublished);
        }
        if self.stop_at == StopAt::Unknown {
            return Err(PublishError::Unknown);
        }
        let pending = state.pending.remove(&operation).unwrap();
        let id = pending.id.as_str().to_owned();
        assert!(state.live.insert(id, pending.sealed.unwrap()).is_none());
        Ok(())
    }
}

#[derive(Default)]
struct Delivery(Mutex<Vec<(ChatId, ShareLink)>>);

#[async_trait]
impl ShareDelivery for Delivery {
    async fn deliver(
        &self,
        chat: ChatId,
        link: ShareLink,
    ) -> Result<(), DeliveryFailed> {
        self.0.lock().unwrap().push((chat, link));
        Ok(())
    }
}

struct WiringWithShare {
    tap: TapWiring,
    tool: Arc<dyn Tool>,
}

#[async_trait]
impl Wiring for WiringWithShare {
    fn connect(&self, url: &str) -> Connect {
        self.tap.connect(url)
    }

    async fn walls(
        &self,
        dir: &Path,
        proxy: Option<&Path>,
    ) -> anyhow::Result<Walls> {
        self.tap.walls(dir, proxy).await
    }

    fn harness(
        &self,
        tap: Arc<Tap>,
        mut tools: Vec<Arc<dyn Tool>>,
        site: &Site,
        bots: bool,
    ) -> Arc<dyn Agent> {
        assert!(!tools.iter().any(|tool| tool.name() == NAME));
        tools.push(self.tool.clone());
        self.tap.harness(tap, tools, site, bots)
    }

    fn computer(&self, site: &Site) -> (Arc<dyn Computer>, Option<Watch>) {
        self.tap.computer(site)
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
    let delivery = Arc::new(Delivery::default());
    let tool =
        sharing::tool(Some(store.clone()), Some(delivery.clone())).unwrap();
    for mode in [Mode::Auto, Mode::Ask, Mode::Unknown] {
        assert_eq!(
            tool.gate(mode, &json!({"path": "~/notes.md"})),
            Some(Gate::Approval)
        );
    }
    let mut world = World::new(HomeKind::Cloud).await;
    let reads = Arc::new(AtomicUsize::new(0));
    let count = reads.clone();
    world.computer.on_read(move |_, _| {
        count.fetch_add(1, Ordering::Relaxed);
    });
    world
        .computer
        .write(Path::new("notes.md"), CONTENTS)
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
    let endpoint = ScriptedEndpoint::start([
        reply(),
        Reply::text("Denied."),
        reply(),
        Reply::text("Shared."),
        reply(),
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
            }],
            state: ConnectorState::Connected,
            rest: Default::default(),
        },
        re: None,
    }]);
    let wiring = WiringWithShare {
        tap: TapWiring {
            computer: world.computer(),
            sites: Reach::Public,
        },
        tool,
    };
    let running = Running::start(world.start_config().await, &wiring)
        .await
        .unwrap();
    world.prompt_saved(&running).await;

    for (index, (allow, said)) in [
        (false, "Denied."),
        (true, "Shared."),
        (true, "Shared again."),
    ]
    .into_iter()
    .enumerate()
    {
        let chat = ChatId::from_array([index as u8; 16]);
        let new = world.new_chat(chat, "Share my notes.");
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
            assert!(delivery.0.lock().unwrap().is_empty());
            assert_eq!(reads.load(Ordering::Relaxed), 0);
        }

        let approved = world.approve(chat, call, allow);
        world.answered(approved).await;
        world.answered(new).await;
        let result = if allow {
            "result c1: The copy was shared and the person has the link."
        } else {
            "error c1: Denied by the user."
        };
        let assistant = format!("assistant: {said}");
        world
            .path_is(
                chat,
                &[
                    "user: Share my notes.",
                    "assistant: Sharing a copy.",
                    "call c1 (gated)",
                    if allow { "allowed" } else { "denied" },
                    result,
                    &assistant,
                ],
            )
            .await;
        if !allow {
            assert!(store.state.lock().unwrap().calls.is_empty());
            assert!(delivery.0.lock().unwrap().is_empty());
            assert_eq!(reads.load(Ordering::Relaxed), 0);
        }
    }

    world.assert_clean().await;
    let timing = serde_json::to_string(&running.home.clock.timings()).unwrap();
    running.stop().await;

    let received = delivery.0.lock().unwrap();
    let store = store.state.lock().unwrap();
    assert_eq!(store.live.len(), 2);
    assert_eq!(received.len(), 2);
    assert_eq!(reads.load(Ordering::Relaxed), 2);

    let records = serde_json::to_string(&test_utils::records(
        &world.backend,
        &world.account,
    ))
    .unwrap();
    let requests = serde_json::to_string(&endpoint.requests()).unwrap();
    let trace = trace.0.lock().unwrap();
    let trace = str::from_utf8(&trace).unwrap();
    assert!(trace.contains("Timed a model request"));
    let urls = received
        .iter()
        .map(|(_, link)| link.to_url())
        .collect::<Vec<_>>();
    let key = |url: &str| url.split_once("#k=").unwrap().1.to_owned();
    assert!(key(urls[0].expose_secret()) != key(urls[1].expose_secret()));
    for (index, ((chat, link), url)) in received.iter().zip(&urls).enumerate() {
        assert_eq!(*chat, ChatId::from_array([index as u8 + 1; 16]));
        let url = url.expose_secret();
        let parsed = url.parse::<ShareLink>().unwrap();
        let doc =
            share::open(&parsed.key, &store.live[link.id.as_str()]).unwrap();
        assert!(doc.data == CONTENTS);
        assert_eq!(doc.metadata.file_name, "notes.md");
        assert_eq!(doc.metadata.title, "notes.md");
        assert_eq!(doc.metadata.media_type, "text/markdown");
        for output in [&*records, &*requests, trace, &*timing] {
            assert!(!output.contains(url));
            assert!(!output.contains(&key(url)));
            assert!(!output.contains(link.id.as_str()));
            assert!(!output.contains(str::from_utf8(CONTENTS).unwrap()));
        }
    }
}

#[tokio::test]
async fn every_failed_store_step_leaves_no_live_share() {
    let computer = MemoryComputer::new(ComputerState::Ready);
    let path = Path::new("notes.md");
    computer.write(path, CONTENTS).await.unwrap();
    let mut rng = FastRng::from_u64(1);
    for (step, calls) in [
        (StopAt::Reserve, &["reserve"][..]),
        (StopAt::Upload, &["reserve", "upload"][..]),
        (StopAt::Publish, &["reserve", "upload", "publish"][..]),
        (StopAt::Unknown, &["reserve", "upload", "publish"][..]),
    ] {
        let store = Store::new(step);
        let why = sharing::publish_file(&computer, path, &store, &mut rng)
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
    let mut rng = FastRng::from_u64(1);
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
        let why =
            sharing::publish_file(&computer, Path::new(path), &store, &mut rng)
                .await
                .unwrap_err();
        assert_eq!(why.to_string(), expected, "{path}");
    }
    assert!(store.state.lock().unwrap().calls.is_empty());
}

#[tokio::test]
async fn a_share_needs_both_services_to_be_offered() {
    let store = Arc::new(Store::new(StopAt::Never));
    let delivery = Arc::new(Delivery::default());
    assert!(sharing::tool(None, Some(delivery)).is_none());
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
