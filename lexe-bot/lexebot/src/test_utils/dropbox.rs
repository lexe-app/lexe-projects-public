//! A fake of Dropbox, in process: its OAuth, after its OAuth guide, for a
//! public client with PKCE (S256), and the part of its files API that
//! `lexebot` calls, after its HTTP documentation, over files kept in
//! memory per account. Authorization redirects at once as the test's
//! consent says, and gives a refresh token only for offline access;
//! revocation ends the token's grant. Every call checks the bearer token
//! and its scopes, answering Dropbox's own 401 and 409. Its routes are
//! under `/dropbox`, the paths of both of Dropbox's API hosts after it, as
//! a config's `connect_url` puts them.

#![allow(clippy::result_large_err)] // A handler's error is its answer

use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use axum::{
    Form, Json, Router,
    body::Bytes,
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

/// A file or a folder of an account's.
#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    /// Its path, from `/`, as cased.
    pub path: String,
    /// `None` for a folder.
    pub data: Option<Vec<u8>>,
    /// False for a file that only an export fetches.
    pub downloadable: bool,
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
    /// Each account's files and folders, by id.
    entries: BTreeMap<String, Vec<Entry>>,
    revocations: usize,
    /// Each call to the API: its path.
    calls: Vec<String>,
    /// The id the next upload's answer gives in place of the file's.
    upload_id: Option<String>,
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

    /// An access token for `scopes` of `account`, as a refresh gives one.
    pub fn access_token(
        &self,
        account: &DropboxAccount,
        scopes: &[&str],
    ) -> String {
        let mut inner = self.state.inner.lock().unwrap();
        inner
            .emails
            .insert(account.id.clone(), account.email.clone());
        let scopes = scopes.iter().map(|s| s.to_string()).collect();
        inner.mint(&account.id, scopes, false).0
    }

    /// Adds a file at `path`, with its folders, to `account`'s, returning
    /// its id.
    pub fn add_file(
        &self,
        account: &DropboxAccount,
        path: &str,
        data: &[u8],
    ) -> String {
        let mut inner = self.state.inner.lock().unwrap();
        inner.add(&account.id, path, Some(data.to_vec()))
    }

    /// Adds a file at `path` that only an export fetches.
    pub fn add_export_only(
        &self,
        account: &DropboxAccount,
        path: &str,
    ) -> String {
        let mut inner = self.state.inner.lock().unwrap();
        let id = inner.add(&account.id, path, Some(Vec::new()));
        let entries = inner.entries.get_mut(&account.id).unwrap();
        let entry = entries.iter_mut().find(|e| e.id == id).unwrap();
        entry.downloadable = false;
        id
    }

    /// `account`'s files and folders.
    pub fn entries(&self, account: &DropboxAccount) -> Vec<Entry> {
        let inner = self.state.inner.lock().unwrap();
        inner.entries.get(&account.id).cloned().unwrap_or_default()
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

    /// Has the next upload's answer give `id` in place of the file's, as
    /// any provider might.
    pub fn answer_upload_id(&self, id: &str) {
        self.state.inner.lock().unwrap().upload_id = Some(id.to_owned());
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

    /// Adds an entry at `path`, a folder if `data` is `None`, with every
    /// folder above it, returning its id.
    fn add(
        &mut self,
        account: &str,
        path: &str,
        data: Option<Vec<u8>>,
    ) -> String {
        let entries = self.entries.entry(account.to_owned()).or_default();
        let mut at = String::new();
        let parts = path.trim_matches('/').split('/').collect::<Vec<_>>();
        for (i, part) in parts.iter().enumerate() {
            at = format!("{at}/{part}");
            let lower = at.to_lowercase();
            if entries.iter().any(|e| e.path.to_lowercase() == lower) {
                continue;
            }
            let last = i + 1 == parts.len();
            entries.push(Entry {
                id: format!(
                    "id:{}",
                    hex::encode(&SysRng::new().gen_bytes::<8>())
                ),
                path: at.clone(),
                data: if last { data.clone() } else { None },
                downloadable: true,
            });
        }
        let lower = at.to_lowercase();
        let entry = entries.iter().find(|e| e.path.to_lowercase() == lower);
        entry.unwrap().id.clone()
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
    body: Bytes,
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
        "files/download" => "files.content.read",
        "files/upload" => "files.content.write",
        "auth/token/revoke" => "",
        _ => "files.metadata.read",
    };
    if !scope.is_empty() && !grant.scopes.contains(scope) {
        return api_error(StatusCode::UNAUTHORIZED, &["missing_scope"]);
    }

    // The content host's calls take their argument in a header, of ASCII.
    let arg = match call.as_str() {
        "files/download" | "files/upload" => {
            let arg = headers.get("Dropbox-API-Arg").map(|v| v.as_bytes());
            let arg =
                arg.filter(|arg| arg.iter().all(|b| (0x20..0x7f).contains(b)));
            match arg.and_then(|arg| serde_json::from_slice::<Value>(arg).ok())
            {
                Some(arg) => arg,
                None =>
                    return (StatusCode::BAD_REQUEST, "Bad Dropbox-API-Arg")
                        .into_response(),
            }
        }
        _ => serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null),
    };
    let account = grant.account.clone();
    let entries = inner.entries.entry(account.clone()).or_default();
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
        "files/search_v2" | "files/search/continue_v2" => {
            let (query, offset) = match cursor(&arg, "search") {
                Some(cursor) => cursor,
                None => (arg["query"].as_str().unwrap_or("").to_lowercase(), 0),
            };
            let max =
                arg["options"]["max_results"].as_u64().unwrap_or(100) as usize;
            let found = entries.iter().filter(|e| {
                let name =
                    e.path.rsplit('/').next().unwrap_or("").to_lowercase();
                let content = e.data.as_deref().map(String::from_utf8_lossy);
                name.contains(&query)
                    || content
                        .is_some_and(|c| c.to_lowercase().contains(&query))
            });
            let found = found.collect::<Vec<_>>();
            let page = found.iter().skip(offset).take(max);
            let matches = page
                .map(|e| {
                    let found = json!({
                        ".tag": "metadata",
                        "metadata": metadata(e, true),
                    });
                    json!({ "metadata": found })
                })
                .collect::<Vec<_>>();
            let more = found.len() > offset + max;
            let mut answer = json!({ "matches": matches, "has_more": more });
            if more {
                answer["cursor"] =
                    json!(format!("search:{}:{query}", offset + max));
            }
            Json(answer).into_response()
        }
        "files/list_folder" | "files/list_folder/continue" => {
            let (folder, offset) = match cursor(&arg, "list") {
                Some(cursor) => cursor,
                None => match arg["path"].as_str().unwrap_or("") {
                    "" => (String::new(), 0),
                    path => match find(entries, path) {
                        Some(e) if e.data.is_none() =>
                            (e.path.to_lowercase(), 0),
                        Some(_) =>
                            return api_error(
                                StatusCode::CONFLICT,
                                &["path", "not_folder"],
                            ),
                        None =>
                            return api_error(
                                StatusCode::CONFLICT,
                                &["path", "not_found"],
                            ),
                    },
                },
            };
            let limit = arg["limit"].as_u64().unwrap_or(2000) as usize;
            let within = entries.iter().filter(|e| {
                let parent = e.path.rsplit_once('/').map_or("", |(p, _)| p);
                parent.to_lowercase() == folder
            });
            let within = within.collect::<Vec<_>>();
            let page = within.iter().skip(offset).take(limit);
            let page = page.map(|e| metadata(e, true)).collect::<Vec<_>>();
            let more = within.len() > offset + limit;
            let next = format!("list:{}:{folder}", offset + limit);
            Json(json!({ "entries": page, "cursor": next, "has_more": more }))
                .into_response()
        }
        "files/get_metadata" => {
            let path = arg["path"].as_str().unwrap_or("");
            match find(entries, path) {
                Some(e) => Json(metadata(e, true)).into_response(),
                None => api_error(StatusCode::CONFLICT, &["path", "not_found"]),
            }
        }
        "files/download" => {
            let path = arg["path"].as_str().unwrap_or("");
            let Some(entry) = find(entries, path) else {
                return api_error(StatusCode::CONFLICT, &["path", "not_found"]);
            };
            let data = match (&entry.data, entry.downloadable) {
                (None, _) =>
                    return api_error(
                        StatusCode::CONFLICT,
                        &["path", "not_file"],
                    ),
                (Some(_), false) =>
                    return api_error(
                        StatusCode::CONFLICT,
                        &["unsupported_file"],
                    ),
                (Some(data), true) => data.clone(),
            };
            let result = metadata(entry, false).to_string();
            ([("Dropbox-API-Result", result)], data).into_response()
        }
        "files/upload" => {
            let (Some(path), Some("add"), Some(false)) = (
                arg["path"].as_str(),
                arg["mode"].as_str(),
                arg["autorename"].as_bool(),
            ) else {
                return (StatusCode::BAD_REQUEST, "The fake adds alone")
                    .into_response();
            };
            if find(entries, path).is_some() {
                return api_error(
                    StatusCode::CONFLICT,
                    &["path", "conflict", "file"],
                );
            }
            let (parent, _) = path.rsplit_once('/').unwrap_or(("", path));
            if !parent.is_empty()
                && find(entries, parent).is_none_or(|e| e.data.is_some())
            {
                return api_error(
                    StatusCode::CONFLICT,
                    &["path", "no_write_permission"],
                );
            }
            let id = inner.add(&account, path, Some(body.to_vec()));
            let answered = inner.upload_id.take();
            let entries = &inner.entries[&account];
            let entry = entries.iter().find(|e| e.id == id).unwrap();
            let mut answer = metadata(entry, false);
            if let Some(id) = answered {
                answer["id"] = json!(id);
            }
            Json(answer).into_response()
        }
        _ => (StatusCode::NOT_FOUND, "Unknown API function").into_response(),
    }
}

/// A continuing call's cursor, `{kind}:{offset}:{what}`, by what it goes
/// over and where.
fn cursor(arg: &Value, kind: &str) -> Option<(String, usize)> {
    let cursor = arg["cursor"].as_str()?;
    let (k, rest) = cursor.split_once(':')?;
    let (offset, what) = rest.split_once(':')?;
    (k == kind).then(|| (what.to_owned(), offset.parse().unwrap_or(0)))
}

/// The entry at `path`: an id, or a path in any case.
fn find<'a>(entries: &'a [Entry], path: &str) -> Option<&'a Entry> {
    let lower = path.to_lowercase();
    entries
        .iter()
        .find(|e| e.id == path || e.path.to_lowercase() == lower)
}

/// `entry`'s metadata, with its `.tag` if `tagged`.
fn metadata(entry: &Entry, tagged: bool) -> Value {
    let name = entry.path.rsplit('/').next().unwrap_or("");
    let mut metadata = json!({
        "id": entry.id,
        "name": name,
        "path_lower": entry.path.to_lowercase(),
        "path_display": entry.path,
    });
    match &entry.data {
        None => metadata[".tag"] = json!("folder"),
        Some(data) => {
            metadata["size"] = json!(data.len());
            metadata["server_modified"] = json!("2026-12-01T09:00:00Z");
            metadata["is_downloadable"] = json!(entry.downloadable);
            metadata[".tag"] = json!("file");
        }
    }
    if !tagged {
        metadata.as_object_mut().unwrap().remove(".tag");
    }
    metadata
}
