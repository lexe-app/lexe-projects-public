//! A home's connections to the user's mail and calendar (SPEC section 13),
//! through each provider's OAuth ([`OAuthProvider`]).

pub mod google;

use std::{
    fmt,
    sync::Arc,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use lexe_bot_core::{
    api::{ConnectClients, HomeConfig},
    log::{ConnectionProvider, Grant},
};
use secrecy::{ExposeSecret, Secret};

use self::google::Google;

/// A provider's access token, which is secret.
#[derive(Clone)]
pub struct AccessToken(Secret<String>);

/// A provider's OAuth, as a home's connections use it.
#[async_trait]
pub trait OAuthProvider: Send + Sync {
    fn provider(&self) -> ConnectionProvider;

    /// The scopes that `grant` needs.
    fn scopes(&self, grant: Grant) -> &'static [&'static str];

    /// Where its API for `grant` is.
    fn api_base(&self, grant: Grant) -> Option<&str>;

    /// The URL that asks the user for `grants`, in the flow of `state`,
    /// whose verifier's S256 challenge is `challenge`.
    fn authorize_url(
        &self,
        grants: &[Grant],
        state: &str,
        challenge: &str,
    ) -> String;

    /// Redeems `code` with `verifier`.
    async fn redeem(
        &self,
        code: &str,
        verifier: &str,
    ) -> Result<Redeemed, OAuthError>;

    async fn refresh(
        &self,
        refresh_token: &str,
    ) -> Result<Refreshed, OAuthError>;

    /// Revokes the grant that `refresh_token` holds.
    async fn revoke(&self, refresh_token: &str) -> Result<(), OAuthError>;

    /// Why the user's sign-in failed, for the OAuth `error` its redirect
    /// carried, in words they can act on.
    fn refusal_why(&self, error: &str) -> String;
}

/// A redeemed code: the account, and its tokens, which are secret.
pub struct Redeemed {
    /// The account's id at the provider, which never changes.
    pub subject: String,
    pub address: String,
    pub refresh_token: String,
    pub access: Access,
    /// The scopes the user gave.
    pub scopes: Vec<String>,
}

/// A refresh: a new access token, and a new refresh token if the provider
/// replaced it.
pub struct Refreshed {
    pub access: Access,
    pub refresh_token: Option<String>,
}

/// An access token, and when it expires.
#[derive(Clone)]
pub struct Access {
    pub token: AccessToken,
    pub expires_at: Instant,
}

/// Why a provider's OAuth failed.
#[derive(Debug, thiserror::Error)]
pub enum OAuthError {
    /// The provider refused the grant (`invalid_grant`), for good.
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    Failed(String),
}

impl AccessToken {
    pub fn new(token: String) -> Self {
        Self(Secret::new(token))
    }

    pub fn expose(&self) -> &str {
        self.0.expose_secret()
    }
}

/// Redacts the token.
impl fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccessToken(..)")
    }
}

impl Access {
    /// `token`, which expires in `expires_in` seconds.
    pub fn new(token: String, expires_in: u64) -> Self {
        Self {
            token: AccessToken::new(token),
            expires_at: Instant::now() + Duration::from_secs(expires_in),
        }
    }
}

/// The providers a home with `config` connects: each the backend gave a
/// client for, in `clients`, that this version implements, at its real
/// endpoints, or at fakes under the config's `connect_url`.
pub fn providers(
    config: &HomeConfig,
    clients: &ConnectClients,
) -> Vec<Arc<dyn OAuthProvider>> {
    let backend = config.backend_url.trim_end_matches('/');
    let redirect_uri = format!("{backend}/v1/connect/return");
    let mut providers = Vec::<Arc<dyn OAuthProvider>>::new();
    if let Some(client) = &clients.google {
        let endpoints = match &config.connect_url {
            Some(url) => google::Endpoints::fake(url),
            None => Ok(google::Endpoints::real()),
        };
        match endpoints {
            Ok(endpoints) => providers.push(Arc::new(Google::new(
                client.clone(),
                redirect_uri,
                endpoints,
            ))),
            Err(e) => tracing::warn!("The config's connect_url: {e}"),
        }
    }
    providers
}
