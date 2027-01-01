//! Connecting Google, Microsoft and Dropbox: the vault, squared with the
//! log at each start; disconnecting; access tokens; and the flow, against
//! the fake backend and the fakes of the providers' OAuth.

mod declarations;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Instant,
};

use async_trait::async_trait;
use futures_util::future;
use lexe_bot_agent::{test_utils::endpoint::Reply, tools::Tool};
use lexe_bot_core::{
    api::{
        BotErrorKind, ConnectClients, HomeConfig, LogEntry, SealedRecord,
        SealedVault, VaultResponse,
    },
    ids::{ConnectFlowId, ConnectionId},
    log::{
        Connection, ConnectionProvider, ConnectionState, Gate, GateReason,
        Grant, Mode, SendMode, Settings,
    },
    session::{ConnectOutcome, ConnectionsState, ToHome},
    vault::{OAuthEntry, Vault, VaultEntry, VaultKey},
};
use reqwest::{StatusCode, Url};
use serde_json::{Value, json};

use super::{
    deleted::{RESET_AT, until_idle},
    early::assert_marked_before,
    *,
};
use crate::{
    agent::{Site, Watch, Wiring},
    connections::{
        ConnectionSource, Connections, OAuthError, OAuthProvider, Redeemed,
        Refreshed, ResolveError, SignIn, TokenError,
    },
    connectors::catalog::{LIST, Listed},
    home::Home,
    log::{AppendError, HomeLog},
    sandbox::Walls,
    tap::{Connect, Tap},
    test_utils::{
        Lines,
        backend::Route,
        dropbox::{DropboxAccount, DropboxConsent, FakeDropbox},
        google::{Consent, FakeGoogle, GoogleAccount},
        mail::FakeMail,
        microsoft::{
            Consent as MicrosoftConsent, FakeMicrosoft, MicrosoftAccount,
            Spelling,
        },
    },
};

const MAIL: &str = "https://www.googleapis.com/auth/gmail.readonly";
const SEND: &str = "https://www.googleapis.com/auth/gmail.send";
const COMPOSE: &str = "https://www.googleapis.com/auth/gmail.compose";
const CALENDAR: &str = "https://www.googleapis.com/auth/calendar.events";
/// An offer's `why`.
const WHY: &str = "To do what you asked";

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
    world.assert_clean().await;
    running.stop().await;
}

/// A home whose account is reset by email revokes at Google each token its
/// vault holds as it stops, writes neither the vault nor the log, and ends
/// its run.
#[tokio::test(flavor = "multi_thread")]
async fn a_reset_revokes_the_tokens_held() {
    let (world, google) = world().await;
    let (ada, record) = world.grant(&google, &ada());
    world.set_vault(1, &vault_of(&[&ada]));
    world.write_as_home(vec![record]);
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    let run =
        Running::run(world.start_config().await, &wiring, future::pending());
    tokio::pin!(run);
    until_idle(&world, &mut run, &[Route::Live, Route::Relay]).await;

    let (appended, puts) =
        (world.backend.appended(), world.backend.vault_puts());
    let keys = world.account.reset().keys();
    world.backend.reset_account(keys, RESET_AT);
    tokio::time::timeout(PATIENCE, run).await.unwrap().unwrap();
    assert!(!google.is_live(&ada.refresh_token));
    assert_eq!(google.revocations(), 1);
    assert_eq!(world.backend.sign_ins_after_gone(), 0);
    assert_eq!(world.backend.appended(), appended);
    assert_eq!(world.backend.vault_puts(), puts);
}

/// A token asked for while a disconnect is under way, as by a tool's call,
/// is refused as not connected.
#[tokio::test(flavor = "multi_thread")]
async fn a_token_asked_during_a_disconnect_is_not_connected() {
    let (mut world, google) = world().await;
    let (ada, record) = world.grant(&google, &ada());
    world.set_vault(1, &vault_of(&[&ada]));
    world.write_as_home(vec![record]);
    let (running, _) = world.start(Vec::new()).await;
    Client::ready(&running).await;

    // The backend refuses the disconnect's first write of the vault, so the
    // disconnect waits to try it again before the log shows it.
    let status = StatusCode::SERVICE_UNAVAILABLE;
    world
        .backend
        .refuse_vault_puts(1, status, BotErrorKind::Server);
    let re = world.disconnect(ada.connection);
    let backend = &world.backend;
    world
        .until("a refused write", |_| {
            (backend.vault_puts() == 1).then_some(())
        })
        .await;
    let connections = &running.home.connections;
    let error = connections.access_token(&ada.connection).await;
    assert_eq!(error.unwrap_err(), TokenError::NotConnected);
    world.answered(re).await;
    running.stop().await;
}

/// A refresh that a disconnect's revocation refuses breaks nothing, and
/// its token is refused as not connected.
#[tokio::test(flavor = "multi_thread")]
async fn a_refresh_that_a_disconnect_refuses_breaks_nothing() {
    let (mut world, google) = world().await;
    let (ada, record) = world.grant(&google, &ada());
    world.set_vault(1, &vault_of(&[&ada]));
    world.write_as_home(vec![record]);
    let (running, _) = world.start(Vec::new()).await;
    Client::ready(&running).await;

    google.hold_refreshes();
    let (connections, id) = (running.home.connections.clone(), ada.connection);
    let token =
        tokio::spawn(async move { connections.access_token(&id).await });
    google.refresh_held().await;
    let re = world.disconnect(id);
    world
        .until("the revocation", |_| {
            (google.revocations() == 1).then_some(())
        })
        .await;
    google.release_refreshes();
    let error = token.await.unwrap().unwrap_err();
    assert_eq!(error, TokenError::NotConnected);
    world.answered(re).await;
    world.assert_clean().await;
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
/// and a flow there fails at once, saying why, but it answers a disconnect,
/// unrevoked. Once none of its connections is left, it starts a new vault
/// over the old.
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
    let why = "Cloud couldn't open your connected accounts".to_owned();
    let unavailable = ConnectionsState::Unavailable { why: why.clone() };
    client.connections(unavailable).await;
    let began = Instant::now();
    let flow = client.begin(&[Grant::Mail]);
    assert_eq!(client.ended(flow).await, ConnectOutcome::Failed { why });
    assert!(began.elapsed() < Connections::START_WAIT);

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

    google.consent(give(bob()));
    connected(client.connect(&[Grant::Mail]).await);
    let (version, vault) = world.vault();
    assert_eq!(version, 2);
    assert_eq!(entries(&vault)[0].subject, bob().subject);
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

/// A write that the backend refuses a few times, as with 429s, is tried
/// again until it lands, so a flow connects, a replaced refresh token is
/// saved, and the vault loses nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_outlasts_a_few_429s() {
    let (world, google) = world().await;
    let (bob, record) = world.grant(&google, &bob());
    world.set_vault(1, &vault_of(&[&bob]));
    world.write_as_home(vec![record]);
    google.consent(give(ada()));
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::ready(&running).await;
    let refuse_two = || {
        let status = StatusCode::TOO_MANY_REQUESTS;
        let kind = BotErrorKind::RateLimited;
        world.backend.refuse_vault_puts(2, status, kind);
    };

    refuse_two();
    let id = connected(client.connect(&[Grant::Mail]).await);
    let (version, vault) = world.vault();
    assert_eq!(version, 2);
    let ada = entries(&vault).into_iter().find(|e| e.connection == id);
    let first = ada.unwrap().refresh_token.clone();

    google.replace_refresh_tokens(1);
    refuse_two();
    let connections = &running.home.connections;
    connections.invalidate(&id);
    connections.access_token(&id).await.unwrap();
    let (version, vault) = world.vault();
    assert_eq!(version, 3);
    let entries = entries(&vault);
    assert!(entries.iter().any(|e| e.connection == bob.connection));
    let ada = entries.iter().find(|e| e.connection == id).unwrap();
    assert_ne!(ada.refresh_token, first);
    assert!(google.is_live(&ada.refresh_token));
    running.stop().await;
}

/// A write that lands but whose answer is lost is tried again and meets a
/// conflict, so it applies its change again to the vault that holds it,
/// which changes nothing: a flow's entry isn't doubled, and a replaced
/// refresh token stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_whose_answer_is_lost_lands_once() {
    let (world, google) = world().await;
    let (bob, record) = world.grant(&google, &bob());
    world.set_vault(1, &vault_of(&[&bob]));
    world.write_as_home(vec![record]);
    google.consent(give(ada()));
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::ready(&running).await;
    let ada_of = |vault: &Vault, id: ConnectionId| {
        let ada = entries(vault).into_iter().find(|e| e.connection == id);
        ada.unwrap().clone()
    };

    // Version 2 lands unanswered, and version 3 adds Ada again.
    world.backend.lose_vault_answers(1);
    let id = connected(client.connect(&[Grant::Mail]).await);
    let (version, vault) = world.vault();
    assert_eq!(version, 3);
    let ada = ada_of(&vault, id);
    assert_eq!(vault, vault_of(&[&bob, &ada]));

    // Version 4 lands unanswered, and version 5 saves the token again.
    google.replace_refresh_tokens(1);
    world.backend.lose_vault_answers(1);
    let connections = &running.home.connections;
    connections.invalidate(&id);
    connections.access_token(&id).await.unwrap();
    let (version, vault) = world.vault();
    assert_eq!(version, 5);
    let rotated = ada_of(&vault, id);
    assert_ne!(rotated.refresh_token, ada.refresh_token);
    assert!(google.is_live(&rotated.refresh_token));
    assert_eq!(vault, vault_of(&[&bob, &rotated]));
    running.stop().await;
}

/// A write that the backend keeps refusing, transiently, fails once
/// [`Connections::RETRY_FOR`] has passed: a disconnect still writes the
/// connection disconnected, leaving its entry for the next start.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_refused_past_its_retries_fails() {
    let (mut world, google) = world().await;
    let (ada, record) = world.grant(&google, &ada());
    world.set_vault(1, &vault_of(&[&ada]));
    world.write_as_home(vec![record]);
    let (running, _) = world.start(Vec::new()).await;
    Client::ready(&running).await;

    let status = StatusCode::SERVICE_UNAVAILABLE;
    let kind = BotErrorKind::Server;
    world.backend.refuse_vault_puts(100, status, kind);
    let started = Instant::now();
    let re = world.disconnect(ada.connection);
    world.answered(re).await;
    assert!(started.elapsed() >= Connections::RETRY_FOR);
    world
        .connection(ada.connection, ConnectionState::is_disconnected)
        .await;
    assert_eq!(world.vault().0, 1);
    running.stop().await;
}

/// A refresh token that the provider replaced, but whose save the backend
/// refused for good, still serves the next refresh, and the next write
/// saves it.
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
    let status = StatusCode::BAD_REQUEST;
    let kind = BotErrorKind::Rejection;
    world.backend.refuse_vault_puts(1, status, kind);
    connections.access_token(&ada.connection).await.unwrap();
    assert!(!google.is_live(&ada.refresh_token));
    // Only one put was refused, so the save wasn't tried again.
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

/// A machine home keeps no vault yet, so it connects nothing, and a flow
/// there fails at once, saying why.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_connects_nothing() {
    let world = World::new(HomeKind::Machine).await;
    let google = FakeGoogle::start().await;
    world.backend.set_connect(clients(&google));
    let (running, _) = world.start(Vec::new()).await;
    let why = "Only Cloud connects mail and calendar for now";
    let unavailable = ConnectionsState::Unavailable {
        why: why.to_owned(),
    };
    let mut client = Client::new(&running);
    client.connections(unavailable).await;

    let began = Instant::now();
    let flow = client.begin(&[Grant::Mail]);
    let why = why.to_owned();
    assert_eq!(client.ended(flow).await, ConnectOutcome::Failed { why });
    assert!(began.elapsed() < Connections::START_WAIT);
    running.stop().await;
}

// --- The flow --- //

/// A flow asks Google for the grants' scopes, offline, with PKCE, to
/// redirect to the backend. The home redeems the code, keeps the token in
/// its vault, sealed, then writes the connection; and every token is one of
/// its secrets.
#[tokio::test(flavor = "multi_thread")]
async fn a_flow_connects_google() {
    let (world, google) = world().await;
    google.consent(give(ada()));
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::ready(&running).await;

    let (flow, url) = client.open(&[Grant::Mail, Grant::Calendar]).await;
    let url = Url::parse(&url).unwrap();
    let authorize = format!("{}/google/o/oauth2/v2/auth", google.url);
    assert_eq!(url.as_str().split('?').next(), Some(authorize.as_str()));
    let query = url.query_pairs().into_owned().collect::<BTreeMap<_, _>>();
    let redirect_uri = format!("{}/v1/connect/return", world.backend.url);
    assert_eq!(query["client_id"], google.client.client_id);
    assert_eq!(query["redirect_uri"], redirect_uri);
    assert_eq!(query["response_type"], "code");
    assert_eq!(query["access_type"], "offline");
    assert_eq!(query["include_granted_scopes"], "true");
    assert_eq!(query["code_challenge_method"], "S256");
    assert_eq!(query["state"].len(), 64);
    let scopes = query["scope"].split(' ').collect::<BTreeSet<_>>();
    let expected = BTreeSet::from([
        "openid",
        "email",
        MAIL,
        "https://www.googleapis.com/auth/gmail.compose",
        CALENDAR,
        "https://www.googleapis.com/auth/calendar.calendarlist.readonly",
    ]);
    assert_eq!(scopes, expected);

    browse(url.as_str()).await;
    let id = connected(client.ended(flow).await);
    let connection = world.connection(id, |_| true).await;
    assert_eq!(connection.home, world.home);
    assert_eq!(connection.provider, ConnectionProvider::Google);
    assert_eq!(connection.address, "ada@example.com");
    assert_eq!(connection.grants, [Grant::Mail, Grant::Calendar]);
    assert_eq!(connection.state, ConnectionState::Connected);

    let (version, vault) = world.vault();
    assert_eq!(version, 1);
    let [entry] = entries(&vault)[..] else {
        panic!("Not one entry")
    };
    assert_eq!(entry.connection, id);
    assert_eq!(entry.subject, ada().subject);
    assert!(entry.scopes.iter().any(|scope| scope == CALENDAR));
    assert!(google.is_live(&entry.refresh_token));

    // The code's access token serves, unrefreshed.
    let connections = &running.home.connections;
    let token = connections.access_token(&id).await.unwrap();
    assert_eq!(google.refreshes(), 0);
    let secrets = [
        entry.refresh_token.as_str(),
        token.expose(),
        google.client.client_secret.as_str(),
    ];
    for secret in secrets {
        assert_eq!(running.home.secrets.scrub(secret), "[secret]");
    }
    world.assert_clean().await;
    running.stop().await;
}

/// Connecting an account the home has again keeps its connection, with the
/// new token, and the grant asked added to those it had; and mends it if
/// broken. A disconnected one stays so, and the account connects anew.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_account_keeps_its_connection() {
    let (mut world, google) = world().await;
    google.consent(give(ada()));
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::ready(&running).await;

    let id = connected(client.connect(&[Grant::Mail]).await);
    let first = world.vault().1;
    let again = connected(client.connect(&[Grant::Calendar]).await);
    assert_eq!(again, id);
    let both = [Grant::Mail, Grant::Calendar];
    world
        .until("both grants", |model| {
            (model.connection(&id)?.grants == both).then_some(())
        })
        .await;
    let (version, vault) = world.vault();
    assert_eq!(version, 2);
    let [entry] = entries(&vault)[..] else {
        panic!("Not one entry")
    };
    assert_eq!(entry.connection, id);
    assert_ne!(entry.refresh_token, entries(&first)[0].refresh_token);

    // Broken, it is mended, with the grants of its new token.
    google.revoke_account(&ada().subject);
    let connections = &running.home.connections;
    connections.invalidate(&id);
    assert!(connections.access_token(&id).await.is_err());
    world.connection(id, is_broken).await;
    assert_eq!(connected(client.connect(&[Grant::Mail]).await), id);
    let connected_now =
        |state: &ConnectionState| *state == ConnectionState::Connected;
    let mended = world.connection(id, connected_now).await;
    assert_eq!(mended.grants, [Grant::Mail]);

    let re = world.disconnect(id);
    world.answered(re).await;
    let anew = connected(client.connect(&[Grant::Mail]).await);
    assert_ne!(anew, id);
    world.assert_clean().await;
    running.stop().await;
}

/// A flow that asked for several grants connects those given in full, and
/// leaves one given in part unconnected. A later flow adds it to the same
/// connection; one that gives none of its grants fails, leaving the
/// connection as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_flow_connects_the_grants_given() {
    let (world, google) = world().await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::ready(&running).await;
    let has = |id: ConnectionId, grants: &'static [Grant]| {
        world.until("its grants", move |model| {
            (model.connection(&id)?.grants == grants).then_some(())
        })
    };

    // One of the calendar's scopes unticked: it is given in part.
    google.consent(Consent::Give {
        account: ada(),
        unticked: vec![CALENDAR.to_owned()],
    });
    let id = connected(client.connect(&[Grant::Mail, Grant::Calendar]).await);
    has(id, &[Grant::Mail]).await;

    let outcome = client.connect(&[Grant::Calendar]).await;
    let ConnectOutcome::Failed { why } = outcome else {
        panic!("Not failed: {outcome:?}")
    };
    assert!(why.contains("your calendar was left unticked"), "{why}");
    has(id, &[Grant::Mail]).await;

    google.consent(give(ada()));
    assert_eq!(connected(client.connect(&[Grant::Calendar]).await), id);
    has(id, &[Grant::Mail, Grant::Calendar]).await;
    assert_eq!(world.model().connections().count(), 1);
    running.stop().await;
}

/// A token covers what the account gave lexe.bot before, as at another
/// home, but a connection grants only what its flows asked: with the mail
/// given before, a flow for the calendar connects the calendar alone, which
/// no mail tool finds. A later flow for the mail keeps both.
#[tokio::test(flavor = "multi_thread")]
async fn a_connection_grants_only_what_was_asked() {
    let (world, google) = world().await;
    google.grant(&ada(), &[MAIL, COMPOSE]);
    google.consent(give(ada()));
    grants_only_what_was_asked(world, ConnectionProvider::Google, MAIL).await;

    let (world, microsoft) = microsoft_world().await;
    microsoft.grant(&carol(), &["Mail.ReadWrite", "Mail.Send"]);
    microsoft.consent(MicrosoftConsent::Give(carol()));
    let provider = ConnectionProvider::Microsoft;
    grants_only_what_was_asked(world, provider, "Mail.ReadWrite").await;
}

/// Connects the calendar of `world`'s account at `provider`, which gave its
/// mail, `mail_scope` among the rest, before; then its mail.
async fn grants_only_what_was_asked(
    world: World,
    provider: ConnectionProvider,
    mail_scope: &str,
) {
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::ready_at(&running, provider).await;

    let id = connected(client.connect(&[Grant::Calendar]).await);
    let connection = world.connection(id, |_| true).await;
    assert_eq!(connection.grants, [Grant::Calendar]);
    // The vault keeps the token's scopes as given.
    let (_, vault) = world.vault();
    assert!(entries(&vault)[0].scopes.iter().any(|s| s == mail_scope));
    let mail = running.home.connections.resolve(Grant::Mail, None);
    assert_eq!(mail.unwrap_err(), ResolveError::NotConnected);

    assert_eq!(connected(client.connect(&[Grant::Mail]).await), id);
    let both = [Grant::Mail, Grant::Calendar];
    world
        .until("both grants", |model| {
            (model.connection(&id)?.grants == both).then_some(())
        })
        .await;
    running.stop().await;
}

/// Connected again while broken, a connection keeps the grants it had that
/// the new token covers, though the flow asked for one of them.
#[tokio::test(flavor = "multi_thread")]
async fn a_mended_connection_keeps_its_grants() {
    let (world, google) = world().await;
    google.consent(give(ada()));
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::ready(&running).await;
    let both = [Grant::Mail, Grant::Calendar];
    let id = connected(client.connect(&both).await);

    // Its refresh token ends, though the account's grants stay.
    let (_, vault) = world.vault();
    google.expire(&entries(&vault)[0].refresh_token);
    let connections = &running.home.connections;
    connections.invalidate(&id);
    assert!(connections.access_token(&id).await.is_err());
    world.connection(id, is_broken).await;

    assert_eq!(connected(client.connect(&[Grant::Mail]).await), id);
    let connected_now =
        |state: &ConnectionState| *state == ConnectionState::Connected;
    let mended = world.connection(id, connected_now).await;
    assert_eq!(mended.grants, both);
    running.stop().await;
}

/// A flow that fails says why and connects nothing: the user said no, left
/// a scope of every grant asked unticked, or lexe.bot's server refused it.
/// One whose time runs out expires.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_flow_says_why() {
    let (world, google) = world().await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::ready(&running).await;

    google.consent(Consent::Deny);
    let why = "You said no at Google, so nothing was connected".to_owned();
    let outcome = client.connect(&[Grant::Mail]).await;
    assert_eq!(outcome, ConnectOutcome::Failed { why });

    google.consent(Consent::Give {
        account: ada(),
        unticked: vec![MAIL.to_owned(), CALENDAR.to_owned()],
    });
    let outcome = client.connect(&[Grant::Mail, Grant::Calendar]).await;
    let why = "The access to your mail and your calendar was left unticked, \
               so nothing was connected. Connect again, and tick the boxes \
               for what you want connected"
        .to_owned();
    assert_eq!(outcome, ConnectOutcome::Failed { why });

    let (flow, _) = client.open(&[Grant::Mail]).await;
    world.backend.expire_flows();
    assert_eq!(client.ended(flow).await, ConnectOutcome::Expired);

    // The server refused it: busy, or for good.
    let refusals = [
        (
            StatusCode::SERVICE_UNAVAILABLE,
            BotErrorKind::AtCapacity,
            "lexe.bot's server is busy, so try again in a few minutes",
        ),
        (
            StatusCode::CONFLICT,
            BotErrorKind::Conflict,
            "lexe.bot's server refused the sign-in",
        ),
    ];
    for (status, kind, why) in refusals {
        world.backend.refuse_flow(status, kind);
        let flow = client.begin(&[Grant::Mail]);
        let why = why.to_owned();
        assert_eq!(client.ended(flow).await, ConnectOutcome::Failed { why });
    }

    assert_eq!(world.model().connections().count(), 0);
    assert_eq!(world.vault().0, 0);
    running.stop().await;
}

/// A flow that panics ends failed, saying nothing of the panic, and is no
/// longer open, so that four such leave room for a fifth.
#[tokio::test(flavor = "multi_thread")]
async fn a_flow_that_panics_fails_and_closes() {
    let world = World::new(HomeKind::Cloud).await;
    let harness = Arc::new(ScriptedHarness::new(Vec::new()));
    let wiring = PanickingWiring(world.wiring(harness));
    let running = Running::start(world.start_config().await, &wiring);
    let running = running.await.unwrap();
    let mut client = Client::ready(&running).await;

    let why = "The sign-in failed on an error in lexe.bot itself. Try again";
    let failed = ConnectOutcome::Failed {
        why: why.to_owned(),
    };
    // One more than may be open at once.
    for _ in 0..5 {
        let flow = client.begin(&[Grant::Mail]);
        assert_eq!(client.ended(flow).await, failed);
        assert_eq!(running.home.connections.open_flows(), 0);
    }
    running.stop().await;
}

// --- Microsoft --- //

/// A flow connects a personal Microsoft account: it asks the `common`
/// tenant, as a public client with PKCE, for the grants' scopes and the
/// account's, and keeps the account by its tenant and its id there.
#[tokio::test(flavor = "multi_thread")]
async fn a_flow_connects_microsoft() {
    let (world, microsoft) = microsoft_world().await;
    microsoft.consent(MicrosoftConsent::Give(carol()));
    let (running, _) = world.start(Vec::new()).await;
    let mut client =
        Client::ready_at(&running, ConnectionProvider::Microsoft).await;

    let (flow, url) = client.open(&[Grant::Mail, Grant::Calendar]).await;
    let url = Url::parse(&url).unwrap();
    let authorize =
        format!("{}/microsoft/common/oauth2/v2.0/authorize", microsoft.url);
    assert_eq!(url.as_str().split('?').next(), Some(authorize.as_str()));
    let query = url.query_pairs().into_owned().collect::<BTreeMap<_, _>>();
    let redirect_uri = format!("{}/v1/connect/return", world.backend.url);
    assert_eq!(query["client_id"], microsoft.client.client_id);
    assert_eq!(query["redirect_uri"], redirect_uri);
    assert_eq!(query["code_challenge_method"], "S256");
    let scopes = query["scope"].split(' ').collect::<BTreeSet<_>>();
    let expected = BTreeSet::from([
        "openid",
        "profile",
        "email",
        "offline_access",
        "Mail.ReadWrite",
        "Mail.Send",
        "Calendars.ReadWrite",
    ]);
    assert_eq!(scopes, expected);

    browse(url.as_str()).await;
    let id = connected(client.ended(flow).await);
    let connection = world.connection(id, |_| true).await;
    assert_eq!(connection.provider, ConnectionProvider::Microsoft);
    assert_eq!(connection.address, "carol@outlook.com");
    assert_eq!(connection.grants, [Grant::Mail, Grant::Calendar]);
    let (_, vault) = world.vault();
    let [entry] = entries(&vault)[..] else {
        panic!("Not one entry")
    };
    assert_eq!(entry.subject, carol().key());
    assert!(entry.scopes.iter().any(|s| s == "Calendars.ReadWrite"));

    let connections = &running.home.connections;
    let token = connections.access_token(&id).await.unwrap();
    assert_eq!(microsoft.refreshes(), 0);
    for secret in [entry.refresh_token.as_str(), token.expose()] {
        assert_eq!(running.home.secrets.scrub(secret), "[secret]");
    }
    world.assert_clean().await;
    running.stop().await;
}

/// A work account whose ID token has no `email` connects by the name it
/// signs in with, its scopes answered in full; connecting it again for
/// another grant keeps the connection, with both.
#[tokio::test(flavor = "multi_thread")]
async fn a_work_account_connects_by_its_sign_in_name() {
    let (world, microsoft) = microsoft_world().await;
    microsoft.consent(MicrosoftConsent::Give(dan()));
    microsoft.spell_scopes(Spelling::Full);
    let (running, _) = world.start(Vec::new()).await;
    let mut client =
        Client::ready_at(&running, ConnectionProvider::Microsoft).await;

    let id = connected(client.connect(&[Grant::Mail]).await);
    let connection = world.connection(id, |_| true).await;
    assert_eq!(connection.address, "dan@contoso.example");
    assert_eq!(connection.grants, [Grant::Mail]);
    let again = connected(client.connect(&[Grant::Calendar]).await);
    assert_eq!(again, id);
    let both = [Grant::Mail, Grant::Calendar];
    world
        .until("both grants", |model| {
            (model.connection(&id)?.grants == both).then_some(())
        })
        .await;
    let (_, vault) = world.vault();
    assert_eq!(entries(&vault)[0].subject, dan().key());
    running.stop().await;
}

/// An address and a provider name one connection, so another account at
/// the address and provider of one the home has, as a personal account
/// made with a work address may be, connects nothing until that one is
/// disconnected.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_account_at_one_address_connects_nothing() {
    let (mut world, microsoft) = microsoft_world().await;
    microsoft.consent(MicrosoftConsent::Give(dan()));
    let (running, _) = world.start(Vec::new()).await;
    let mut client =
        Client::ready_at(&running, ConnectionProvider::Microsoft).await;
    let work = connected(client.connect(&[Grant::Mail]).await);

    let id = "00000000-0000-0000-1c5e-0d0f6a3e9b27";
    let personal = MicrosoftAccount::personal(id, "Dan@Contoso.example");
    microsoft.consent(MicrosoftConsent::Give(personal));
    let why = "Dan@Contoso.example is already connected through Microsoft. \
               Disconnect Dan@Contoso.example first to connect this account"
        .to_owned();
    let refused = client.connect(&[Grant::Mail]).await;
    assert_eq!(refused, ConnectOutcome::Failed { why });
    let (_, vault) = world.vault();
    assert_eq!(entries(&vault).len(), 1);

    let re = world.disconnect(work);
    world.answered(re).await;
    let personal = connected(client.connect(&[Grant::Mail]).await);
    assert_ne!(personal, work);
    running.stop().await;
}

/// Accounts at two providers may share an address: a Microsoft account
/// connects beside a Google one at its address, and the agent disconnects
/// the one its name names, leaving the other.
#[tokio::test(flavor = "multi_thread")]
async fn two_providers_share_an_address() {
    let (mut world, microsoft) = microsoft_world().await;
    world.device.write(&world.backend, sends(SendMode::Ask));
    // This world signs in at Microsoft only, so Ada at Google is written
    // as already connected.
    let google = FakeGoogle::start().await;
    let (ada, record) = world.grant(&google, &ada());
    world.set_vault(1, &vault_of(&[&ada]));
    world.write_as_home(vec![record]);
    let disconnect = disconnecting("ada@example.com (microsoft)");
    let endpoint = ScriptedEndpoint::start(disconnect).await;
    let running = world.start_agent(&endpoint).await;
    let id = "00000000-0000-0000-0000-00000000ada0";
    let personal = MicrosoftAccount::personal(id, "Ada@Example.com");
    microsoft.consent(MicrosoftConsent::Give(personal));
    let mut client =
        Client::ready_at(&running, ConnectionProvider::Microsoft).await;
    let at_microsoft = connected(client.connect(&[Grant::Mail]).await);
    assert_ne!(at_microsoft, ada.connection);

    let chat = chat_id();
    world.new_chat(chat, "Disconnect Ada at Microsoft");
    let result = "result d1: {\"disconnected\":\"Ada@Example.com \
                  (Microsoft)\",\"note\":\"This home forgot the account, \
                  but Microsoft wasn't told, so it may still list lexe.bot \
                  among the apps that reach the account. Its row under \
                  Settings, Connections says so, and where to remove \
                  lexe.bot.\"}";
    let expected = [
        "user: Disconnect Ada at Microsoft",
        "assistant: ",
        "call d1",
        result,
        "assistant: Done",
    ];
    world.path_is(chat, &expected).await;
    let model = world.model();
    let state = |id| model.connection(&id).unwrap().state.clone();
    let unrevoked = ConnectionState::Disconnected { revoked: false };
    assert_eq!(state(at_microsoft), unrevoked);
    assert_eq!(state(ada.connection), ConnectionState::Connected);
    assert_eq!(entries(&world.vault().1), [&ada]);
    world.assert_clean().await;
    running.stop().await;
}

/// Each refresh rolls the refresh token, and the vault keeps the new one.
/// Once the user takes access away at Microsoft, a refresh is refused and
/// the connection is broken.
#[tokio::test(flavor = "multi_thread")]
async fn microsoft_tokens_roll_until_refused() {
    let (world, microsoft) = microsoft_world().await;
    microsoft.consent(MicrosoftConsent::Give(carol()));
    let (running, _) = world.start(Vec::new()).await;
    let mut client =
        Client::ready_at(&running, ConnectionProvider::Microsoft).await;
    let id = connected(client.connect(&[Grant::Mail]).await);
    let first = entries(&world.vault().1)[0].refresh_token.clone();

    let connections = &running.home.connections;
    connections.invalidate(&id);
    connections.access_token(&id).await.unwrap();
    assert_eq!(microsoft.refreshes(), 1);
    let (version, vault) = world.vault();
    assert_eq!(version, 2);
    let rolled = entries(&vault)[0].refresh_token.clone();
    assert_ne!(rolled, first);
    assert_eq!(running.home.secrets.scrub(&rolled), "[secret]");

    // The next refresh sends the new token.
    microsoft.expire(&first);
    connections.invalidate(&id);
    connections.access_token(&id).await.unwrap();
    assert_eq!(microsoft.refreshes(), 2);

    microsoft.revoke_account(&carol());
    connections.invalidate(&id);
    let error = connections.access_token(&id).await.unwrap_err();
    assert!(matches!(error, TokenError::Broken { .. }), "{error:?}");
    world.connection(id, is_broken).await;
    running.stop().await;
}

/// A disconnect drops the token from the vault, but Microsoft can't revoke
/// it, so the connection is written disconnected, not revoked, and the
/// user takes access away at Microsoft.
#[tokio::test(flavor = "multi_thread")]
async fn a_microsoft_disconnect_revokes_nothing() {
    let (mut world, microsoft) = microsoft_world().await;
    microsoft.consent(MicrosoftConsent::Give(carol()));
    let (running, _) = world.start(Vec::new()).await;
    let mut client =
        Client::ready_at(&running, ConnectionProvider::Microsoft).await;
    let id = connected(client.connect(&[Grant::Mail]).await);
    let token = entries(&world.vault().1)[0].refresh_token.clone();

    let re = world.disconnect(id);
    world.answered(re).await;
    let connection =
        world.connection(id, ConnectionState::is_disconnected).await;
    let unrevoked = ConnectionState::Disconnected { revoked: false };
    assert_eq!(connection.state, unrevoked);
    assert!(microsoft.is_live(&token));
    assert_eq!(world.vault().1.entries.len(), 0);
    running.stop().await;
}

/// A sign-in that Microsoft sends back refused connects nothing, and says
/// that the user said no or that their organisation must approve first.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_microsoft_sign_in_says_why() {
    let (world, microsoft) = microsoft_world().await;
    microsoft.consent(MicrosoftConsent::Refuse("access_denied"));
    let (running, _) = world.start(Vec::new()).await;
    let mut client =
        Client::ready_at(&running, ConnectionProvider::Microsoft).await;

    let outcome = client.connect(&[Grant::Mail]).await;
    let ConnectOutcome::Failed { why } = outcome else {
        panic!("Not failed: {outcome:?}")
    };
    assert!(why.contains("organisation must approve"), "{why}");
    assert_eq!(world.model().connections().count(), 0);
    running.stop().await;
}

// --- Dropbox --- //

/// A flow connects Dropbox: it asks, as a public client with PKCE, for
/// offline access and the files' scopes, hinting at no account, and keeps
/// the account by its id.
#[tokio::test(flavor = "multi_thread")]
async fn a_flow_connects_dropbox() {
    let (world, dropbox) = dropbox_world().await;
    dropbox.consent(DropboxConsent::Allow {
        account: eve(),
        unticked: Vec::new(),
    });
    let (running, _) = world.start(Vec::new()).await;
    let mut client =
        Client::ready_at(&running, ConnectionProvider::Dropbox).await;

    let (flow, url) = client.open(&[Grant::Files]).await;
    let url = Url::parse(&url).unwrap();
    let authorize = format!("{}/dropbox/oauth2/authorize", dropbox.url);
    assert_eq!(url.as_str().split('?').next(), Some(authorize.as_str()));
    let query = url.query_pairs().into_owned().collect::<BTreeMap<_, _>>();
    let redirect_uri = format!("{}/v1/connect/return", world.backend.url);
    assert_eq!(query["client_id"], dropbox.client.client_id);
    assert_eq!(query["redirect_uri"], redirect_uri);
    assert_eq!(query["code_challenge_method"], "S256");
    assert_eq!(query["token_access_type"], "offline");
    assert!(!query.contains_key("login_hint"));
    let scopes = query["scope"].split(' ').collect::<BTreeSet<_>>();
    let expected = BTreeSet::from([
        "account_info.read",
        "files.metadata.read",
        "files.content.read",
        "files.content.write",
    ]);
    assert_eq!(scopes, expected);

    browse(url.as_str()).await;
    let id = connected(client.ended(flow).await);
    let connection = world.connection(id, |_| true).await;
    assert_eq!(connection.provider, ConnectionProvider::Dropbox);
    assert_eq!(connection.address, "eve@example.com");
    assert_eq!(connection.grants, [Grant::Files]);
    let (_, vault) = world.vault();
    let [entry] = entries(&vault)[..] else {
        panic!("Not one entry")
    };
    assert_eq!(entry.subject, eve().id);
    let token = running.home.connections.access_token(&id).await.unwrap();
    for secret in [entry.refresh_token.as_str(), token.expose()] {
        assert_eq!(running.home.secrets.scrub(secret), "[secret]");
    }
    world.assert_clean().await;
    running.stop().await;
}

/// Google's mail and Dropbox's files at one address both connect: Dropbox
/// connects beside Ada's Google account at her address.
#[tokio::test(flavor = "multi_thread")]
async fn dropbox_connects_beside_google_at_one_address() {
    let (world, dropbox) = dropbox_world().await;
    // This world signs in at Dropbox only, so Ada at Google is written as
    // already connected.
    let google = FakeGoogle::start().await;
    let (ada, record) = world.grant(&google, &ada());
    world.set_vault(1, &vault_of(&[&ada]));
    world.write_as_home(vec![record]);
    dropbox.consent(DropboxConsent::Allow {
        account: DropboxAccount::new("dbid:ada", "Ada@Example.com"),
        unticked: Vec::new(),
    });
    let (running, _) = world.start(Vec::new()).await;
    let mut client =
        Client::ready_at(&running, ConnectionProvider::Dropbox).await;

    let (flow, url) = client.open(&[Grant::Files]).await;
    browse(&url).await;
    let at_dropbox = connected(client.ended(flow).await);
    assert_ne!(at_dropbox, ada.connection);
    let model = world.model();
    let state = |id| model.connection(&id).unwrap().state.clone();
    assert_eq!(state(at_dropbox), ConnectionState::Connected);
    assert_eq!(state(ada.connection), ConnectionState::Connected);
    world.assert_clean().await;
    running.stop().await;
}

/// Dropbox grants files alone, so a flow there for mail opens nothing. A
/// sign-in that leaves a scope out, or says no, connects nothing.
#[tokio::test(flavor = "multi_thread")]
async fn dropbox_connects_files_alone() {
    let (world, dropbox) = dropbox_world().await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client =
        Client::ready_at(&running, ConnectionProvider::Dropbox).await;
    let failed = |outcome: ConnectOutcome| match outcome {
        ConnectOutcome::Failed { why } => why,
        outcome => panic!("Not failed: {outcome:?}"),
    };

    let flow = client.begin(&[Grant::Mail]);
    let why = failed(client.ended(flow).await);
    assert_eq!(why, "Choose what to connect: your files");
    assert!(dropbox.authorizations().is_empty());

    let unticked = vec!["files.content.write".to_owned()];
    let account = eve();
    dropbox.consent(DropboxConsent::Allow { account, unticked });
    let why = failed(client.connect(&[Grant::Files]).await);
    assert!(why.contains("lacks a permission it needs"), "{why}");

    dropbox.consent(DropboxConsent::Deny);
    let why = failed(client.connect(&[Grant::Files]).await);
    assert_eq!(why, "You said no at Dropbox, so nothing was connected");
    assert_eq!(world.model().connections().count(), 0);
    running.stop().await;
}

/// Dropbox takes no hint of the account, so a sign-in while a Dropbox
/// account is connected has whoever is signed in at its site sign in
/// again, and the first doesn't.
#[tokio::test(flavor = "multi_thread")]
async fn a_second_dropbox_sign_in_starts_afresh() {
    let (world, dropbox) = dropbox_world().await;
    dropbox.consent(DropboxConsent::Allow {
        account: eve(),
        unticked: Vec::new(),
    });
    let (running, _) = world.start(Vec::new()).await;
    let mut client =
        Client::ready_at(&running, ConnectionProvider::Dropbox).await;
    connected(client.connect(&[Grant::Files]).await);
    connected(client.connect(&[Grant::Files]).await);
    let afresh = dropbox
        .authorizations()
        .into_iter()
        .map(|query| query.get("force_reauthentication").cloned());
    let afresh = afresh.collect::<Vec<_>>();
    assert_eq!(afresh, [None, Some("true".to_owned())]);
    running.stop().await;
}

/// A Dropbox token refreshes with the refresh token it has, which lasts.
/// A disconnect revokes the grant, so the connection is written revoked.
#[tokio::test(flavor = "multi_thread")]
async fn a_dropbox_disconnect_revokes_the_grant() {
    let (mut world, dropbox) = dropbox_world().await;
    dropbox.consent(DropboxConsent::Allow {
        account: eve(),
        unticked: Vec::new(),
    });
    let (running, _) = world.start(Vec::new()).await;
    let mut client =
        Client::ready_at(&running, ConnectionProvider::Dropbox).await;
    let id = connected(client.connect(&[Grant::Files]).await);
    let token = entries(&world.vault().1)[0].refresh_token.clone();

    let connections = &running.home.connections;
    connections.invalidate(&id);
    let access = connections.access_token(&id).await.unwrap();
    assert!(dropbox.is_live(access.expose()));
    let (version, vault) = world.vault();
    assert_eq!(version, 1);
    assert_eq!(entries(&vault)[0].refresh_token, token);

    let re = world.disconnect(id);
    world.answered(re).await;
    let connection =
        world.connection(id, ConnectionState::is_disconnected).await;
    let revoked = ConnectionState::Disconnected { revoked: true };
    assert_eq!(connection.state, revoked);
    assert_eq!(dropbox.revocations(), 1);
    assert!(!dropbox.is_live(&token));
    assert!(!dropbox.is_live(access.expose()));
    assert_eq!(world.vault().1.entries.len(), 0);
    running.stop().await;
}

/// A token endpoint's error names its code only if OAuth's RFC or the
/// provider's docs list it, as the answer may hold anything: a code of its
/// own is in no log line, no flow's outcome and no tool's result.
// One thread runs every task, so that each logs where the test reads.
#[tokio::test]
async fn a_token_error_names_no_unknown_code() {
    let (world, google) = world().await;
    google.consent(give(ada()));
    let refuse = |error: &str| google.refuse_tokens(error);
    names_no_unknown_code(world, ConnectionProvider::Google, refuse).await;

    let (world, microsoft) = microsoft_world().await;
    microsoft.consent(MicrosoftConsent::Give(carol()));
    let refuse = |error: &str| microsoft.refuse_tokens(error);
    names_no_unknown_code(world, ConnectionProvider::Microsoft, refuse).await;
}

/// Connects `world`'s account at `provider`, has `refuse` make the token
/// endpoint answer a code of its own, and checks that neither a mail
/// search, which can't refresh its token, nor a sign-in, which can't redeem
/// its code, says it.
async fn names_no_unknown_code(
    mut world: World,
    provider: ConnectionProvider,
    refuse: impl Fn(&str),
) {
    let (lines, _logging) = Lines::capture();
    let replies = [
        Reply::calls("", &[("r1", "search_mail", "{}")]),
        Reply::text("Searched"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let mut client = Client::ready_at(&running, provider).await;
    let id = connected(client.connect(&[Grant::Mail]).await);

    let marker = "marker-5b1c";
    refuse(marker);
    running.home.connections.invalidate(&id);
    let new = world.new_chat(chat_id(), "Any mail?");
    world.answered(new).await;
    let outcome = client.connect(&[Grant::Mail]).await;

    let why = format!("{provider:?} answered 400 Bad Request");
    assert_eq!(outcome, ConnectOutcome::Failed { why: why.clone() });
    let asked = endpoint.requests();
    let asked = asked.iter().map(|request| request.to_string());
    let asked = asked.collect::<String>();
    assert!(asked.contains(&why), "{asked}");
    assert!(!asked.contains(marker), "{asked}");
    let lines = lines.lines();
    assert!(lines.iter().any(|line| line.contains(&why)), "{lines:#?}");
    assert!(
        !lines.iter().any(|line| line.contains(marker)),
        "{lines:#?}"
    );
    running.stop().await;
}

// --- A halted home --- //

/// A flow open as the home halts ends there, failed, in the halt's words:
/// the code that arrives after is never redeemed, and the vault isn't
/// written.
#[tokio::test(flavor = "multi_thread")]
async fn a_flow_open_at_a_halt_ends_there() {
    let (world, google) = world().await;
    google.consent(give(ada()));
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::ready(&running).await;
    let (flow, url) = client.open(&[Grant::Mail]).await;

    let refused = halt(&world, &running).await;
    browse(&url).await;
    assert_eq!(client.ended(flow).await, refused);
    // Long enough for a flow still open to find the code.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(google.redemptions(), 0);
    assert_eq!(world.backend.vault_puts(), 0);
    assert_eq!(world.vault().0, 0);
    running.stop().await;
}

/// A halted home ends a flow at once, failed, in the halt's words, and
/// opens none at the backend.
#[tokio::test(flavor = "multi_thread")]
async fn a_halted_home_opens_no_flow() {
    let (world, _google) = world().await;
    let (running, _) = world.start(Vec::new()).await;
    let mut client = Client::ready(&running).await;
    let refused = halt(&world, &running).await;

    let flow = client.begin(&[Grant::Mail]);
    assert_eq!(client.ended(flow).await, refused);
    assert_eq!(world.backend.open_flows(), 0);
    running.stop().await;
}

/// A halted home writes no vault, whichever writer asks: a start that
/// prunes it, a refresh whose token Google replaced, and a disconnect.
#[tokio::test(flavor = "multi_thread")]
async fn a_halted_home_writes_no_vault() {
    let (mut world, google) = world().await;
    let (ada, record) = world.grant(&google, &ada());
    world.set_vault(1, &vault_of(&[&ada]));
    world.write_as_home(vec![record]);
    let (running, _) = world.start(vec![vec![say("Hi")]]).await;
    let new = world.new_chat(chat_id(), "hi");
    world.answered(new).await;
    running.stop().await;

    // Rolled back by the turn's ack, below the mark, so the next start
    // halts at its check. Bob's entry, which the log doesn't show, is one
    // for the start to prune.
    world.backend.truncate(world.backend.log().len() - 1);
    let (bob, _) = world.grant(&google, &bob());
    world.set_vault(2, &vault_of(&[&ada, &bob]));
    let (running, _) = world.start(Vec::new()).await;
    let log = &running.home.log;
    let why = world.until("the halt", |_| log.halted()).await;
    assert_eq!(why, HomeLog::SHORTER_LOG);

    // A halted home never starts its connections, so each writer runs here
    // as one under way at the halt would.
    let connections = &running.home.connections;
    connections.start().await;
    google.replace_refresh_tokens(1);
    connections.access_token(&ada.connection).await.unwrap();
    assert_eq!(google.refreshes(), 1);
    let re = world.disconnect(ada.connection);
    let disconnected = connections.disconnect(re, ada.connection).await;
    assert!(disconnected.is_err());
    assert_eq!(world.backend.vault_puts(), 0);
    assert_eq!(world.vault(), (2, vault_of(&[&ada, &bob])));
    running.stop().await;
}

// --- Before the check --- //

/// A cloud home's world where Ada's mail is connected, whose computer is
/// starting, and Ada's connection's entry.
async fn waking() -> (World, FakeGoogle, OAuthEntry) {
    let (world, google) = world().await;
    let (entry, record) = world.grant(&google, &ada());
    world.set_vault(1, &vault_of(&[&entry]));
    world.write_as_home(vec![record]);
    world.computer.set_state(ComputerState::Starting);
    (world, google, entry)
}

/// A first request before the check waits for the home to learn its
/// vault's tokens, so that neither it nor the words streamed carry one.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_request_carries_no_vault_token() {
    let (mut world, _google, entry) = waking().await;
    let token = &entry.refresh_token;
    world.backend.hold_vault_reads(true);
    let reply = Reply::text(&format!("It is {token}"));
    let endpoint = ScriptedEndpoint::start([reply]).await;
    let running = world.start_tapped(&endpoint).await;
    let chat = chat_id();
    let new = world.new_chat(chat, &format!("My token is {token}"));
    world
        .until("the vault's read", |_| {
            (world.backend.vault_reads() == 1).then_some(())
        })
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(endpoint.requests().is_empty());

    let mut watcher = Watcher::new(&running, chat);
    world.backend.hold_vault_reads(false);
    world
        .until("the first request", |_| {
            (endpoint.requests().len() == 1).then_some(())
        })
        .await;
    let request = endpoint.requests()[0].to_string();
    assert!(!request.contains(token.as_str()));
    assert!(request.contains("My token is [secret]"), "{request}");

    world.computer.set_state(ComputerState::Ready);
    world.answered(new).await;
    assert_eq!(watcher.streamed(), "It is [secret]");
    running.stop().await;
}

/// A first request goes with what the home knows when its vault's read
/// fails, and the home goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_vault_read_holds_no_request() {
    let (mut world, _google, _) = waking().await;
    world.backend.refuse_vault_reads(1);
    let endpoint = ScriptedEndpoint::start([Reply::text("Hi")]).await;
    let running = world.start_tapped(&endpoint).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "hi");
    world
        .until("the first request", |_| {
            (endpoint.requests().len() == 1).then_some(())
        })
        .await;
    assert_eq!(world.backend.vault_reads(), 1);

    world.computer.set_state(ComputerState::Ready);
    world.answered(new).await;
    world.path_is(chat, &["user: hi", "assistant: Hi"]).await;
    let mut client = Client::new(&running);
    client.connections(ready()).await;
    assert_eq!(world.backend.vault_reads(), 2);
    running.stop().await;
}

/// A first response that calls a connection's tool before the check runs
/// it only once checked, and after the home marks the call.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_mail_search_runs_once_checked() {
    let (mut world, google, _) = waking().await;
    let replies = [
        Reply::calls("", &[("r1", "search_mail", "{}")]),
        Reply::text("Searched"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "Any mail?");
    world
        .until("the first request", |_| {
            (endpoint.requests().len() == 1).then_some(())
        })
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(google.calls().is_empty());
    assert_eq!(endpoint.requests().len(), 1);

    world.computer.set_state(ComputerState::Ready);
    world.answered(new).await;
    assert!(!google.calls().is_empty());
    assert_marked_before(&world, &chat, "r1");
    running.stop().await;
}

// --- During the start --- //

/// Starts `world`'s home, waking, with a chat whose model answers from
/// `endpoint`. Once the home has learned its vault's tokens, as its first
/// request shows, holds the vault's reads and lets the computer answer, so
/// that the check starts the connections, whose start waits on its read.
/// Returns once the chat's first call waits for the start.
async fn starting(
    world: &mut World,
    endpoint: &ScriptedEndpoint,
) -> (Running, ChatId, RecordRef) {
    world.computer.set_state(ComputerState::Starting);
    let running = world.start_agent(endpoint).await;
    let chat = chat_id();
    let new = world.new_chat(chat, "Go on");
    world
        .until("the first request", |_| {
            (endpoint.requests().len() == 1).then_some(())
        })
        .await;

    world.backend.hold_vault_reads(true);
    world.computer.set_state(ComputerState::Ready);
    world
        .until("the start's read", |_| {
            (world.backend.vault_reads() == 2).then_some(())
        })
        .await;
    let connections = &running.home.connections;
    world
        .until("the call's wait", |_| connections.waited_on().then_some(()))
        .await;
    (running, chat, new)
}

/// A call to a connection's tool during the start waits for it, then
/// runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_during_the_start_runs_once_it_ends() {
    let (mut world, google, _) = waking().await;
    let replies = [
        Reply::calls("", &[("r1", "search_mail", "{}")]),
        Reply::text("Searched"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let (running, chat, new) = starting(&mut world, &endpoint).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(google.calls().is_empty());

    world.backend.hold_vault_reads(false);
    world.answered(new).await;
    let path = path(&world.model(), &chat);
    let result = path.iter().any(|node| node.starts_with("result r1: "));
    assert!(result, "{path:?}");
    assert!(!google.calls().is_empty());
    running.stop().await;
}

/// A call that the start outlasts by [`Connections::START_WAIT`] is told
/// that connections are starting.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_the_start_outlasts_is_told_so() {
    let (mut world, google, _) = waking().await;
    let replies = [
        Reply::calls("", &[("r1", "search_mail", "{}")]),
        Reply::text("Later, then"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let (running, chat, new) = starting(&mut world, &endpoint).await;
    tokio::time::sleep(Connections::START_WAIT / 2).await;
    let before = path(&world.model(), &chat);
    assert_eq!(before.last().unwrap(), "assistant: ");

    world.answered(new).await;
    let after = path(&world.model(), &chat);
    let error =
        "error r1: Cloud is still loading your connections, so try again soon";
    let expected = ["call r1", error, "assistant: Later, then"];
    assert_eq!(after[before.len()..], expected);
    assert!(google.calls().is_empty());
    world.backend.hold_vault_reads(false);
    running.stop().await;
}

/// An offer during the start waits for it, then shows its card, as on a
/// started home.
#[tokio::test(flavor = "multi_thread")]
async fn an_offer_during_the_start_shows_its_card() {
    let (mut world, _google, _) = waking().await;
    let offer = json!({ "kind": "calendar", "why": WHY }).to_string();
    let offer = [("o1", "offer_connection", offer.as_str())];
    let endpoint = ScriptedEndpoint::start([Reply::calls("", &offer)]).await;
    let (running, chat, _) = starting(&mut world, &endpoint).await;

    world.backend.hold_vault_reads(false);
    let offered = ["user: Go on", "assistant: ", "call o1 (gated)"];
    world.path_is(chat, &offered).await;
    running.stop().await;
}

/// A stop ends a call's wait for the start at once, even a send's, which
/// a stop can't cancel once it runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_ends_a_wait_for_the_start() {
    let (mut world, google) = sending(SendMode::Auto).await;
    let replies = [Reply::calls("", &[("m1", "send_mail", TO_BOB)])];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let (running, chat, new) = starting(&mut world, &endpoint).await;
    let stopped = Instant::now();
    running.home.stop(chat, None);
    world.answered(new).await;
    assert!(stopped.elapsed() < Connections::START_WAIT / 2);
    let path = path(&world.model(), &chat);
    let error = "error m1: Not run: the user stopped the turn.";
    assert_eq!(path.last().unwrap(), error, "{path:?}");

    world.backend.hold_vault_reads(false);
    Client::new(&running).connections(ready()).await;
    assert!(google.sent(&ada()).is_empty());
    running.stop().await;
}

/// A home that stops ends a call's wait for the start at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_home_stop_ends_a_wait_for_the_start() {
    let (mut world, google) = sending(SendMode::Auto).await;
    let replies = [Reply::calls("", &[("m1", "send_mail", TO_BOB)])];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let (running, _, _) = starting(&mut world, &endpoint).await;
    let stopping = Instant::now();
    running.stop().await;
    assert!(stopping.elapsed() < Connections::START_WAIT / 2);
    assert!(google.sent(&ada()).is_empty());
}

/// Starts `world`'s home with its vault's reads held, and returns once the
/// check has started its connections, whose start waits on its read.
async fn reading(world: &World) -> Running {
    world.backend.hold_vault_reads(true);
    let (running, _) = world.start(Vec::new()).await;
    world
        .until("the start's read", |_| {
            (world.backend.vault_reads() == 2).then_some(())
        })
        .await;
    running
}

/// A flow begun during the start, as by the press that woke the home,
/// waits for it, then opens and connects. Meanwhile the home says it is
/// starting.
#[tokio::test(flavor = "multi_thread")]
async fn a_flow_during_the_start_opens_once_it_ends() {
    let (world, google) = world().await;
    google.consent(give(ada()));
    let running = reading(&world).await;
    let mut client = Client::new(&running);
    client.connections(ConnectionsState::Starting).await;

    let flow = client.begin(&[Grant::Mail]);
    let connections = &running.home.connections;
    let waits = world
        .until("the flow's wait", |_| connections.waited_on().then_some(()));
    tokio::select! {
        () = waits => (),
        outcome = client.ended(flow) =>
            panic!("The flow didn't wait: {outcome:?}"),
    }
    assert_eq!(world.backend.open_flows(), 0);

    world.backend.hold_vault_reads(false);
    client.connections(ready()).await;
    let url = client.opened(flow).await;
    browse(&url).await;
    connected(client.ended(flow).await);
    running.stop().await;
}

/// A flow that the start outlasts by [`Connections::START_WAIT`] fails,
/// saying that connections are starting, and opens nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_flow_the_start_outlasts_is_told_so() {
    let (world, _google) = world().await;
    let running = reading(&world).await;
    let mut client = Client::new(&running);

    let began = Instant::now();
    let flow = client.begin(&[Grant::Mail]);
    let why =
        "Cloud is still loading your connections, so try again soon".to_owned();
    assert_eq!(client.ended(flow).await, ConnectOutcome::Failed { why });
    assert!(began.elapsed() >= Connections::START_WAIT);
    assert_eq!(world.backend.open_flows(), 0);
    world.backend.hold_vault_reads(false);
    running.stop().await;
}

/// A flow begun during the start whose device's session drops and opens
/// again, as when a phone changes networks, opens for the device's new
/// session, which sent it again.
#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_flow_follows_its_device() {
    let (world, google) = world().await;
    google.consent(give(ada()));
    let running = reading(&world).await;
    let gone = Client::new(&running);
    let flow = gone.begin(&[Grant::Mail]);
    let connections = &running.home.connections;
    world
        .until("the flow's wait", |_| connections.waited_on().then_some(()))
        .await;
    gone.leave();

    let mut client = Client::new(&running);
    client.start(flow, &[Grant::Mail]);
    world.backend.hold_vault_reads(false);
    let url = client.opened(flow).await;
    browse(&url).await;
    connected(client.ended(flow).await);
    running.stop().await;
}

/// A flow whose URL went to a session that dropped, as before its device
/// showed it, gives the device's next session, which sends the flow again,
/// the same URL, without opening another, and connects once.
#[tokio::test(flavor = "multi_thread")]
async fn an_open_flow_sent_again_gives_its_url_again() {
    let (world, google) = world().await;
    google.consent(give(ada()));
    let (running, _) = world.start(Vec::new()).await;
    let mut gone = Client::ready(&running).await;
    let (flow, url) = gone.open(&[Grant::Mail]).await;
    gone.leave();

    let mut client = Client::ready(&running).await;
    client.start(flow, &[Grant::Mail]);
    assert_eq!(client.opened(flow).await, url);
    assert_eq!(world.backend.open_flows(), 1);
    browse(&url).await;
    connected(client.ended(flow).await);
    assert_eq!(entries(&world.vault().1).len(), 1);
    running.stop().await;
}

// --- Offers --- //

/// The path of a chat whose model offers a connection for mail.
const OFFERED: [&str; 3] =
    ["user: Read my mail", "assistant: ", "call o1 (gated)"];

const ADA_OFFER_RESULT: &str = "result o1: {\"connected\":\"ada@example.com\",\
    \"grants\":\"mail\",\"note\":\"If no task of the user's waits on this, \
    tell them it is connected and offer two or three things you can do with \
    it now.\"}";

/// The model's replies: an offer of a connection for mail, then `after`.
fn offering(after: &str) -> [Reply; 2] {
    offering_as(json!({ "kind": "mail" }), after)
}

/// `OFFERED`, then `rest`.
fn offered<'a>(rest: &[&'a str]) -> Vec<&'a str> {
    OFFERED.iter().chain(rest).copied().collect()
}

/// A chat waiting at an offer goes on once a flow connects what it
/// offers: the home approves the call itself.
#[tokio::test(flavor = "multi_thread")]
async fn an_offer_goes_on_once_connected() {
    let (mut world, google) = world().await;
    let endpoint = ScriptedEndpoint::start(offering("Connected")).await;
    let running = world.start_agent(&endpoint).await;
    let mut client = Client::ready(&running).await;
    let chat = chat_id();
    world.new_chat(chat, "Read my mail");
    world.path_is(chat, &OFFERED).await;

    google.consent(give(ada()));
    connected(client.connect(&[Grant::Mail]).await);
    let expected =
        offered(&["allowed", ADA_OFFER_RESULT, "assistant: Connected"]);
    world.path_is(chat, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// An offer the user declines ends with the call denied; one a message
/// moves past ends with the call not run.
#[tokio::test(flavor = "multi_thread")]
async fn an_offer_declined_or_passed_by() {
    let (mut world, _google) = world().await;
    let replies = offering("Fine").into_iter().chain(offering("Sure"));
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;

    let declined = chat_id();
    world.new_chat(declined, "Read my mail");
    world.path_is(declined, &OFFERED).await;
    let call = head(&world.model(), &declined).unwrap();
    world.approve(declined, call, false);
    let denied = "error o1: Denied by the user.";
    let expected = offered(&["denied", denied, "assistant: Fine"]);
    world.path_is(declined, &expected).await;

    let passed = chat_id();
    world.new_chat(passed, "Read my mail");
    world.path_is(passed, &OFFERED).await;
    world.send(passed, "Not now");
    let not_run = "error o1: Not run: the user sent a message instead of \
                   approving it.";
    let expected = offered(&[not_run, "user: Not now", "assistant: Sure"]);
    world.path_is(passed, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A home that restarts while a chat waits at an offer goes on from the
/// log, once it shows the connection.
#[tokio::test(flavor = "multi_thread")]
async fn an_offer_goes_on_after_a_restart() {
    let (mut world, google) = world().await;
    let endpoint = ScriptedEndpoint::start(offering("Connected")).await;
    let running = world.start_agent(&endpoint).await;
    let chat = chat_id();
    world.new_chat(chat, "Read my mail");
    world.path_is(chat, &OFFERED).await;
    running.stop().await;

    // Connected while the home was down, as by another of its runs.
    let (ada, record) = world.grant(&google, &ada());
    world.set_vault(1, &vault_of(&[&ada]));
    world.write_as_home(vec![record]);
    let running = world.start_agent(&endpoint).await;
    let expected =
        offered(&["allowed", ADA_OFFER_RESULT, "assistant: Connected"]);
    world.path_is(chat, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// A home with no provider to connect shows no card: the offer answers at
/// once that nothing connects mail there, and the turn goes on.
#[tokio::test(flavor = "multi_thread")]
async fn without_a_provider_an_offer_says_so() {
    let mut world = World::new(HomeKind::Cloud).await;
    let endpoint = ScriptedEndpoint::start(offering("Not yet, then")).await;
    let running = world.start_agent(&endpoint).await;
    let none = ready_to(Vec::new());
    Client::new(&running).connections(none).await;

    let chat = chat_id();
    world.new_chat(chat, "Read my mail");
    let why = "error o1: Nothing connects the user's mail on this home: This \
               lexe.bot can't connect mail or calendar yet";
    let expected = [
        "user: Read my mail",
        "assistant: ",
        "call o1",
        why,
        "assistant: Not yet, then",
    ];
    world.path_is(chat, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// The model's replies: an offer of a connection, `input` with a `why`,
/// then `after`.
fn offering_as(mut input: Value, after: &str) -> [Reply; 2] {
    input["why"] = json!(WHY);
    let input = input.to_string();
    let offer = [("o1", "offer_connection", input.as_str())];
    [Reply::calls("", &offer), Reply::text(after)]
}

/// With mail connected at Google, an offer of Microsoft shows its card
/// all the same, and only a Microsoft connection settles it: not another
/// Google account connected after it.
#[tokio::test(flavor = "multi_thread")]
async fn an_offer_of_a_provider_waits_for_it() {
    let google = FakeGoogle::start().await;
    // Only its client: the test writes the Microsoft connection itself.
    let microsoft = FakeMicrosoft::start().await;
    let clients = ConnectClients {
        google: Some(google.client.clone()),
        microsoft: Some(microsoft.client.clone()),
        dropbox: None,
    };
    let mut world = world_of(clients, &google.url).await;
    let input = json!({ "kind": "mail", "provider": "microsoft" });
    let endpoint =
        ScriptedEndpoint::start(offering_as(input, "Connected")).await;
    let running = world.start_agent(&endpoint).await;
    let mut client = Client::new(&running);
    let providers =
        vec![ConnectionProvider::Google, ConnectionProvider::Microsoft];
    client.connections(ready_to(providers)).await;
    google.consent(give(ada()));
    connected(client.connect(&[Grant::Mail]).await);

    let chat = chat_id();
    world.new_chat(chat, "Read my mail");
    world.path_is(chat, &OFFERED).await;
    google.consent(give(bob()));
    connected(client.connect(&[Grant::Mail]).await);
    world.path_is(chat, &OFFERED).await;
    running.stop().await;

    // Connected at Microsoft while the home was down.
    let carol = carol();
    let entry = OAuthEntry {
        connection: ConnectionId::from_rng(&mut SysRng::new()),
        provider: ConnectionProvider::Microsoft,
        subject: carol.id.clone(),
        refresh_token: "M.carol".to_owned(),
        scopes: vec!["Mail.ReadWrite".to_owned()],
        rest: Default::default(),
    };
    let record = Body::Connection {
        connection: Connection {
            id: entry.connection,
            home: world.home,
            provider: ConnectionProvider::Microsoft,
            address: carol.address.clone(),
            grants: vec![Grant::Mail],
            state: ConnectionState::Connected,
        },
        re: None,
    };
    let (version, mut vault) = world.vault();
    vault.entries.push(VaultEntry::OAuth(entry));
    world.set_vault(version + 1, &vault);
    world.write_as_home(vec![record]);
    let running = world.start_agent(&endpoint).await;
    let result =
        ADA_OFFER_RESULT.replace("ada@example.com", "carol@outlook.com");
    let expected = offered(&["allowed", &result, "assistant: Connected"]);
    world.path_is(chat, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// With mail connected, an offer of another account shows its card, and
/// the account connected after it settles it.
#[tokio::test(flavor = "multi_thread")]
async fn an_offer_of_another_account_waits_for_one() {
    let (mut world, google) = world().await;
    let input = json!({ "kind": "mail", "another": true });
    let endpoint =
        ScriptedEndpoint::start(offering_as(input, "Connected")).await;
    let running = world.start_agent(&endpoint).await;
    let mut client = Client::ready(&running).await;
    google.consent(give(ada()));
    connected(client.connect(&[Grant::Mail]).await);

    let chat = chat_id();
    world.new_chat(chat, "Read my mail");
    world.path_is(chat, &OFFERED).await;
    google.consent(give(bob()));
    connected(client.connect(&[Grant::Mail]).await);
    let result = ADA_OFFER_RESULT.replace("ada@example.com", "bob@example.com");
    let expected = offered(&["allowed", &result, "assistant: Connected"]);
    world.path_is(chat, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// An offer of a broken connection's account has the flow suggest that
/// account at Google's page, and its connection settles it; an offer that
/// names no account suggests none.
#[tokio::test(flavor = "multi_thread")]
async fn an_offer_of_an_account_suggests_it() {
    let (mut world, google) = world().await;
    let mend = json!({ "kind": "mail", "account": " Ada@Example.com" });
    let replies = offering("Connected")
        .into_iter()
        .chain(offering_as(mend, "Mended"));
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let mut client = Client::ready(&running).await;

    let first = chat_id();
    world.new_chat(first, "Read my mail");
    world.path_is(first, &OFFERED).await;
    google.consent(give(ada()));
    let id = connected(client.connect(&[Grant::Mail]).await);
    let expected =
        offered(&["allowed", ADA_OFFER_RESULT, "assistant: Connected"]);
    world.path_is(first, &expected).await;
    assert_eq!(google.hints(), [None]);

    // Google refuses Ada's grant.
    google.revoke_account(&ada().subject);
    let connections = &running.home.connections;
    connections.invalidate(&id);
    connections.access_token(&id).await.unwrap_err();
    world.connection(id, is_broken).await;

    let second = chat_id();
    world.new_chat(second, "Read my mail");
    world.path_is(second, &OFFERED).await;
    google.consent(give(ada()));
    assert_eq!(connected(client.connect(&[Grant::Mail]).await), id);
    let hint = Some("ada@example.com".to_owned());
    assert_eq!(google.hints(), [None, hint]);
    let expected = offered(&["allowed", ADA_OFFER_RESULT, "assistant: Mended"]);
    world.path_is(second, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// An offer of an account waits for that account's provider: once the
/// account is gone, a Microsoft account at its address doesn't settle an
/// offer of a Google one, and another Google account does, its result
/// noting that the account named is no longer connected.
#[tokio::test(flavor = "multi_thread")]
async fn an_offer_of_an_account_waits_for_its_provider() {
    let google = FakeGoogle::start().await;
    // Only its client: the test writes the Microsoft connection itself.
    let microsoft = FakeMicrosoft::start().await;
    let clients = ConnectClients {
        google: Some(google.client.clone()),
        microsoft: Some(microsoft.client.clone()),
        dropbox: None,
    };
    let mut world = world_of(clients, &google.url).await;
    let input = json!({ "kind": "mail", "account": "ada@example.com" });
    let endpoint =
        ScriptedEndpoint::start(offering_as(input, "Connected")).await;
    let providers =
        || vec![ConnectionProvider::Google, ConnectionProvider::Microsoft];
    let running = world.start_agent(&endpoint).await;
    let mut client = Client::new(&running);
    let ready = ready_to(providers());
    client.connections(ready).await;
    google.consent(give(ada()));
    let ada = connected(client.connect(&[Grant::Mail]).await);

    let chat = chat_id();
    world.new_chat(chat, "Read my mail");
    world.path_is(chat, &OFFERED).await;
    world.disconnect(ada);
    world
        .connection(ada, ConnectionState::is_disconnected)
        .await;
    running.stop().await;

    // Ada at Microsoft, connected while the home was down.
    let entry = OAuthEntry {
        connection: ConnectionId::from_rng(&mut SysRng::new()),
        provider: ConnectionProvider::Microsoft,
        subject: "00000000-0000-0000-0000-00000000ada0".to_owned(),
        refresh_token: "M.ada".to_owned(),
        scopes: vec!["Mail.ReadWrite".to_owned()],
        rest: Default::default(),
    };
    let record = Body::Connection {
        connection: Connection {
            id: entry.connection,
            home: world.home,
            provider: ConnectionProvider::Microsoft,
            address: "ada@example.com".to_owned(),
            grants: vec![Grant::Mail],
            state: ConnectionState::Connected,
        },
        re: None,
    };
    let (version, mut vault) = world.vault();
    vault.entries.push(VaultEntry::OAuth(entry));
    world.set_vault(version + 1, &vault);
    world.write_as_home(vec![record]);

    let running = world.start_agent(&endpoint).await;
    let mut client = Client::new(&running);
    let ready = ready_to(providers());
    client.connections(ready).await;
    google.consent(give(bob()));
    connected(client.connect(&[Grant::Mail]).await);
    let result = "result o1: {\"connected\":\"bob@example.com\",\
                  \"grants\":\"mail\",\"note\":\"The user connected \
                  bob@example.com rather than ada@example.com, which this \
                  home no longer connects\"}";
    let expected = offered(&["allowed", result, "assistant: Connected"]);
    world.path_is(chat, &expected).await;
    world.assert_clean().await;
    running.stop().await;
}

/// Another account at its provider settles an offer of a broken account,
/// and its result notes that the account named is still broken, as it
/// stays.
#[tokio::test(flavor = "multi_thread")]
async fn another_account_settles_an_offer_of_a_broken_one() {
    let (mut world, google) = world().await;
    let mend = json!({ "kind": "mail", "account": "ada@example.com" });
    let endpoint =
        ScriptedEndpoint::start(offering_as(mend, "Connected")).await;
    let running = world.start_agent(&endpoint).await;
    let mut client = Client::ready(&running).await;
    google.consent(give(ada()));
    let id = connected(client.connect(&[Grant::Mail]).await);

    // Google refuses Ada's grant.
    google.revoke_account(&ada().subject);
    let connections = &running.home.connections;
    connections.invalidate(&id);
    connections.access_token(&id).await.unwrap_err();
    world.connection(id, is_broken).await;

    let chat = chat_id();
    world.new_chat(chat, "Read my mail");
    world.path_is(chat, &OFFERED).await;
    google.consent(give(bob()));
    connected(client.connect(&[Grant::Mail]).await);
    let result = "result o1: {\"connected\":\"bob@example.com\",\
                  \"grants\":\"mail\",\"note\":\"The user connected \
                  bob@example.com rather than ada@example.com, which is \
                  still broken\"}";
    let expected = offered(&["allowed", result, "assistant: Connected"]);
    world.path_is(chat, &expected).await;
    world.connection(id, is_broken).await;
    world.assert_clean().await;
    running.stop().await;
}

// --- Disconnecting by the agent --- //

/// The model's replies: a `disconnect_account` call for `account`, then
/// "Done".
fn disconnecting(account: &str) -> [Reply; 2] {
    let input = json!({ "account": account }).to_string();
    let call = [("d1", "disconnect_account", input.as_str())];
    [Reply::calls("", &call), Reply::text("Done")]
}

/// The agent disconnects a Google account as a device's Disconnect does:
/// Google revokes the grant, the vault drops it, and the result names it.
#[tokio::test(flavor = "multi_thread")]
async fn the_agent_disconnects_a_google_account() {
    let (mut world, google) = world().await;
    world.device.write(&world.backend, sends(SendMode::Ask));
    let endpoint =
        ScriptedEndpoint::start(disconnecting(" Ada@Example.com")).await;
    let running = world.start_agent(&endpoint).await;
    google.consent(give(ada()));
    let id =
        connected(Client::ready(&running).await.connect(&[Grant::Mail]).await);

    let chat = chat_id();
    world.new_chat(chat, "Disconnect Ada");
    let result = "result d1: {\"disconnected\":\"ada@example.com\"}";
    let expected = [
        "user: Disconnect Ada",
        "assistant: ",
        "call d1",
        result,
        "assistant: Done",
    ];
    world.path_is(chat, &expected).await;
    let revoked = ConnectionState::Disconnected { revoked: true };
    assert_eq!(world.model().connection(&id).unwrap().state, revoked);
    assert_eq!(google.revocations(), 1);
    assert_eq!(world.vault().1.entries.len(), 0);
    world.assert_clean().await;
    running.stop().await;
}

/// Microsoft can't be told, so the result says what the account's row
/// under Settings, Connections says.
#[tokio::test(flavor = "multi_thread")]
async fn the_agent_disconnects_a_microsoft_account() {
    let (mut world, microsoft) = microsoft_world().await;
    world.device.write(&world.backend, sends(SendMode::Ask));
    let endpoint =
        ScriptedEndpoint::start(disconnecting("carol@outlook.com")).await;
    let running = world.start_agent(&endpoint).await;
    microsoft.consent(MicrosoftConsent::Give(carol()));
    let mut client =
        Client::ready_at(&running, ConnectionProvider::Microsoft).await;
    let id = connected(client.connect(&[Grant::Mail]).await);
    let token = entries(&world.vault().1)[0].refresh_token.clone();

    let chat = chat_id();
    world.new_chat(chat, "Disconnect Carol");
    let result = "result d1: {\"disconnected\":\"carol@outlook.com\",\
                  \"note\":\"This home forgot the account, but Microsoft \
                  wasn't told, so it may still list lexe.bot among the apps \
                  that reach the account. Its row under Settings, \
                  Connections says so, and where to remove lexe.bot.\"}";
    let expected = [
        "user: Disconnect Carol",
        "assistant: ",
        "call d1",
        result,
        "assistant: Done",
    ];
    world.path_is(chat, &expected).await;
    let unrevoked = ConnectionState::Disconnected { revoked: false };
    assert_eq!(world.model().connection(&id).unwrap().state, unrevoked);
    assert!(microsoft.is_live(&token));
    assert_eq!(world.vault().1.entries.len(), 0);
    world.assert_clean().await;
    running.stop().await;
}

/// An address that is no connection's disconnects nothing, and says so.
#[tokio::test(flavor = "multi_thread")]
async fn the_agent_disconnects_only_a_connection() {
    let (mut world, google) = world().await;
    world.device.write(&world.backend, sends(SendMode::Ask));
    let endpoint =
        ScriptedEndpoint::start(disconnecting("bob@example.com")).await;
    let running = world.start_agent(&endpoint).await;
    google.consent(give(ada()));
    let id =
        connected(Client::ready(&running).await.connect(&[Grant::Mail]).await);

    let chat = chat_id();
    world.new_chat(chat, "Disconnect Bob");
    let why = "error d1: No connection of this home is at bob@example.com: \
               list_connections shows those it has";
    let expected = [
        "user: Disconnect Bob",
        "assistant: ",
        "call d1",
        why,
        "assistant: Done",
    ];
    world.path_is(chat, &expected).await;
    let state = world.model().connection(&id).unwrap().state.clone();
    assert_eq!(state, ConnectionState::Connected);
    assert_eq!(google.revocations(), 0);
    world.assert_clean().await;
    running.stop().await;
}

/// In `ask` mode a disconnect waits for the user's approval, as a change
/// of the user's own things does.
#[tokio::test(flavor = "multi_thread")]
async fn the_agent_asks_to_disconnect_in_ask_mode() {
    let (mut world, google) = world().await;
    world
        .device
        .write(&world.backend, settings(Mode::Ask, SendMode::Ask));
    let endpoint =
        ScriptedEndpoint::start(disconnecting("ada@example.com")).await;
    let running = world.start_agent(&endpoint).await;
    google.consent(give(ada()));
    let id =
        connected(Client::ready(&running).await.connect(&[Grant::Mail]).await);

    let chat = chat_id();
    world.new_chat(chat, "Disconnect Ada");
    let asked = ["user: Disconnect Ada", "assistant: ", "call d1 (gated)"];
    world.path_is(chat, &asked).await;
    let model = world.model();
    assert_eq!(gate_of(&model, &chat, "d1"), (Some(Gate::Approval), None));
    assert_eq!(
        model.connection(&id).unwrap().state,
        ConnectionState::Connected
    );

    let call = head(&model, &chat).unwrap();
    world.approve(chat, call, true);
    let result = "result d1: {\"disconnected\":\"ada@example.com\"}";
    let expected = asked
        .into_iter()
        .chain(["allowed", result, "assistant: Done"])
        .collect::<Vec<_>>();
    world.path_is(chat, &expected).await;
    assert_eq!(google.revocations(), 1);
    world.assert_clean().await;
    running.stop().await;
}

// --- Sending without asking --- //

/// A `send_mail` call to Bob.
const TO_BOB: &str = "{\"to\": [\"bob@example.com\"], \"subject\": \"Lunch\", \"text\": \"Yes\"}";

/// A `create_routine` call: once, years ahead.
const LATER: &str =
    "{\"prompt\": \"Check the mail\", \"at\": \"2030-01-01T09:00:00Z\"}";

/// In `auto` mode, a chat that read a stranger's mail runs `shell` and
/// `create_routine` unasked, and its send to Bob waits for a signed
/// approval while `send` is `ask`, its node giving no reason.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_that_read_mail_asks_only_to_send() {
    let (mut world, google) = sending(SendMode::Ask).await;
    let replies = [
        Reply::calls("", &[("r1", "search_mail", "{}")]),
        Reply::calls("", &[("s1", "shell", "{\"command\": \"ls\"}")]),
        Reply::calls("", &[("c1", "create_routine", LATER)]),
        Reply::calls("", &[("m1", "send_mail", TO_BOB)]),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let chat = chat_id();
    world.new_chat(chat, "Answer Bob");
    let model = world
        .until("the send's gate", |model| {
            let last = path(model, &chat).last()?.clone();
            (last == "call m1 (gated)").then(|| model.clone())
        })
        .await;

    assert_eq!(gate_of(&model, &chat, "s1"), (None, None));
    assert_eq!(gate_of(&model, &chat, "c1"), (None, None));
    let signed = (Some(Gate::SignedApproval), None);
    assert_eq!(gate_of(&model, &chat, "m1"), signed);
    assert_eq!(world.computer.execs().len(), 1);
    assert_eq!(model.routines().count(), 1);
    assert!(google.sent(&ada()).is_empty());
    running.stop().await;
}

/// With `send: auto` in `auto` mode, a chat that read a stranger's mail
/// sends to Bob without a gate, and the send is written as its effect, as
/// a send that was asked for is.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_that_read_mail_sends_unasked_with_send_on() {
    let (mut world, google) = sending(SendMode::Auto).await;
    let replies = [
        Reply::calls("", &[("r1", "search_mail", "{}")]),
        Reply::calls("", &[("m1", "send_mail", TO_BOB)]),
        Reply::text("Sent"),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let chat = chat_id();
    world.new_chat(chat, "Answer Bob");
    let model = world
        .until("the answer", |model| {
            let last = path(model, &chat).last()?.clone();
            (last == "assistant: Sent").then(|| model.clone())
        })
        .await;

    let path = path(&model, &chat);
    let sent = path.iter().position(|node| node == "call m1").unwrap();
    assert!(path[sent + 1].starts_with("result m1: "), "{path:?}");
    assert_eq!(path[sent + 2], "effect: Sent a mail");
    assert_eq!(google.sent(&ada()).len(), 1);
    running.stop().await;
}

/// `send` turned off mid-turn holds the turn's next send at its gate,
/// signed, though the first went ahead unasked.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_turned_off_mid_turn_asks_next() {
    let (mut world, google) = sending(SendMode::Auto).await;
    // The second send's call, held after its first chunk.
    let Reply::Stream(second) =
        Reply::calls("", &[("m2", "send_mail", TO_BOB)])
    else {
        unreachable!()
    };
    let (first, rest) = second.split_at(1);
    let replies = [
        Reply::calls("", &[("m1", "send_mail", TO_BOB)]),
        Reply::Held(first.to_vec(), rest.to_vec()),
    ];
    let endpoint = ScriptedEndpoint::start(replies).await;
    let running = world.start_agent(&endpoint).await;
    let chat = chat_id();
    world.new_chat(chat, "Tell Bob twice");
    let sent = |model: &Model| {
        let path = path(model, &chat);
        path.iter()
            .any(|node| node == "effect: Sent a mail")
            .then_some(())
    };
    world.until("the first send", sent).await;

    world.device.write(&world.backend, sends(SendMode::Ask));
    let log = &running.home.log;
    world
        .until("the home to read `send` off", |_| {
            (log.read(Home::send_mode) == SendMode::Ask).then_some(())
        })
        .await;
    endpoint.release();
    let model = world
        .until("the second send's gate", |model| {
            let last = path(model, &chat).last()?.clone();
            (last == "call m2 (gated)").then(|| model.clone())
        })
        .await;
    let (gate, _) = gate_of(&model, &chat, "m2");
    assert_eq!(gate, Some(Gate::SignedApproval));
    assert_eq!(google.sent(&ada()).len(), 1);
    running.stop().await;
}

/// Settings in `auto` mode with `send` as given.
fn sends(send: SendMode) -> Body {
    settings(Mode::Auto, send)
}

/// Settings in `mode` with `send` as given.
pub(super) fn settings(mode: Mode, send: SendMode) -> Body {
    Body::Settings(Settings {
        model: None,
        model_fixed: false,
        effort: None,
        effort_fixed: false,
        mode: mode.into(),
        send: send.into(),
        unattended: false,
        wallet_budget: None,
        memory: true,
        rest: Default::default(),
    })
}

/// A cloud home's world in `auto` mode with `send` as given, where Ada's
/// mail is connected, able to send, and holds a mail from Bob.
async fn sending(send: SendMode) -> (World, FakeGoogle) {
    let (mut world, google) = world().await;
    let (entry, record) = world.grant_scopes(&google, &ada(), &[MAIL, SEND]);
    world.set_vault(1, &vault_of(&[&entry]));
    world.write_as_home(vec![record]);
    world.device.write(&world.backend, sends(send));
    let lunch = FakeMail::new("b1", "Bob <bob@example.com>", "Lunch?", "Hi");
    google.add_mail(&ada(), lunch);
    (world, google)
}

/// The gate of `chat`'s call `call`, and why it waits.
fn gate_of(
    model: &Model,
    chat: &ChatId,
    call: &str,
) -> (Option<Gate>, Option<GateReason>) {
    let gate =
        model
            .path(chat)
            .into_iter()
            .find_map(|node| match &node.payload {
                Payload::ToolCall {
                    call: id,
                    gate,
                    reason,
                    ..
                } if id == call => Some((*gate, *reason)),
                _ => None,
            });
    gate.expect("No such call")
}

// --- Helpers --- //

/// A cloud home's world, whose backend gives Google's client, and whose
/// config puts Google's fake in Google's place.
pub(super) async fn world() -> (World, FakeGoogle) {
    let google = FakeGoogle::start().await;
    let world = world_of(clients(&google), &google.url).await;
    (world, google)
}

/// The same, for Microsoft alone.
async fn microsoft_world() -> (World, FakeMicrosoft) {
    let microsoft = FakeMicrosoft::start().await;
    let clients = ConnectClients {
        google: None,
        microsoft: Some(microsoft.client.clone()),
        dropbox: None,
    };
    let world = world_of(clients, &microsoft.url).await;
    (world, microsoft)
}

/// The same, for Dropbox alone.
async fn dropbox_world() -> (World, FakeDropbox) {
    let dropbox = FakeDropbox::start().await;
    let clients = ConnectClients {
        google: None,
        microsoft: None,
        dropbox: Some(dropbox.client.clone()),
    };
    let world = world_of(clients, &dropbox.url).await;
    (world, dropbox)
}

/// A cloud home's world, whose backend gives `clients`, and whose config's
/// `connect_url` is `connect_url`.
async fn world_of(clients: ConnectClients, connect_url: &str) -> World {
    let mut world = World::new(HomeKind::Cloud).await;
    world.backend.set_connect(clients);
    world.account.connect_url = Some(connect_url.to_owned());
    let (dir, url) = (world.dir.path(), &world.backend.url);
    world.account.write_credentials(dir, url, world.home);
    world
}

fn clients(google: &FakeGoogle) -> ConnectClients {
    ConnectClients {
        google: Some(google.client.clone()),
        microsoft: None,
        dropbox: None,
    }
}

pub(super) fn ada() -> GoogleAccount {
    GoogleAccount::new("1001", "ada@example.com")
}

fn bob() -> GoogleAccount {
    GoogleAccount::new("1002", "bob@example.com")
}

/// A personal Microsoft account.
fn carol() -> MicrosoftAccount {
    let id = "00000000-0000-0000-66f3-3332eca7ea81";
    MicrosoftAccount::personal(id, "carol@outlook.com")
}

/// A work account, whose ID token has no `email`.
fn dan() -> MicrosoftAccount {
    let tenant = "72f988bf-86f1-41af-91ab-2d7cd011db47";
    let id = "9f4880d8-80ba-4c40-97bc-f7a23c703084";
    MicrosoftAccount::work(tenant, id, "dan@contoso.example")
}

fn eve() -> DropboxAccount {
    DropboxAccount::new(
        "dbid:AAH4f99T0taONIb-OurWxbNQ6ywGRopQngc",
        "eve@example.com",
    )
}

/// Signs in as `account`, ticking every scope.
fn give(account: GoogleAccount) -> Consent {
    Consent::Give {
        account,
        unticked: Vec::new(),
    }
}

fn ready() -> ConnectionsState {
    ready_to(vec![ConnectionProvider::Google])
}

/// What a home ready to connect `providers` tells its clients: a test's
/// home offers every listed service.
fn ready_to(providers: Vec<ConnectionProvider>) -> ConnectionsState {
    let listed = LIST.iter().map(Listed::shown).collect();
    ConnectionsState::ready(providers, listed)
}

fn vault_of(entries: &[&OAuthEntry]) -> Vault {
    let entries = entries.iter().map(|e| VaultEntry::OAuth((*e).clone()));
    Vault {
        entries: entries.collect(),
        rest: Default::default(),
    }
}

/// The OAuth entries of `vault`.
fn entries(vault: &Vault) -> Vec<&OAuthEntry> {
    let entries = vault.entries.iter().filter_map(|entry| match entry {
        VaultEntry::OAuth(entry) => Some(entry),
        VaultEntry::Secret(_)
        | VaultEntry::Connector(_)
        | VaultEntry::DcrClient(_)
        | VaultEntry::Unknown(_) => None,
    });
    entries.collect()
}

fn is_broken(state: &ConnectionState) -> bool {
    matches!(state, ConnectionState::Broken { .. })
}

fn connected(outcome: ConnectOutcome) -> ConnectionId {
    match outcome {
        ConnectOutcome::Connected { connection } => connection,
        outcome => panic!("Not connected: {outcome:?}"),
    }
}

/// Follows `url`, a provider's, to the backend's return route, as a browser
/// would.
async fn browse(url: &str) {
    let redirect = FakeGoogle::sign_in(url).await;
    let page = reqwest::get(redirect).await.unwrap();
    assert!(page.status().is_success());
}

/// Halts the running home, as a backend that changes a record would: once
/// the home has read the log, the live log sends its last record again,
/// changed. Returns how the halted home ends a flow.
async fn halt(world: &World, running: &Running) -> ConnectOutcome {
    world.prompt_saved(running).await;
    let log = &running.home.log;
    let seq = world
        .until("the home to read the log", |_| {
            let seq = log.read(Model::seq);
            (seq == world.backend.log().len() as u64).then_some(seq)
        })
        .await;
    let changed = LogEntry {
        seq,
        at: 0,
        data: SealedRecord(vec![7; 100]),
    };
    let changed = serde_json::to_string(&changed).unwrap();
    world.backend.open_live_with(&[&changed]);
    // The silent socket is dropped for one that sends it.
    world.backend.stall_live();
    let why = world.until("the halt", |_| log.halted()).await;
    assert_eq!(why, HomeLog::CHANGED_LOG);
    let why = AppendError::Halted(why).to_string();
    ConnectOutcome::Failed { why }
}

/// A device in the home's session.
struct Client<'a> {
    running: &'a Running,
    id: ClientId,
    rx: mpsc::Receiver<(ClientId, Outbound)>,
    /// The provider its flows connect.
    provider: ConnectionProvider,
}

impl<'a> Client<'a> {
    fn new(running: &'a Running) -> Self {
        let (tx, rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        let id = running.home.hub.connect(tx);
        let provider = ConnectionProvider::Google;
        Self {
            running,
            id,
            rx,
            provider,
        }
    }

    /// A client, once the home can connect Google.
    async fn ready(running: &'a Running) -> Self {
        Self::ready_at(running, ConnectionProvider::Google).await
    }

    /// A client of `provider`, once the home can connect it alone.
    async fn ready_at(
        running: &'a Running,
        provider: ConnectionProvider,
    ) -> Self {
        let mut client = Self {
            provider,
            ..Self::new(running)
        };
        let providers = vec![provider];
        client.connections(ready_to(providers)).await;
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

    /// Starts a flow for `grants` at its provider.
    fn begin(&self, grants: &[Grant]) -> ConnectFlowId {
        let flow = ConnectFlowId::from_rng(&mut SysRng::new());
        self.start(flow, grants);
        flow
    }

    /// Sends flow `flow` for `grants`, as a device does when it begins the
    /// flow, and again each time its session opens until the flow opens.
    fn start(&self, flow: ConnectFlowId, grants: &[Grant]) {
        let connect = ToHome::Connect {
            flow,
            provider: self.provider,
            grants: grants.to_vec(),
        };
        self.running.home.take(self.id, connect);
    }

    /// Leaves the session, as a device whose session drops.
    fn leave(self) {
        self.running.home.hub.disconnect(self.id);
    }

    /// Starts a flow for `grants`, and waits for its URL.
    async fn open(&mut self, grants: &[Grant]) -> (ConnectFlowId, String) {
        let flow = self.begin(grants);
        (flow, self.opened(flow).await)
    }

    /// Waits for flow `flow`'s URL.
    async fn opened(&mut self, flow: ConnectFlowId) -> String {
        self.until("the flow's URL", |message| match message {
            ToClient::ConnectOpen { flow: f, url, .. } if f == flow =>
                Some(url.display().to_owned()),
            _ => None,
        })
        .await
    }

    async fn ended(&mut self, flow: ConnectFlowId) -> ConnectOutcome {
        self.until("the flow's end", |message| match message {
            ToClient::ConnectEnded { flow: f, outcome } if f == flow =>
                Some(outcome),
            _ => None,
        })
        .await
    }

    /// Runs a flow for `grants` through its provider's fake, as the
    /// browser would, to its end.
    async fn connect(&mut self, grants: &[Grant]) -> ConnectOutcome {
        let (flow, url) = self.open(grants).await;
        browse(&url).await;
        self.ended(flow).await
    }
}

impl World {
    pub(super) fn vault_key(&self) -> VaultKey {
        VaultKey::derive(&self.account.agent_secret(), &self.home)
    }

    /// The home's vault, opened, and its version.
    pub(super) fn vault(&self) -> (u64, Vault) {
        let VaultResponse { version, sealed } = self.backend.vault(&self.home);
        let vault = match sealed {
            Some(SealedVault(sealed)) =>
                self.vault_key().open(version, &sealed).unwrap(),
            None => Vault::default(),
        };
        (version, vault)
    }

    /// Writes `vault` as the vault's version `version`, behind the home.
    pub(super) fn set_vault(&self, version: u64, vault: &Vault) {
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
        self.grant_scopes(google, account, &[MAIL])
    }

    /// The same, the token granting `scopes`.
    pub(super) fn grant_scopes(
        &self,
        google: &FakeGoogle,
        account: &GoogleAccount,
        scopes: &[&str],
    ) -> (OAuthEntry, Body) {
        let entry = OAuthEntry {
            connection: ConnectionId::from_rng(&mut SysRng::new()),
            provider: ConnectionProvider::Google,
            subject: account.subject.clone(),
            refresh_token: google.grant(account, scopes),
            scopes: scopes.iter().map(|scope| scope.to_string()).collect(),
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
        self.request(None, Request::Disconnect { connection })
    }
}

/// The world's wiring, but its home connects [`PanickingGoogle`] alone.
struct PanickingWiring(TestWiring);

#[async_trait]
impl Wiring for PanickingWiring {
    fn connect(&self, url: &str) -> Connect {
        self.0.connect(url)
    }

    async fn walls(
        &self,
        state_dir: &Path,
        proxy: Option<&Path>,
    ) -> anyhow::Result<Walls> {
        self.0.walls(state_dir, proxy).await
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

    fn providers(
        &self,
        _: &HomeConfig,
        _: &ConnectClients,
    ) -> Vec<Arc<dyn OAuthProvider>> {
        vec![Arc::new(PanickingGoogle)]
    }
}

/// Google, whose sign-in panics as it makes its link.
struct PanickingGoogle;

#[async_trait]
impl OAuthProvider for PanickingGoogle {
    fn provider(&self) -> ConnectionProvider {
        ConnectionProvider::Google
    }

    fn scopes(&self, _: Grant) -> &'static [&'static str] {
        &[]
    }

    fn api_base(&self, _: Grant) -> Option<&str> {
        None
    }

    fn authorize_url(
        &self,
        _: &[Grant],
        _: &str,
        _: &str,
        _: &SignIn,
    ) -> String {
        panic!("A sign-in panicked, as the test asked");
    }

    async fn redeem(&self, _: &str, _: &str) -> Result<Redeemed, OAuthError> {
        unreachable!()
    }

    async fn refresh(&self, _: &str) -> Result<Refreshed, OAuthError> {
        unreachable!()
    }

    async fn revoke(&self, _: &str) -> Result<bool, OAuthError> {
        unreachable!()
    }

    fn refusal_why(&self, _: &str) -> String {
        unreachable!()
    }

    fn ungranted_why(&self, _: &str) -> String {
        unreachable!()
    }
}
