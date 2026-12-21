//! Connectors: a home connects a fake service's MCP server through its
//! sign-in, keeps the sign-in, signs in again, and removes it.

use std::collections::HashMap;

use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{Method, StatusCode, Uri, header::WWW_AUTHENTICATE},
    response::{IntoResponse, Response},
};
use futures_util::future;
use lexe_bot_core::{
    ids::{ConnectFlowId, ConnectorId},
    log::{Connector, ConnectorState, Outcome},
    session::{ConnectOutcome, ConnectorTarget, ToHome},
    vault::{ConnectorEntry, Vault, VaultEntry},
};
use reqwest::Url;
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::{
    deleted::{RESET_AT, until_idle},
    refusals::ack,
    *,
};
use crate::{secrets::Secrets, test_utils::backend::Route, time};

/// A service's MCP server and its authorization server, at one origin,
/// whose issuer that origin is.
struct FakeService {
    state: Arc<Mutex<Service>>,
    base: String,
}

/// What a [`FakeService`] does, and what it was asked.
struct Service {
    base: String,
    /// It takes lexe.bot's client document; else it registers clients.
    documents: bool,
    /// It gives refresh tokens.
    refreshes: bool,
    /// Each token request's form.
    tokens: Vec<Value>,
    /// Each registration's body.
    registrations: Vec<Value>,
    /// Each revocation's form.
    revocations: Vec<Value>,
}

impl FakeService {
    /// One that takes client documents and gives refresh tokens.
    async fn start() -> Self {
        Self::start_as(true, true).await
    }

    async fn start_as(documents: bool, refreshes: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(Service {
            base: base.clone(),
            documents,
            refreshes,
            tokens: Vec::new(),
            registrations: Vec::new(),
            revocations: Vec::new(),
        }));
        let app = Router::new().fallback(answer).with_state(state.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { state, base }
    }

    /// Its MCP server's address.
    fn server(&self) -> String {
        format!("{}/mcp", self.base)
    }

    fn tokens(&self) -> Vec<Value> {
        self.state.lock().unwrap().tokens.clone()
    }

    fn registrations(&self) -> usize {
        self.state.lock().unwrap().registrations.len()
    }

    fn revocations(&self) -> Vec<Value> {
        self.state.lock().unwrap().revocations.clone()
    }
}

/// The `n`th refresh token a service gives.
fn refresh_token(n: usize) -> String {
    format!("refresh-token-of-the-service-{n}")
}

/// The `n`th access token a service gives.
fn access_token(n: usize) -> String {
    format!("access-token-of-the-service-{n}")
}

async fn answer(
    State(state): State<Arc<Mutex<Service>>>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let mut service = state.lock().unwrap();
    let base = service.base.clone();
    let form = || -> Value {
        url::form_urlencoded::parse(&body)
            .map(|(key, value)| (key.into_owned(), Value::from(value)))
            .collect()
    };
    match (method, uri.path()) {
        (Method::POST, "/mcp") => {
            let metadata =
                format!("{base}/.well-known/oauth-protected-resource/mcp");
            let challenge = format!("Bearer resource_metadata=\"{metadata}\"");
            let header = [(WWW_AUTHENTICATE, challenge)];
            (StatusCode::UNAUTHORIZED, header).into_response()
        }
        (Method::GET, "/.well-known/oauth-protected-resource/mcp") =>
            Json(json!({
                "resource": format!("{base}/mcp"),
                "authorization_servers": [base],
                "scopes_supported": ["tasks"],
            }))
            .into_response(),
        (Method::GET, "/.well-known/oauth-authorization-server") =>
            Json(json!({
                "issuer": base,
                "authorization_endpoint": format!("{base}/authorize"),
                "token_endpoint": format!("{base}/token"),
                "registration_endpoint": format!("{base}/register"),
                "revocation_endpoint": format!("{base}/revoke"),
                "code_challenge_methods_supported": ["S256"],
                "client_id_metadata_document_supported": service.documents,
                "authorization_response_iss_parameter_supported": true,
            }))
            .into_response(),
        (Method::POST, "/token") => {
            service.tokens.push(form());
            let n = service.tokens.len();
            let mut tokens = json!({
                "access_token": access_token(n),
                "token_type": "Bearer",
                "expires_in": 3600,
                "scope": "tasks",
            });
            if service.refreshes {
                tokens["refresh_token"] = json!(refresh_token(n));
            }
            Json(tokens).into_response()
        }
        (Method::POST, "/register") => {
            service
                .registrations
                .push(serde_json::from_slice(&body).unwrap());
            let n = service.registrations.len();
            let registered = json!({
                "client_id": format!("registered-{n}"),
                "token_endpoint_auth_method": "none",
            });
            (StatusCode::CREATED, Json(registered)).into_response()
        }
        (Method::POST, "/revoke") => {
            service.revocations.push(form());
            StatusCode::OK.into_response()
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A device in the home's session, which runs connect flows.
struct Session<'a> {
    running: &'a Running,
    id: ClientId,
    rx: mpsc::Receiver<(ClientId, Outbound)>,
}

impl<'a> Session<'a> {
    fn new(running: &'a Running) -> Self {
        let (tx, rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        let id = running.home.hub.connect(tx);
        Self { running, id, rx }
    }

    /// Starts a flow connecting `target`.
    fn begin(&self, target: ConnectorTarget) -> ConnectFlowId {
        let flow = ConnectFlowId::from_rng(&mut SysRng::new());
        let connect = ToHome::ConnectConnector { flow, target };
        self.running.home.take(self.id, connect);
        flow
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

    async fn ended(&mut self, flow: ConnectFlowId) -> ConnectOutcome {
        self.until("the flow's end", |message| match message {
            ToClient::ConnectEnded { flow: f, outcome } if f == flow =>
                Some(outcome),
            _ => None,
        })
        .await
    }

    /// Runs a flow connecting `target`, signing in as a browser would, to
    /// its end.
    async fn connect(&mut self, target: ConnectorTarget) -> ConnectOutcome {
        let flow = self.begin(target);
        let url = self
            .until("the flow's URL", |message| match message {
                ToClient::ConnectOpen { flow: f, url, .. } if f == flow =>
                    Some(url.display().to_owned()),
                _ => None,
            })
            .await;
        sign_in(&url).await;
        self.ended(flow).await
    }

    /// How a flow connecting `target` ends, which ends before a sign-in.
    async fn refused(&mut self, target: ConnectorTarget) -> String {
        let flow = self.begin(target);
        match self.ended(flow).await {
            ConnectOutcome::Failed { why } => why,
            outcome => panic!("Not refused: {outcome:?}"),
        }
    }
}

/// Signs in at `url`, a fake service's authorization request, as a
/// browser would: the service redirects with a code, the issuer and the
/// request's state to the backend's return route.
async fn sign_in(url: &str) {
    let url = Url::parse(url).unwrap();
    let query = url.query_pairs().into_owned().collect::<HashMap<_, _>>();
    let mut back = Url::parse(&query["redirect_uri"]).unwrap();
    back.query_pairs_mut()
        .append_pair("code", "code-of-the-sign-in")
        .append_pair("state", &query["state"])
        .append_pair("iss", &url.origin().ascii_serialization());
    let page = reqwest::get(back).await.unwrap();
    assert!(page.status().is_success());
}

fn connected(outcome: ConnectOutcome) -> ConnectorId {
    match outcome {
        ConnectOutcome::ConnectorConnected { connector } => connector,
        outcome => panic!("Not connected: {outcome:?}"),
    }
}

fn address(service: &FakeService, name: Option<&str>) -> ConnectorTarget {
    ConnectorTarget::Address {
        url: service.server(),
        name: name.map(str::to_owned),
    }
}

/// The connectors' sign-ins in `vault`.
fn entries(vault: &Vault) -> Vec<&ConnectorEntry> {
    vault.connectors().collect()
}

impl World {
    /// Connector `id`, once the log shows it in a state `f` takes.
    async fn connector(
        &self,
        id: ConnectorId,
        f: impl Fn(&ConnectorState) -> bool,
    ) -> Connector {
        self.until("the connector", |model| {
            let connector = model.connector(&id)?;
            f(&connector.state).then(|| connector.clone())
        })
        .await
    }

    /// A connector of this home at `server`, in `state`, as its record.
    fn connector_at(&self, server: &str, state: ConnectorState) -> Connector {
        Connector {
            id: ConnectorId::from_rng(&mut SysRng::new()),
            home: self.home,
            server: server.to_owned(),
            name: "Tasks".to_owned(),
            listed: None,
            tools: Vec::new(),
            state,
            rest: Default::default(),
        }
    }
}

/// A sign-in at `service` of connector `id`, with refresh token `token`.
fn entry(service: &FakeService, id: ConnectorId, token: &str) -> VaultEntry {
    VaultEntry::Connector(ConnectorEntry {
        connector: id,
        issuer: service.base.clone(),
        resource: service.server(),
        client_id: "client-of-the-test".to_owned(),
        refresh_token: Some(token.to_owned()),
        access_token: None,
        scopes: vec!["tasks".to_owned()],
        rest: Default::default(),
    })
}

fn record(connector: Connector) -> Body {
    Body::Connector {
        connector,
        re: None,
    }
}

/// An address connects as lexe.bot's client document, under the name the
/// person gave it, and the home keeps its refresh token in the vault, as a
/// secret; signing in again, and adding the address again, keep its id.
#[tokio::test(flavor = "multi_thread")]
async fn an_address_connects_and_signs_in_again() {
    let world = World::new(HomeKind::Cloud).await;
    let service = FakeService::start().await;
    let (running, _) = world.start(Vec::new()).await;
    let mut session = Session::new(&running);

    let named = address(&service, Some(" My\n tasks "));
    let id = connected(session.connect(named).await);
    let connector = world.connector(id, |_| true).await;
    assert_eq!(connector.name, "My tasks");
    assert_eq!(connector.server, service.server());
    assert_eq!(connector.listed, None);
    assert_eq!(connector.state, ConnectorState::Connected);

    let document = format!("{}/v1/connect/client", world.backend.url);
    let (_, vault) = world.vault();
    let found = entries(&vault);
    let [entry] = found[..] else {
        panic!("Not one entry: {vault:?}");
    };
    assert_eq!(entry.connector, id);
    assert_eq!(entry.issuer, service.base);
    assert_eq!(entry.resource, service.server());
    assert_eq!(entry.client_id, document);
    assert_eq!(entry.refresh_token, Some(refresh_token(1)));
    assert!(entry.access_token.is_none());
    assert_eq!(entry.scopes, ["tasks"]);
    assert!(vault.dcr_clients().next().is_none());

    // The code was redeemed with the flow's verifier, for the server.
    let tokens = service.tokens();
    let form = &tokens[0];
    assert_eq!(form["grant_type"], "authorization_code");
    assert_eq!(form["code"], "code-of-the-sign-in");
    assert_eq!(form["resource"], service.server().as_str());
    assert_eq!(form["client_id"], document.as_str());
    let redirect = format!("{}/v1/connect/return", world.backend.url);
    assert_eq!(form["redirect_uri"], redirect.as_str());
    assert!(form["code_verifier"].as_str().unwrap().len() >= 43);
    let secrets = &running.home.secrets;
    for token in [refresh_token(1), access_token(1)] {
        assert_eq!(secrets.scrub(&token), Secrets::MARKER);
    }

    // Signing in again replaces the sign-in, and the address added again
    // is the same connector, which keeps its name.
    let again = ConnectorTarget::Again { connector: id };
    assert_eq!(connected(session.connect(again).await), id);
    assert_eq!(
        connected(session.connect(address(&service, None)).await),
        id
    );
    let (_, vault) = world.vault();
    let found = entries(&vault);
    let [entry] = found[..] else {
        panic!("Not one entry: {vault:?}");
    };
    assert_eq!(entry.refresh_token, Some(refresh_token(3)));
    let connector = world.connector(id, |_| true).await;
    assert_eq!(connector.name, "My tasks");
    world.assert_clean().await;
    running.stop().await;
}

/// A server that takes no client document has the home register a client
/// once, which the vault keeps for its next sign-in; without a refresh
/// token, the vault keeps the access token, until it expires.
#[tokio::test(flavor = "multi_thread")]
async fn a_registered_client_is_kept_for_the_next_sign_in() {
    let world = World::new(HomeKind::Cloud).await;
    let service = FakeService::start_as(false, false).await;
    let (running, _) = world.start(Vec::new()).await;
    let mut session = Session::new(&running);

    let before = time::now_ms();
    let id = connected(session.connect(address(&service, None)).await);
    assert_eq!(world.connector(id, |_| true).await.name, "127.0.0.1");
    assert_eq!(service.registrations(), 1);
    let (_, vault) = world.vault();
    let clients = vault.dcr_clients().collect::<Vec<_>>();
    let [client] = clients[..] else {
        panic!("Not one client: {vault:?}");
    };
    assert_eq!(client.issuer, service.base);
    assert_eq!(client.client_id, "registered-1");
    let redirect = format!("{}/v1/connect/return", world.backend.url);
    assert_eq!(client.redirect_uri, redirect);
    let found = entries(&vault);
    let [entry] = found[..] else {
        panic!("Not one entry: {vault:?}");
    };
    assert_eq!(entry.client_id, "registered-1");
    assert_eq!(entry.refresh_token, None);
    let kept = entry.access_token.as_ref().unwrap();
    assert_eq!(kept.token, access_token(1));
    // It expires in the hour the service said.
    let hour = 3_600_000;
    let expires_at = kept.expires_at.unwrap();
    assert!((before + hour..=time::now_ms() + hour).contains(&expires_at));

    let again = ConnectorTarget::Again { connector: id };
    assert_eq!(connected(session.connect(again).await), id);
    assert_eq!(service.registrations(), 1);
    assert_eq!(service.tokens()[1]["client_id"], "registered-1");
    world.assert_clean().await;
    running.stop().await;
}

/// A removal revokes the sign-in at the service, drops it from the vault,
/// and writes the connector removed, saying the service was told; a
/// second is refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_removal_revokes_the_sign_in() {
    let mut world = World::new(HomeKind::Cloud).await;
    let service = FakeService::start().await;
    let (running, _) = world.start(Vec::new()).await;
    let mut session = Session::new(&running);
    let id = connected(session.connect(address(&service, None)).await);
    world.connector(id, |_| true).await;

    let re = world.request(None, Request::RemoveConnector { connector: id });
    world.answered(re).await;
    let removed = |state: &ConnectorState| state.is_removed();
    let connector = world.connector(id, removed).await;
    assert_eq!(connector.state, ConnectorState::Removed { revoked: true });
    let revoked = json!({
        "token": refresh_token(1),
        "token_type_hint": "refresh_token",
        "client_id": format!("{}/v1/connect/client", world.backend.url),
    });
    assert_eq!(service.revocations(), [revoked]);
    let (_, vault) = world.vault();
    assert!(entries(&vault).is_empty());

    let again = world.request(None, Request::RemoveConnector { connector: id });
    world.answered(again).await;
    let message = "This connector is already removed".to_owned();
    assert_eq!(ack(&world, again), Some(Outcome::Failed { message }));
    let target = ConnectorTarget::Again { connector: id };
    let why = session.refused(target).await;
    assert_eq!(why, "This connector is removed, so add it again");
    world.assert_clean().await;
    running.stop().await;
}

/// The start revokes and drops the sign-ins of connectors that the log
/// shows removed, or doesn't show, and has a connected connector whose
/// sign-in the vault lacks sign in again.
#[tokio::test(flavor = "multi_thread")]
async fn the_start_squares_the_vault_with_the_log() {
    let world = World::new(HomeKind::Cloud).await;
    let service = FakeService::start().await;
    let server = service.server();
    let removed = ConnectorState::Removed { revoked: false };
    let removed = world.connector_at(&server, removed);
    let lost = world.connector_at(&server, ConnectorState::Connected);
    let unknown = ConnectorId::from_rng(&mut SysRng::new());
    world.write_as_home(vec![record(removed.clone()), record(lost.clone())]);
    let vault = Vault {
        entries: vec![
            entry(&service, removed.id, "refresh-token-of-the-removed"),
            entry(&service, unknown, "refresh-token-of-the-unknown"),
        ],
        rest: Default::default(),
    };
    world.set_vault(1, &vault);

    let (running, _) = world.start(Vec::new()).await;
    let signing_in =
        |state: &ConnectorState| *state != ConnectorState::Connected;
    let lost = world.connector(lost.id, signing_in).await;
    let why = "Cloud lost this sign-in, so sign in again".to_owned();
    assert_eq!(lost.state, ConnectorState::SignIn { why });
    let mut revoked = service
        .revocations()
        .iter()
        .map(|form| form["token"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    revoked.sort();
    let both = [
        "refresh-token-of-the-removed",
        "refresh-token-of-the-unknown",
    ];
    assert_eq!(revoked, both);
    let (version, vault) = world.vault();
    assert_eq!((version, entries(&vault).len()), (2, 0));
    world.assert_clean().await;
    running.stop().await;
}

/// A home keeps at most 16 connectors, and a flow says why it connects
/// none it can't.
#[tokio::test(flavor = "multi_thread")]
async fn a_flow_says_why_it_cant_connect() {
    let mut world = World::new(HomeKind::Cloud).await;
    let connected = ConnectorState::Connected;
    let full = (0..16).map(|n| {
        let server = format!("https://s{n}.example/mcp");
        record(world.connector_at(&server, connected.clone()))
    });
    world.write_as_home(full.collect());
    // A connector of another home of the account's.
    let other = HomeId::from_rng(&mut SysRng::new());
    let kind = HomeKind::Machine;
    world.device.add_home(&world.backend, other, kind, "Other");
    let theirs = Connector {
        home: other,
        ..world.connector_at("https://theirs.example/mcp", connected)
    };
    let (account, backend) = (&world.account, &world.backend);
    let mut writer = Device::as_home_after(account, other, kind, backend);
    writer.write(backend, record(theirs.clone()));
    let (running, _) = world.start(Vec::new()).await;
    let mut session = Session::new(&running);

    let new = ConnectorTarget::Address {
        url: "https://another.example/mcp".to_owned(),
        name: None,
    };
    let full = "Cloud keeps at most 16 connectors, so remove a connector first";
    assert_eq!(session.refused(new).await, full);
    let listed = ConnectorTarget::Listed {
        key: "hey".to_owned(),
    };
    assert_eq!(session.refused(listed).await, full);

    let refusals = [
        (
            ConnectorTarget::Listed {
                key: "nobody".to_owned(),
            },
            "Cloud doesn't offer that service",
        ),
        (
            ConnectorTarget::Address {
                url: "ftp://files.example/mcp".to_owned(),
                name: None,
            },
            "A server's address is an https URL with a domain name",
        ),
        (
            ConnectorTarget::Again {
                connector: ConnectorId::from_rng(&mut SysRng::new()),
            },
            "This connector doesn't exist",
        ),
        (
            ConnectorTarget::Again {
                connector: theirs.id,
            },
            "This connector belongs to another home",
        ),
        (
            ConnectorTarget::Unknown,
            "This lexebot can't connect that kind of connector, so update \
             lexebot",
        ),
    ];
    for (target, why) in refusals {
        assert_eq!(session.refused(target).await, why);
    }
    running.stop().await;
}

/// A home whose account is reset by email revokes each connector's
/// sign-in that its vault holds as it stops, writing neither the vault nor
/// the log.
#[tokio::test(flavor = "multi_thread")]
async fn a_reset_revokes_the_sign_ins_held() {
    let world = World::new(HomeKind::Cloud).await;
    let service = FakeService::start().await;
    let connector =
        world.connector_at(&service.server(), ConnectorState::Connected);
    let token = "refresh-token-of-the-reset";
    let vault = Vault {
        entries: vec![entry(&service, connector.id, token)],
        rest: Default::default(),
    };
    world.set_vault(1, &vault);
    world.write_as_home(vec![record(connector)]);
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
    let revoked = service.revocations();
    assert_eq!(revoked.len(), 1);
    assert_eq!(revoked[0]["token"], token);
    assert_eq!(world.backend.appended(), appended);
    assert_eq!(world.backend.vault_puts(), puts);
}
