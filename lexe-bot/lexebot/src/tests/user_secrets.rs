//! The user's secrets on a cloud home: kept, replaced, given other uses and
//! deleted as a client asks, squared with the log at the start, scrubbed
//! from 8 characters, and used by the agent by name.

use lexe_bot_agent::test_utils::endpoint::Reply;
use lexe_bot_core::{
    log::{Routine, Schedule, SecretUse, UserSecret},
    secret::{Refusal, SecretField},
    session::{SecretOutcome, SecretValue, ToHome},
    vault::{SecretEntry, Vault, VaultEntry},
};
use lexe_cloud_browser::fake::{Reaction, Site};
use serde_json::{Map, Value, json};

use super::{memory::system, routines, *};
use crate::{
    browser::computer::fake_browser, home::Home, test_utils::site::FakeSite,
    time,
};

/// A secret's value, made up.
const VALUE: &str = "sk_test_4eC39HqLyjWDarjtT1zdp7dc";
/// Another, which replaces it.
const OTHER: &str = "rk_test_51Hx2PqLyjWDarjtT1zd";
/// A value as short as one may be.
const SHORT: &str = "pa55word";

/// The heading of the `<secrets>` section's list.
const HEADING: &str = "The user's secrets right now. lexe.bot rewrites this \
    list each time the user sends a message, so it is newer than everything \
    in the chat below. The user can add, change or delete a secret at any \
    time, also in the middle of a chat: a secret that you used earlier and \
    that is not listed here has since been deleted, and you can no longer \
    use it.";

const REQUEST: SecretUse = SecretUse::Request;
const PROGRAM: SecretUse = SecretUse::Program;
const PAGE: SecretUse = SecretUse::Page;

/// A secret is kept, replaced and deleted as a client asks: the vault holds
/// its value, and the record that follows names it, its uses and its
/// sites, never the value. A put that breaks a rule changes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_secret_is_kept_replaced_and_deleted() {
    let world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::new(&running);
    let home = world.home;
    let recorded = || world.model().secret(&home, "stripe-key").cloned();
    let kept = || {
        let (version, vault) = world.vault();
        let entries = vault.secrets().map(|entry| {
            (entry.name.clone(), entry.value.clone(), entry.sites.clone())
        });
        (version, entries.collect::<Vec<_>>())
    };
    let named = |sites: &[&str]| {
        sites
            .iter()
            .map(|site| site.to_string())
            .collect::<Vec<_>>()
    };

    let sites = ["api.stripe.com"];
    let put = client.put("stripe-key", VALUE, &[REQUEST], &sites).await;
    assert_eq!(put, SecretOutcome::Done);
    let entry = ("stripe-key".to_owned(), VALUE.to_owned(), named(&sites));
    assert_eq!(kept(), (1, vec![entry]));
    let secret = UserSecret {
        home,
        name: "stripe-key".to_owned(),
        uses: vec![REQUEST],
        sites: named(&sites),
    };
    assert_eq!(recorded(), Some(secret.clone()));

    // Its value, uses and sites, replaced.
    let put = client.put("stripe-key", OTHER, &[PROGRAM], &[]).await;
    assert_eq!(put, SecretOutcome::Done);
    let entry = ("stripe-key".to_owned(), OTHER.to_owned(), Vec::new());
    assert_eq!(kept(), (2, vec![entry]));
    let replaced = UserSecret {
        uses: vec![PROGRAM],
        sites: Vec::new(),
        ..secret
    };
    assert_eq!(recorded(), Some(replaced));

    let field = |outcome| match outcome {
        SecretOutcome::Refused(refusal) => refusal.field,
        outcome => panic!("{outcome:?}"),
    };
    let refused = client.put("Stripe", VALUE, &[PROGRAM], &[]).await;
    assert_eq!(field(refused), Some(SecretField::Name));
    let refused = client.put("other-key", VALUE, &[REQUEST], &[]).await;
    assert_eq!(field(refused), Some(SecretField::Sites));
    let refused = client.put("other-key", "1234567", &[PROGRAM], &[]).await;
    assert_eq!(field(refused), Some(SecretField::Value));
    assert_eq!(kept().0, 2);

    assert_eq!(client.delete("stripe-key").await, SecretOutcome::Done);
    assert_eq!(kept(), (3, Vec::new()));
    assert!(recorded().unwrap().is_deleted());
    let gone = Refusal::whole("No secret is named stripe-key");
    let deleted = client.delete("stripe-key").await;
    assert_eq!(deleted, SecretOutcome::Refused(gone));

    let records = test_utils::records(&world.backend, &world.account);
    let secrets = records.iter().filter(|r| matches!(r.body, Body::Secret(_)));
    assert_eq!(secrets.count(), 3);
    let shown = format!("{records:?}");
    assert!(!shown.contains(VALUE) && !shown.contains(OTHER));
    running.stop().await;
}

/// A change of a secret's uses and sites keeps its value, and the fields of
/// its entry that this version doesn't know, which another writer came
/// before with. The record that follows has the new uses and sites, never
/// the value, and the tools use them: a request to a new site sends the
/// value as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_uses_keeps_the_value() {
    let mut world = World::new(HomeKind::Cloud).await;
    let site = FakeSite::start().await;
    let replies = [Reply::calls("", &[CHARGE]), Reply::text("Charged")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let reach = Reach::Local(site.addr);
    let running = world.start_reaching(&endpoint, reach).await;
    let mut client = Client::new(&running);
    let home = world.home;
    let put = client.put("stripe-key", VALUE, &[PROGRAM], &[]).await;
    assert_eq!(put, SecretOutcome::Done);

    // Another writer's next version, with a field this one doesn't know.
    let (_, mut vault) = world.vault();
    let [VaultEntry::Secret(entry)] = vault.entries.as_mut_slice() else {
        panic!("One secret");
    };
    entry.rest.insert("label".to_owned(), json!("Stripe"));
    world.set_vault(2, &vault);

    let (uses, sites) = ([REQUEST, PAGE], [SITE, "files.stripe.com"]);
    let set = client.set_uses("stripe-key", &uses, &sites).await;
    assert_eq!(set, SecretOutcome::Done);
    let (version, vault) = world.vault();
    assert_eq!(version, 3);
    let [VaultEntry::Secret(entry)] = vault.entries.as_slice() else {
        panic!("One secret");
    };
    let sites = sites.map(str::to_owned).to_vec();
    assert_eq!(entry.name, "stripe-key");
    assert_eq!(entry.value, VALUE);
    let used = entry.uses.iter().map(|used| **used).collect::<Vec<_>>();
    assert_eq!(used, uses);
    assert_eq!(entry.sites, sites);
    assert_eq!(entry.rest.get("label"), Some(&json!("Stripe")));
    let secret = UserSecret {
        home,
        name: "stripe-key".to_owned(),
        uses: uses.to_vec(),
        sites,
    };
    assert_eq!(world.model().secret(&home, "stripe-key"), Some(&secret));

    let chat = chat_id();
    world.new_chat(chat, "Charge it");
    let shown = world
        .until("the answer", |model| {
            let shown = path(model, &chat);
            (shown.last()? == "assistant: Charged").then_some(shown)
        })
        .await;
    assert_scrubbed(&shown);
    assert_eq!(site.got(), [format!("Bearer {VALUE}")]);
    let records = test_utils::records(&world.backend, &world.account);
    let shown = format!("{records:?}");
    assert!(!shown.contains(VALUE), "{shown}");
    running.stop().await;
}

/// A change of uses is refused by its field, and writes nothing: of a name
/// the home doesn't keep, of one deleted, with no use, or with a site that
/// isn't one.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_uses_is_refused_by_its_field() {
    let world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::new(&running);
    let home = world.home;
    let put = client.put("stripe-key", VALUE, &[PROGRAM], &[]).await;
    assert_eq!(put, SecretOutcome::Done);
    let put = client.put("old-key", OTHER, &[PROGRAM], &[]).await;
    assert_eq!(put, SecretOutcome::Done);
    assert_eq!(client.delete("old-key").await, SecretOutcome::Done);
    let (version, _) = world.vault();
    let kept = world.model().secret(&home, "stripe-key").cloned();

    let unnamed = |name: &str| {
        let why = format!("No secret is named {name}");
        SecretOutcome::Refused(Refusal::of(SecretField::Name, why))
    };
    let unknown = client.set_uses("other-key", &[PROGRAM], &[]).await;
    assert_eq!(unknown, unnamed("other-key"));
    let deleted = client.set_uses("old-key", &[PROGRAM], &[]).await;
    assert_eq!(deleted, unnamed("old-key"));

    let field = |outcome| match outcome {
        SecretOutcome::Refused(refusal) => refusal.field,
        outcome => panic!("{outcome:?}"),
    };
    let unused = client.set_uses("stripe-key", &[], &[]).await;
    assert_eq!(field(unused), Some(SecretField::Uses));
    let port = ["api.stripe.com:443"];
    let ported = client.set_uses("stripe-key", &[REQUEST], &port).await;
    assert_eq!(field(ported), Some(SecretField::Sites));
    let siteless = client.set_uses("stripe-key", &[PAGE], &[]).await;
    assert_eq!(field(siteless), Some(SecretField::Sites));

    assert_eq!(world.vault().0, version);
    assert_eq!(world.model().secret(&home, "stripe-key").cloned(), kept);
    running.stop().await;
}

/// The status says that a cloud home takes a change of a secret's uses,
/// and a machine home's says nothing of it.
#[tokio::test(flavor = "multi_thread")]
async fn the_status_says_a_cloud_home_sets_uses() {
    for (kind, sets) in [(HomeKind::Cloud, true), (HomeKind::Machine, false)] {
        let world = World::new(kind).await;
        let (running, _) = world.start(Vec::new()).await;
        let mut client = Client::new(&running);
        assert_eq!(client.sets_uses().await, sets, "{kind:?}");
        running.stop().await;
    }
}

/// A put that another writer came before reads the vault again, and keeps
/// what it puts and what the other wrote, which it doesn't know.
#[tokio::test(flavor = "multi_thread")]
async fn a_conflicting_put_reads_the_vault_again() {
    let world = World::new(HomeKind::Cloud).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::new(&running);
    let put = client.put("stripe-key", VALUE, &[PROGRAM], &[]).await;
    assert_eq!(put, SecretOutcome::Done);

    // Another writer's next version, with an entry this one doesn't know.
    let (_, mut vault) = world.vault();
    let unknown = json!({ "kind": "app_password", "address": "a@b.c" });
    vault.entries.push(VaultEntry::Unknown(unknown.clone()));
    world.set_vault(2, &vault);

    let put = client.put("deploy-key", OTHER, &[PROGRAM], &[]).await;
    assert_eq!(put, SecretOutcome::Done);
    let (version, vault) = world.vault();
    assert_eq!(version, 3);
    let names = vault.secrets().map(|entry| entry.name.as_str());
    assert_eq!(names.collect::<Vec<_>>(), ["stripe-key", "deploy-key"]);
    assert!(vault.entries.contains(&VaultEntry::Unknown(unknown)));
    running.stop().await;
}

/// At its start the home squares the vault with the log: a secret whose
/// value the vault lost is written deleted, and an entry the log doesn't
/// show kept is dropped.
#[tokio::test(flavor = "multi_thread")]
async fn the_start_squares_the_vault_with_the_log() {
    let world = World::new(HomeKind::Cloud).await;
    let home = world.home;
    let record = |name: &str| {
        Body::Secret(UserSecret {
            home,
            name: name.to_owned(),
            uses: vec![PROGRAM],
            sites: Vec::new(),
        })
    };
    world.write_as_home(vec![record("lost-key"), record("stripe-key")]);
    let entry = |name: &str, value: &str| {
        VaultEntry::Secret(SecretEntry {
            name: name.to_owned(),
            value: value.to_owned(),
            uses: vec![PROGRAM.into()],
            sites: Vec::new(),
            rest: Map::new(),
        })
    };
    let entries = vec![entry("stripe-key", VALUE), entry("stale-key", OTHER)];
    let vault = Vault {
        entries,
        rest: Map::new(),
    };
    world.set_vault(1, &vault);

    let (running, _) = world.start(Vec::new()).await;
    world
        .until("the lost secret deleted", |model| {
            let lost = model.secret(&home, "lost-key")?;
            lost.is_deleted().then_some(())
        })
        .await;
    let (version, vault) = world.vault();
    assert_eq!(version, 2);
    let names = vault.secrets().map(|entry| entry.name.as_str());
    assert_eq!(names.collect::<Vec<_>>(), ["stripe-key"]);
    let model = world.model();
    let kept = model.secrets(&home).map(|secret| secret.name.as_str());
    assert_eq!(kept.collect::<Vec<_>>(), ["stripe-key"]);
    running.stop().await;
}

/// A machine home keeps no secrets, and says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_keeps_no_secrets() {
    let world = World::new(HomeKind::Machine).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::new(&running);
    let refused = SecretOutcome::Refused(Refusal::whole(Home::NO_SECRETS));
    let put = client.put("stripe-key", VALUE, &[PROGRAM], &[]).await;
    assert_eq!(put, refused);
    let set = client.set_uses("stripe-key", &[PROGRAM], &[]).await;
    assert_eq!(set, refused);
    assert_eq!(client.delete("stripe-key").await, refused);
    running.stop().await;
}

/// A secret that `shell` names is in that one command's environment, and a
/// value as short as 8 characters is scrubbed from what the command prints,
/// from what the model writes, and from the model's requests.
#[tokio::test(flavor = "multi_thread")]
async fn a_programs_secret_is_scrubbed() {
    let mut world = World::new(HomeKind::Cloud).await;
    world.computer.on_exec(|exec: &Exec| {
        let token = exec.env.iter().find(|(name, _)| name == "SHORT_PASS");
        let token = token.map_or("none", |(_, value)| value.as_str());
        ExecOutput {
            stdout: format!("token: {token}").into_bytes(),
            stderr: Vec::new(),
            status: ExitStatus::Code(0),
        }
    });
    let named = r#"{"command": "./login", "secrets": ["short-pass"]}"#;
    let unnamed = r#"{"command": "./login"}"#;
    let replies = [
        Reply::calls("", &[("c1", "shell", named)]),
        Reply::calls("", &[("c2", "shell", unnamed)]),
        Reply::text(&format!("It printed {SHORT}")),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_tapped(&endpoint).await;
    let mut client = Client::new(&running);
    let put = client.put("short-pass", SHORT, &[PROGRAM], &[]).await;
    assert_eq!(put, SecretOutcome::Done);

    let chat = chat_id();
    world.new_chat(chat, "Log in");
    let expected = [
        "user: Log in",
        "assistant: ",
        "call c1",
        "result c1: token: [secret]",
        "assistant: ",
        "call c2",
        "result c2: token: none",
        "assistant: It printed [secret]",
    ];
    world.path_is(chat, &expected).await;
    let requests = endpoint.requests();
    assert_eq!(requests.len(), 3);
    let asked = format!("{requests:?}");
    assert!(asked.contains("token: [secret]"), "{asked}");
    let records = test_utils::records(&world.backend, &world.account);
    for shown in [asked, format!("{records:?}")] {
        assert!(!shown.contains(SHORT), "{shown}");
    }
    running.stop().await;
}

/// `secret_request` sends the value to the secret's site, and an answer
/// that echoes it reaches the chat and the model as `[secret]`.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_sends_the_value_and_its_echo_is_scrubbed() {
    let mut world = World::new(HomeKind::Cloud).await;
    let site = FakeSite::start().await;
    let replies = [Reply::calls("", &[CHARGE]), Reply::text("Charged")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let reach = Reach::Local(site.addr);
    let running = world.start_reaching(&endpoint, reach).await;
    let mut client = Client::new(&running);
    let put = client.put("stripe-key", VALUE, &[REQUEST], &[SITE]).await;
    assert_eq!(put, SecretOutcome::Done);

    let chat = chat_id();
    world.new_chat(chat, "Charge it");
    let shown = world
        .until("the answer", |model| {
            let shown = path(model, &chat);
            (shown.last()? == "assistant: Charged").then_some(shown)
        })
        .await;
    assert_scrubbed(&shown);
    assert_eq!(site.got(), [format!("Bearer {VALUE}")]);
    let requests = endpoint.requests();
    let asked = format!("{requests:?}");
    assert!(asked.contains("You sent Bearer [secret]"), "{asked}");
    let records = test_utils::records(&world.backend, &world.account);
    for shown in [asked, format!("{records:?}")] {
        assert!(!shown.contains(VALUE), "{shown}");
    }
    running.stop().await;
}

/// A routine's run uses a secret as a chat does.
#[tokio::test(flavor = "multi_thread")]
async fn a_routines_run_uses_a_secret() {
    let mut world = World::new(HomeKind::Cloud).await;
    let site = FakeSite::start().await;
    let replies = [Reply::calls("", &[CHARGE]), Reply::text("Charged")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let reach = Reach::Local(site.addr);
    let running = world.start_reaching(&endpoint, reach).await;
    let mut client = Client::new(&running);
    let put = client.put("stripe-key", VALUE, &[REQUEST], &[SITE]).await;
    assert_eq!(put, SecretOutcome::Done);

    let at = time::now_ms() + 3_600_000;
    let charge = Routine {
        auto: true,
        ..routines::routine(world.home, Schedule::At { at }, "Charge it")
    };
    let re = world.request(None, Request::Routine(charge.clone()));
    world.answered(re).await;
    let run = Request::RunRoutine { routine: charge.id };
    let re = world.request(None, run);
    world.answered(re).await;
    let shown = world
        .until("the run's answer", |model| {
            let chat = routines::chat_starting(model, "Charge it")?;
            let shown = path(model, &chat);
            (shown.last()? == "assistant: Charged").then_some(shown)
        })
        .await;
    assert_scrubbed(&shown);
    assert_eq!(site.got(), [format!("Bearer {VALUE}")]);
    running.stop().await;
}

/// Each request of a turn on a cloud home lists the secrets that the log
/// shows, with their uses and sites and never a value, so that one added
/// during a chat reaches its next turn. A machine home's lists none.
#[tokio::test(flavor = "multi_thread")]
async fn the_model_learns_of_each_secret() {
    let mut world = World::new(HomeKind::Cloud).await;
    let replies = [Reply::text("Hello"), Reply::text("Noted")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_tapped(&endpoint).await;
    let mut client = Client::new(&running);
    let sites = [SITE, "files.stripe.com"];
    let put = client
        .put("stripe-key", VALUE, &[REQUEST, PROGRAM], &sites)
        .await;
    assert_eq!(put, SecretOutcome::Done);

    let chat = chat_id();
    world.new_chat(chat, "Hi");
    let hello = ["user: Hi", "assistant: Hello"];
    world.path_is(chat, &hello).await;
    let put = client.put("deploy-key", OTHER, &[PROGRAM], &[]).await;
    assert_eq!(put, SecretOutcome::Done);
    world.send(chat, "I added one");
    let noted = ["user: I added one", "assistant: Noted"];
    world.path_is(chat, &[hello, noted].concat()).await;

    let requests = endpoint.requests();
    let stripe = "- stripe-key: for requests to api.stripe.com, \
                  files.stripe.com; programs";
    let deploy = "- deploy-key: for programs";
    let first = system(&requests[0]);
    let rules = "<secrets>\nThe user keeps secrets here: keys, tokens and \
                 passwords, each under a name.";
    assert!(first.contains(rules), "{first}");
    let listed = format!("{HEADING}\n{stripe}\n</secrets>");
    assert!(first.ends_with(&listed), "{first}");
    let second = system(&requests[1]);
    let listed = format!("{HEADING}\n{deploy}\n{stripe}\n</secrets>");
    assert!(second.ends_with(&listed), "{second}");
    let asked = format!("{requests:?}");
    assert!(!asked.contains(VALUE) && !asked.contains(OTHER));
    running.stop().await;

    let mut world = World::new(HomeKind::Machine).await;
    let endpoint = ScriptedEndpoint::start([Reply::text("Hello")]).await;
    let running = world.start_agent(&endpoint).await;
    let chat = chat_id();
    world.new_chat(chat, "Hi");
    world.path_is(chat, &hello).await;
    assert!(!system(&endpoint.requests()[0]).contains("<secrets>"));
    running.stop().await;
}

/// A secret deleted between two turns of a chat is gone from the second's
/// list, though the chat's first answer still names it.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_secret_leaves_the_next_turns_list() {
    let mut world = World::new(HomeKind::Cloud).await;
    let replies = [Reply::text("deploy-key"), Reply::text("None")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_tapped(&endpoint).await;
    let mut client = Client::new(&running);
    let put = client.put("deploy-key", OTHER, &[PROGRAM], &[]).await;
    assert_eq!(put, SecretOutcome::Done);

    let chat = chat_id();
    world.new_chat(chat, "My secrets?");
    let named = ["user: My secrets?", "assistant: deploy-key"];
    world.path_is(chat, &named).await;
    assert_eq!(client.delete("deploy-key").await, SecretOutcome::Done);
    world.send(chat, "Now?");
    let none = ["user: Now?", "assistant: None"];
    world.path_is(chat, &[named, none].concat()).await;

    let requests = endpoint.requests();
    let first = secrets_section(&requests[0]);
    let listed = format!("{HEADING}\n- deploy-key: for programs");
    assert!(first.ends_with(&listed), "{first}");
    let second = secrets_section(&requests[1]);
    let none = format!("{HEADING}\nNone: the user keeps no secret now.");
    assert!(second.ends_with(&none), "{second}");
    assert!(!second.contains("deploy-key"), "{second}");
    assert!(requests[1].to_string().contains("deploy-key"));
    running.stop().await;
}

/// A secret whose sites change between two turns of a chat shows its new
/// sites in the second's list, and not its old.
#[tokio::test(flavor = "multi_thread")]
async fn a_secrets_new_sites_reach_the_next_turn() {
    let mut world = World::new(HomeKind::Cloud).await;
    let replies = [Reply::text("Hello"), Reply::text("Noted")];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_tapped(&endpoint).await;
    let mut client = Client::new(&running);
    let put = client.put("stripe-key", VALUE, &[REQUEST], &[SITE]).await;
    assert_eq!(put, SecretOutcome::Done);

    let chat = chat_id();
    world.new_chat(chat, "Hi");
    let hello = ["user: Hi", "assistant: Hello"];
    world.path_is(chat, &hello).await;
    let new = "files.stripe.com";
    let put = client.put("stripe-key", VALUE, &[REQUEST], &[new]).await;
    assert_eq!(put, SecretOutcome::Done);
    world.send(chat, "I moved it");
    let noted = ["user: I moved it", "assistant: Noted"];
    world.path_is(chat, &[hello, noted].concat()).await;

    let requests = endpoint.requests();
    let first = secrets_section(&requests[0]);
    let listed = format!("{HEADING}\n- stripe-key: for requests to {SITE}");
    assert!(first.ends_with(&listed), "{first}");
    let second = secrets_section(&requests[1]);
    let listed = format!("{HEADING}\n- stripe-key: for requests to {new}");
    assert!(second.ends_with(&listed), "{second}");
    assert!(!second.contains(SITE), "{second}");
    running.stop().await;
}

/// A secret typed into a field of a page of its site reaches the page
/// whole, and the model never has it: neither the answer nor a later read
/// shows it, in the chat, the log and the model's requests. The driver
/// reads the plain field it went into as a password field, and shows it as
/// `•••` in the page's own words.
#[tokio::test(flavor = "multi_thread")]
async fn a_secret_typed_into_a_page_is_scrubbed() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (browser, computer) = fake_browser();
    world.computer = computer;
    let url = "https://accounts.example.com/signin";
    browser.serve(url, sign_in());
    browser.echo(2, 4);
    let calls = [
        ("o1", "browser_open", format!(r#"{{"url": "{url}"}}"#)),
        (
            "t1",
            "browser_type",
            r#"{"ref": "e1", "element": "the email field",
                "secret": "shop-login", "site": "accounts.example.com"}"#
                .to_owned(),
        ),
        ("r1", "browser_read", "{}".to_owned()),
    ];
    let replies = calls
        .iter()
        .map(|(id, name, input)| Reply::calls("", &[(*id, *name, input)]))
        .chain([Reply::text("Signed in")]);
    let endpoint = ScriptedEndpoint::start(replies.collect::<Vec<_>>()).await;
    let running = world.start_tapped(&endpoint).await;
    let mut client = Client::new(&running);
    let site = ["accounts.example.com"];
    let put = client.put("shop-login", VALUE, &[PAGE], &site).await;
    assert_eq!(put, SecretOutcome::Done);

    let chat = chat_id();
    world.new_chat(chat, "Sign in");
    let shown = world
        .until("the answer", |model| {
            let shown = path(model, &chat);
            (shown.last()? == "assistant: Signed in").then_some(shown)
        })
        .await;
    let typed = browser.sent("Input.insertText");
    let typed = typed.iter().map(|sent| sent["params"]["text"].clone());
    assert_eq!(typed.collect::<Vec<_>>(), [VALUE]);
    let result = |id: &str| {
        let start = format!("result {id}: ");
        let result = shown.iter().find(|node| node.starts_with(&start));
        result.unwrap_or_else(|| panic!("{shown:?}")).clone()
    };
    let answer = result("t1");
    assert!(answer.contains("The secret shop-login"), "{answer}");
    let read = result("r1");
    assert!(
        read.contains(r#"textbox \"Email\" password [e1]"#),
        "{read}"
    );
    assert!(read.contains("Typed: \u{2022}\u{2022}\u{2022}"), "{read}");
    let requests = format!("{:?}", endpoint.requests());
    assert!(
        requests.contains("Typed: \u{2022}\u{2022}\u{2022}"),
        "{requests}"
    );
    let records = test_utils::records(&world.backend, &world.account);
    for shown in [format!("{shown:?}"), requests, format!("{records:?}")] {
        assert!(!shown.contains(VALUE), "{shown}");
    }
    running.stop().await;
}

/// A secret typed into a field of a form that the page sends on Enter is in
/// the next page's address, form-encoded, which a later read shows as
/// `[secret]`, and nothing shows it otherwise: not the chat, the log or the
/// model's requests.
#[tokio::test(flavor = "multi_thread")]
async fn a_secret_a_form_sends_is_scrubbed_from_the_address() {
    let mut world = World::new(HomeKind::Cloud).await;
    let (browser, computer) = fake_browser();
    world.computer = computer;
    let url = "https://accounts.example.com/signin";
    let value = "shop pass@home/1+2&3";
    let sent = format!("{url}?email=shop+pass%40home%2F1%2B2%263");
    browser.serve(url, sign_in());
    browser.serve(&sent, sign_in());
    browser.on_key("Enter", vec![Reaction::Go(sent.clone())]);
    let calls = [
        ("o1", "browser_open", format!(r#"{{"url": "{url}"}}"#)),
        (
            "t1",
            "browser_type",
            r#"{"ref": "e1", "element": "the email field",
                "secret": "shop-login", "site": "accounts.example.com",
                "enter": true, "pays": false}"#
                .to_owned(),
        ),
        ("r1", "browser_read", "{}".to_owned()),
    ];
    let replies = calls
        .iter()
        .map(|(id, name, input)| Reply::calls("", &[(*id, *name, input)]))
        .chain([Reply::text("Signed in")]);
    let endpoint = ScriptedEndpoint::start(replies.collect::<Vec<_>>()).await;
    let running = world.start_tapped(&endpoint).await;
    let mut client = Client::new(&running);
    let site = ["accounts.example.com"];
    let put = client.put("shop-login", value, &[PAGE], &site).await;
    assert_eq!(put, SecretOutcome::Done);

    let chat = chat_id();
    world.new_chat(chat, "Sign in");
    let shown = world
        .until("the answer", |model| {
            let shown = path(model, &chat);
            (shown.last()? == "assistant: Signed in").then_some(shown)
        })
        .await;
    let read = shown.iter().find(|node| node.starts_with("result r1: "));
    let read = read.unwrap_or_else(|| panic!("{shown:?}"));
    let scrubbed = format!("{url}?email=[secret]");
    assert!(read.contains(&scrubbed), "{read}");
    let requests = format!("{:?}", endpoint.requests());
    assert!(requests.contains(&scrubbed), "{requests}");
    let records = test_utils::records(&world.backend, &world.account);
    for shown in [format!("{shown:?}"), requests, format!("{records:?}")] {
        assert!(!shown.contains(value), "{shown}");
        assert!(!shown.contains("shop+pass"), "{shown}");
    }
    running.stop().await;
}

// --- Helpers --- //

/// `system` as a cloud home that keeps no connectors and no secrets sends
/// it.
pub(super) fn with_none_kept(system: &str) -> String {
    let connectors = "None connected. offer_connector offers a listed service.";
    let secrets = crate::user_secrets::section(std::iter::empty(), true);
    format!(
        "{system}\n\n<connectors>\n{connectors}\n</connectors>\n\n\
         <secrets>\n{secrets}\n</secrets>"
    )
}

/// The text of the `<secrets>` section that ends `request`'s system prompt.
fn secrets_section(request: &Value) -> &str {
    let (_, section) = system(request).rsplit_once("<secrets>\n").unwrap();
    section.strip_suffix("\n</secrets>").unwrap()
}

/// The site of [`CHARGE`].
const SITE: &str = "api.stripe.com";

/// A call of `secret_request` with `stripe-key` in a header.
const CHARGE: (&str, &str, &str) = (
    "r1",
    "secret_request",
    r#"{"secret": "stripe-key", "url": "https://api.stripe.com/v1/charges",
        "method": "POST", "headers": {"Authorization": "Bearer {{secret}}"}}"#,
);

/// A sign-in page, whose email field is the first thing to act on, `e1`,
/// and whose element 4's words a script sets.
fn sign_in() -> Site {
    let node = |id: i64, role: &str, name: &str, children: &[i64]| {
        let children = children.iter().map(i64::to_string);
        json!({
            "nodeId": id.to_string(),
            "ignored": false,
            "role": { "value": role },
            "name": { "value": name },
            "childIds": children.collect::<Vec<_>>(),
            "backendDOMNodeId": id,
        })
    };
    let mut email = node(2, "textbox", "Email", &[]);
    let editable = json!({ "value": "plaintext" });
    email["properties"] = json!([{ "name": "editable", "value": editable }]);
    let nodes = vec![
        node(1, "RootWebArea", "Sign in", &[2, 3]),
        email,
        node(3, "paragraph", "", &[4]),
        node(4, "StaticText", "Nothing typed", &[]),
    ];
    Site {
        title: "Sign in".to_owned(),
        nodes: Value::Array(nodes),
    }
}

/// A device in the home's session, which changes its secrets.
struct Client<'a> {
    running: &'a Running,
    id: ClientId,
    rx: mpsc::Receiver<(ClientId, Outbound)>,
    /// The last request's number.
    request: u64,
}

impl<'a> Client<'a> {
    fn new(running: &'a Running) -> Self {
        let (tx, rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        let id = running.home.hub.connect(tx);
        Self {
            running,
            id,
            rx,
            request: 0,
        }
    }

    /// Puts secret `name` of `value`, for `uses`, with `sites`.
    async fn put(
        &mut self,
        name: &str,
        value: &str,
        uses: &[SecretUse],
        sites: &[&str],
    ) -> SecretOutcome {
        self.request += 1;
        let put = ToHome::PutSecret {
            request: self.request,
            name: name.to_owned(),
            value: SecretValue::new(value.to_owned()),
            uses: uses.to_vec(),
            sites: sites.iter().map(|site| site.to_string()).collect(),
        };
        self.change(put).await
    }

    /// Uses secret `name` for `uses`, with `sites`, keeping its value.
    async fn set_uses(
        &mut self,
        name: &str,
        uses: &[SecretUse],
        sites: &[&str],
    ) -> SecretOutcome {
        self.request += 1;
        let set = ToHome::SetSecretUses {
            request: self.request,
            name: name.to_owned(),
            uses: uses.to_vec(),
            sites: sites.iter().map(|site| site.to_string()).collect(),
        };
        self.change(set).await
    }

    async fn delete(&mut self, name: &str) -> SecretOutcome {
        self.request += 1;
        let request = self.request;
        let name = name.to_owned();
        self.change(ToHome::DeleteSecret { request, name }).await
    }

    /// Whether the home's status, which it sends first, says that it takes
    /// `set_secret_uses`.
    async fn sets_uses(&mut self) -> bool {
        let wait = async {
            loop {
                let (_, outbound) = self.rx.recv().await.expect("Connected");
                if let Outbound::Session(ToClient::Status {
                    sets_secret_uses,
                    ..
                }) = outbound
                {
                    return sets_secret_uses;
                }
            }
        };
        tokio::time::timeout(PATIENCE, wait)
            .await
            .expect("Timed out waiting for the status")
    }

    /// Sends `message`, and waits for its answer.
    async fn change(&mut self, message: ToHome) -> SecretOutcome {
        let request = self.request;
        self.running.home.take(self.id, message);
        let wait = async {
            loop {
                let (_, outbound) = self.rx.recv().await.expect("Connected");
                if let Outbound::Session(ToClient::SecretChanged {
                    request: answered,
                    outcome,
                }) = outbound
                    && answered == request
                {
                    return outcome;
                }
            }
        };
        tokio::time::timeout(PATIENCE, wait)
            .await
            .expect("Timed out waiting for the secret's answer")
    }
}

/// Fails unless the path `shown` has [`CHARGE`]'s result, which a
/// [`FakeSite`] echoes, scrubbed.
fn assert_scrubbed(shown: &[String]) {
    let result = shown.iter().find(|node| node.starts_with("result r1: "));
    let result = result.unwrap_or_else(|| panic!("{shown:?}"));
    assert!(result.contains("You sent Bearer [secret]"), "{result}");
}
