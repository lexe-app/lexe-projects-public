//! Dropbox as a connection's provider: OAuth's authorization code with
//! PKCE (S256), as a public client, which has no secret, with offline
//! access for a refresh token; where its API is; and the files
//! ([`files`]) over it. The pages it follows:
//!
//! - The flow: <https://developers.dropbox.com/oauth-guide> and <https://www.dropbox.com/developers/documentation/http/documentation#oauth2-authorize>
//! - Its token endpoint: <https://www.dropbox.com/developers/documentation/http/documentation#oauth2-token>
//! - The account's address: <https://www.dropbox.com/developers/documentation/http/documentation#users-get_current_account>
//! - Revocation: <https://www.dropbox.com/developers/documentation/http/documentation#auth-token-revoke>
//!
//! Dropbox has no account chooser and no `login_hint`: the sign-in is for
//! the account signed in to Dropbox in the browser, if any.

use async_trait::async_trait;
use lexe_bot_core::{
    api::DropboxClient,
    log::{ConnectionProvider, Grant},
};
use reqwest::{StatusCode, Url, header};
use serde::Deserialize;

use super::{
    Access, OAuthError, OAuthProvider, Redeemed, Refreshed, SignIn,
    oauth::{self, Tokens},
};
use crate::backend::Backend;

pub mod files;

mod api;

/// Dropbox, for one home.
pub struct Dropbox {
    client: DropboxClient,
    /// The backend's return route.
    redirect_uri: String,
    endpoints: Endpoints,
    http: reqwest::Client,
}

/// Where Dropbox's OAuth and API are: Dropbox's own, or fakes under a
/// config's `connect_url`.
pub struct Endpoints {
    authorize: Url,
    /// The API's host, before its paths (`/oauth2/token`, `/2/...`).
    api: String,
}

/// What `lexebot` reads of an account.
#[derive(Deserialize)]
struct Account {
    account_id: String,
    email: String,
}

impl Endpoints {
    /// Dropbox's own.
    pub fn real() -> Self {
        let authorize = "https://www.dropbox.com/oauth2/authorize";
        Self {
            authorize: Url::parse(authorize).expect("A URL"),
            api: Dropbox::API.to_owned(),
        }
    }

    /// The fakes under a config's `connect_url`: each is
    /// `{connect_url}/dropbox` then its path at Dropbox, whose hosts' paths
    /// don't overlap.
    pub fn fake(connect_url: &str) -> Result<Self, String> {
        let base = format!("{}/dropbox", connect_url.trim_end_matches('/'));
        let authorize = format!("{base}/oauth2/authorize");
        Ok(Self {
            authorize: Url::parse(&authorize).map_err(|e| e.to_string())?,
            api: base,
        })
    }
}

impl Dropbox {
    /// The `files` grant's: the account's address, and every file read
    /// and added. No scope of Dropbox's limits writes to new files, so the
    /// calls do: they only add.
    const FILES: &[&str] = &[
        "account_info.read",
        "files.metadata.read",
        "files.content.read",
        "files.content.write",
    ];
    /// Dropbox's API host, and the host of its calls that carry a file's
    /// content.
    const API: &str = "https://api.dropboxapi.com";
    const CONTENT: &str = "https://content.dropboxapi.com";

    /// Dropbox with `client`, redirecting to `redirect_uri`, at
    /// `endpoints`.
    pub fn new(
        client: DropboxClient,
        redirect_uri: String,
        endpoints: Endpoints,
    ) -> Self {
        Self {
            client,
            redirect_uri,
            endpoints,
            http: oauth::http(),
        }
    }

    /// Where the calls that carry a file's content go, for an API at
    /// `api`: Dropbox's content host, or a fake's one base.
    pub(super) fn content_base(api: &str) -> String {
        match api == Self::API {
            true => Self::CONTENT.to_owned(),
            false => api.to_owned(),
        }
    }

    /// Posts `form` to the token endpoint.
    async fn post(&self, form: &[(&str, &str)]) -> Result<Tokens, OAuthError> {
        let url = format!("{}/oauth2/token", self.endpoints.api);
        oauth::post(&self.http, "Dropbox", &url, form, Self::refusal).await
    }

    /// The error that `status` and `body`, an OAuth error's, say:
    /// `invalid_grant` refuses the grant for good.
    fn refusal(status: StatusCode, body: &[u8]) -> OAuthError {
        match oauth::token_error(body, &[]) {
            Some("invalid_grant") => OAuthError::Refused(
                "Dropbox no longer accepts lexe.bot's access to this \
                 account, so connect the account again"
                    .to_owned(),
            ),
            Some(error) => OAuthError::Failed(format!(
                "Dropbox answered {status}: {error}"
            )),
            None => OAuthError::Failed(format!("Dropbox answered {status}")),
        }
    }

    /// POSTs to `path` of the API with `access_token` and no arguments,
    /// for the answer's body.
    async fn call(
        &self,
        path: &str,
        access_token: &str,
    ) -> Result<Vec<u8>, OAuthError> {
        let url = format!("{}{path}", self.endpoints.api);
        let response = self
            .http
            .post(url)
            .bearer_auth(access_token)
            .header(header::CONTENT_LENGTH, "0")
            .send()
            .await
            .map_err(|e| oauth::unreached("Dropbox", e))?;
        let status = response.status();
        let body = Backend::body(response, oauth::MAX_BODY).await;
        match (status.is_success(), body) {
            (true, Ok(body)) => Ok(body),
            (true, Err(_)) => Err(OAuthError::Failed(
                "Dropbox's answer was cut off".to_owned(),
            )),
            (false, _) =>
                Err(OAuthError::Failed(format!("Dropbox answered {status}"))),
        }
    }

    /// The account's id and address, which `access_token` reaches.
    async fn identity(
        &self,
        access_token: &str,
    ) -> Result<(String, String), OAuthError> {
        let path = "/2/users/get_current_account";
        let body = self.call(path, access_token).await?;
        let account = serde_json::from_slice::<Account>(&body);
        let account = account.map_err(|_| {
            let why = "Dropbox didn't say the account's address".to_owned();
            OAuthError::Failed(why)
        })?;
        Ok((account.account_id, account.email))
    }

    /// The scopes in `scope`, a token answer's, that the grant needs.
    fn granted(scope: &str) -> Vec<String> {
        let needed = |given: &&str| Self::FILES.contains(given);
        let granted = scope.split_whitespace().filter(needed);
        granted.map(str::to_owned).collect()
    }
}

#[async_trait]
impl OAuthProvider for Dropbox {
    fn provider(&self) -> ConnectionProvider {
        ConnectionProvider::Dropbox
    }

    fn scopes(&self, grant: Grant) -> &'static [&'static str] {
        match grant {
            Grant::Files => Self::FILES,
            _ => &[],
        }
    }

    fn api_base(&self, grant: Grant) -> Option<&str> {
        match grant {
            Grant::Files => Some(&self.endpoints.api),
            _ => None,
        }
    }

    /// Dropbox takes no hint of the account, and signs in again whoever is
    /// signed in at its site only when asked to: for another account than
    /// one connected already.
    fn authorize_url(
        &self,
        grants: &[Grant],
        state: &str,
        challenge: &str,
        sign_in: &SignIn,
    ) -> String {
        let scopes = grants.iter().flat_map(|grant| self.scopes(*grant));
        let scope = scopes.copied().collect::<Vec<_>>().join(" ");
        let mut url = self.endpoints.authorize.clone();
        url.query_pairs_mut()
            .append_pair("client_id", &self.client.client_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("token_access_type", "offline")
            .append_pair("scope", &scope)
            .append_pair("state", state)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256");
        if sign_in.afresh {
            url.query_pairs_mut()
                .append_pair("force_reauthentication", "true");
        }
        url.into()
    }

    async fn redeem(
        &self,
        code: &str,
        verifier: &str,
    ) -> Result<Redeemed, OAuthError> {
        let form = [
            ("code", code),
            ("grant_type", "authorization_code"),
            ("code_verifier", verifier),
            ("client_id", self.client.client_id.as_str()),
            ("redirect_uri", &self.redirect_uri),
        ];
        let tokens = self.post(&form).await?;
        let refresh_token = tokens.refresh_token.ok_or_else(|| {
            let why = "Dropbox gave no refresh token. Try again".to_owned();
            OAuthError::Failed(why)
        })?;
        let (subject, address) = self.identity(&tokens.access_token).await?;
        Ok(Redeemed {
            subject,
            address,
            refresh_token,
            access: Access::new(tokens.access_token, tokens.expires_in),
            scopes: Self::granted(tokens.scope.as_deref().unwrap_or_default()),
        })
    }

    /// A refresh answers no new refresh token: the one there is lasts
    /// until the grant ends.
    async fn refresh(
        &self,
        refresh_token: &str,
    ) -> Result<Refreshed, OAuthError> {
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", self.client.client_id.as_str()),
        ];
        let tokens = self.post(&form).await?;
        Ok(Refreshed {
            access: Access::new(tokens.access_token, tokens.expires_in),
            refresh_token: tokens.refresh_token,
        })
    }

    /// Dropbox revokes by an access token, which ends the refresh token it
    /// came from, so this refreshes first. A refresh token it refuses is
    /// one whose grant has ended already.
    async fn revoke(&self, refresh_token: &str) -> Result<bool, OAuthError> {
        let access = match self.refresh(refresh_token).await {
            Ok(refreshed) => refreshed.access,
            Err(OAuthError::Refused(_)) => return Ok(true),
            Err(e) => return Err(e),
        };
        let path = "/2/auth/token/revoke";
        self.call(path, access.token.expose()).await?;
        Ok(true)
    }

    fn refusal_why(&self, error: &str) -> String {
        match error {
            "access_denied" =>
                "You said no at Dropbox, so nothing was connected".to_owned(),
            "temporarily_unavailable" | "server_error" =>
                "Dropbox couldn't sign you in just now. Try again in a few \
                 minutes"
                    .to_owned(),
            error => match oauth::sign_in_error(error, &[]) {
                Some(error) => format!("Dropbox refused the sign-in ({error})"),
                None => "Dropbox refused the sign-in".to_owned(),
            },
        }
    }

    /// Dropbox's consent has no box to untick, so a token that lacks the
    /// grant's scopes is one of an app that asks less than lexe.bot needs.
    fn ungranted_why(&self, ungiven: &str) -> String {
        format!(
            "lexe.bot's Dropbox app lacks a permission it needs, so \
             Dropbox gave no access to {ungiven}, and nothing was \
             connected"
        )
    }
}
