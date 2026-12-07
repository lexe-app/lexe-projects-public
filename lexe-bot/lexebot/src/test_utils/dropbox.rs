//! A fake of Dropbox, in process: its OAuth, after its OAuth guide, for a
//! public client with PKCE (S256), and the account's own call, after its
//! HTTP documentation. Authorization redirects at once as the test's
//! consent says, and gives a refresh token only for offline access;
//! revocation ends the token's grant. Every call checks the bearer token
//! and its scopes, answering Dropbox's own 401. Its routes are under
//! `/dropbox`, Dropbox's paths after it, as a config's `connect_url` puts
//! them.

#![allow(clippy::result_large_err)] // A handler's error is its answer

use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use axum::{
    Form, Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lexe_bot_core::api::DropboxClient;
use lexe_crypto::rng::{RngExt, SysRng};
use lexe_hex::hex;
use lexe_sha256::sha256;
use reqwest::Url;
use serde_json::{Value, json};
use tokio::{net::TcpListener, task::JoinHandle};

/// The fake, serving until dropped.
pub struct FakeDropbox {
    /// `http://127.0.0.1:<port>`: a config's `connect_url`.
    pub url: String,
    /// The one client it knows.
    pub client: DropboxClient,
    state: Arc<Fake>,
    server: JoinHandle<()>,
}

/// An account at Dropbox.
#[derive(Clone, Debug)]
pub struct DropboxAccount {
    /// Its `account_id`, which never changes.
    pub id: String,
    pub email: String,
}

/// What the user does at Dropbox's authorization page.
#[derive(Clone, Debug)]
pub enum DropboxConsent {
    /// Allows `account` every scope asked but `unticked`.
    Allow {
        account: DropboxAccount,
        unticked: Vec<String>,
    },
    /// Says no.
    Deny,
}

struct Fake {
    client: DropboxClient,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    consent: Option<DropboxConsent>,
    /// The codes not redeemed yet.
    codes: BTreeMap<String, Code>,
    /// Each live token's grant, by token: refresh and access tokens.
    tokens: BTreeMap<String, Grant>,
    /// Each authorization's query, in order.
    authorizations: Vec<BTreeMap<String, String>>,
    /// Each account's address, by id.
    emails: BTreeMap<String, String>,
    revocations: usize,
    /// Each call to the API: its path.
    calls: Vec<String>,
}

/// A grant: its account, its scopes, and the refresh token it came of.
#[derive(Clone)]
struct Grant {
    account: String,
    scopes: BTreeSet<String>,
    refresh: Option<String>,
}

/// A code, and what it was given for.
struct Code {
    account: String,
    redirect_uri: String,
    challenge: String,
    scopes: BTreeSet<String>,
    offline: bool,
}

impl FakeDropbox {
    /// Serves on a free port of localhost.
    pub async fn start() -> Self {
        let client = DropboxClient {
            client_id: "fake-dropbox-app-key".to_owned(),
        };
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .expect("Binds");
        let url = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Fake {
            client: client.clone(),
            inner: Mutex::new(Inner::default()),
        });
        let router = Router::new()
            .route("/dropbox/oauth2/authorize", get(authorize))
            .route("/dropbox/oauth2/token", post(token))
            .route("/dropbox/2/{*call}", post(call))
            .with_state(state.clone());
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.expect("Serves");
        });
        Self {
            url,
            client,
            state,
            server,
        }
    }

    /// What the next authorization does.
    pub fn consent(&self, consent: DropboxConsent) {
        self.state.inner.lock().unwrap().consent = Some(consent);
    }

    /// Grants the client `scopes` of `account`, as a sign-in would,
    /// returning the grant's refresh token.
    pub fn grant(&self, account: &DropboxAccount, scopes: &[&str]) -> String {
        let mut inner = self.state.inner.lock().unwrap();
        inner
            .emails
            .insert(account.id.clone(), account.email.clone());
        let scopes = scopes.iter().map(|s| s.to_string()).collect();
        inner.mint(&account.id, scopes, true).1.unwrap()
    }

    /// Each authorization's query, in order.
    pub fn authorizations(&self) -> Vec<BTreeMap<String, String>> {
        self.state.inner.lock().unwrap().authorizations.clone()
    }

    pub fn revocations(&self) -> usize {
        self.state.inner.lock().unwrap().revocations
    }

    /// Each call to the API so far: its path, after `/2/`.
    pub fn calls(&self) -> Vec<String> {
        self.state.inner.lock().unwrap().calls.clone()
    }

    /// Whether `token` is live.
    pub fn is_live(&self, token: &str) -> bool {
        self.state.inner.lock().unwrap().tokens.contains_key(token)
    }
}

impl DropboxAccount {
    pub fn new(id: &str, email: &str) -> Self {
        Self {
            id: id.to_owned(),
            email: email.to_owned(),
        }
    }
}

impl Drop for FakeDropbox {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Inner {
    /// A new access token of `account`'s with `scopes`, and a refresh
    /// token for it if `offline`.
    fn mint(
        &mut self,
        account: &str,
        scopes: BTreeSet<String>,
        offline: bool,
    ) -> (String, Option<String>) {
        let token = || hex::encode(&SysRng::new().gen_bytes::<16>());
        let refresh = offline.then(|| format!("r.{}", token()));
        let access = format!("sl.{}", token());
        let grant = Grant {
            account: account.to_owned(),
            scopes,
            refresh: refresh.clone(),
        };
        if let Some(refresh) = &refresh {
            self.tokens.insert(refresh.clone(), grant.clone());
        }
        self.tokens.insert(access.clone(), grant);
        (access, refresh)
    }
}

/// Dropbox's error: a summary of its tags, and its tagged union.
fn api_error(status: StatusCode, tags: &[&str]) -> Response {
    let summary = format!("{}/..", tags.join("/"));
    let error = json!({ ".tag": tags[0] });
    (
        status,
        Json(json!({ "error_summary": summary, "error": error })),
    )
        .into_response()
}

fn oauth_error(error: &str, description: &str) -> Response {
    let body = json!({ "error": error, "error_description": description });
    (StatusCode::BAD_REQUEST, Json(body)).into_response()
}

async fn authorize(
    State(fake): State<Arc<Fake>>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Response {
    let param = |name: &str| query.get(name).map(String::as_str);
    let refused =
        |why: &str| (StatusCode::BAD_REQUEST, why.to_owned()).into_response();
    if param("client_id") != Some(&fake.client.client_id) {
        return refused("Invalid client_id");
    }
    if param("response_type") != Some("code")
        || param("code_challenge_method") != Some("S256")
    {
        return refused("Invalid response_type or code_challenge_method");
    }
    let (Some(redirect_uri), Some(challenge), Some(scope)) = (
        param("redirect_uri"),
        param("code_challenge"),
        param("scope"),
    ) else {
        return refused("Missing redirect_uri, code_challenge or scope");
    };
    let Ok(mut redirect) = Url::parse(redirect_uri) else {
        return refused("Invalid redirect_uri");
    };
    let mut inner = fake.inner.lock().unwrap();
    inner.authorizations.push(query.clone());
    let Some(consent) = inner.consent.clone() else {
        return refused("the test gave no consent");
    };
    let mut pairs = redirect.query_pairs_mut();
    if let Some(state) = param("state") {
        pairs.append_pair("state", state);
    }
    match consent {
        DropboxConsent::Deny => {
            pairs
                .append_pair("error", "access_denied")
                .append_pair("error_description", "The user chose not to give your app access to their Dropbox account.");
        }
        DropboxConsent::Allow { account, unticked } => {
            inner
                .emails
                .insert(account.id.clone(), account.email.clone());
            let scopes = scope
                .split(' ')
                .filter(|scope| !unticked.iter().any(|u| u == scope))
                .map(str::to_owned)
                .collect();
            let code = hex::encode(&SysRng::new().gen_bytes::<16>());
            pairs.append_pair("code", &code);
            let code_of = Code {
                account: account.id,
                redirect_uri: redirect_uri.to_owned(),
                challenge: challenge.to_owned(),
                scopes,
                offline: param("token_access_type") == Some("offline"),
            };
            inner.codes.insert(code, code_of);
        }
    }
    drop(pairs);
    let location = String::from(redirect);
    (StatusCode::FOUND, [(header::LOCATION, location)]).into_response()
}

/// Redeems a code with its verifier, or a refresh token, for tokens.
async fn token(
    State(fake): State<Arc<Fake>>,
    Form(form): Form<BTreeMap<String, String>>,
) -> Response {
    let param = |name: &str| form.get(name).map(String::as_str);
    if param("client_id") != Some(&fake.client.client_id)
        || form.contains_key("client_secret")
    {
        return oauth_error("invalid_client", "Invalid client_id or secret");
    }
    let mut inner = fake.inner.lock().unwrap();
    match param("grant_type") {
        Some("authorization_code") => {
            let Some(code) = param("code").and_then(|c| inner.codes.remove(c))
            else {
                return oauth_error(
                    "invalid_grant",
                    "code doesn't exist or has expired",
                );
            };
            let verifier = param("code_verifier").unwrap_or_default();
            let challenge =
                URL_SAFE_NO_PAD.encode(sha256::digest(verifier.as_bytes()));
            if challenge != code.challenge
                || param("redirect_uri") != Some(&code.redirect_uri)
            {
                return oauth_error(
                    "invalid_grant",
                    "invalid code verifier or redirect_uri",
                );
            }
            let scope =
                code.scopes.iter().cloned().collect::<Vec<_>>().join(" ");
            let (access, refresh) =
                inner.mint(&code.account, code.scopes, code.offline);
            let mut tokens = json!({
                "access_token": access,
                "expires_in": 14400,
                "token_type": "bearer",
                "scope": scope,
                "account_id": code.account,
                "uid": "12345",
            });
            if let Some(refresh) = refresh {
                tokens["refresh_token"] = json!(refresh);
            }
            Json(tokens).into_response()
        }
        // A refresh gives no new refresh token.
        Some("refresh_token") => {
            let grant = param("refresh_token")
                .and_then(|r| inner.tokens.get(r))
                .filter(|grant| grant.refresh.is_some())
                .cloned();
            let Some(grant) = grant else {
                return oauth_error(
                    "invalid_grant",
                    "refresh token is invalid or revoked",
                );
            };
            let scope =
                grant.scopes.iter().cloned().collect::<Vec<_>>().join(" ");
            let access =
                format!("sl.{}", hex::encode(&SysRng::new().gen_bytes::<16>()));
            inner.tokens.insert(access.clone(), grant);
            Json(json!({
                "access_token": access,
                "expires_in": 14400,
                "token_type": "bearer",
                "scope": scope,
            }))
            .into_response()
        }
        _ => oauth_error("unsupported_grant_type", "grant_type is unsupported"),
    }
}

/// A call to the API, which checks its token and the call's scope.
async fn call(
    State(fake): State<Arc<Fake>>,
    axum::extract::Path(call): axum::extract::Path<String>,
    headers: HeaderMap,
) -> Response {
    let mut inner = fake.inner.lock().unwrap();
    inner.calls.push(call.clone());
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let Some(grant) = bearer.and_then(|t| inner.tokens.get(t)).cloned() else {
        return api_error(StatusCode::UNAUTHORIZED, &["invalid_access_token"]);
    };
    let scope = match call.as_str() {
        "users/get_current_account" => "account_info.read",
        "auth/token/revoke" => "",
        _ =>
            return (StatusCode::NOT_FOUND, "Unknown API function")
                .into_response(),
    };
    if !scope.is_empty() && !grant.scopes.contains(scope) {
        return api_error(StatusCode::UNAUTHORIZED, &["missing_scope"]);
    }
    let account = grant.account.clone();
    match call.as_str() {
        "auth/token/revoke" => {
            let refresh = grant.refresh.clone();
            inner.tokens.retain(|token, g| {
                Some(token) != bearer.map(str::to_owned).as_ref()
                    && (refresh.is_none() || g.refresh != refresh)
            });
            inner.revocations += 1;
            Json(Value::Null).into_response()
        }
        "users/get_current_account" => {
            let email = inner.emails.get(&account).cloned().unwrap_or_default();
            Json(json!({
                "account_id": account,
                "email": email,
                "email_verified": true,
                "name": { "display_name": "Fake" },
            }))
            .into_response()
        }
        _ => unreachable!("A call refused above"),
    }
}
