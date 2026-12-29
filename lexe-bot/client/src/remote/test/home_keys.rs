//! Sending lexe.bot the key of a machine home added before it kept them:
//! once the log is read up to date, one `PUT` with the key that the home's
//! `home` record names, quietly, and again only after a failure that may
//! pass.

use super::*;
use crate::test_utils::Logged;

/// A keyless machine home gets one `PUT`, with its record's key under its
/// listed name, and none once listed with its key. It logs nothing at info
/// or above.
#[tokio::test(start_paused = true)]
async fn a_keyless_machine_home_gets_its_key_once() {
    let (client, platform) = live().await;
    let (logged, _capture) = Logged::capture();
    let writer = Writer::of(&client);
    let (laptop, pk) = listed_machine(&mut platform.servers(), &writer);
    send_ended(&logged, laptop, "Sent the home's key").await;
    homes_polled(&platform).await;

    let request = PutHomeRequest {
        kind: HomeKind::Machine,
        name: LISTED.to_owned(),
        new: false,
        pk: Some(pk),
    };
    assert_eq!(key_puts(&platform.servers(), laptop), [request]);
    let logged = logged.text();
    let home = format!("home={laptop}");
    let sent = |l: &str| l.starts_with("DEBUG") && l.contains(&home);
    assert!(logged.lines().any(sent), "{logged}");
    let loud = ["INFO", "WARN", "ERROR"];
    let loud = |l: &&str| loud.iter().any(|level| l.starts_with(level));
    assert_eq!(logged.lines().filter(loud).count(), 0, "{logged}");
}

/// Of the homes listed without their key, only a machine home that the log
/// names gets a `PUT`: not one keyed already, the cloud home, nor one the
/// log lacks.
#[tokio::test(start_paused = true)]
async fn only_a_keyless_machine_home_in_the_log_gets_a_put() {
    let (client, platform) = live().await;
    let writer = Writer::of(&client);
    let keyless = {
        let mut servers = platform.servers();
        let (keyed, pk) = listed_machine(&mut servers, &writer);
        servers.home_keys.insert(keyed, pk);
        let unlogged = HomeId::from_rng(&mut SysRng::new());
        let put = PutHomeRequest {
            kind: HomeKind::Machine,
            name: LISTED.to_owned(),
            new: false,
            pk: None,
        };
        servers.homes.insert(unlogged, put.clone());
        let cloud = PutHomeRequest {
            kind: HomeKind::Cloud,
            ..put
        };
        let cloud_home = HomeId::from_rng(&mut SysRng::new());
        servers.homes.insert(cloud_home, cloud);
        listed_machine(&mut servers, &writer).0
    };
    servers_hold(&platform, "the key", |s| s.home_keys.contains_key(&keyless))
        .await;
    homes_polled(&platform).await;

    let servers = platform.servers();
    let put = servers.key_puts.iter().map(|(home, ..)| *home);
    assert_eq!(put.collect::<Vec<_>>(), [keyless]);
}

/// A key that lexe.bot keeps as another home's is sent once in a session,
/// and the refusal said once, at warn, by the home's id alone.
#[tokio::test(start_paused = true)]
async fn a_refused_key_isnt_sent_again() {
    let (client, platform) = live().await;
    let (logged, _capture) = Logged::capture();
    let writer = Writer::of(&client);
    let (laptop, pk) = {
        let mut servers = platform.servers();
        let (laptop, pk) = listed_machine(&mut servers, &writer);
        let another = HomeId::from_rng(&mut SysRng::new());
        servers.home_keys.insert(another, pk);
        (laptop, pk)
    };
    send_ended(&logged, laptop, "so it isn't sent again").await;
    homes_polled(&platform).await;

    assert_eq!(key_puts(&platform.servers(), laptop).len(), 1);
    let logged = logged.text();
    let warned = logged.lines().filter(|l| l.starts_with("WARN"));
    let [warned] = warned.collect::<Vec<_>>()[..] else {
        panic!("Not one warning: {logged}");
    };
    assert!(warned.contains(&format!("home={laptop}")), "{warned}");
    assert!(!logged.contains(&pk.to_string()), "{logged}");
}

/// A key whose `PUT` failed with a 503 is sent again, once the backoff's
/// first wait has passed.
#[tokio::test(start_paused = true)]
async fn a_failed_key_is_sent_again_after_a_wait() {
    let (client, platform) = live().await;
    let writer = Writer::of(&client);
    let laptop = {
        let mut servers = platform.servers();
        let down = refused(503, BotErrorKind::AtCapacity, "Down");
        servers.refuse_key_puts.push(down);
        listed_machine(&mut servers, &writer).0
    };
    servers_hold(&platform, "the key", |s| s.home_keys.contains_key(&laptop))
        .await;

    let servers = platform.servers();
    let sent = servers.key_puts.iter().filter(|(home, ..)| *home == laptop);
    let [first, again] = sent.map(|(.., at)| *at).collect::<Vec<_>>()[..]
    else {
        panic!("Not two PUTs: {:?}", key_puts(&servers, laptop));
    };
    // The least of the first wait, which is drawn from half of it to all.
    assert!(again - first >= Ctx::KEY_RETRY / 2, "{:?}", again - first);
}

/// A refusal is logged by the home's id, kind and code alone: its words,
/// which may quote the key, are not.
#[tokio::test(start_paused = true)]
async fn a_refusals_words_arent_logged() {
    let (client, platform) = live().await;
    let (logged, _capture) = Logged::capture();
    let writer = Writer::of(&client);
    let (laptop, pk) = {
        let mut servers = platform.servers();
        let (laptop, pk) = listed_machine(&mut servers, &writer);
        let words = format!("Not a key: {pk}");
        let refusal = refused(400, BotErrorKind::Rejection, &words);
        servers.refuse_key_puts.push(refusal);
        (laptop, pk)
    };
    send_ended(&logged, laptop, "Couldn't send the key").await;
    homes_polled(&platform).await;

    assert_eq!(key_puts(&platform.servers(), laptop).len(), 1);
    let logged = logged.text();
    let warned = logged.lines().filter(|l| l.starts_with("WARN"));
    let [warned] = warned.collect::<Vec<_>>()[..] else {
        panic!("Not one warning: {logged}");
    };
    assert!(warned.contains(&format!("home={laptop}")), "{warned}");
    assert!(warned.contains("kind=Some(Rejection)"), "{warned}");
    assert!(!logged.contains(&pk.to_string()), "{logged}");
    assert!(!logged.contains("Not a key"), "{logged}");
}

/// A home that lexe.bot removed while its key was on the way stays
/// removed: the request answers 404, said once at debug, and isn't sent
/// again.
#[tokio::test(start_paused = true)]
async fn a_home_gone_when_its_key_arrives_isnt_added_back() {
    let (client, platform) = live().await;
    let (logged, _capture) = Logged::capture();
    let writer = Writer::of(&client);
    let (laptop, _) = held_put(&platform, &writer, |servers, laptop| {
        servers.homes.remove(&laptop);
    })
    .await;
    send_ended(&logged, laptop, "has no such home").await;
    homes_polled(&platform).await;

    let servers = platform.servers();
    assert_eq!(key_puts(&servers, laptop).len(), 1);
    assert!(!servers.homes.contains_key(&laptop));
    assert!(!servers.home_keys.contains_key(&laptop));
    let logged = logged.text();
    let home = format!("home={laptop}");
    let said = logged.lines().filter(|l| l.contains(&home));
    let [said] = said.collect::<Vec<_>>()[..] else {
        panic!("Not one line: {logged}");
    };
    assert!(said.starts_with("DEBUG"), "{said}");
    assert!(said.contains("no such home"), "{said}");
    let loud = ["INFO", "WARN", "ERROR"];
    let loud = |l: &&str| loud.iter().any(|level| l.starts_with(level));
    assert_eq!(logged.lines().filter(loud).count(), 0, "{logged}");
}

/// A key's request names the home as it was listed, but lexe.bot keeps its
/// own name, as when it was renamed there meanwhile.
#[tokio::test(start_paused = true)]
async fn a_key_leaves_lexe_bots_name_as_it_is() {
    let (client, platform) = live().await;
    let writer = Writer::of(&client);
    let (laptop, pk) = held_put(&platform, &writer, |servers, laptop| {
        let found = servers.homes.get_mut(&laptop).unwrap();
        found.name = "Studio".to_owned();
    })
    .await;
    servers_hold(&platform, "the key", |s| s.home_keys.contains_key(&laptop))
        .await;

    let servers = platform.servers();
    let names = key_puts(&servers, laptop).into_iter().map(|put| put.name);
    assert_eq!(names.collect::<Vec<_>>(), [LISTED]);
    assert_eq!(servers.homes[&laptop].name, "Studio");
    assert_eq!(servers.home_keys[&laptop], pk);
}

/// A lock stops a key that waits to be sent again, though the session
/// ends only after a password change that the lock waits behind.
#[tokio::test(start_paused = true)]
async fn a_lock_stops_a_key_waiting_to_be_sent_again() {
    let (client, platform) = live().await;
    let writer = Writer::of(&client);
    let laptop = {
        let mut servers = platform.servers();
        servers.hold_home_puts = true;
        let down = refused(503, BotErrorKind::AtCapacity, "Down");
        servers.refuse_key_puts.push(down);
        listed_machine(&mut servers, &writer).0
    };
    let put = format!("/v1/homes/{laptop}");
    servers_hold(&platform, "the PUT", |s| held(s, &put)).await;

    // The lock raises the epoch at once, then waits for the change.
    platform.servers().hold_password = true;
    client.dispatch(Intent::ChangePassword {
        current: Secret::new(PASSWORD),
        password: Secret::new("another long and unusual passphrase"),
    });
    let change = "/v1/account/password";
    servers_hold(&platform, "the change", |s| held(s, change)).await;
    client.dispatch(Intent::Lock);
    platform.servers().hold_home_puts = false;
    servers_hold(&platform, "the 503", |s| s.refuse_key_puts.is_empty()).await;

    // Longer than the first wait before the key is sent again.
    tokio::time::sleep(Ctx::KEY_RETRY * 2).await;
    assert_eq!(key_puts(&platform.servers(), laptop).len(), 1);
    platform.servers().hold_password = false;
}

/// After a restart, nothing is sent while the log is being read, though
/// the device's kept log names the home and lexe.bot lists it without its
/// key: the key goes once the log is live.
#[tokio::test(start_paused = true)]
async fn nothing_is_sent_before_the_log_is_live() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let writer = Writer::of(&client);
    // Listed with its key until the restart, so nothing is owed before.
    let laptop = {
        let mut servers = platform.servers();
        let (laptop, pk) = listed_machine(&mut servers, &writer);
        servers.home_keys.insert(laptop, pk);
        laptop
    };
    watch.until("the laptop", shows(laptop)).await;
    drop(watch);
    drop(client);

    {
        let mut servers = platform.servers();
        servers.hold_log_reads = true;
        servers.home_keys.remove(&laptop);
    }
    let client = Client::new(config(), platform.clone()).unwrap();
    let mut watch = Watch::new(&client);
    watch.until("the laptop", shows(laptop)).await;
    homes_polled(&platform).await;
    assert!(key_puts(&platform.servers(), laptop).is_empty());

    platform.servers().hold_log_reads = false;
    servers_hold(&platform, "the key", |s| s.home_keys.contains_key(&laptop))
        .await;
}

/// The name lexe.bot lists each machine home by, which its record doesn't
/// have.
const LISTED: &str = "Den laptop";

/// A device signed up, its log live.
async fn live() -> (Client, Arc<TestPlatform>) {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let live = |w: &Watch| w.sync() == Some(&SyncState::Live);
    watch.until("live", live).await;
    (client, platform)
}

/// A machine home named "Laptop" that another device of the account wrote
/// into the log, as before lexe.bot kept homes' keys, which lexe.bot lists
/// as [`LISTED`] without its key: its id, and the key its record names.
fn listed_machine(
    servers: &mut Servers,
    writer: &Writer,
) -> (HomeId, ed25519::PublicKey) {
    let home = HomeId::from_rng(&mut SysRng::new());
    let pk = *HomeKey::from_rng(&mut SysRng::new()).public_key();
    let body = Body::Home(Home {
        home,
        home_kind: HomeKind::Machine.into(),
        name: "Laptop".to_owned(),
        pk,
        retired: false,
        rest: Map::new(),
    });
    writer.write(servers, Writer::device(), body);
    let put = PutHomeRequest {
        kind: HomeKind::Machine,
        name: LISTED.to_owned(),
        new: false,
        pk: None,
    };
    servers.homes.insert(home, put);
    (home, pk)
}

/// Lists a machine home as [`listed_machine`] does, and holds its key's
/// `PUT` until `change` has changed lexe.bot: its id, and its key.
async fn held_put(
    platform: &TestPlatform,
    writer: &Writer,
    change: impl FnOnce(&mut Servers, HomeId),
) -> (HomeId, ed25519::PublicKey) {
    let (laptop, pk) = {
        let mut servers = platform.servers();
        servers.hold_home_puts = true;
        listed_machine(&mut servers, writer)
    };
    let put = format!("/v1/homes/{laptop}");
    servers_hold(platform, "the PUT", |s| held(s, &put)).await;
    let mut servers = platform.servers();
    change(&mut servers, laptop);
    servers.hold_home_puts = false;
    (laptop, pk)
}

/// Whether lexe.bot holds a request whose URL ends with `path`.
fn held(servers: &Servers, path: &str) -> bool {
    servers.held.iter().any(|url| url.ends_with(path))
}

/// Each key's `PUT` for `home`, in order.
fn key_puts(servers: &Servers, home: HomeId) -> Vec<PutHomeRequest> {
    let puts = servers.key_puts.iter().filter(|(h, ..)| *h == home);
    puts.map(|(_, put, _)| put.clone()).collect()
}

/// Waits until the client logged `said` of `home`, as it does once it is
/// done sending the home's key: only a later listing can then have it sent
/// again.
async fn send_ended(logged: &Logged, home: HomeId, said: &str) {
    let home = format!("home={home}");
    let ended = |l: &str| l.contains(said) && l.contains(&home);
    poll_until(said, async || logged.text().lines().any(ended)).await;
}
