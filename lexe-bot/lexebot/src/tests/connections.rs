//! Google's connections: the vault, squared with the log at each start;
//! disconnecting; and access tokens, against the fake backend and the fake
//! of Google's OAuth.

use std::collections::BTreeSet;

use futures_util::future;
use lexe_bot_core::{
    api::{ConnectClients, SealedVault, VaultResponse},
    ids::ConnectionId,
    log::{Connection, ConnectionProvider, ConnectionState, Grant},
    session::ConnectionsState,
    vault::{OAuthEntry, Vault, VaultEntry, VaultKey},
};
use serde_json::json;

use super::*;
use crate::{
    connections::{ConnectionSource, TokenError},
    test_utils::google::{FakeGoogle, GoogleAccount},
};

const MAIL: &str = "https://www.googleapis.com/auth/gmail.readonly";

// --- The vault --- //

/// A disconnect revokes the token at Google, drops it from the vault and
/// writes the connection disconnected, revoked.
#[tokio::test(flavor = "multi_thread")]
async fn a_disconnect_revokes_the_token() {
    let (mut world, google) = world().await;
    let (ada, record) = world.grant(&google, &ada());
    world.set_vault(1, &vault_of(&[&ada]));
    world.write_as_home(vec![record]);
    let (running, _) = world.start(Vec::new()).await;
    Client::ready(&running).await;

    let re = world.disconnect(ada.connection);
    world.answered(re).await;
    let connection = world
        .connection(ada.connection, ConnectionState::is_disconnected)
        .await;
    let revoked = ConnectionState::Disconnected { revoked: true };
    assert_eq!(connection.state, revoked);
    assert!(!google.is_live(&ada.refresh_token));
    assert_eq!(google.revocations(), 1);
    let (version, vault) = world.vault();
    assert_eq!((version, vault.entries.len()), (2, 0));
    let connections = &running.home.connections;
    let error = connections.access_token(&ada.connection).await;
    assert_eq!(error.unwrap_err(), TokenError::NotConnected);
    assert_clean(&world.model(), &world.home);
    running.stop().await;
}

/// At start, the home revokes and drops an entry whose connection the log
/// doesn't show, as a crash between the vault and the record leaves; and
/// writes a connection whose entry the vault lost disconnected, unrevoked.
#[tokio::test(flavor = "multi_thread")]
async fn a_start_squares_the_vault_with_the_log() {
    let (world, google) = world().await;
    let (ada, record) = world.grant(&google, &ada());
    let (bob, _) = world.grant(&google, &bob());
    world.set_vault(1, &vault_of(&[&bob]));
    world.write_as_home(vec![record]);
    let (running, _) = world.start(Vec::new()).await;

    let lost = world
        .connection(ada.connection, ConnectionState::is_disconnected)
        .await;
    let unrevoked = ConnectionState::Disconnected { revoked: false };
    assert_eq!(lost.state, unrevoked);
    assert!(!google.is_live(&bob.refresh_token));
    assert!(google.is_live(&ada.refresh_token));
    assert_eq!(google.revocations(), 1);
    let (version, vault) = world.vault();
    assert_eq!((version, vault.entries.len()), (2, 0));
    assert!(world.model().connection(&bob.connection).is_none());
    running.stop().await;
}

/// A vault that doesn't open is never written: the home connects nothing,
/// and says why, but answers a disconnect, unrevoked. Once none of its
/// connections is left, it starts a new vault over the old.
#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_vault_waits_for_no_connection_left() {
    let (mut world, google) = world().await;
    let (ada, record) = world.grant(&google, &ada());
    world.write_as_home(vec![record]);
    let unreadable = VaultResponse {
        version: 1,
        sealed: Some(SealedVault(vec![7; 100])),
    };
    world.backend.set_vault(world.home, unreadable.clone());
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::new(&running);
    let why = "This home's connections don't open".to_owned();
    let unavailable = ConnectionsState::Unavailable { why };
    client.connections(unavailable).await;

    let re = world.disconnect(ada.connection);
    world.answered(re).await;
    let connection = world
        .connection(ada.connection, ConnectionState::is_disconnected)
        .await;
    let unrevoked = ConnectionState::Disconnected { revoked: false };
    assert_eq!(connection.state, unrevoked);
    assert_eq!(google.revocations(), 0);
    client.connections(ready()).await;
    assert_eq!(world.backend.vault(&world.home), unreadable);
    running.stop().await;
}

/// A write that another came before reads the vault again and applies its
/// change to that, keeping what this version doesn't know.
#[tokio::test(flavor = "multi_thread")]
async fn a_conflicting_write_reads_the_vault_again() {
    let (mut world, google) = world().await;
    let (ada, record) = world.grant(&google, &ada());
    world.set_vault(1, &vault_of(&[&ada]));
    world.write_as_home(vec![record]);
    let (running, _) = world.start(Vec::new()).await;
    Client::ready(&running).await;

    // Another writer's next version, with an entry this one doesn't know.
    let mut vault = vault_of(&[&ada]);
    let unknown = json!({ "kind": "app_password", "address": "a@b.c" });
    vault.entries.push(VaultEntry::Unknown(unknown.clone()));
    world.set_vault(2, &vault);

    let re = world.disconnect(ada.connection);
    world.answered(re).await;
    let connection = world
        .connection(ada.connection, ConnectionState::is_disconnected)
        .await;
    let revoked = ConnectionState::Disconnected { revoked: true };
    assert_eq!(connection.state, revoked);
    let (version, vault) = world.vault();
    assert_eq!(version, 3);
    assert_eq!(vault.entries, [VaultEntry::Unknown(unknown)]);
    running.stop().await;
}

/// An access token is refreshed once it has under a minute left, one
/// refresh at a time, and is a secret. One that Google refuses breaks the
/// connection.
#[tokio::test(flavor = "multi_thread")]
async fn access_tokens_refresh_and_break() {
    let (world, google) = world().await;
    let (ada, record) = world.grant(&google, &ada());
    world.set_vault(1, &vault_of(&[&ada]));
    world.write_as_home(vec![record]);
    let (running, _) = world.start(Vec::new()).await;
    Client::ready(&running).await;
    let connections = &running.home.connections;
    let id = &ada.connection;

    let first = connections.access_token(id).await.unwrap();
    connections.access_token(id).await.unwrap();
    assert_eq!(google.refreshes(), 1);
    let secrets = &running.home.secrets;
    for secret in [ada.refresh_token.as_str(), first.expose()] {
        assert_eq!(secrets.scrub(secret), "[secret]");
    }

    connections.invalidate(id);
    let tokens = (0..3).map(|_| connections.access_token(id));
    let tokens = future::join_all(tokens)
        .await
        .into_iter()
        .map(|token| token.unwrap().expose().to_owned())
        .collect::<BTreeSet<_>>();
    assert_eq!(google.refreshes(), 2);
    assert_eq!(tokens.len(), 1);
    assert!(!tokens.contains(first.expose()));

    google.set_expires_in(30);
    connections.invalidate(id);
    connections.access_token(id).await.unwrap();
    connections.access_token(id).await.unwrap();
    assert_eq!(google.refreshes(), 4);

    google.revoke_account(&ada.subject);
    connections.invalidate(id);
    let error = connections.access_token(id).await.unwrap_err();
    assert!(matches!(error, TokenError::Broken { .. }), "{error:?}");
    world.connection(*id, is_broken).await;
    running.stop().await;
}

/// A refresh token that the provider replaced, but whose save the backend
/// refused, still serves the next refresh, and the next write saves it.
#[tokio::test(flavor = "multi_thread")]
async fn a_replaced_refresh_token_outlives_a_failed_save() {
    let (mut world, google) = world().await;
    let (ada, ada_record) = world.grant(&google, &ada());
    let (bob, bob_record) = world.grant(&google, &bob());
    world.set_vault(1, &vault_of(&[&ada, &bob]));
    world.write_as_home(vec![ada_record, bob_record]);
    let (running, _) = world.start(Vec::new()).await;
    Client::ready(&running).await;
    let connections = &running.home.connections;

    google.replace_refresh_tokens(1);
    world.backend.refuse_vault_puts(1);
    connections.access_token(&ada.connection).await.unwrap();
    assert!(!google.is_live(&ada.refresh_token));
    assert_eq!(world.vault().0, 1);

    // Ada's old token is dead, so this refresh sends the new one.
    connections.invalidate(&ada.connection);
    connections.access_token(&ada.connection).await.unwrap();
    assert_eq!(google.refreshes(), 2);

    let re = world.disconnect(bob.connection);
    world.answered(re).await;
    let (version, vault) = world.vault();
    assert_eq!(version, 2);
    let [VaultEntry::OAuth(entry)] = &vault.entries[..] else {
        panic!("Not Ada's entry alone")
    };
    assert_eq!(entry.connection, ada.connection);
    assert!(google.is_live(&entry.refresh_token));
    running.stop().await;
}

/// A machine home keeps no vault yet, so it connects nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_connects_nothing() {
    let world = World::new(HomeKind::Machine).await;
    let google = FakeGoogle::start().await;
    world.backend.set_connect(clients(&google));
    let (running, _) = world.start(Vec::new()).await;
    let why = "Only lexe.bot's cloud home connects mail and calendar for now";
    let unavailable = ConnectionsState::Unavailable {
        why: why.to_owned(),
    };
    Client::new(&running).connections(unavailable).await;
    running.stop().await;
}

// --- Helpers --- //

/// A cloud home's world, whose backend gives Google's client, and whose
/// config puts Google's fake in Google's place.
async fn world() -> (World, FakeGoogle) {
    let mut world = World::new(HomeKind::Cloud).await;
    let google = FakeGoogle::start().await;
    world.backend.set_connect(clients(&google));
    world.account.connect_url = Some(google.url.clone());
    let (dir, url) = (world.dir.path(), &world.backend.url);
    world.account.write_credentials(dir, url, world.home);
    (world, google)
}

fn clients(google: &FakeGoogle) -> ConnectClients {
    ConnectClients {
        google: Some(google.client.clone()),
        microsoft: None,
    }
}

fn ada() -> GoogleAccount {
    GoogleAccount::new("1001", "ada@example.com")
}

fn bob() -> GoogleAccount {
    GoogleAccount::new("1002", "bob@example.com")
}

fn ready() -> ConnectionsState {
    ConnectionsState::Ready {
        providers: vec![ConnectionProvider::Google],
    }
}

fn vault_of(entries: &[&OAuthEntry]) -> Vault {
    let entries = entries.iter().map(|e| VaultEntry::OAuth((*e).clone()));
    Vault {
        entries: entries.collect(),
        rest: Default::default(),
    }
}

fn is_broken(state: &ConnectionState) -> bool {
    matches!(state, ConnectionState::Broken { .. })
}

/// A device in the home's session.
struct Client {
    rx: mpsc::Receiver<(ClientId, Outbound)>,
}

impl Client {
    fn new(running: &Running) -> Self {
        let (tx, rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        running.home.hub.connect(tx);
        Self { rx }
    }

    /// A client, once the home can connect Google.
    async fn ready(running: &Running) -> Self {
        let mut client = Self::new(running);
        client.connections(ready()).await;
        client
    }

    /// Waits for the first message that `f` takes.
    async fn until<T>(
        &mut self,
        what: &str,
        f: impl Fn(ToClient) -> Option<T>,
    ) -> T {
        let wait = async {
            loop {
                let (_, outbound) = self.rx.recv().await.expect("Connected");
                if let Outbound::Session(message) = outbound
                    && let Some(found) = f(message)
                {
                    return found;
                }
            }
        };
        tokio::time::timeout(PATIENCE, wait)
            .await
            .unwrap_or_else(|_| panic!("Timed out waiting for {what}"))
    }

    /// Waits until the home says `expected` of its connections.
    async fn connections(&mut self, expected: ConnectionsState) {
        let what = format!("{expected:?}");
        self.until(&what, |message| match message {
            ToClient::Connections { state } =>
                (state == expected).then_some(()),
            _ => None,
        })
        .await;
    }
}

impl World {
    fn vault_key(&self) -> VaultKey {
        VaultKey::derive(&self.account.agent_secret(), &self.home)
    }

    /// The home's vault, opened, and its version.
    fn vault(&self) -> (u64, Vault) {
        let VaultResponse { version, sealed } = self.backend.vault(&self.home);
        let vault = match sealed {
            Some(SealedVault(sealed)) =>
                self.vault_key().open(version, &sealed).unwrap(),
            None => Vault::default(),
        };
        (version, vault)
    }

    /// Writes `vault` as the vault's version `version`, behind the home.
    fn set_vault(&self, version: u64, vault: &Vault) {
        let sealed = self.vault_key().seal(&mut SysRng::new(), version, vault);
        let vault = VaultResponse {
            version,
            sealed: Some(SealedVault(sealed.unwrap())),
        };
        self.backend.set_vault(self.home, vault);
    }

    /// `account`'s grant of mail at `google`, as a new connection's vault
    /// entry, and the connection's record.
    fn grant(
        &self,
        google: &FakeGoogle,
        account: &GoogleAccount,
    ) -> (OAuthEntry, Body) {
        let entry = OAuthEntry {
            connection: ConnectionId::from_rng(&mut SysRng::new()),
            provider: ConnectionProvider::Google,
            subject: account.subject.clone(),
            refresh_token: google.grant(account, &[MAIL]),
            scopes: vec![MAIL.to_owned()],
            rest: Default::default(),
        };
        let connection = Connection {
            id: entry.connection,
            home: self.home,
            provider: entry.provider,
            address: account.address.clone(),
            grants: vec![Grant::Mail],
            state: ConnectionState::Connected,
        };
        let record = Body::Connection {
            connection,
            re: None,
        };
        (entry, record)
    }

    /// Writes `bodies` as the home, which hasn't started yet.
    fn write_as_home(&self, bodies: Vec<Body>) {
        let mut home = Device::as_home(&self.account, self.home, self.kind);
        for body in bodies {
            home.write(&self.backend, body);
        }
    }

    /// Connection `id`, once the log shows it in a state `f` takes.
    async fn connection(
        &self,
        id: ConnectionId,
        f: impl Fn(&ConnectionState) -> bool,
    ) -> Connection {
        self.until("the connection", |model| {
            let connection = model.connection(&id)?;
            f(&connection.state).then(|| connection.clone())
        })
        .await
    }

    fn disconnect(&mut self, connection: ConnectionId) -> RecordRef {
        let home = self.home;
        self.request(Request::Disconnect { home, connection })
    }
}
