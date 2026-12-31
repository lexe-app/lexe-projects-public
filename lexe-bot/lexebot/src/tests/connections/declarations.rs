use std::fs;

use lexe_bot_agent::provider::{Message, Provider};
use lexe_bot_core::log::Routine;
use lexe_byte_array::ByteArray;
use lexe_hex::hex;
use lexe_sha256::sha256;

use super::*;
use crate::run::ReleaseGates;

const MAIL_TOOLS: &[&str] = &[
    "search_mail",
    "read_mail",
    "save_attachment",
    "draft_mail",
    "send_mail",
];
const CALENDAR_TOOLS: &[&str] = &[
    "list_calendars",
    "list_events",
    "create_event",
    "update_event",
    "delete_event",
];
const FILE_TOOLS: &[&str] = &[
    "search_cloud_files",
    "list_cloud_folder",
    "read_cloud_file",
    "save_cloud_file",
    "upload_cloud_file",
];
const MANAGE: &[&str] =
    &["list_connections", "offer_connection", "disconnect_account"];

#[tokio::test(flavor = "multi_thread")]
async fn service_declaration_matrix() {
    for desktop in [false, true] {
        let (mut world, google) = world().await;
        world.has_computer = desktop;
        let endpoint = ScriptedEndpoint::start([]).await;
        let running = start(&mut world, &endpoint, false).await;
        let request = sample(&running);
        let baseline = capture(&running, &endpoint, &request).await;
        save(desktop, "closed", &baseline);
        running.stop().await;

        let running = start(&mut world, &endpoint, true).await;
        let mut client = Client::ready(&running).await;
        let accounts =
            [ada(), bob(), GoogleAccount::new("300", "casey@example.com")];
        let grants = [Grant::Mail, Grant::Calendar, Grant::Files];
        let mut ids = [None; 3];
        let mut previous = 0_u8;
        let mut empty = Vec::new();
        // One account changes at a time, so every grant combination is sampled.
        for mask in [0_u8, 1, 3, 2, 6, 7, 5, 4, 0] {
            if previous != mask {
                let bit = (previous ^ mask).trailing_zeros() as usize;
                if mask & (1 << bit) != 0 {
                    google.consent(give(accounts[bit].clone()));
                    ids[bit] =
                        Some(connected(client.connect(&[grants[bit]]).await));
                } else {
                    disconnect(&mut world, &running, ids[bit].take().unwrap())
                        .await;
                }
            }
            let bytes = capture(&running, &endpoint, &request).await;
            check_shape(&baseline, &bytes, mask, desktop);
            save(desktop, &format!("grants-{mask}"), &bytes);
            if mask == 0 {
                if empty.is_empty() {
                    empty = bytes;
                } else {
                    assert_eq!(empty, bytes);
                }
            }
            previous = mask;
        }

        google.consent(give(ada()));
        let ada_id = connected(client.connect(&[Grant::Mail]).await);
        let one = capture(&running, &endpoint, &request).await;
        google.consent(give(bob()));
        let bob_id = connected(client.connect(&[Grant::Mail]).await);
        let two = capture(&running, &endpoint, &request).await;
        assert_eq!(one, two);
        disconnect(&mut world, &running, ada_id).await;
        let remaining = capture(&running, &endpoint, &request).await;
        assert_eq!(one, remaining);

        google.revoke_account(&bob().subject);
        let connections = &running.home.connections;
        connections.invalidate(&bob_id);
        assert!(connections.access_token(&bob_id).await.is_err());
        world.connection(bob_id, is_broken).await;
        world.read_by(&running).await;
        let broken = capture(&running, &endpoint, &request).await;
        assert_eq!(empty, broken);

        google.consent(give(bob()));
        assert_eq!(connected(client.connect(&[Grant::Mail]).await), bob_id);
        let healed = capture(&running, &endpoint, &request).await;
        assert_eq!(remaining, healed);

        google.consent(give(accounts[2].clone()));
        connected(client.connect(&[Grant::Calendar, Grant::Files]).await);
        running.stop().await;

        let running = start(&mut world, &endpoint, false).await;
        Client::ready(&running).await;
        let still_closed =
            capture(&running, &endpoint, &sample(&running)).await;
        assert_eq!(baseline, still_closed);
        save(desktop, "closed-grants-7", &still_closed);
        running.stop().await;
        world.assert_clean().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_changes_the_next_request_and_history_outlives_the_grant() {
    let (mut world, google) = world().await;
    let [offer, _] = offering("unused");
    let search = || Reply::calls("", &[("mail", "search_mail", "{}")]);
    let Reply::Stream(late_search) = search() else {
        unreachable!();
    };
    let endpoint = ScriptedEndpoint::start([
        offer,
        search(),
        Reply::text("Read mail"),
        Reply::Held(Vec::new(), late_search),
        Reply::text("Disconnected"),
        search(),
        Reply::text("Still disconnected"),
    ])
    .await;
    let running = start(&mut world, &endpoint, true).await;
    let mut client = Client::ready(&running).await;
    let chat = chat_id();
    world.new_chat(chat, "Read my mail");
    world.path_is(chat, &OFFERED).await;

    google.consent(give(ada()));
    let id = connected(client.connect(&[Grant::Mail]).await);
    wait_for_reply(&world, chat, "Read mail").await;
    let bytes = endpoint.request_bytes();
    assert_eq!(bytes.len(), 3);
    save(true, "card-no-grants", &bytes[0]);
    save(true, "card-mail", &bytes[1]);
    let requests = endpoint.requests();
    assert!(!has(&requests[0], "search_mail"));
    assert!(has(&requests[1], "search_mail"));
    assert!(
        requests[1]["messages"]
            .to_string()
            .contains("ada@example.com")
    );
    assert!(requests[2]["messages"].to_string().contains("mail"));
    assert!(google.calls().iter().any(|call| call == "GET messages"));
    let provider_calls = google.calls();

    world.send(chat, "Read it again");
    wait_for_requests(&world, &endpoint, 4).await;
    assert!(has(&endpoint.requests()[3], "search_mail"));
    disconnect(&mut world, &running, id).await;
    let after_disconnect = google.calls();
    assert!(after_disconnect.starts_with(&provider_calls));
    endpoint.release();
    wait_for_reply(&world, chat, "Disconnected").await;
    world.send(chat, "Read it one more time");
    wait_for_reply(&world, chat, "Still disconnected").await;
    let requests = endpoint.requests();
    let after = &requests[5];
    assert!(!has(after, "search_mail"));
    assert!(after["messages"].to_string().contains("search_mail"));
    for next in [&requests[4], &requests[6]] {
        assert!(!has(next, "search_mail"));
        assert!(
            next["messages"]
                .to_string()
                .contains("No connection grants")
        );
    }
    let bytes = endpoint.request_bytes();
    save(true, "history-after-disconnect", &bytes[5]);
    assert_eq!(google.calls(), after_disconnect);
    running.stop().await;
    world.assert_clean().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_and_restart_change_prefill_and_routine_requests() {
    let (mut world, google) = world().await;
    let endpoint = ScriptedEndpoint::start([Reply::text("Ready")]).await;
    let running = start(&mut world, &endpoint, true).await;
    let chat = chat_id();
    world.new_chat(chat, "Start a thread");
    wait_for_reply(&world, chat, "Ready").await;
    assert!(!has(&endpoint.requests()[0], "list_events"));

    let mut client = Client::ready(&running).await;
    google.consent(give(ada()));
    let id = connected(client.connect(&[Grant::Calendar]).await);
    let task = Routine {
        chat: Some(chat),
        ..routines::routine(
            world.home,
            routines::daily_far_off(),
            "Check my calendar",
        )
    };
    let registered = world.request(None, Request::Routine(task.clone()));
    world.answered(registered).await;
    endpoint.push([Reply::text("Before the restart").with_usage(10, 1)]);
    running.home.prefill(chat);
    prefilled(&running, chat).await;
    let requests = endpoint.requests();
    assert_eq!(requests[1]["max_tokens"], 1);
    assert!(has(&requests[1], "list_events"));
    save(true, "prefill-calendar", &endpoint.request_bytes()[1]);

    running.stop().await;
    let running = start(&mut world, &endpoint, true).await;
    Client::ready(&running).await;
    endpoint.push([Reply::text("After the restart")]);
    world.request(None, Request::RunRoutine { routine: task.id });
    wait_for_reply(&world, chat, "After the restart").await;
    assert!(has(&endpoint.requests()[2], "list_events"));
    disconnect(&mut world, &running, id).await;

    endpoint.push([Reply::text("After disconnecting")]);
    world.request(None, Request::RunRoutine { routine: task.id });
    wait_for_reply(&world, chat, "After disconnecting").await;
    assert!(!has(&endpoint.requests()[3], "list_events"));
    let bytes = endpoint.request_bytes();
    save(true, "routine-calendar", &bytes[2]);
    save(true, "routine-no-grants", &bytes[3]);
    running.stop().await;
    world.assert_clean().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn shared_grants_span_providers_on_both_profiles() {
    for desktop in [false, true] {
        let google = FakeGoogle::start().await;
        let microsoft = FakeMicrosoft::start().await;
        let clients = ConnectClients {
            microsoft: Some(microsoft.client.clone()),
            ..clients(&google)
        };
        let mut world = world_of(clients, &microsoft.url).await;
        world.has_computer = desktop;
        let (entry, record) = world.grant(&google, &ada());
        world.set_vault(1, &vault_of(&[&entry]));
        world.write_as_home(vec![record]);
        let endpoint = ScriptedEndpoint::start([]).await;
        let running = start(&mut world, &endpoint, true).await;
        let mut client = Client {
            provider: ConnectionProvider::Microsoft,
            ..Client::new(&running)
        };
        client
            .connections(ready_to(vec![
                ConnectionProvider::Google,
                ConnectionProvider::Microsoft,
            ]))
            .await;
        let request = sample(&running);
        let before = capture(&running, &endpoint, &request).await;
        assert!(has(
            &serde_json::from_slice(&before).unwrap(),
            "search_mail"
        ));
        microsoft.consent(MicrosoftConsent::Give(carol()));
        let id = connected(client.connect(&[Grant::Mail]).await);
        let two = capture(&running, &endpoint, &request).await;
        assert_eq!(before, two);
        disconnect(&mut world, &running, id).await;
        let after = capture(&running, &endpoint, &request).await;
        assert_eq!(before, after);
        running.stop().await;
        world.assert_clean().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transport_retry_reuses_the_original_grant_snapshot() {
    let (mut world, google) = world().await;
    let endpoint = ScriptedEndpoint::start([
        Reply::HeldStatus(503, "{}".to_owned()),
        Reply::text("Tried again"),
    ])
    .await;
    let running = start(&mut world, &endpoint, true).await;
    let mut client = Client::ready(&running).await;
    let chat = chat_id();
    world.new_chat(chat, "Hi");
    wait_for_requests(&world, &endpoint, 1).await;
    assert!(!has(&endpoint.requests()[0], "search_mail"));
    google.consent(give(ada()));
    connected(client.connect(&[Grant::Mail]).await);
    endpoint.release();
    wait_for_reply(&world, chat, "Tried again").await;
    let bytes = endpoint.request_bytes();
    assert_eq!(bytes.len(), 2);
    assert_eq!(bytes[0], bytes[1]);
    endpoint.push([Reply::text("Next request")]);
    world.send(chat, "Continue");
    wait_for_reply(&world, chat, "Next request").await;
    assert!(has(&endpoint.requests()[2], "search_mail"));
    running.stop().await;
    world.assert_clean().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_request_uses_the_logged_grant_while_startup_is_held() {
    let (mut world, _google, entry) = waking().await;
    world.backend.hold_vault_reads(true);
    let endpoint =
        ScriptedEndpoint::start([Reply::text("Mail is visible")]).await;
    let running = start(&mut world, &endpoint, true).await;
    let chat = chat_id();
    world.new_chat(chat, "Read my mail");
    world
        .until("the pending vault read", |_| {
            (world.backend.vault_reads() == 1).then_some(())
        })
        .await;
    assert!(endpoint.request_bytes().is_empty());
    world.backend.hold_vault_reads(false);
    wait_for_requests(&world, &endpoint, 1).await;
    assert!(has(&endpoint.requests()[0], "search_mail"));
    let request = endpoint.request_bytes().pop().unwrap();
    assert!(
        !request
            .windows(entry.refresh_token.len())
            .any(|part| { part == entry.refresh_token.as_bytes() })
    );
    world.computer.set_state(ComputerState::Ready);
    wait_for_reply(&world, chat, "Mail is visible").await;
    running.stop().await;
    world.assert_clean().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_from_a_full_pin_can_be_declined_with_no_grant() {
    let (mut world, _google) = world().await;
    let endpoint = ScriptedEndpoint::start(offering("Fine")).await;
    let running = start(&mut world, &endpoint, false).await;
    let chat = chat_id();
    world.new_chat(chat, "Read my mail");
    world.path_is(chat, &OFFERED).await;
    running.stop().await;

    let running = start(&mut world, &endpoint, true).await;
    let call = head(&world.model(), &chat).unwrap();
    world.approve(chat, call, false);
    wait_for_reply(&world, chat, "Fine").await;
    let requests = endpoint.requests();
    assert!(has(&requests[0], "search_mail"));
    assert!(!has(&requests[1], "search_mail"));
    assert!(
        requests[1]["messages"]
            .to_string()
            .contains("Denied by the user.")
    );
    running.stop().await;
    world.assert_clean().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_approved_write_reports_the_missing_account_to_the_model() {
    let (mut world, google) = world().await;
    let endpoint = ScriptedEndpoint::start([
        Reply::calls("", &[("send", "send_mail", TO_BOB)]),
        Reply::text("Please approve a new draft"),
    ])
    .await;
    let running = start(&mut world, &endpoint, true).await;
    let mut client = Client::ready(&running).await;
    google.consent(give(ada()));
    let id = connected(client.connect(&[Grant::Mail]).await);
    let chat = chat_id();
    world.new_chat(chat, "Send the mail");
    let call = world
        .until("the signed approval card", |model| {
            let id = head(model, &chat)?;
            let node = model.node(&id)?;
            matches!(
                &node.node.payload,
                Payload::ToolCall {
                    gate: Some(Gate::SignedApproval),
                    ..
                }
            )
            .then_some(id)
        })
        .await;
    disconnect(&mut world, &running, id).await;
    google.consent(give(bob()));
    connected(client.connect(&[Grant::Mail]).await);
    let signed = Request::approval_message(&call, true, "send_mail", TO_BOB);
    let sig = world.account.account_key().sign_raw(&signed);
    world.request(
        Some(chat),
        Request::Approve {
            call,
            allow: true,
            sig: Some(sig),
        },
    );
    wait_for_reply(&world, chat, "Please approve a new draft").await;

    let why = "The approved account is no longer available. Nothing was changed. Ask for approval again.";
    let model = world.model();
    let result = format!("error send: {why}");
    assert!(path(&model, &chat).contains(&result));
    let requests = endpoint.requests();
    let messages = requests[1]["messages"].as_array().unwrap();
    assert!(messages.iter().any(|message| {
        message["role"] == "tool"
            && message["tool_call_id"] == "send"
            && message["content"]
                .as_str()
                .is_some_and(|text| text.contains(why))
    }));
    assert!(google.sent(&bob()).is_empty());
    running.stop().await;
    world.assert_clean().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fork_restores_a_sparse_pin_then_changes_computer_profiles() {
    let (mut world, google) = world().await;
    world.has_computer = false;
    let endpoint = ScriptedEndpoint::start([Reply::text("Pinned")]).await;
    let running = start(&mut world, &endpoint, false).await;
    let chat = chat_id();
    world.new_chat(chat, "Start a thread");
    wait_for_reply(&world, chat, "Pinned").await;
    running.stop().await;

    // Keep an old-style prompt on the shared path. Its one existing
    // service declaration and summary should survive the restoration.
    let model = world.model();
    let at = head(&model, &chat).unwrap();
    let mut node = model.node(&at).unwrap().node.clone();
    let mut harness: Value =
        serde_json::from_str(node.harness.as_deref().unwrap()).unwrap();
    let pin = &mut harness["prompt"];
    pin["tools"].as_array_mut().unwrap().retain_mut(|tool| {
        let name = tool["function"]["name"].as_str().unwrap();
        if name == "list_calendars" {
            tool["function"]["description"] = json!("Pinned calendar schema");
            return true;
        }
        ![MANAGE, MAIL_TOOLS, CALENDAR_TOOLS, FILE_TOOLS]
            .iter()
            .any(|family| family.contains(&name))
    });
    let system = pin["system"]
        .as_str()
        .unwrap()
        .lines()
        .filter_map(|line| {
            let Some((name, _)) = line
                .strip_prefix("- ")
                .and_then(|line| line.split_once(": "))
            else {
                return Some(line);
            };
            if name == "list_calendars" {
                return Some("- list_calendars: Pinned calendar summary");
            }
            (![MANAGE, MAIL_TOOLS, CALENDAR_TOOLS, FILE_TOOLS]
                .iter()
                .any(|family| family.contains(&name)))
            .then_some(line)
        })
        .filter(|line| {
            !line.contains("Mail, calendar and cloud files at a provider")
        })
        .collect::<Vec<_>>()
        .join("\n");
    pin["system"] = json!(system);
    node.id = NodeId::from_rng(&mut SysRng::new());
    node.parent = Some(at);
    node.harness = Some(harness.to_string());
    let legacy = node.id;
    world.write_as_home(vec![Body::Node(node)]);

    let running = start(&mut world, &endpoint, true).await;
    let mut client = Client::ready(&running).await;
    google.consent(give(ada()));
    connected(
        client
            .connect(&[Grant::Mail, Grant::Calendar, Grant::Files])
            .await,
    );
    let fork = chat_id();
    let re = world.request(
        None,
        Request::Fork {
            chat: fork,
            from_chat: chat,
            head: Some(legacy),
        },
    );
    world.answered(re).await;
    endpoint.push([
        Reply::too_long(),
        Reply::text("The shared thread started"),
        Reply::text("Restored"),
    ]);
    world.send(fork, "Continue");
    wait_for_reply(&world, fork, "Restored").await;
    let requests = endpoint.requests();
    let restored = &requests[1];
    assert!(has(restored, "offer_connection"));
    assert!(has(restored, "search_mail"));
    assert!(has(restored, "search_cloud_files"));
    assert!(!has(restored, "save_cloud_file"));
    assert!(
        restored["tools"]
            .to_string()
            .contains("Pinned calendar schema")
    );
    assert!(
        system_text(restored)
            .contains("- list_calendars: Pinned calendar summary")
    );
    assert!(system_text(restored).contains("The turn ends at the card"));
    assert!(requests[2].get("tools").is_none());
    assert!(has(&requests[3], "list_calendars"));
    save(false, "legacy-fork", &endpoint.request_bytes()[1]);
    running.stop().await;

    world.has_computer = true;
    let running = start(&mut world, &endpoint, true).await;
    Client::ready(&running).await;
    endpoint.push([Reply::text("Repinned on desktop")]);
    world.send(fork, "Continue on the desktop");
    wait_for_reply(&world, fork, "Repinned on desktop").await;
    let requests = endpoint.requests();
    assert!(has(&requests[4], "save_cloud_file"));
    assert!(!system_text(&requests[4]).contains("Pinned calendar summary"));
    let node = world
        .model()
        .node(&head(&world.model(), &fork).unwrap())
        .unwrap()
        .node
        .clone();
    let entry: Value =
        serde_json::from_str(node.harness.as_deref().unwrap()).unwrap();
    assert!(entry["prompt"].is_object());
    running.stop().await;

    world.has_computer = false;
    let running = start(&mut world, &endpoint, true).await;
    Client::ready(&running).await;
    endpoint.push([Reply::text("Back on Free")]);
    world.send(fork, "Continue on Free");
    wait_for_reply(&world, fork, "Back on Free").await;
    let requests = endpoint.requests();
    assert!(has(&requests[5], "search_cloud_files"));
    assert!(!has(&requests[5], "save_cloud_file"));
    assert!(!has(&requests[5], "upload_cloud_file"));
    assert!(!has(&requests[5], "save_attachment"));
    running.stop().await;
    world.assert_clean().await;
}

async fn start(
    world: &mut World,
    endpoint: &ScriptedEndpoint,
    enabled: bool,
) -> Running {
    world.patience = Duration::from_secs(30);
    world.account.provider_url = endpoint.url().to_owned();
    endpoint.set_aside(test_utils::is_title);
    let wiring = TapWiring {
        computer: world.computer(),
        sites: Reach::Public,
    };
    let config = world.start_config().await;
    let running = if enabled {
        Running::start(config, &wiring).await.unwrap()
    } else {
        Running::start_with_gates(
            config,
            &wiring,
            ReleaseGates::default(),
            None,
        )
        .await
        .unwrap()
    };
    if !world.has_computer {
        let log = &running.home.log;
        let seq = log.read(Model::seq);
        log.vouch(Some(test_utils::seen(&world.backend, &world.account, seq)));
        world.prompt_saved(&running).await;
    }
    running
}

fn sample(running: &Running) -> ProviderRequest {
    let prompt = &running.home.prompt;
    let tap = &running.home.tap;
    ProviderRequest {
        model: tap.default_model().clone(),
        messages: vec![
            Message::System {
                text: prompt.system.clone(),
            },
            Message::User {
                text: "Can you read my email?".to_owned(),
                images: vec![],
            },
        ],
        tools: prompt.tools.clone(),
        max_tokens: Some(1024),
        cache_key: Some("grant-matrix".to_owned()),
        cache_secret: None,
        params: Default::default(),
    }
}

async fn capture(
    running: &Running,
    endpoint: &ScriptedEndpoint,
    request: &ProviderRequest,
) -> Vec<u8> {
    endpoint.push([Reply::text("Done")]);
    running
        .home
        .tap
        .stream(request.clone())
        .await
        .unwrap()
        .response()
        .await
        .unwrap();
    endpoint.request_bytes().pop().unwrap()
}

fn check_shape(baseline: &[u8], filtered: &[u8], mask: u8, desktop: bool) {
    let baseline: Value = serde_json::from_slice(baseline).unwrap();
    let filtered: Value = serde_json::from_slice(filtered).unwrap();
    let declarations = |body: &Value| body["tools"].as_array().unwrap().clone();
    let includes = |name: &str| {
        ![(MAIL_TOOLS, 1), (CALENDAR_TOOLS, 2), (FILE_TOOLS, 4)]
            .iter()
            .any(|(tools, bit)| tools.contains(&name) && mask & bit == 0)
    };
    let baseline_tools = declarations(&baseline);
    let name =
        |tool: &Value| tool["function"]["name"].as_str().unwrap().to_owned();
    for tool in MANAGE.iter().copied().chain(["offer_connector"]) {
        assert!(has(&baseline, tool) && has(&filtered, tool), "{tool}");
    }
    for tool in ["save_attachment", "save_cloud_file", "upload_cloud_file"] {
        assert_eq!(has(&baseline, tool), desktop, "{tool}");
    }
    let expected = baseline_tools
        .into_iter()
        .filter(|tool| includes(&name(tool)));
    let mut actual = declarations(&filtered);
    let offer = actual
        .iter_mut()
        .find(|tool| name(tool) == "offer_connection")
        .unwrap();
    let description = offer["function"]["description"].as_str().unwrap();
    assert!(description.contains("mail, calendars or cloud files"));
    assert!(description.contains("offer_connection with the matching kind"));
    let old = baseline["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| name(tool) == "offer_connection")
        .unwrap();
    offer["function"]["description"] = old["function"]["description"].clone();
    assert_eq!(actual, expected.collect::<Vec<_>>());

    let index = |body: &Value| {
        system_text(body)
            .split_once("\n<tools>\n")
            .unwrap()
            .1
            .split_once("\n</tools>")
            .unwrap()
            .0
            .to_owned()
    };
    let baseline_index = index(&baseline);
    let expected = baseline_index
        .lines()
        .filter(|line| {
            let tool =
                line.strip_prefix("- ").unwrap().split_once(": ").unwrap().0;
            includes(tool)
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(index(&filtered), expected);
    let prompt = system_text(&filtered);
    for wording in [
        "a task or capability",
        "the provider handles sign-in",
        "If declined, offer again only if asked",
        "A broken connection",
        "Never ask the user for a password",
        "A file or a folder the user names",
    ] {
        assert!(
            prompt.to_lowercase().contains(&wording.to_lowercase()),
            "{wording}"
        );
    }
    assert_eq!(baseline["messages"][1], filtered["messages"][1]);
    assert_eq!(baseline["prompt_cache_key"], filtered["prompt_cache_key"]);
}

fn system_text(body: &Value) -> &str {
    body["messages"][0]["content"].as_str().unwrap()
}

fn has(body: &Value, name: &str) -> bool {
    body["tools"].as_array().is_some_and(|tools| {
        tools.iter().any(|tool| tool["function"]["name"] == name)
    })
}

async fn disconnect(world: &mut World, running: &Running, id: ConnectionId) {
    let re = world.disconnect(id);
    world.answered(re).await;
    world.connection(id, ConnectionState::is_disconnected).await;
    world.read_by(running).await;
}

async fn wait_for_reply(world: &World, chat: ChatId, reply: &str) {
    world.until(reply, |model| {
        let node = model.node(&head(model, &chat)?)?;
        let answered = matches!(&node.node.payload, Payload::Assistant { text, .. } if text == reply);
        (answered && !model.running(&chat)).then_some(())
    }).await;
}

async fn wait_for_requests(
    world: &World,
    endpoint: &ScriptedEndpoint,
    count: usize,
) {
    world
        .until("the model request", |_| {
            (endpoint.request_bytes().len() >= count).then_some(())
        })
        .await;
}

fn save(desktop: bool, name: &str, body: &[u8]) {
    let Some(dir) = std::env::var_os("LEXE_BOT_GRANT_CAPTURE_DIR") else {
        return;
    };
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    let profile = if desktop { "desktop" } else { "free" };
    if matches!(name, "base" | "closed") {
        let digest = hex::encode(sha256::digest(body).as_slice());
        fs::write(dir.join(format!("{profile}-{name}.sha256")), digest)
            .unwrap();
    }
    let mut capture: Value = serde_json::from_slice(body).unwrap();
    if let Some(secret) = capture["user_cache_secret"].as_str() {
        capture["user_cache_secret"] = json!("0".repeat(secret.len()));
    }
    let capture = serde_json::to_vec(&capture).unwrap();
    assert_eq!(capture.len(), body.len());
    fs::write(dir.join(format!("{profile}-{name}.json")), capture).unwrap();
}
