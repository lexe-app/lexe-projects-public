//! Signing in to a connector's server, as MCP's authorization (2026-07-28)
//! asks: the authorization server that the server's protected resource
//! metadata names, a client id there (our client document's URL, or one
//! registered), the sign-in's URL, and the tokens that a code or a refresh
//! token redeems. Every endpoint is https, and every answer is bounded and
//! a stranger's.

use std::time::Duration;

use reqwest::{StatusCode, Url, header};
use serde::Deserialize;
use serde_json::json;

use super::mcp::challenge::Challenge;
use crate::{
    backend::Backend,
    connections::{OAuthError, oauth},
};

#[cfg(test)]
mod test;

/// The longest a step of a sign-in takes: finding the servers, registering,
/// or a call to the token endpoint.
const DEADLINE: Duration = Duration::from_secs(30);
/// The most scopes a sign-in asks for.
const MAX_SCOPES: usize = 64;
/// The longest scope asked for.
const MAX_SCOPE_LEN: usize = 256;
/// The longest client id or secret taken from a registration.
const MAX_CLIENT_LEN: usize = 1024;

/// The codes RFC 7591 gives a registration's refusal, in section 3.2.2.
const REGISTRATION_ERRORS: [&str; 4] = [
    "invalid_redirect_uri",
    "invalid_client_metadata",
    "invalid_software_statement",
    "unapproved_software_statement",
];

/// A server's authorization server, found and checked, as one service's
/// sign-in uses it.
pub(crate) struct Authority {
    http: reqwest::Client,
    /// The service's name, which errors say.
    name: String,
    pub metadata: Metadata,
}

/// An authorization server's metadata (RFC 8414) as far as a sign-in needs
/// it, checked: its endpoints are https, and it takes PKCE with S256.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Metadata {
    /// Its `issuer` as it says it, which an authorization response's `iss`
    /// must be.
    pub issuer: String,
    pub authorization_endpoint: Url,
    pub token_endpoint: Url,
    pub registration_endpoint: Option<Url>,
    pub revocation_endpoint: Option<Url>,
    /// It takes a client id that is a client document's URL.
    pub takes_documents: bool,
    /// It sends `iss` in its authorization responses.
    pub sends_iss: bool,
    /// It may give refresh tokens: it lists the grant, or no grants.
    pub refreshes: bool,
    /// Its `scopes_supported`.
    pub scopes: Vec<String>,
    /// Its `token_endpoint_auth_methods_supported`, if it lists them.
    auth_methods: Option<Vec<String>>,
}

/// What a server's protected resource metadata (RFC 9728) and its
/// challenge give a sign-in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Resource {
    /// The server's canonical URI, which every sign-in and token request
    /// names as its `resource`.
    pub resource: String,
    /// The scopes to ask for: the challenge's, else the server's.
    pub scopes: Vec<String>,
}

/// The client lexe.bot signs in as at an authorization server.
#[derive(Clone)]
pub(crate) struct OAuthClient {
    pub id: String,
    /// Secret, and sent in the token requests' form, if the server
    /// registered the client so (`client_secret_post`).
    pub secret: Option<String>,
    /// When the secret expires, in unix seconds, if the server says; `0`
    /// for never.
    pub secret_expires_at: Option<u64>,
}

/// What a sign-in's URL carries.
pub(crate) struct SignIn<'a> {
    pub client: &'a OAuthClient,
    pub redirect_uri: &'a str,
    pub resource: &'a Resource,
    /// Names the flow at the backend.
    pub state: &'a str,
    /// The S256 challenge of the flow's PKCE verifier.
    pub challenge: &'a str,
}

/// A token endpoint's answer. Its tokens are secret.
#[derive(Deserialize)]
pub(crate) struct Tokens {
    pub access_token: String,
    token_type: Option<String>,
    /// Seconds until the access token expires, if the server says.
    pub expires_in: Option<u64>,
    /// `None` if the server gave none, which it may always do.
    pub refresh_token: Option<String>,
    /// The scopes given, space-separated, if the server says.
    pub scope: Option<String>,
}

/// Why a step of a sign-in failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum AuthError {
    /// The service refused the grant for good: the user signs in again.
    #[error("{0}")]
    SignIn(String),
    /// The service doesn't know the client: register again, then sign in.
    #[error("{0}")]
    Unregistered(String),
    #[error("{0}")]
    Failed(String),
}

impl Authority {
    /// The authorization server of the server at `server`, which refused a
    /// request with `challenge`, as the server's protected resource
    /// metadata names it: the first it names, or for a listed service, the
    /// one that is its `pinned` issuer. Also what that metadata says.
    /// `http` is [`Client::http`](super::mcp::Client::http).
    pub(crate) async fn find(
        http: reqwest::Client,
        name: &str,
        server: &Url,
        challenge: &Challenge,
        pinned: Option<&str>,
    ) -> Result<(Self, Resource), AuthError> {
        let urls = helpers::resource_metadata_urls(server, challenge);
        let accept = |document| {
            let document =
                serde_json::from_value::<ResourceDocument>(document).ok()?;
            let resource = Url::parse(&document.resource).ok()?;
            (resource == *server).then_some(document)
        };
        let unsaid = || {
            let why = format!("{name}'s server doesn't say where to sign in");
            AuthError::Failed(why)
        };
        let found =
            async { Ok(helpers::first(name, &http, urls, accept).await) };
        let document =
            helpers::bounded(name, found).await?.ok_or_else(unsaid)?;

        let servers = &document.authorization_servers;
        let issuer = servers.iter().find(|issuer| {
            pinned.is_none_or(|pinned| helpers::same_issuer(issuer, pinned))
        });
        let Some(issuer) = issuer else {
            if servers.is_empty() {
                return Err(unsaid());
            }
            let why = format!("{name}'s server names another sign-in server");
            return Err(AuthError::Failed(why));
        };
        let authority = Self::at(http, name, issuer).await?;

        let mut scopes = helpers::scopes(helpers::challenged(challenge));
        if scopes.is_empty() {
            scopes = helpers::scopes(document.scopes_supported);
        }
        let resource = Resource {
            resource: document.resource,
            scopes,
        };
        Ok((authority, resource))
    }

    /// The authorization server whose issuer is `issuer`, from its metadata
    /// at the first of RFC 8414's and OpenID's addresses that MCP orders.
    /// Its `issuer` must be `issuer`, or one trailing slash apart.
    pub(crate) async fn at(
        http: reqwest::Client,
        name: &str,
        issuer: &str,
    ) -> Result<Self, AuthError> {
        let unfound = || {
            let why = format!("Couldn't find {name}'s sign-in server");
            AuthError::Failed(why)
        };
        let identifier = helpers::secure(issuer)
            .filter(|issuer| issuer.query().is_none())
            .ok_or_else(unfound)?;
        let urls = helpers::server_metadata_urls(&identifier);
        let accept = |document| {
            let document =
                serde_json::from_value::<ServerDocument>(document).ok()?;
            helpers::same_issuer(&document.issuer, issuer).then_some(document)
        };
        let found =
            async { Ok(helpers::first(name, &http, urls, accept).await) };
        let document =
            helpers::bounded(name, found).await?.ok_or_else(unfound)?;
        let metadata = document.checked(name)?;
        Ok(Self {
            http,
            name: name.to_owned(),
            metadata,
        })
    }

    /// Registers lexe.bot as a client that returns to `redirect_uri` (RFC
    /// 7591), at a server that takes no client document.
    pub(crate) async fn register(
        &self,
        redirect_uri: &str,
    ) -> Result<OAuthClient, AuthError> {
        let name = &self.name;
        let no_client = || {
            let why = format!("{name} takes no client that lexe.bot can be");
            AuthError::Failed(why)
        };
        let endpoint = self.metadata.registration_endpoint.as_ref();
        let endpoint = endpoint.ok_or_else(no_client)?;
        let asked = self.metadata.auth_method().ok_or_else(no_client)?;
        let mut grant_types = vec!["authorization_code"];
        if self.metadata.refreshes {
            grant_types.push("refresh_token");
        }
        let body = json!({
            "client_name": "lexe.bot",
            "client_uri": "https://lexe.bot",
            "redirect_uris": [redirect_uri],
            "grant_types": grant_types,
            "response_types": ["code"],
            "token_endpoint_auth_method": asked,
            "application_type": "web",
        });
        let request = self.http.post(endpoint.clone()).json(&body);
        let refusal = |status: StatusCode, body: &[u8]| {
            let error = oauth::token_error(body, &REGISTRATION_ERRORS);
            let why = match error {
                Some(error) => format!("{name} refused lexe.bot ({error})"),
                None => format!("{name} refused lexe.bot ({status})"),
            };
            AuthError::Failed(why)
        };
        let registered = oauth::answer::<Registered, _>(name, request, refusal);
        let registered = helpers::bounded(name, registered).await?;

        let unusable = || {
            let why = format!("{name} registered a client lexe.bot can't use");
            AuthError::Failed(why)
        };
        let method = registered.token_endpoint_auth_method.as_deref();
        let secret = match method.unwrap_or(asked) {
            "none" => None,
            "client_secret_post" =>
                Some(registered.client_secret.ok_or_else(unusable)?),
            _ => return Err(unusable()),
        };
        let fits = |text: &String| text.len() <= MAX_CLIENT_LEN;
        if !fits(&registered.client_id) || !secret.iter().all(fits) {
            return Err(unusable());
        }
        Ok(OAuthClient {
            id: registered.client_id,
            secret,
            secret_expires_at: registered.client_secret_expires_at,
        })
    }

    /// The URL that a sign-in opens: an authorization request with PKCE,
    /// for `sign_in.resource`, with its scopes and `offline_access` if the
    /// server lists it.
    pub(crate) fn authorize_url(&self, sign_in: &SignIn<'_>) -> Url {
        let mut scopes = sign_in.resource.scopes.clone();
        let offline = "offline_access";
        if self.metadata.scopes.iter().any(|scope| scope == offline) {
            scopes.push(offline.to_owned());
        }
        let scopes = helpers::scopes(scopes);

        let mut url = self.metadata.authorization_endpoint.clone();
        let mut query = url.query_pairs_mut();
        query
            .append_pair("response_type", "code")
            .append_pair("client_id", &sign_in.client.id)
            .append_pair("redirect_uri", sign_in.redirect_uri)
            .append_pair("state", sign_in.state)
            .append_pair("code_challenge", sign_in.challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("resource", &sign_in.resource.resource);
        if !scopes.is_empty() {
            query.append_pair("scope", &scopes.join(" "));
        }
        drop(query);
        url
    }

    /// Checks `iss`, an authorization response's, as RFC 9207 and MCP ask:
    /// it is the issuer exactly, and present if the server sends it. A
    /// response that fails is read no further.
    pub(crate) fn check_iss(&self, iss: Option<&str>) -> Result<(), AuthError> {
        match iss {
            Some(iss) if iss == self.metadata.issuer => Ok(()),
            None if !self.metadata.sends_iss => Ok(()),
            _ => {
                let name = &self.name;
                let why = format!(
                    "The sign-in's answer didn't come from {name}'s sign-in \
                     server, so nothing was connected"
                );
                Err(AuthError::Failed(why))
            }
        }
    }

    /// Redeems `code`, which a sign-in returned, with its flow's `verifier`.
    pub(crate) async fn redeem(
        &self,
        client: &OAuthClient,
        resource: &str,
        redirect_uri: &str,
        code: &str,
        verifier: &str,
    ) -> Result<Tokens, AuthError> {
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", verifier),
            ("resource", resource),
        ];
        self.token(client, &form).await
    }

    /// Redeems `refresh_token` for a new access token, and maybe a new
    /// refresh token, which then replaces it.
    pub(crate) async fn refresh(
        &self,
        client: &OAuthClient,
        resource: &str,
        refresh_token: &str,
    ) -> Result<Tokens, AuthError> {
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("resource", resource),
        ];
        self.token(client, &form).await
    }

    /// Revokes `token` (RFC 7009), of the kind `hint` names, as
    /// `refresh_token`, and returns whether the server was told, which a
    /// server without the endpoint isn't. The token goes in the body, so
    /// that no error that quotes the URL carries it.
    pub(crate) async fn revoke(
        &self,
        client: &OAuthClient,
        token: &str,
        hint: &str,
    ) -> Result<bool, AuthError> {
        let Some(endpoint) = &self.metadata.revocation_endpoint else {
            return Ok(false);
        };
        let name = &self.name;
        let form = client.form([("token", token), ("token_type_hint", hint)]);
        let request = self.http.post(endpoint.clone()).form(&form);
        helpers::bounded(name, async {
            let response = request
                .send()
                .await
                .map_err(|e| oauth::unreached(name, e))?;
            let status = response.status();
            if status.is_success() {
                return Ok(true);
            }
            let body = Backend::body(response, oauth::MAX_BODY).await;
            Err(helpers::refusal(name, status, &body.unwrap_or_default()))
        })
        .await
    }

    /// Posts `form` to the token endpoint, as `client`.
    async fn token(
        &self,
        client: &OAuthClient,
        form: &[(&str, &str)],
    ) -> Result<Tokens, AuthError> {
        let name = &self.name;
        let form = client.form(form.iter().copied());
        let url = self.metadata.token_endpoint.as_str();
        let refusal =
            |status, body: &[u8]| helpers::refusal(name, status, body);
        let posted =
            oauth::post::<Tokens, _>(&self.http, name, url, &form, refusal);
        let tokens = helpers::bounded(name, posted).await?;
        let kind = tokens.token_type.as_deref().unwrap_or("bearer");
        if !kind.eq_ignore_ascii_case("bearer") {
            let why = format!("{name} gave a kind of token lexe.bot can't use");
            return Err(AuthError::Failed(why));
        }
        Ok(tokens)
    }
}

impl Metadata {
    /// How lexe.bot's client authenticates at the token endpoint: as a
    /// public client, if the server takes one, else with a secret in the
    /// form. `None` if it takes neither.
    fn auth_method(&self) -> Option<&'static str> {
        let Some(methods) = &self.auth_methods else {
            return Some("none");
        };
        ["none", "client_secret_post"]
            .into_iter()
            .find(|method| methods.iter().any(|listed| listed == method))
    }
}

impl Resource {
    /// Adds the scopes of `challenge`, a 403's, to those asked, for a
    /// step-up's sign-in.
    pub(crate) fn step_up(&mut self, challenge: &Challenge) {
        let asked = std::mem::take(&mut self.scopes);
        let challenged = helpers::challenged(challenge);
        self.scopes = helpers::scopes(asked.into_iter().chain(challenged));
    }
}

impl OAuthClient {
    /// `form`, with the client's id, and its secret if it has one.
    fn form<'a>(
        &'a self,
        form: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Vec<(&'a str, &'a str)> {
        let mut form = form.into_iter().collect::<Vec<_>>();
        form.push(("client_id", &self.id));
        if let Some(secret) = &self.secret {
            form.push(("client_secret", secret));
        }
        form
    }
}

impl From<OAuthError> for AuthError {
    fn from(e: OAuthError) -> Self {
        match e {
            OAuthError::Refused(why) => Self::SignIn(why),
            OAuthError::Failed(why) => Self::Failed(why),
        }
    }
}

/// A protected resource metadata document (RFC 9728), as far as it is
/// read.
#[derive(Deserialize)]
struct ResourceDocument {
    resource: String,
    #[serde(default)]
    authorization_servers: Vec<String>,
    #[serde(default)]
    scopes_supported: Vec<String>,
}

/// An authorization server's metadata document (RFC 8414), as far as it is
/// read.
#[derive(Deserialize)]
struct ServerDocument {
    issuer: String,
    authorization_endpoint: Option<String>,
    token_endpoint: Option<String>,
    registration_endpoint: Option<String>,
    revocation_endpoint: Option<String>,
    #[serde(default)]
    code_challenge_methods_supported: Vec<String>,
    response_types_supported: Option<Vec<String>>,
    grant_types_supported: Option<Vec<String>>,
    token_endpoint_auth_methods_supported: Option<Vec<String>>,
    #[serde(default)]
    scopes_supported: Vec<String>,
    #[serde(default)]
    client_id_metadata_document_supported: bool,
    #[serde(default)]
    authorization_response_iss_parameter_supported: bool,
}

/// A registration's answer (RFC 7591), as far as it is read.
#[derive(Deserialize)]
struct Registered {
    client_id: String,
    client_secret: Option<String>,
    client_secret_expires_at: Option<u64>,
    token_endpoint_auth_method: Option<String>,
}

impl ServerDocument {
    /// The metadata, if a sign-in can use it: its endpoints are https and
    /// it takes PKCE with S256, as MCP requires, and codes.
    fn checked(self, name: &str) -> Result<Metadata, AuthError> {
        let unusable = |what: &str| {
            let why = format!("{name}'s sign-in server {what}");
            AuthError::Failed(why)
        };
        let endpoint = |url: Option<String>| match url {
            None => Ok(None),
            Some(url) => helpers::secure(&url).map(Some).ok_or_else(|| {
                unusable("has an endpoint that isn't https to a domain name")
            }),
        };
        let required = |url: Option<String>| {
            endpoint(url)?.ok_or_else(|| unusable("lacks an endpoint"))
        };

        let methods = &self.code_challenge_methods_supported;
        if !methods.iter().any(|method| method == "S256") {
            return Err(unusable("doesn't take PKCE with S256"));
        }
        let codes = self.response_types_supported.as_deref();
        if codes.is_some_and(|types| !types.iter().any(|kind| kind == "code")) {
            return Err(unusable("doesn't give codes"));
        }
        let grants = self.grant_types_supported.as_deref();
        Ok(Metadata {
            authorization_endpoint: required(self.authorization_endpoint)?,
            token_endpoint: required(self.token_endpoint)?,
            registration_endpoint: endpoint(self.registration_endpoint)?,
            revocation_endpoint: endpoint(self.revocation_endpoint)?,
            takes_documents: self.client_id_metadata_document_supported,
            sends_iss: self.authorization_response_iss_parameter_supported,
            refreshes: grants.is_none_or(|grants| {
                grants.iter().any(|grant| grant == "refresh_token")
            }),
            scopes: helpers::scopes(self.scopes_supported),
            auth_methods: self.token_endpoint_auth_methods_supported,
            issuer: self.issuer,
        })
    }
}

mod helpers {
    use super::*;

    /// `future`, unless it outlasts [`DEADLINE`].
    pub(super) async fn bounded<T>(
        name: &str,
        future: impl Future<Output = Result<T, AuthError>>,
    ) -> Result<T, AuthError> {
        tokio::time::timeout(DEADLINE, future)
            .await
            .unwrap_or_else(|_| {
                let why = format!("{name} didn't answer in time");
                Err(AuthError::Failed(why))
            })
    }

    /// Where `server`'s protected resource metadata may be, in MCP's
    /// order: the challenge's URL if it gave one, else the well-known URL
    /// with the server's path, then without (RFC 9728 section 3.1).
    pub(super) fn resource_metadata_urls(
        server: &Url,
        challenge: &Challenge,
    ) -> Vec<Url> {
        if let Some(url) = &challenge.resource_metadata {
            return secure(url).into_iter().collect();
        }
        let origin = server.origin().ascii_serialization();
        let path = match server.path() {
            "/" => "",
            path => path,
        };
        let suffix = "/.well-known/oauth-protected-resource";
        let mut inserted = format!("{origin}{suffix}{path}");
        if let Some(query) = server.query() {
            inserted = format!("{inserted}?{query}");
        }
        let root = format!("{origin}{suffix}");
        let urls = match path.is_empty() && server.query().is_none() {
            true => vec![root],
            false => vec![inserted, root],
        };
        urls.iter().filter_map(|url| Url::parse(url).ok()).collect()
    }

    /// Where the metadata of the authorization server with `issuer` may be,
    /// in MCP's order: RFC 8414's well-known URL, then OpenID's, with the
    /// issuer's path inserted, then OpenID's with it appended.
    pub(super) fn server_metadata_urls(issuer: &Url) -> Vec<Url> {
        let origin = issuer.origin().ascii_serialization();
        let path = issuer.path().trim_end_matches('/');
        let oauth = "/.well-known/oauth-authorization-server";
        let openid = "/.well-known/openid-configuration";
        let urls = match path.is_empty() {
            true =>
                vec![format!("{origin}{oauth}"), format!("{origin}{openid}")],
            false => vec![
                format!("{origin}{oauth}{path}"),
                format!("{origin}{openid}{path}"),
                format!("{origin}{path}{openid}"),
            ],
        };
        urls.iter().filter_map(|url| Url::parse(url).ok()).collect()
    }

    /// The first JSON document at `urls` that `accept` takes. One that
    /// can't be fetched or read is passed over, as is one `accept` refuses.
    pub(super) async fn first<T>(
        name: &str,
        http: &reqwest::Client,
        urls: Vec<Url>,
        accept: impl Fn(serde_json::Value) -> Option<T>,
    ) -> Option<T> {
        for url in urls {
            let request =
                http.get(url).header(header::ACCEPT, "application/json");
            let refusal = |_, _: &[u8]| OAuthError::Failed(String::new());
            let document =
                oauth::answer::<serde_json::Value, _>(name, request, refusal);
            if let Ok(document) = document.await
                && let Some(accepted) = accept(document)
            {
                return Some(accepted);
            }
        }
        None
    }

    /// The error that `status` and `body`, a token or revocation endpoint's
    /// refusal, say.
    pub(super) fn refusal(
        name: &str,
        status: StatusCode,
        body: &[u8],
    ) -> AuthError {
        match oauth::token_error(body, &[]) {
            Some("invalid_grant") => {
                let why = format!(
                    "{name} no longer accepts lexe.bot's access, so sign in \
                     again"
                );
                AuthError::SignIn(why)
            }
            Some("invalid_client") => {
                let why = format!("{name} no longer knows lexe.bot's client");
                AuthError::Unregistered(why)
            }
            Some(error) =>
                AuthError::Failed(format!("{name} answered {status}: {error}")),
            None => AuthError::Failed(format!("{name} answered {status}")),
        }
    }

    /// `url`, if it is one a sign-in may use: https to a domain name, as
    /// the client's resolver checks names alone, with no user or fragment,
    /// or in tests plain HTTP to loopback.
    pub(super) fn secure(url: &str) -> Option<Url> {
        let url = Url::parse(url).ok()?;
        let loopback = cfg!(test) && url.host_str() == Some("127.0.0.1");
        let https =
            (url.scheme() == "https" && url.domain().is_some()) || loopback;
        let plain = url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none();
        (https && plain).then_some(url)
    }

    /// The scopes of `challenge`.
    pub(super) fn challenged(
        challenge: &Challenge,
    ) -> impl Iterator<Item = String> {
        let scope = challenge.scope.as_deref().unwrap_or_default();
        scope.split_whitespace().map(str::to_owned)
    }

    /// Whether issuers `a` and `b` are the same, or one trailing slash apart.
    pub(super) fn same_issuer(a: &str, b: &str) -> bool {
        a == b
            || a.strip_suffix('/') == Some(b)
            || b.strip_suffix('/') == Some(a)
    }

    /// `scopes` that are scope tokens (RFC 6749 section 3.3), each once,
    /// [`MAX_SCOPES`] at most.
    pub(super) fn scopes(
        scopes: impl IntoIterator<Item = String>,
    ) -> Vec<String> {
        let is_scope = |scope: &String| {
            (1..=MAX_SCOPE_LEN).contains(&scope.len())
                && scope.bytes().all(|byte| {
                    byte.is_ascii_graphic() && byte != b'"' && byte != b'\\'
                })
        };
        let mut kept = Vec::new();
        for scope in scopes.into_iter().filter(is_scope) {
            if kept.len() == MAX_SCOPES {
                break;
            }
            if !kept.contains(&scope) {
                kept.push(scope);
            }
        }
        kept
    }
}
