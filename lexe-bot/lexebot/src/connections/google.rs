//! Google as a connection's provider: OAuth's authorization code with PKCE
//! (S256), as a Web client whose secret every home is given, so that nothing
//! rests on the secret but PKCE; where Gmail's and Calendar's APIs are; and
//! the mailbox and the calendar over them ([`gmail`], [`calendar`]).

use std::time::Duration;

use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lexe_bot_core::{
    api::GoogleClient,
    log::{ConnectionProvider, Grant},
};
use reqwest::{StatusCode, Url};
use serde::{Deserialize, de::DeserializeOwned};

use super::{Access, OAuthError, OAuthProvider, Redeemed, Refreshed};
use crate::backend::{Backend, BackendError};

pub mod calendar;
pub mod gmail;

mod api;

/// Google, for one home.
pub struct Google {
    client: GoogleClient,
    /// The backend's return route.
    redirect_uri: String,
    endpoints: Endpoints,
    http: reqwest::Client,
}

/// Where Google's OAuth and APIs are: Google's own, or fakes under a
/// config's `connect_url`.
pub struct Endpoints {
    authorize: Url,
    token: String,
    revoke: String,
    /// Gmail's API, before its paths (`/gmail/v1/...`).
    gmail: String,
    /// Calendar's API, before its paths (`/calendar/v3/...`).
    calendar: String,
    /// What an ID token's `iss` may be.
    issuers: Vec<String>,
}

/// The token endpoint's answer, to a code or a refresh token. Its tokens
/// are secret.
#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
    /// The scopes given, space-delimited.
    scope: Option<String>,
    id_token: Option<String>,
}

/// An OAuth error's body.
#[derive(Deserialize)]
struct ErrorBody {
    error: String,
}

/// What `lexebot` reads of an ID token.
#[derive(Deserialize)]
struct Claims {
    iss: String,
    aud: String,
    sub: String,
    email: Option<String>,
}

impl Endpoints {
    /// Google's own.
    pub fn real() -> Self {
        let authorize = "https://accounts.google.com/o/oauth2/v2/auth";
        Self {
            authorize: Url::parse(authorize).expect("A URL"),
            token: "https://oauth2.googleapis.com/token".to_owned(),
            revoke: "https://oauth2.googleapis.com/revoke".to_owned(),
            gmail: "https://gmail.googleapis.com".to_owned(),
            calendar: "https://www.googleapis.com".to_owned(),
            issuers: vec![
                "https://accounts.google.com".to_owned(),
                "accounts.google.com".to_owned(),
            ],
        }
    }

    /// The fakes under a config's `connect_url`: each is
    /// `{connect_url}/google` then its path at Google, and that prefix is
    /// the ID token's issuer.
    pub fn fake(connect_url: &str) -> Result<Self, String> {
        let base = format!("{}/google", connect_url.trim_end_matches('/'));
        let authorize = format!("{base}/o/oauth2/v2/auth");
        Ok(Self {
            authorize: Url::parse(&authorize).map_err(|e| e.to_string())?,
            token: format!("{base}/token"),
            revoke: format!("{base}/revoke"),
            gmail: base.clone(),
            calendar: base.clone(),
            issuers: vec![base],
        })
    }
}

impl Google {
    /// Asked with every grant: the account's id and address, which the ID
    /// token carries.
    const IDENTITY: &[&str] = &["openid", "email"];
    const MAIL: &[&str] = &[
        "https://www.googleapis.com/auth/gmail.readonly",
        "https://www.googleapis.com/auth/gmail.compose",
    ];
    const CALENDAR: &[&str] = &[
        "https://www.googleapis.com/auth/calendar.events",
        "https://www.googleapis.com/auth/calendar.calendarlist.readonly",
    ];
    const TIMEOUT: Duration = Duration::from_secs(30);
    /// The most a token endpoint's answer may take.
    const MAX_BODY: usize = 64 * 1024;

    /// Google with `client`, redirecting to `redirect_uri`, at `endpoints`.
    pub fn new(
        client: GoogleClient,
        redirect_uri: String,
        endpoints: Endpoints,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Self::TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("A client with a timeout builds");
        Self {
            client,
            redirect_uri,
            endpoints,
            http,
        }
    }

    /// Posts `form` to `url`, and takes its JSON, or the OAuth error it
    /// answers: `invalid_grant` refuses the grant for good.
    async fn post<R: DeserializeOwned>(
        &self,
        url: &str,
        form: &[(&str, &str)],
    ) -> Result<R, OAuthError> {
        let failed = |why: String| OAuthError::Failed(why);
        let response = self
            .http
            .post(url)
            .form(form)
            .send()
            .await
            .map_err(Self::unreached)?;
        let status = response.status();
        let body =
            Backend::body(response, Self::MAX_BODY).await.map_err(|e| {
                let why = match e {
                    BackendError::TooLong { .. } =>
                        "Google's answer is too long",
                    _ => "Google's answer was cut off",
                };
                failed(why.to_owned())
            })?;
        if status.is_success() {
            return serde_json::from_slice(&body).map_err(|e| {
                failed(format!("Google's answer is malformed: {e}"))
            });
        }
        Err(Self::refusal(status, &body))
    }

    /// Why a request to Google got no answer. A `reqwest::Error`'s words
    /// carry the request's URL, so these are words of its own.
    fn unreached(e: reqwest::Error) -> OAuthError {
        let why = match e.is_timeout() {
            true => "Google didn't answer in time",
            false => "Couldn't reach Google",
        };
        OAuthError::Failed(why.to_owned())
    }

    /// The error that `status` and `body`, an OAuth error's, say.
    fn refusal(status: StatusCode, body: &[u8]) -> OAuthError {
        match serde_json::from_slice::<ErrorBody>(body) {
            Ok(ErrorBody { error }) if error == "invalid_grant" => {
                let why = "Google refused the grant: connect the account again";
                OAuthError::Refused(why.to_owned())
            }
            Ok(ErrorBody { error }) => {
                let why = format!("Google answered {status}: {error}");
                OAuthError::Failed(why)
            }
            Err(_) => OAuthError::Failed(format!("Google answered {status}")),
        }
    }

    /// The account's id and address, from `id_token`, which came straight
    /// from Google's token endpoint over TLS, so that its signature needn't
    /// be checked: only that it is Google's, and for this client.
    fn identity(&self, id_token: &str) -> Result<(String, String), OAuthError> {
        let malformed =
            || OAuthError::Failed("Google's ID token is malformed".to_owned());
        let payload = id_token.split('.').nth(1).ok_or_else(malformed)?;
        let payload =
            URL_SAFE_NO_PAD.decode(payload).map_err(|_| malformed())?;
        let claims = serde_json::from_slice::<Claims>(&payload)
            .map_err(|_| malformed())?;
        if !self.endpoints.issuers.contains(&claims.iss) {
            return Err(OAuthError::Failed(format!(
                "The ID token's issuer isn't Google: {}",
                claims.iss
            )));
        }
        if claims.aud != self.client.client_id {
            let why = "The ID token is for another client".to_owned();
            return Err(OAuthError::Failed(why));
        }
        let address = claims.email.ok_or_else(|| {
            OAuthError::Failed(
                "Google didn't say the account's address".to_owned(),
            )
        })?;
        Ok((claims.sub, address))
    }
}

#[async_trait]
impl OAuthProvider for Google {
    fn provider(&self) -> ConnectionProvider {
        ConnectionProvider::Google
    }

    fn scopes(&self, grant: Grant) -> &'static [&'static str] {
        match grant {
            Grant::Mail => Self::MAIL,
            Grant::Calendar => Self::CALENDAR,
            Grant::Unknown => &[],
        }
    }

    fn api_base(&self, grant: Grant) -> Option<&str> {
        match grant {
            Grant::Mail => Some(&self.endpoints.gmail),
            Grant::Calendar => Some(&self.endpoints.calendar),
            Grant::Unknown => None,
        }
    }

    /// Asks for offline access, and for consent each time, so that a
    /// refresh token always comes, for the account the user picks. A second
    /// grant adds to the first (`include_granted_scopes`).
    fn authorize_url(
        &self,
        grants: &[Grant],
        state: &str,
        challenge: &str,
    ) -> String {
        let scopes = grants.iter().flat_map(|grant| self.scopes(*grant));
        let scope = Self::IDENTITY
            .iter()
            .chain(scopes)
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        let mut url = self.endpoints.authorize.clone();
        url.query_pairs_mut()
            .append_pair("client_id", &self.client.client_id)
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", &scope)
            .append_pair("access_type", "offline")
            .append_pair("include_granted_scopes", "true")
            .append_pair("prompt", "select_account consent")
            .append_pair("state", state)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256");
        url.into()
    }

    async fn redeem(
        &self,
        code: &str,
        verifier: &str,
    ) -> Result<Redeemed, OAuthError> {
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", &self.client.client_id),
            ("client_secret", &self.client.client_secret),
            ("redirect_uri", &self.redirect_uri),
            ("code_verifier", verifier),
        ];
        let tokens = self.post::<Tokens>(&self.endpoints.token, &form).await?;
        let missing = |what: &str| {
            OAuthError::Failed(format!("Google gave no {what}; try again"))
        };
        let refresh_token = tokens
            .refresh_token
            .ok_or_else(|| missing("refresh token"))?;
        let id_token = tokens.id_token.ok_or_else(|| missing("ID token"))?;
        let (subject, address) = self.identity(&id_token)?;
        let scopes = tokens.scope.unwrap_or_default();
        Ok(Redeemed {
            subject,
            address,
            refresh_token,
            access: Access::new(tokens.access_token, tokens.expires_in),
            scopes: scopes.split_whitespace().map(str::to_owned).collect(),
        })
    }

    async fn refresh(
        &self,
        refresh_token: &str,
    ) -> Result<Refreshed, OAuthError> {
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", &self.client.client_id),
            ("client_secret", &self.client.client_secret),
        ];
        let tokens = self.post::<Tokens>(&self.endpoints.token, &form).await?;
        Ok(Refreshed {
            access: Access::new(tokens.access_token, tokens.expires_in),
            refresh_token: tokens.refresh_token,
        })
    }

    /// Revokes every grant of the account to Google's project, every
    /// home's. The token goes in the body, not the query, so that no error
    /// that quotes the URL carries it.
    async fn revoke(&self, refresh_token: &str) -> Result<(), OAuthError> {
        let form = [("token", refresh_token)];
        let response = self
            .http
            .post(&self.endpoints.revoke)
            .form(&form)
            .send()
            .await
            .map_err(Self::unreached)?;
        let status = response.status();
        if status.is_success() {
            return Ok(());
        }
        let body = Backend::body(response, Self::MAX_BODY)
            .await
            .unwrap_or_default();
        Err(Self::refusal(status, &body))
    }

    fn refusal_why(&self, error: &str) -> String {
        match error {
            "access_denied" =>
                "You said no at Google, so nothing was connected".to_owned(),
            "admin_policy_enforced" | "org_internal" =>
                "Your organisation must let lexe.bot in before this account \
                 can connect: ask its Google Workspace admin"
                    .to_owned(),
            error => format!("Google refused the sign-in ({error})"),
        }
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use lexe_sha256::sha256;
    use serde_json::json;

    use super::*;
    use crate::test_utils::google::{Consent, FakeGoogle, GoogleAccount};

    fn google(client: GoogleClient, endpoints: Endpoints) -> Google {
        let redirect_uri = "http://127.0.0.1:1/v1/connect/return".to_owned();
        Google::new(client, redirect_uri, endpoints)
    }

    /// A code redeems once, with its verifier, for the account its ID token
    /// names and the scopes given. Its refresh token refreshes until
    /// revoked, after which Google refuses it for good.
    #[tokio::test]
    async fn a_code_redeems_then_refreshes_until_revoked() {
        crate::install_crypto();
        let fake = FakeGoogle::start().await;
        let ada = GoogleAccount::new("1001", "ada@example.com");
        fake.consent(Consent::Give {
            account: ada,
            unticked: Vec::new(),
        });
        let endpoints = Endpoints::fake(&fake.url).unwrap();
        let google = google(fake.client.clone(), endpoints);

        let verifier = "a".repeat(43);
        let challenge = sha256::digest(verifier.as_bytes());
        let challenge = URL_SAFE_NO_PAD.encode(challenge.as_slice());
        let url = google.authorize_url(&[Grant::Mail], "state", &challenge);
        let redirect = FakeGoogle::sign_in(&url).await;
        let (_, code) = redirect
            .query_pairs()
            .find(|(name, _)| name == "code")
            .unwrap();

        let redeemed = google.redeem(&code, &verifier).await.unwrap();
        assert_eq!(redeemed.subject, "1001");
        assert_eq!(redeemed.address, "ada@example.com");
        for scope in Google::MAIL {
            assert!(redeemed.scopes.iter().any(|s| s == scope));
        }
        let again = google.redeem(&code, &verifier).await;
        assert!(matches!(again, Err(OAuthError::Refused(_))));

        let token = redeemed.refresh_token;
        google.refresh(&token).await.unwrap();
        google.revoke(&token).await.unwrap();
        let refused = google.refresh(&token).await;
        assert!(matches!(refused, Err(OAuthError::Refused(_))));
        assert!(google.revoke(&token).await.is_err());
    }

    /// An ID token is read only if Google issued it for this client, with
    /// the account's address.
    #[test]
    fn an_id_token_must_be_for_this_client() {
        crate::install_crypto();
        let client = GoogleClient {
            client_id: "ours".to_owned(),
            client_secret: "secret".to_owned(),
        };
        let google = google(client, Endpoints::real());
        let id_token = |claims: serde_json::Value| {
            let claims = URL_SAFE_NO_PAD.encode(claims.to_string());
            format!("e30.{claims}.c2ln")
        };
        let claims = |iss: &str, aud: &str| {
            let address = "ada@example.com";
            json!({ "iss": iss, "aud": aud, "sub": "1001", "email": address })
        };

        let ours =
            google.identity(&id_token(claims("accounts.google.com", "ours")));
        let expected = ("1001".to_owned(), "ada@example.com".to_owned());
        assert_eq!(ours.unwrap(), expected);
        let iss = "https://accounts.google.com";
        let wrong = [
            claims("https://accounts.example.com", "ours"),
            claims(iss, "theirs"),
            json!({ "iss": iss, "aud": "ours", "sub": "1001" }),
        ];
        for claims in wrong {
            assert!(google.identity(&id_token(claims)).is_err());
        }
        assert!(google.identity("not a token").is_err());
    }
}
