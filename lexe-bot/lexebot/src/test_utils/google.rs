//! A fake of Google's OAuth, in process, after Google's "Using OAuth 2.0
//! for Web Server Applications" and its OpenID Connect page: authorization,
//! which redirects at once as the test's consent says; the token endpoint,
//! for a code with PKCE (S256) and for a refresh token, with the client's
//! secret checked strictly; and revocation, which ends every grant of the
//! account's at once. Its routes are under `/google`, Google's paths after
//! it, as a config's `connect_url` puts them.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use axum::{
    Form, Json, Router,
    extract::{Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lexe_bot_core::api::GoogleClient;
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::{RngExt, SysRng};
use lexe_hex::hex;
use lexe_sha256::sha256;
use reqwest::Url;
use serde_json::json;
use tokio::{net::TcpListener, task::JoinHandle};

use crate::time;

/// The fake, serving until dropped.
pub struct FakeGoogle {
    /// `http://127.0.0.1:<port>`: a config's `connect_url`.
    pub url: String,
    /// The one client it knows, which `home/start` gives.
    pub client: GoogleClient,
    state: Arc<Fake>,
    server: JoinHandle<()>,
}

/// An account at Google.
#[derive(Clone, Debug)]
pub struct GoogleAccount {
    /// Its id, the ID token's `sub`, which never changes.
    pub subject: String,
    pub address: String,
}

/// What the user does at Google's consent screen.
#[derive(Clone, Debug)]
pub enum Consent {
    /// Signs in as `account` and ticks every scope asked but `unticked`.
    Give {
        account: GoogleAccount,
        unticked: Vec<String>,
    },
    /// Says no.
    Deny,
}

struct Fake {
    client: GoogleClient,
    /// The ID tokens' `iss`: its URL, then `/google`.
    issuer: String,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// What the next authorization does.
    consent: Option<Consent>,
    /// The codes not redeemed yet.
    codes: BTreeMap<String, Code>,
    /// Each live token's account, by subject: refresh and access tokens.
    tokens: BTreeMap<String, String>,
    /// The scopes each account gave the client, so far, by subject.
    granted: BTreeMap<String, BTreeSet<String>>,
    /// How long access tokens last, in seconds, if not Google's hour.
    expires_in: Option<u64>,
    /// How many more refreshes replace the refresh token.
    replacing: usize,
    refreshes: usize,
    revocations: usize,
}

/// A code, and what it was given for.
struct Code {
    account: GoogleAccount,
    redirect_uri: String,
    challenge: String,
    scopes: BTreeSet<String>,
}

impl FakeGoogle {
    /// Serves on a free port of localhost.
    pub async fn start() -> Self {
        let client = GoogleClient {
            client_id: "fake-client.apps.googleusercontent.com".to_owned(),
            client_secret: "GOCSPX-fake-client-secret".to_owned(),
        };
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .expect("Binds");
        let url = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Fake {
            client: client.clone(),
            issuer: format!("{url}/google"),
            inner: Mutex::new(Inner::default()),
        });
        let router = Router::new()
            .route("/google/o/oauth2/v2/auth", get(authorize))
            .route("/google/token", post(token))
            .route("/google/revoke", post(revoke))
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

    /// Follows `url`, an authorization URL, as the user's browser would, to
    /// where Google redirects it.
    pub async fn sign_in(url: &str) -> Url {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let response = http.get(url).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::FOUND);
        let location = response.headers()[header::LOCATION].to_str().unwrap();
        Url::parse(location).unwrap()
    }

    /// Grants the client `scopes` of `account`, as a sign-in would,
    /// returning the grant's refresh token.
    pub fn grant(&self, account: &GoogleAccount, scopes: &[&str]) -> String {
        let mut inner = self.state.inner.lock().unwrap();
        let subject = &account.subject;
        let granted = inner.granted.entry(subject.clone()).or_default();
        granted.extend(scopes.iter().map(|scope| scope.to_string()));
        inner.mint("1//", subject)
    }

    /// Has the next authorizations do as `consent` says.
    pub fn consent(&self, consent: Consent) {
        self.state.inner.lock().unwrap().consent = Some(consent);
    }

    /// Gives access tokens that last `secs` seconds.
    pub fn set_expires_in(&self, secs: u64) {
        self.state.inner.lock().unwrap().expires_in = Some(secs);
    }

    /// Replaces the refresh token at each of the next `refreshes`
    /// refreshes, ending the old one, as Microsoft does.
    pub fn replace_refresh_tokens(&self, refreshes: usize) {
        self.state.inner.lock().unwrap().replacing = refreshes;
    }

    /// Ends every grant of the account `subject`, as its user would in
    /// their Google Account.
    pub fn revoke_account(&self, subject: &str) {
        self.state.inner.lock().unwrap().revoke(subject);
    }

    /// Whether `token` still works.
    pub fn is_live(&self, token: &str) -> bool {
        self.state.inner.lock().unwrap().tokens.contains_key(token)
    }

    /// How many refreshes it answered.
    pub fn refreshes(&self) -> usize {
        self.state.inner.lock().unwrap().refreshes
    }

    /// How many revocations it answered.
    pub fn revocations(&self) -> usize {
        self.state.inner.lock().unwrap().revocations
    }
}

impl GoogleAccount {
    pub fn new(subject: &str, address: &str) -> Self {
        Self {
            subject: subject.to_owned(),
            address: address.to_owned(),
        }
    }
}

impl Drop for FakeGoogle {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Inner {
    fn mint(&mut self, prefix: &str, subject: &str) -> String {
        let token = format!(
            "{prefix}{}",
            hex::encode(&SysRng::new().gen_bytes::<24>())
        );
        self.tokens.insert(token.clone(), subject.to_owned());
        token
    }

    /// Ends every grant of the account `subject`.
    fn revoke(&mut self, subject: &str) {
        self.tokens.retain(|_, of| of != subject);
        self.granted.remove(subject);
    }
}

/// An OAuth error, as Google's token endpoint answers it.
fn oauth_error(status: StatusCode, error: &str, description: &str) -> Response {
    let body = json!({ "error": error, "error_description": description });
    (status, Json(body)).into_response()
}

/// Asks the user as the test's consent says, and redirects to the client's
/// `redirect_uri` with a code, or with `access_denied`. A request Google
/// would refuse gets a page that says so, as Google shows one.
async fn authorize(
    State(fake): State<Arc<Fake>>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Response {
    let param = |name: &str| query.get(name).map(String::as_str);
    let refused = |why: &str| {
        (StatusCode::BAD_REQUEST, format!("Error 400: {why}")).into_response()
    };
    if param("client_id") != Some(&fake.client.client_id) {
        return refused("invalid_client");
    }
    let Some(redirect_uri) = param("redirect_uri") else {
        return refused("redirect_uri_mismatch");
    };
    if param("response_type") != Some("code")
        || param("code_challenge_method") != Some("S256")
    {
        return refused("invalid_request");
    }
    let (Some(challenge), Some(scope)) =
        (param("code_challenge"), param("scope"))
    else {
        return refused("invalid_request");
    };
    let Ok(mut redirect) = Url::parse(redirect_uri) else {
        return refused("redirect_uri_mismatch");
    };

    let mut inner = fake.inner.lock().unwrap();
    let Some(consent) = inner.consent.clone() else {
        return refused("the test gave no consent");
    };
    let mut pairs = redirect.query_pairs_mut();
    if let Some(state) = param("state") {
        pairs.append_pair("state", state);
    }
    match consent {
        Consent::Deny => {
            pairs.append_pair("error", "access_denied");
        }
        Consent::Give { account, unticked } => {
            let mut scopes = scope
                .split(' ')
                .filter(|scope| !unticked.iter().any(|u| u == scope))
                .map(str::to_owned)
                .collect::<BTreeSet<_>>();
            if param("include_granted_scopes") == Some("true") {
                let granted = inner.granted.get(&account.subject);
                scopes.extend(granted.into_iter().flatten().cloned());
            }
            let code =
                format!("4/{}", hex::encode(&SysRng::new().gen_bytes::<16>()));
            let joined = scopes.iter().cloned().collect::<Vec<_>>().join(" ");
            pairs
                .append_pair("code", &code)
                .append_pair("scope", &joined);
            let code_of = Code {
                account,
                redirect_uri: redirect_uri.to_owned(),
                challenge: challenge.to_owned(),
                scopes,
            };
            inner.codes.insert(code, code_of);
        }
    }
    drop(pairs);
    let location = String::from(redirect);
    (StatusCode::FOUND, [(header::LOCATION, location)]).into_response()
}

/// Redeems a code, with its verifier, or a refresh token, for tokens: the
/// client's id and secret must be its own.
async fn token(
    State(fake): State<Arc<Fake>>,
    Form(form): Form<BTreeMap<String, String>>,
) -> Response {
    let param = |name: &str| form.get(name).map(String::as_str);
    if param("client_id") != Some(&fake.client.client_id)
        || param("client_secret") != Some(&fake.client.client_secret)
    {
        return oauth_error(
            StatusCode::UNAUTHORIZED,
            "invalid_client",
            "Unauthorized",
        );
    }
    let mut inner = fake.inner.lock().unwrap();
    let expires_in = inner.expires_in.unwrap_or(3599);
    match param("grant_type") {
        Some("authorization_code") => {
            let code = param("code").unwrap_or_default();
            let Some(code) = inner.codes.remove(code) else {
                let why = "Malformed auth code.";
                return oauth_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_grant",
                    why,
                );
            };
            if param("redirect_uri") != Some(&code.redirect_uri) {
                let why = "Bad Request";
                return oauth_error(
                    StatusCode::BAD_REQUEST,
                    "redirect_uri_mismatch",
                    why,
                );
            }
            let verifier = param("code_verifier").unwrap_or_default();
            let digest = sha256::digest(verifier.as_bytes());
            if URL_SAFE_NO_PAD.encode(digest.as_slice()) != code.challenge {
                let why = "Invalid code verifier.";
                return oauth_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_grant",
                    why,
                );
            }

            let subject = &code.account.subject;
            inner.granted.insert(subject.clone(), code.scopes.clone());
            let refresh_token = inner.mint("1//", subject);
            let access_token = inner.mint("ya29.", subject);
            let id_token = id_token(&fake, &code.account);
            let scope = code.scopes.into_iter().collect::<Vec<_>>().join(" ");
            Json(json!({
                "access_token": access_token,
                "expires_in": expires_in,
                "refresh_token": refresh_token,
                "scope": scope,
                "token_type": "Bearer",
                "id_token": id_token,
            }))
            .into_response()
        }
        Some("refresh_token") => {
            let refresh_token = param("refresh_token").unwrap_or_default();
            let Some(subject) = inner.tokens.get(refresh_token).cloned() else {
                let why = "Token has been expired or revoked.";
                return oauth_error(
                    StatusCode::BAD_REQUEST,
                    "invalid_grant",
                    why,
                );
            };
            inner.refreshes += 1;
            let access_token = inner.mint("ya29.", &subject);
            let granted = inner.granted.get(&subject).into_iter().flatten();
            let scope = granted.cloned().collect::<Vec<_>>().join(" ");
            let mut tokens = json!({
                "access_token": access_token,
                "expires_in": expires_in,
                "scope": scope,
                "token_type": "Bearer",
            });
            if inner.replacing > 0 {
                inner.replacing -= 1;
                inner.tokens.remove(refresh_token);
                tokens["refresh_token"] = json!(inner.mint("1//", &subject));
            }
            Json(tokens).into_response()
        }
        _ => oauth_error(
            StatusCode::BAD_REQUEST,
            "unsupported_grant_type",
            "Invalid grant_type",
        ),
    }
}

/// Revokes a token, refresh or access, which ends every grant of its
/// account. Google takes it in the query too, which `lexebot` doesn't use.
async fn revoke(
    State(fake): State<Arc<Fake>>,
    Form(form): Form<BTreeMap<String, String>>,
) -> Response {
    let mut inner = fake.inner.lock().unwrap();
    let token = form.get("token");
    let subject = token.and_then(|token| inner.tokens.get(token).cloned());
    let Some(subject) = subject else {
        let why = "Token expired or revoked";
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_token", why);
    };
    inner.revoke(&subject);
    inner.revocations += 1;
    StatusCode::OK.into_response()
}

/// An ID token for `account`, unsigned, as `lexebot` checks no signature
/// of a token straight from the token endpoint.
fn id_token(fake: &Fake, account: &GoogleAccount) -> String {
    let now = time::now_secs();
    let header = json!({ "alg": "RS256", "kid": "fake", "typ": "JWT" });
    let claims = json!({
        "iss": fake.issuer,
        "azp": fake.client.client_id,
        "aud": fake.client.client_id,
        "sub": account.subject,
        "email": account.address,
        "email_verified": true,
        "iat": now,
        "exp": now + 3600,
    });
    let encode = |value: serde_json::Value| {
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&value).unwrap())
    };
    let signature = URL_SAFE_NO_PAD.encode(b"fake");
    format!("{}.{}.{signature}", encode(header), encode(claims))
}
