//! The tools with which an incognito chat changes files, mail, calendars,
//! cloud files and a connector's service: each leaves what it was asked to
//! make where it was asked to, and nothing anywhere else.

use std::collections::BTreeSet;

use lexe_bot_agent::computer::ComputerError;
use lexe_bot_core::{
    log::{ConnectorState, Grant, SendMode},
    vault::{Vault, VaultEntry},
};

use super::{
    tools::{CONNECTED, declared, result, start},
    *,
};
use crate::{
    connections::ConnectionSource,
    test_utils::{
        Lines,
        google::FakeGoogle,
        mail::{FakeMail, INVOICE_PDF},
        search::FakeSearch,
    },
    tests::{
        connections::{self, ada},
        connectors::{self, FakeService},
    },
};

const SEND: (&str, &str, &str) = (
    "c-send",
    "send_mail",
    r#"{"to":["bob@example.com"],"subject":"quokka sent","text":"quokka"}"#,
);

/// A cloud home in `auto` mode, where only what reaches others asks, with
/// Ada's Google account and a connector connected.
struct Connected {
    world: World,
    google: FakeGoogle,
    service: FakeService,
    search: FakeSearch,
}

impl Connected {
    async fn new() -> Self {
        let (mut world, google) = connections::world().await;
        let scopes = [
            "gmail.compose",
            "gmail.readonly",
            "calendar.events",
            "calendar.calendarlist.readonly",
            "drive.file",
            "drive.readonly",
        ]
        .map(|scope| format!("https://www.googleapis.com/auth/{scope}"));
        let scopes = scopes.each_ref().map(String::as_str);
        let (account, mut record) =
            world.grant_scopes(&google, &ada(), &scopes);
        let Body::Connection { connection, .. } = &mut record else {
            unreachable!();
        };
        connection.grants = vec![Grant::Mail, Grant::Calendar, Grant::Files];

        let service = FakeService::start().await;
        let connector =
            world.connector_at(&service.server(), ConnectorState::Connected);
        let token = connectors::refresh_token(0);
        let connector_entry = connectors::entry(&service, connector.id, &token);
        let vault = Vault {
            entries: vec![VaultEntry::OAuth(account), connector_entry],
            rest: Default::default(),
        };
        world.set_vault(1, &vault);
        world.write_as_home(vec![record, connectors::record(connector)]);
        let settings = connections::settings(Mode::Auto, SendMode::Ask);
        world.device.write(&world.backend, settings);
        Self {
            world,
            google,
            service,
            search: FakeSearch::start().await,
        }
    }

    /// The home, once its accounts are ready and the log has its
    /// connector's tools, which the first listing records.
    async fn start(
        &mut self,
        replies: impl IntoIterator<Item = Reply>,
    ) -> (ScriptedEndpoint, Running) {
        let computer = self.world.computer.clone();
        let (provider, running) = start(
            &mut self.world,
            &self.search,
            computer,
            Reach::Public,
            replies,
        )
        .await;
        let home = &running.home;
        home.connections.ready().await;
        let connector = home.connectors.named("Tasks").unwrap();
        home.connectors.tools(&connector).await.unwrap();
        self.world
            .until("the connector's tools", |model| {
                let connector = model.connector(&connector.id)?;
                (!connector.tools.is_empty()).then_some(())
            })
            .await;
        self.world.read_by(&running).await;
        (provider, running)
    }
}

/// The account's signature that allows `call` or not.
fn sign(
    key: &ed25519::KeyPair,
    call: &Node,
    allow: bool,
) -> ed25519::Signature {
    let Payload::ToolCall { name, input, .. } = &call.payload else {
        panic!("Expected a call, got {call:?}");
    };
    key.sign_raw(&Request::approval_message(&call.id, allow, name, input))
}

/// The call that `outcome` waits at, and the receipt for its answer.
fn waits(outcome: IncognitoOutcome) -> (NodeId, NodeId) {
    match outcome {
        IncognitoOutcome::Approval { call, receipt } => (call, receipt),
        outcome => panic!("Expected an approval, got {outcome:?}"),
    }
}

/// Each tool does what it was asked, a mail and a connector's call once
/// approved, and the home keeps no record of any of it.
#[tokio::test]
async fn each_action_is_all_that_is_left() {
    let mut connected = Connected::new().await;
    let google = &connected.google;
    let computer = connected.world.computer.clone();
    let old = Path::new("quokka-old.txt");
    computer.write(old, b"quokka old").await.unwrap();

    let mut mail = FakeMail::invoice("quokka-mail");
    mail.subject = "quokka invoice".to_owned();
    google.add_mail(&ada(), mail);
    let event = |title: &str| {
        let event = json!({
            "summary": title,
            "start": { "dateTime": "2026-11-20T09:00:00Z" },
            "end": { "dateTime": "2026-11-20T10:00:00Z" },
        });
        google.add_event(&ada(), None, event)
    };
    let (moved, deleted) = (event("quokka moved"), event("quokka deleted"));
    let drive_file = google.add_drive_file(
        &ada(),
        "root",
        "quokka-plan.txt",
        "text/plain",
        b"quokka plan",
    );

    let inputs = [
        (
            "write",
            json!({ "path": "quokka/new.txt", "content": "quokka new" }),
        ),
        (
            "edit",
            json!({
                "path": "quokka-old.txt",
                "edits": [{ "oldText": "old", "newText": "edited" }],
            }),
        ),
        ("list_connections", json!({})),
        ("search_mail", json!({ "text": "quokka" })),
        ("read_mail", json!({ "id": "quokka-mail" })),
        (
            "save_attachment",
            json!({
                "id": "quokka-mail",
                "attachment": 1,
                "path": "quokka-saved.pdf",
            }),
        ),
        (
            "draft_mail",
            json!({
                "to": ["bob@example.com"],
                "subject": "quokka draft",
                "text": "quokka",
            }),
        ),
        ("list_calendars", json!({})),
        (
            "list_events",
            json!({
                "from": "2026-11-20T00:00:00Z",
                "to": "2026-11-21T00:00:00Z",
            }),
        ),
        (
            "create_event",
            json!({
                "title": "quokka made",
                "start": "2026-11-21T09:00",
                "end": "2026-11-21T10:00",
                "tz": "Europe/Berlin",
            }),
        ),
        (
            "update_event",
            json!({ "id": moved, "notify": false, "title": "quokka renamed" }),
        ),
        ("delete_event", json!({ "id": deleted, "notify": false })),
        ("search_cloud_files", json!({ "query": "quokka" })),
        ("list_cloud_folder", json!({})),
        ("read_cloud_file", json!({ "id": drive_file })),
        (
            "save_cloud_file",
            json!({ "id": drive_file, "path": "quokka-plan.txt" }),
        ),
        (
            "upload_cloud_file",
            json!({ "path": "quokka-old.txt", "name": "quokka-up.txt" }),
        ),
        ("list_connector_tools", json!({ "connector": "Tasks" })),
    ];
    let inputs = inputs.map(|(tool, input)| (tool, input.to_string()));
    let calls = inputs
        .each_ref()
        .map(|(tool, i)| (*tool, *tool, i.as_str()));
    let add = json!({
        "connector": "Tasks",
        "tool": "add_task",
        "arguments": { "title": "quokka task" },
    });
    let add = ("c-add", "call_connector_tool", &*add.to_string());
    let (provider, running) = connected
        .start([
            Reply::calls("quokka plan", &calls),
            Reply::calls("", &[SEND]),
            Reply::calls("", &[add]),
            Reply::stall("quokka partial"),
        ])
        .await;
    let Connected {
        world,
        google,
        service,
        ..
    } = &connected;
    let home = &running.home;
    let mut device = connect(world, true).await;
    assert!(capable(&mut device).await);
    let before = Saved::read(world, home);
    let (diagnostics, _capture) = Lines::capture_at(tracing::Level::DEBUG);
    trace_probe("public diagnostic");

    let (run, user) = open_turn(home, world.device.writer);
    let mut path = vec![user];
    run_path(&mut device, &run, &path).await;
    let (call, receipt) = waits(outcome(&mut device, &mut path).await);
    for (tool, found) in [
        ("write", "quokka/new.txt"),
        ("edit", "quokka-old.txt"),
        ("list_connections", "ada@example.com"),
        ("search_mail", "quokka invoice"),
        ("read_mail", "invoice-42.pdf"),
        ("save_attachment", "quokka-saved.pdf"),
        ("draft_mail", "draft"),
        ("list_calendars", "ada@example.com"),
        ("list_events", "quokka moved"),
        ("create_event", "quokka made"),
        ("update_event", "quokka renamed"),
        ("delete_event", "ada@example.com"),
        ("search_cloud_files", "quokka-plan.txt"),
        ("list_cloud_folder", "quokka-plan.txt"),
        ("read_cloud_file", "quokka plan"),
        ("save_cloud_file", "quokka-plan.txt"),
        ("upload_cloud_file", "quokka-up.txt"),
        ("list_connector_tools", "add_task"),
    ] {
        let (text, is_error) = result(&path, tool);
        assert!(!is_error && text.contains(found), "{tool}: {text}");
    }
    assert!(google.sent(&ada()).is_empty());

    let key = world.account.account_key();
    let sig = sign(&key, path.last().unwrap(), true);
    let to_call = text_path(path.clone());
    answer(&mut device, &run, &to_call, call, receipt, true, Some(sig)).await;
    let (call, receipt) = waits(outcome(&mut device, &mut path).await);
    assert!(service.calls().is_empty());
    approve(&mut device, &run, &path, call, receipt).await;
    until_text(&mut device, "quokka partial", &mut path).await;
    stop(&mut device, &run).await;
    let ended = outcome(&mut device, &mut path).await;
    assert_eq!(ended, IncognitoOutcome::Stopped);
    for call in ["c-send", "c-add"] {
        let (text, is_error) = result(&path, call);
        assert!(!is_error, "{call}: {text}");
    }

    // What was asked for is there, and nothing beside it.
    let list = async |path: &str| {
        let entries = computer.list(Path::new(path)).await.unwrap();
        let names = entries.into_iter().map(|entry| entry.name);
        names.collect::<BTreeSet<_>>()
    };
    let made = ["quokka", "quokka-old.txt", "quokka-plan.txt"];
    let made = made.into_iter().chain(["quokka-saved.pdf"]);
    assert_eq!(list("").await, made.map(str::to_owned).collect());
    assert_eq!(list("quokka").await, BTreeSet::from(["new.txt".to_owned()]));
    for (file, data) in [
        ("quokka/new.txt", &b"quokka new"[..]),
        ("quokka-old.txt", b"quokka edited"),
        ("quokka-saved.pdf", INVOICE_PDF),
        ("quokka-plan.txt", b"quokka plan"),
    ] {
        assert_eq!(computer.file(file).as_deref(), Some(data), "{file}");
    }
    let [sent] = &google.sent(&ada())[..] else {
        panic!("Expected one mail sent");
    };
    assert_eq!(sent.header("Subject").as_deref(), Some("quokka sent"));
    let [draft] = &google.drafts(&ada())[..] else {
        panic!("Expected one draft");
    };
    assert_eq!(draft.header("Subject").as_deref(), Some("quokka draft"));
    let renamed = google.event(&ada(), None, &moved).unwrap();
    assert_eq!(renamed["summary"], "quokka renamed");
    assert_eq!(google.event(&ada(), None, &deleted), None);
    let files = google.drive_files(&ada()).into_iter();
    let files = files.map(|file| (file.name, file.data)).collect::<Vec<_>>();
    let uploaded = ("quokka-up.txt".to_owned(), b"quokka edited".to_vec());
    let plan = ("quokka-plan.txt".to_owned(), b"quokka plan".to_vec());
    assert_eq!(files, [plan, uploaded]);
    let task = ("add_task".to_owned(), json!({ "title": "quokka task" }));
    assert_eq!(service.calls(), [task]);

    let requests = provider.requests();
    let offered = declared(&requests[0]);
    assert!(CONNECTED.iter().all(|name| offered.contains(name)));
    let system = requests[0]["messages"][0]["content"].as_str().unwrap();
    assert!(system.contains("list_connector_tools gives"), "{system}");
    // One write for each of the four files.
    let mut after = before;
    after.writes += 4;
    assert_eq!(Saved::read(world, home), after);
    no_private(&diagnostics);
    running.stop().await;
    assert_eq!(world.backend.log(), after.log);
}

/// A call that waits for a signed approval runs for the account's signature
/// over that call and that answer alone, once, and the signature is kept
/// nowhere.
#[tokio::test]
async fn a_mail_is_sent_for_the_accounts_signature_alone() {
    let mut connected = Connected::new().await;
    let (_provider, running) = connected
        .start([
            Reply::calls("", &[SEND]),
            Reply::stall("quokka partial"),
            Reply::calls("", &[SEND]),
            Reply::stall("quokka partial"),
        ])
        .await;
    let Connected { world, google, .. } = &connected;
    let home = &running.home;
    let mut device = connect(world, true).await;
    assert!(capable(&mut device).await);
    let before = Saved::read(world, home);
    let (diagnostics, _capture) = Lines::capture_at(tracing::Level::DEBUG);
    trace_probe("public diagnostic");

    let (run, user) = open_turn(home, world.device.writer);
    let mut path = vec![user];
    run_path(&mut device, &run, &path).await;
    let (call, receipt) = waits(outcome(&mut device, &mut path).await);
    let to_call = text_path(path.clone());
    let node = path.last().unwrap();
    assert!(matches!(
        node.payload,
        Payload::ToolCall {
            gate: Some(Gate::SignedApproval),
            ..
        }
    ));

    let key = world.account.account_key();
    let stranger = ed25519::KeyPair::from_rng(&mut SysRng::new());
    let mut other_call = node.clone();
    other_call.id = NodeId::from_rng(&mut SysRng::new());
    let mut other_input = node.clone();
    let Payload::ToolCall { input, .. } = &mut other_input.payload else {
        unreachable!();
    };
    *input = input.replace("bob@", "eve@");
    for (allow, sig) in [
        (true, None),
        (false, None),
        (true, Some(sign(&stranger, node, true))),
        (true, Some(sign(&key, &other_call, true))),
        (true, Some(sign(&key, &other_input, true))),
        (true, Some(sign(&key, node, false))),
        (false, Some(sign(&key, node, true))),
    ] {
        answer(&mut device, &run, &to_call, call, receipt, allow, sig).await;
        refused(&mut device, IncognitoRefusal::Approval).await;
        assert!(google.sent(&ada()).is_empty());
        assert_eq!(Saved::read(world, home), before);
    }

    let sig = sign(&key, node, true);
    answer(&mut device, &run, &to_call, call, receipt, true, Some(sig)).await;
    until_text(&mut device, "quokka partial", &mut path).await;
    stop(&mut device, &run).await;
    outcome(&mut device, &mut path).await;
    assert!(!result(&path, "c-send").1);
    assert_eq!(google.sent(&ada()).len(), 1);
    assert_eq!(Saved::read(world, home), before);
    answer(&mut device, &run, &to_call, call, receipt, true, Some(sig)).await;
    refused(&mut device, IncognitoRefusal::Approval).await;
    assert_eq!(google.sent(&ada()).len(), 1);

    // A signed no ends the call without a mail.
    let (run, user) = open_turn(home, world.device.writer);
    let mut denied = vec![user];
    run_path(&mut device, &run, &denied).await;
    let (call, receipt) = waits(outcome(&mut device, &mut denied).await);
    let no = sign(&key, denied.last().unwrap(), false);
    let to_call = text_path(denied.clone());
    answer(&mut device, &run, &to_call, call, receipt, false, Some(no)).await;
    until_text(&mut device, "quokka partial", &mut denied).await;
    stop(&mut device, &run).await;
    outcome(&mut device, &mut denied).await;
    assert!(result(&denied, "c-send").1);
    assert_eq!(google.sent(&ada()).len(), 1);

    for (path, sig) in [(&path, sig), (&denied, no)] {
        let sig = sig.to_string();
        assert!(!serde_json::to_string(path).unwrap().contains(&sig));
        assert!(!diagnostics.lines().iter().any(|l| l.contains(&sig)));
    }
    assert_eq!(Saved::read(world, home), before);
    no_private(&diagnostics);
    running.stop().await;
}

/// An action that fails, at the computer, the provider or the connector,
/// says why to the model alone.
#[tokio::test]
async fn a_failed_action_leaves_nothing_in_diagnostics() {
    let mail = r#"{"to":["quokka"],"subject":"quokka","text":"quokka"}"#;
    let saves = r#"{"id":"quokka","attachment":1,"path":"quokka.txt"}"#;
    let edits = r#"{"path":"quokka.txt",
        "edits":[{"oldText":"quokka","newText":"b"}]}"#;
    let changes = r#"{"id":"quokka","notify":false,"title":"quokka"}"#;
    let calls = [
        ("c-input", "write", r#"{"quokka":1}"#),
        (
            "c-write",
            "write",
            r#"{"path":"quokka.txt","content":"quokka"}"#,
        ),
        ("c-edit", "edit", edits),
        ("c-read", "read_mail", r#"{"id":"quokka"}"#),
        ("c-attached", "save_attachment", saves),
        ("c-draft", "draft_mail", mail),
        (
            "c-list",
            "list_events",
            r#"{"from":"quokka","to":"quokka"}"#,
        ),
        (
            "c-create",
            "create_event",
            r#"{"title":"quokka","start":"quokka","end":"quokka"}"#,
        ),
        ("c-update", "update_event", changes),
        (
            "c-delete",
            "delete_event",
            r#"{"id":"quokka","notify":false}"#,
        ),
        ("c-cloud", "read_cloud_file", r#"{"id":"quokka"}"#),
        (
            "c-save",
            "save_cloud_file",
            r#"{"id":"quokka","path":"quokka.txt"}"#,
        ),
        ("c-upload", "upload_cloud_file", r#"{"path":"quokka.txt"}"#),
        (
            "c-tools",
            "list_connector_tools",
            r#"{"connector":"quokka"}"#,
        ),
        (
            "c-call",
            "call_connector_tool",
            r#"{"connector":"quokka","tool":"quokka"}"#,
        ),
    ];
    let mut connected = Connected::new().await;
    let (_provider, running) = connected
        .start([Reply::calls("", &calls), Reply::stall("quokka partial")])
        .await;
    let Connected {
        world,
        google,
        service,
        ..
    } = &connected;
    let home = &running.home;
    let full = ComputerError::Other("quokka disk is full".to_owned());
    world.computer.refuse_writes(Some(full));
    let mut device = connect(world, true).await;
    assert!(capable(&mut device).await);
    let before = Saved::read(world, home);
    let (diagnostics, _capture) = Lines::capture_at(tracing::Level::DEBUG);
    trace_probe("public diagnostic");

    let (run, user) = open_turn(home, world.device.writer);
    let mut path = vec![user];
    run_path(&mut device, &run, &path).await;
    until_text(&mut device, "quokka partial", &mut path).await;
    stop(&mut device, &run).await;
    outcome(&mut device, &mut path).await;
    for (call, ..) in calls {
        let (text, is_error) = result(&path, call);
        assert!(is_error, "{call}: {text}");
    }

    assert!(google.drafts(&ada()).is_empty());
    assert!(google.drive_files(&ada()).is_empty());
    assert!(service.calls().is_empty());
    assert_eq!(Saved::read(world, home), before);
    no_private(&diagnostics);
    running.stop().await;
}

/// Stop, and the loss of the session, each end a request to a connected
/// service that it never answers, and free the chat for another run.
#[tokio::test]
async fn an_interrupted_action_ends_its_request() {
    for lost in [false, true] {
        let list = ("c", "list_connector_tools", r#"{"connector":"Tasks"}"#);
        let mut connected = Connected::new().await;
        let (_provider, running) =
            connected.start([Reply::calls("", &[list])]).await;
        let Connected { world, service, .. } = &connected;
        let mut lists = service.hold_lists();
        let home = &running.home;
        let mut device = connect(world, true).await;
        assert!(capable(&mut device).await);
        let before = Saved::read(world, home);

        let (run, user) = open_turn(home, world.device.writer);
        let mut path = vec![user];
        run_path(&mut device, &run, &path).await;
        let held = tokio::time::timeout(PATIENCE, lists.recv()).await;
        let mut held = held.expect("A list in time").unwrap();
        assert!(home.in_use.working(Instant::now()));
        match lost {
            true => drop(device),
            false => {
                stop(&mut device, &run).await;
                let ended = outcome(&mut device, &mut path).await;
                assert_eq!(ended, IncognitoOutcome::Stopped);
            }
        }
        tokio::time::timeout(PATIENCE, held.closed())
            .await
            .expect("The request ends");
        world
            .until("the run to end", |_| {
                let free = !home.in_use.working(Instant::now());
                let private = home.incognito.as_ref().unwrap();
                (free && private.reserve(run.chat).is_some()).then_some(())
            })
            .await;
        assert_eq!(Saved::read(world, home), before);
        running.stop().await;
    }
}
