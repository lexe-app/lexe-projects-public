//! A fake of Microsoft, in process: the identity platform's authorization
//! code flow with PKCE for a public client, after the pages that
//! `connections::microsoft` lists. Authorization redirects at once as the
//! test's consent says; the token endpoint takes a code with its verifier,
//! or a refresh token, from a client that sends no secret, and answers a
//! new refresh token at every refresh, the old one living on, as
//! Microsoft's do. Its errors are in the shape the flow's page shows. Graph
//! holds each account's mail ([`outlook`]) and calendars ([`calendar`]),
//! checking the bearer token and its scopes, answering Graph's own 401 and 403,
//! and failing the next call as a test says ([`GraphFailure`]). Its routes are
//! under `/microsoft`, Microsoft's paths after it, as a config's `connect_url`
//! puts them.

#![allow(clippy::result_large_err)] // A handler's error is its answer

use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use axum::{
    Form, Json, Router,
    extract::{Query, Request, State},
    http::{Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use jiff::Timestamp;
use lexe_bot_core::api::MicrosoftClient;
use lexe_byte_array::ByteArray;
use lexe_crypto::rng::{RngExt, SysRng};
use lexe_hex::hex;
use lexe_sha256::sha256;
use reqwest::Url;
use serde_json::{Value, json};
use tokio::{net::TcpListener, task::JoinHandle};

use self::{
    calendar::FakeCalendars,
    onedrive::Drives,
    outlook::{FakeOutlook, Upload},
};
use crate::time;

pub mod calendar;
pub mod onedrive;
pub mod outlook;

/// How many items a page holds unless `$top` says, and the most it may.
const PAGE: usize = 10;
const MAX_PAGE: usize = 1000;

/// The fake, serving until dropped.
pub struct FakeMicrosoft {
    /// `http://127.0.0.1:<port>`: a config's `connect_url`.
    pub url: String,
    /// The one client it knows, which `home/start` gives.
    pub client: MicrosoftClient,
    state: Arc<Fake>,
    server: JoinHandle<()>,
}

/// An account at Microsoft.
#[derive(Clone, Debug)]
pub struct MicrosoftAccount {
    /// Its tenant: its organisation's, or [`Self::CONSUMERS`].
    pub tenant: String,
    /// Its id in its tenant, the ID token's `oid`.
    pub id: String,
    pub address: String,
    /// Whether its ID token has an `email`, which a work account's may
    /// not, so that only `preferred_username` says its address.
    pub email: bool,
}

/// What the user does at Microsoft's sign-in and consent.
#[derive(Clone, Debug)]
pub enum Consent {
    /// Signs in as `account` and consents to every scope asked.
    Give(MicrosoftAccount),
    /// Comes back with the OAuth `error`, as one who says no, or whose
    /// organisation must approve the app first.
    Refuse(&'static str),
}

/// A call to Graph, as the fake took it.
#[derive(Clone, Debug)]
pub struct GraphCall {
    pub method: Method,
    /// Its path after `/v1.0/me/`, as sent.
    pub path: String,
    pub query: Vec<(String, String)>,
}

/// How the fake fails a call to Graph.
#[derive(Clone, Copy, Debug)]
pub enum GraphFailure {
    /// Throttles it, doing nothing, as Graph's page on throttling shows.
    Throttle { retry_after: u64 },
    /// Refuses it with `status` and Graph's error `code` and `message`,
    /// doing nothing.
    Refuse {
        status: StatusCode,
        code: &'static str,
        message: &'static str,
    },
    /// Does it, and answers a 503, as a server failing after the fact.
    Failing,
}

/// How the token endpoint spells the scopes it gave.
#[derive(Copy, Clone, Debug)]
pub enum Spelling {
    /// As asked, such as `Mail.ReadWrite`, as Graph's tutorials show.
    Short,
    /// In full, lowercase, such as
    /// `https://graph.microsoft.com/mail.readwrite`, as the flow's page
    /// shows.
    Full,
}

struct Fake {
    client: MicrosoftClient,
    /// Its URL, then `/microsoft`: an ID token's `iss` begins with it.
    base: String,
    inner: Mutex<Inner>,
}

struct Inner {
    /// What the next authorization does.
    consent: Option<Consent>,
    spelling: Spelling,
    /// The codes not redeemed yet.
    codes: BTreeMap<String, Code>,
    /// Each live token's account, by key: refresh and access tokens.
    tokens: BTreeMap<String, String>,
    /// Each account, by key.
    accounts: BTreeMap<String, MicrosoftAccount>,
    /// The scopes each account gave the client, so far, by key.
    granted: BTreeMap<String, BTreeSet<String>>,
    redemptions: usize,
    refreshes: usize,
    /// Each account's mail, by key.
    mailboxes: BTreeMap<String, FakeOutlook>,
    /// Each account's calendars, by key.
    calendars: BTreeMap<String, FakeCalendars>,
    drives: Drives,
    /// Each upload session not done, by id.
    uploads: BTreeMap<String, Upload>,
    /// Each call to Graph so far.
    calls: Vec<GraphCall>,
    /// How the next call to Graph whose method and path hold each pattern
    /// fails, in the order the test said.
    failing: Vec<(String, GraphFailure)>,
    /// The error code the token endpoint refuses everything with, if any.
    refusing: Option<String>,
}

/// A handler's answer, or Graph's refusal.
type Answer = Result<Response, Response>;

/// The account that a call to Graph is for, by key, and the call.
#[derive(Clone)]
struct Caller {
    key: String,
    call: GraphCall,
}

/// A code, and what it was given for.
struct Code {
    key: String,
    redirect_uri: String,
    challenge: String,
}

impl FakeMicrosoft {
    /// Serves on a free port of localhost.
    pub async fn start() -> Self {
        let client = MicrosoftClient {
            client_id: "00001111-aaaa-2222-bbbb-3333cccc4444".to_owned(),
        };
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .expect("Binds");
        let url = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Fake {
            client: client.clone(),
            base: format!("{url}/microsoft"),
            inner: Mutex::new(Inner {
                consent: None,
                spelling: Spelling::Short,
                codes: BTreeMap::new(),
                tokens: BTreeMap::new(),
                accounts: BTreeMap::new(),
                granted: BTreeMap::new(),
                redemptions: 0,
                refreshes: 0,
                mailboxes: BTreeMap::new(),
                calendars: BTreeMap::new(),
                drives: Drives::default(),
                uploads: BTreeMap::new(),
                calls: Vec::new(),
                failing: Vec::new(),
                refusing: None,
            }),
        });
        let oauth = "/microsoft/common/oauth2/v2.0";
        let graph = middleware::from_fn_with_state(state.clone(), graph);
        let router = Router::new()
            .route(&format!("{oauth}/authorize"), get(authorize))
            .route(&format!("{oauth}/token"), post(token))
            .merge(outlook::routes().layer(graph.clone()))
            .merge(outlook::uploads())
            .merge(onedrive::routes().layer(graph.clone()))
            .merge(onedrive::downloads())
            .merge(calendar::routes().layer(graph))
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
    /// where Microsoft redirects it.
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

    /// Has the next authorizations do as `consent` says.
    pub fn consent(&self, consent: Consent) {
        self.state.inner.lock().unwrap().consent = Some(consent);
    }

    /// Grants the client `scopes` of `account`, as a sign-in would,
    /// returning the grant's refresh token.
    pub fn grant(&self, account: &MicrosoftAccount, scopes: &[&str]) -> String {
        let mut inner = self.state.inner.lock().unwrap();
        let key = account.key();
        inner.accounts.insert(key.clone(), account.clone());
        let granted = inner.granted.entry(key.clone()).or_default();
        granted.extend(scopes.iter().map(|scope| scope.to_string()));
        inner.mint("M.C5", &key)
    }

    /// A new access token for `account`, as a refresh would give.
    pub fn access_token(&self, account: &MicrosoftAccount) -> String {
        let mut inner = self.state.inner.lock().unwrap();
        inner.mint("EwA", &account.key())
    }

    /// Has the token endpoint refuse every request with `error`, as a 400.
    pub fn refuse_tokens(&self, error: &str) {
        self.state.inner.lock().unwrap().refusing = Some(error.to_owned());
    }

    /// Has the next call to Graph whose method and path hold `call`, such
    /// as `POST messages`, fail as `failure` says.
    pub fn fail_next(&self, call: &str, failure: GraphFailure) {
        let mut inner = self.state.inner.lock().unwrap();
        inner.failing.push((call.to_owned(), failure));
    }

    /// Each call to Graph so far.
    pub fn calls(&self) -> Vec<GraphCall> {
        self.state.inner.lock().unwrap().calls.clone()
    }

    /// Has the token endpoint spell the scopes it gave as `spelling` says.
    pub fn spell_scopes(&self, spelling: Spelling) {
        self.state.inner.lock().unwrap().spelling = spelling;
    }

    /// Ends every grant of `account`, as its user would, taking access
    /// away at Microsoft.
    pub fn revoke_account(&self, account: &MicrosoftAccount) {
        let mut inner = self.state.inner.lock().unwrap();
        let key = account.key();
        inner.tokens.retain(|_, of| *of != key);
        inner.granted.remove(&key);
    }

    /// Whether `token` still works.
    pub fn is_live(&self, token: &str) -> bool {
        self.state.inner.lock().unwrap().tokens.contains_key(token)
    }

    /// Ends `token`, as when it expires.
    pub fn expire(&self, token: &str) {
        self.state.inner.lock().unwrap().tokens.remove(token);
    }

    /// How many codes it was asked to redeem.
    pub fn redemptions(&self) -> usize {
        self.state.inner.lock().unwrap().redemptions
    }

    /// How many refreshes it answered.
    pub fn refreshes(&self) -> usize {
        self.state.inner.lock().unwrap().refreshes
    }
}

impl MicrosoftAccount {
    /// The tenant of every personal account.
    pub const CONSUMERS: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";

    /// A personal account, such as an Outlook.com one, whose ID token has
    /// its `email`.
    pub fn personal(id: &str, address: &str) -> Self {
        Self {
            tenant: Self::CONSUMERS.to_owned(),
            id: id.to_owned(),
            address: address.to_owned(),
            email: true,
        }
    }

    /// A work or school account of `tenant`, whose ID token has no
    /// `email`.
    pub fn work(tenant: &str, id: &str, address: &str) -> Self {
        Self {
            tenant: tenant.to_owned(),
            id: id.to_owned(),
            address: address.to_owned(),
            email: false,
        }
    }

    /// Its connection's subject, which the fake keys it by.
    pub fn key(&self) -> String {
        format!("{}/{}", self.tenant, self.id)
    }
}

impl GraphCall {
    /// Its query's `name`, if it has one.
    pub fn param(&self, name: &str) -> Option<&str> {
        let found = self.query.iter().find(|(key, _)| key == name);
        found.map(|(_, value)| value.as_str())
    }

    /// The scopes it needs one of.
    fn needs(&self) -> &'static [&'static str] {
        let calendar = self.path.starts_with("calendar");
        let drive = self.path.starts_with("drive");
        match self.method {
            Method::GET if drive => &["Files.Read", "Files.ReadWrite"],
            _ if drive => &["Files.ReadWrite.AppFolder", "Files.ReadWrite"],
            Method::GET if calendar =>
                &["Calendars.Read", "Calendars.ReadWrite"],
            _ if calendar => &["Calendars.ReadWrite"],
            Method::POST if self.path.ends_with("/send") => &["Mail.Send"],
            Method::GET => &["Mail.Read", "Mail.ReadWrite"],
            _ => &["Mail.ReadWrite"],
        }
    }
}

impl Drop for FakeMicrosoft {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Fake {
    /// Records `call`, which `token` bears, and checks the token: its
    /// account's key, and how the call is to fail, if the test said; else
    /// Graph's 401 or 403.
    fn check(
        &self,
        call: &GraphCall,
        token: Option<&str>,
    ) -> Result<(String, Option<GraphFailure>), Response> {
        let mut inner = self.inner.lock().unwrap();
        inner.calls.push(call.clone());
        let token = token.filter(|token| token.starts_with("EwA"));
        let Some(key) = token.and_then(|t| inner.tokens.get(t)).cloned() else {
            let why = "Access token has expired or is not yet valid.";
            let code = "InvalidAuthenticationToken";
            return Err(graph_error(StatusCode::UNAUTHORIZED, code, why));
        };
        let granted = inner.granted.get(&key);
        let mut needed = call.needs().iter();
        if !needed.any(|scope| granted.is_some_and(|g| g.contains(*scope))) {
            let why = "Access is denied. Check credentials and try again.";
            let code = match call.path.starts_with("drive") {
                true => "accessDenied",
                false => "ErrorAccessDenied",
            };
            return Err(graph_error(StatusCode::FORBIDDEN, code, why));
        }
        let what = format!("{} {}", call.method, call.path);
        let failing =
            inner.failing.iter().position(|(of, _)| what.contains(of));
        let failure = failing.map(|i| inner.failing.remove(i).1);
        Ok((key, failure))
    }
}

impl Inner {
    fn mint(&mut self, prefix: &str, key: &str) -> String {
        let token = format!(
            "{prefix}{}",
            hex::encode(&SysRng::new().gen_bytes::<24>())
        );
        self.tokens.insert(token.clone(), key.to_owned());
        token
    }

    /// The scopes that `key`'s account gave, spelled as the test says.
    fn scope(&self, key: &str) -> String {
        let granted = self.granted.get(key).into_iter().flatten();
        let spelled = granted.map(|scope| match self.spelling {
            Spelling::Short => scope.clone(),
            Spelling::Full =>
                format!("https://graph.microsoft.com/{}", scope.to_lowercase()),
        });
        // The OpenID scopes asked come back too, but not `offline_access`.
        let openid = ["openid", "profile", "email"].map(str::to_owned);
        spelled.chain(openid).collect::<Vec<_>>().join(" ")
    }
}

/// Takes a call to Graph: records it, and lets it on, as the test says it
/// fails if it does, if its token is live and grants a scope it needs.
async fn graph(
    State(fake): State<Arc<Fake>>,
    mut request: Request,
    next: Next,
) -> Response {
    let uri = request.uri();
    let path = uri.path().strip_prefix("/microsoft/v1.0/me/");
    let query = format!("http://fake/?{}", uri.query().unwrap_or_default());
    let query = Url::parse(&query).expect("A query parses");
    let call = GraphCall {
        method: request.method().clone(),
        path: path.unwrap_or_default().to_owned(),
        query: query
            .query_pairs()
            .map(|(k, v)| (k.into(), v.into()))
            .collect(),
    };
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let (key, failure) = match fake.check(&call, token) {
        Ok(checked) => checked,
        Err(response) => return response,
    };
    request.extensions_mut().insert(Caller { key, call });
    match failure {
        None => next.run(request).await,
        Some(GraphFailure::Throttle { retry_after }) => throttled(retry_after),
        Some(GraphFailure::Refuse {
            status,
            code,
            message,
        }) => graph_error(status, code, message),
        Some(GraphFailure::Failing) => {
            next.run(request).await;
            let status = StatusCode::SERVICE_UNAVAILABLE;
            let why = "The service is temporarily unavailable.";
            graph_error(status, "serviceNotAvailable", why)
        }
    }
}

/// Graph's error for a call with `status`, as its page on errors shows one.
fn graph_error(status: StatusCode, code: &str, message: &str) -> Response {
    let date = Timestamp::now().strftime("%Y-%m-%dT%H:%M:%S").to_string();
    let error = json!({
        "code": code,
        "message": message,
        "innerError": {
            "date": date,
            "request-id": "2a4f1c3e-7b8d-4e6f-9a0b-1c2d3e4f5a6b",
            "client-request-id": "2a4f1c3e-7b8d-4e6f-9a0b-1c2d3e4f5a6b",
        },
    });
    (status, Json(json!({ "error": error }))).into_response()
}

/// Graph's answer to a call it throttles, as its page on throttling shows
/// one.
fn throttled(retry_after: u64) -> Response {
    let date = Timestamp::now().strftime("%Y-%m-%dT%H:%M:%S").to_string();
    let error = json!({
        "code": "TooManyRequests",
        "innerError": {
            "code": "429",
            "date": date,
            "message": "Please retry after",
            "request-id": "94fb3b52-452a-4535-a601-69e0a90e3aa2",
            "status": "429",
        },
        "message": "Please retry again later.",
    });
    let retry_after = [(header::RETRY_AFTER, retry_after.to_string())];
    let body = Json(json!({ "error": error }));
    (StatusCode::TOO_MANY_REQUESTS, retry_after, body).into_response()
}

/// `value`, of type `kind`, with only the properties that `call`'s
/// `$select` names, and its id and annotations; or Graph's refusal of a
/// property the type doesn't have.
fn select(
    call: &GraphCall,
    mut value: Value,
    kind: &str,
) -> Result<Value, Response> {
    let Some(select) = call.param("$select") else {
        return Ok(value);
    };
    let names = select.split(',').map(str::trim).collect::<Vec<_>>();
    let object = value.as_object_mut().unwrap();
    if let Some(name) = names.iter().find(|n| !object.contains_key(**n)) {
        let why = format!(
            "Could not find a property named '{name}' on type \
             'microsoft.graph.{kind}'."
        );
        return Err(bad_request(&why));
    }
    object.retain(|key, _| {
        key.starts_with('@') || key == "id" || names.contains(&&**key)
    });
    Ok(value)
}

/// The page of `items` that `call`'s `$top` and `$skip` ask, linking
/// to the next if more are left.
fn page(fake: &Fake, call: &GraphCall, items: Vec<Value>) -> Answer {
    let number = |name: &str, default: usize| match call.param(name) {
        None => Ok(default),
        Some(value) => value
            .parse::<usize>()
            .map_err(|_| bad_request(&format!("Invalid {name}"))),
    };
    let (top, skip) = (number("$top", PAGE)?, number("$skip", 0)?);
    if !(1..=MAX_PAGE).contains(&top) {
        return Err(bad_request("Invalid $top"));
    }
    let more = items.len() > skip + top;
    let items = items.into_iter().skip(skip).take(top);
    let context = format!("{}/v1.0/$metadata#Collection", fake.base);
    let mut page = json!({
        "@odata.context": context,
        "value": items.collect::<Vec<_>>(),
    });
    if more {
        let next = format!("{}/v1.0/me/{}", fake.base, call.path);
        let mut next = Url::parse(&next).unwrap();
        let query = call.query.iter().filter(|(key, _)| key != "$skip");
        next.query_pairs_mut()
            .extend_pairs(query)
            .append_pair("$skip", &(skip + top).to_string());
        page["@odata.nextLink"] = json!(next.as_str());
    }
    Ok(Json(page).into_response())
}

/// Graph's answer to an id it doesn't have.
fn not_found() -> Response {
    let why = "The specified object was not found in the store.";
    graph_error(StatusCode::NOT_FOUND, "ErrorItemNotFound", why)
}

/// Graph's answer to a request it can't take, as `why` says.
fn bad_request(why: &str) -> Response {
    graph_error(StatusCode::BAD_REQUEST, "badRequest", why)
}

/// A new id, as Graph's look: `prefix`, then base64.
fn new_id(prefix: &str) -> String {
    let id = URL_SAFE_NO_PAD.encode(SysRng::new().gen_bytes::<24>());
    format!("{prefix}{id}")
}

/// Microsoft's OAuth error, as the flow's page shows one: `code` is the
/// `AADSTS` number its description begins with.
fn oauth_error(error: &str, code: u32, description: &str) -> Response {
    let now = Timestamp::now().strftime("%Y-%m-%d %H:%M:%SZ").to_string();
    let trace = "255d1aef-8c98-452f-ac51-23d051240864";
    let correlation = "fb3d2015-bc17-4bb9-bb85-30c5cf1aaaa7";
    let body = json!({
        "error": error,
        "error_description": format!(
            "AADSTS{code}: {description}\r\nTrace ID: {trace}\r\n\
             Correlation ID: {correlation}\r\nTimestamp: {now}"
        ),
        "error_codes": [code],
        "timestamp": now,
        "trace_id": trace,
        "correlation_id": correlation,
        "error_uri":
            format!("https://login.microsoftonline.com/error?code={code}"),
    });
    (StatusCode::BAD_REQUEST, Json(body)).into_response()
}

/// Asks the user as the test's consent says, and redirects to the client's
/// `redirect_uri` with a code, or with the error the consent says. A
/// request Microsoft would refuse gets a page that says so, as Microsoft
/// shows one.
async fn authorize(
    State(fake): State<Arc<Fake>>,
    Query(query): Query<BTreeMap<String, String>>,
) -> Response {
    let param = |name: &str| query.get(name).map(String::as_str);
    let refused = |code: u32| {
        let why = format!(
            "Sorry, but we're having trouble signing you in. \
                           AADSTS{code}"
        );
        (StatusCode::BAD_REQUEST, why).into_response()
    };
    if param("client_id") != Some(&fake.client.client_id) {
        return refused(700016);
    }
    let Some(redirect_uri) = param("redirect_uri") else {
        return refused(900144);
    };
    if param("response_type") != Some("code")
        || param("response_mode").is_some_and(|mode| mode != "query")
        || param("code_challenge_method") != Some("S256")
    {
        return refused(900144);
    }
    let (Some(challenge), Some(scope)) =
        (param("code_challenge"), param("scope"))
    else {
        return refused(900144);
    };
    let Ok(mut redirect) = Url::parse(redirect_uri) else {
        return refused(50011);
    };

    let mut inner = fake.inner.lock().unwrap();
    let Some(consent) = inner.consent.clone() else {
        return (StatusCode::BAD_REQUEST, "The test gave no consent")
            .into_response();
    };
    let mut pairs = redirect.query_pairs_mut();
    match consent {
        Consent::Refuse(error) => {
            let description = "AADSTS65004: User declined to consent to \
                               access the app.";
            pairs
                .append_pair("error", error)
                .append_pair("error_description", description);
        }
        Consent::Give(account) => {
            // What the user consents to adds to what they gave before.
            let key = account.key();
            let scopes = scope.split(' ').filter(|scope| {
                !["openid", "profile", "email", "offline_access"]
                    .contains(scope)
            });
            let granted = inner.granted.entry(key.clone()).or_default();
            granted.extend(scopes.map(str::to_owned));
            inner.accounts.insert(key.clone(), account);
            let code = format!(
                "0.ARoA{}",
                hex::encode(&SysRng::new().gen_bytes::<16>())
            );
            pairs.append_pair("code", &code);
            let code_of = Code {
                key,
                redirect_uri: redirect_uri.to_owned(),
                challenge: challenge.to_owned(),
            };
            inner.codes.insert(code, code_of);
        }
    }
    if let Some(state) = param("state") {
        pairs.append_pair("state", state);
    }
    drop(pairs);
    let location = String::from(redirect);
    (StatusCode::FOUND, [(header::LOCATION, location)]).into_response()
}

/// Redeems a code, with its verifier, or a refresh token, for tokens: the
/// client's id must be its own, and it may send no secret.
async fn token(
    State(fake): State<Arc<Fake>>,
    Form(form): Form<BTreeMap<String, String>>,
) -> Response {
    let param = |name: &str| form.get(name).map(String::as_str);
    if param("client_id") != Some(&fake.client.client_id) {
        let why = "Application not found in the directory.";
        return oauth_error("unauthorized_client", 700016, why);
    }
    if form.contains_key("client_secret") {
        let why = "Client is public so neither 'client_assertion' nor \
                   'client_secret' should be presented.";
        return oauth_error("invalid_client", 700025, why);
    }
    let mut inner = fake.inner.lock().unwrap();
    if let Some(error) = &inner.refusing {
        return oauth_error(error, 70000, "Refused, as the test asked");
    }
    let key = match param("grant_type") {
        Some("authorization_code") => {
            inner.redemptions += 1;
            let code = param("code").unwrap_or_default();
            let Some(code) = inner.codes.remove(code) else {
                let why = "The provided authorization code or refresh \
                           token has expired due to inactivity.";
                return oauth_error("invalid_grant", 70008, why);
            };
            if param("redirect_uri") != Some(&code.redirect_uri) {
                let why = "The redirect URI isn't the authorization's.";
                return oauth_error("invalid_grant", 70000, why);
            }
            let verifier = param("code_verifier").unwrap_or_default();
            let digest = sha256::digest(verifier.as_bytes());
            if URL_SAFE_NO_PAD.encode(digest.as_slice()) != code.challenge {
                let why = "The Code_Verifier does not match the \
                           code_challenge supplied in the authorization \
                           request.";
                return oauth_error("invalid_grant", 501481, why);
            }
            code.key
        }
        Some("refresh_token") => {
            let refresh_token = param("refresh_token").unwrap_or_default();
            let Some(key) = inner.tokens.get(refresh_token).cloned() else {
                let why = "The refresh token has expired due to inactivity.";
                return oauth_error("invalid_grant", 700082, why);
            };
            inner.refreshes += 1;
            key
        }
        _ => {
            let why = "The provided value for the input parameter \
                       'grant_type' isn't valid.";
            return oauth_error("unsupported_grant_type", 70003, why);
        }
    };
    let mut tokens = json!({
        "token_type": "Bearer",
        "scope": inner.scope(&key),
        "expires_in": 3599,
        "ext_expires_in": 3599,
        "access_token": inner.mint("EwA", &key),
        "refresh_token": inner.mint("M.C5", &key),
    });
    if param("grant_type") == Some("authorization_code") {
        let account = &inner.accounts[&key];
        tokens["id_token"] = json!(id_token(&fake, account));
    }
    Json(tokens).into_response()
}

/// A v2.0 ID token for `account`, unsigned, as `lexebot` checks no
/// signature of a token straight from the token endpoint.
fn id_token(fake: &Fake, account: &MicrosoftAccount) -> String {
    let now = time::now_secs();
    let header = json!({ "typ": "JWT", "alg": "RS256", "kid": "fake" });
    // `sub` is the account's for this app alone.
    let sub = sha256::digest(account.key().as_bytes());
    let mut claims = json!({
        "ver": "2.0",
        "iss": format!("{}/{}/v2.0", fake.base, account.tenant),
        "sub": URL_SAFE_NO_PAD.encode(&sub.as_slice()[..16]),
        "aud": fake.client.client_id,
        "exp": now + 3600,
        "iat": now,
        "nbf": now,
        "name": "Ada Lovelace",
        "preferred_username": account.address,
        "oid": account.id,
        "tid": account.tenant,
    });
    if account.email {
        claims["email"] = json!(account.address);
    }
    let encode = |value: Value| {
        URL_SAFE_NO_PAD.encode(serde_json::to_vec(&value).unwrap())
    };
    let signature = URL_SAFE_NO_PAD.encode(b"fake");
    format!("{}.{}.{signature}", encode(header), encode(claims))
}
