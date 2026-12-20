//! Google as a connection's provider: OAuth's authorization code with PKCE
//! (S256), as a Web client whose secret every home is given, so that nothing
//! rests on the secret but PKCE; where Gmail's and Calendar's APIs are; and
//! the mailbox and the calendar over them ([`gmail`], [`calendar`]).

use async_trait::async_trait;
use lexe_bot_core::{
    api::GoogleClient,
    log::{ConnectionProvider, Grant},
};
use reqwest::{StatusCode, Url};
use serde::Deserialize;

use super::{
    Access, OAuthError, OAuthProvider, Redeemed, Refreshed, SignIn,
    oauth::{self, Tokens},
};
use crate::backend::Backend;

pub mod calendar;
pub mod drive;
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
    /// Drive's API, before its paths (`/drive/v3/...`, and
    /// `/upload/drive/v3/...` for an upload).
    drive: String,
    /// What an ID token's `iss` may be.
    issuers: Vec<String>,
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
            drive: "https://www.googleapis.com".to_owned(),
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
            drive: base.clone(),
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
    /// Every file read, and only lexe.bot's own written.
    const FILES: &[&str] = &[
        "https://www.googleapis.com/auth/drive.readonly",
        "https://www.googleapis.com/auth/drive.file",
    ];

    /// Google with `client`, redirecting to `redirect_uri`, at `endpoints`.
    pub fn new(
        client: GoogleClient,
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

    /// Posts `form` to the token endpoint.
    async fn post(&self, form: &[(&str, &str)]) -> Result<Tokens, OAuthError> {
        let url = &self.endpoints.token;
        oauth::post(&self.http, "Google", url, form, Self::refusal).await
    }

    /// The error that `status` and `body`, an OAuth error's, say:
    /// `invalid_grant` refuses the grant for good.
    fn refusal(status: StatusCode, body: &[u8]) -> OAuthError {
        match oauth::token_error(body, &[]) {
            Some("invalid_grant") => {
                let why = "Google no longer accepts lexe.bot's access to \
                           this account, so connect the account again";
                OAuthError::Refused(why.to_owned())
            }
            Some(error) => {
                let why = format!("Google answered {status}: {error}");
                OAuthError::Failed(why)
            }
            None => OAuthError::Failed(format!("Google answered {status}")),
        }
    }

    /// The account's id and address, from `id_token`, if it is Google's,
    /// and for this client.
    fn identity(&self, id_token: &str) -> Result<(String, String), OAuthError> {
        let claims = oauth::claims::<Claims>("Google", id_token)?;
        if !self.endpoints.issuers.contains(&claims.iss) {
            let why = "The ID token's issuer isn't Google".to_owned();
            return Err(OAuthError::Failed(why));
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
            Grant::Files => Self::FILES,
            Grant::Unknown => &[],
        }
    }

    fn api_base(&self, grant: Grant) -> Option<&str> {
        match grant {
            Grant::Mail => Some(&self.endpoints.gmail),
            Grant::Calendar => Some(&self.endpoints.calendar),
            Grant::Files => Some(&self.endpoints.drive),
            Grant::Unknown => None,
        }
    }

    /// Asks for offline access, and for consent each time, so that a
    /// refresh token always comes, for the account the user picks. The token
    /// covers all the account gave lexe.bot (`include_granted_scopes`), so
    /// that a second grant's token covers the first's too; a connection
    /// keeps only the grants its flows asked.
    fn authorize_url(
        &self,
        grants: &[Grant],
        state: &str,
        challenge: &str,
        sign_in: &SignIn,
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
        if let Some(hint) = &sign_in.hint {
            url.query_pairs_mut().append_pair("login_hint", hint);
        }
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
        let tokens = self.post(&form).await?;
        let missing = |what: &str| {
            OAuthError::Failed(format!("Google gave no {what}. Try again"))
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
        let tokens = self.post(&form).await?;
        Ok(Refreshed {
            access: Access::new(tokens.access_token, tokens.expires_in),
            refresh_token: tokens.refresh_token,
        })
    }

    /// Revokes every grant of the account to Google's project, every
    /// home's. The token goes in the body, not the query, so that no error
    /// that quotes the URL carries it.
    async fn revoke(&self, refresh_token: &str) -> Result<bool, OAuthError> {
        let form = [("token", refresh_token)];
        let response = self
            .http
            .post(&self.endpoints.revoke)
            .form(&form)
            .send()
            .await
            .map_err(|e| oauth::unreached("Google", e))?;
        let status = response.status();
        if status.is_success() {
            return Ok(true);
        }
        let body = Backend::body(response, oauth::MAX_BODY)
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
                 can connect, so ask your organisation's Google Workspace \
                 admin"
                    .to_owned(),
            error => match oauth::sign_in_error(error, &[]) {
                Some(error) => format!("Google refused the sign-in ({error})"),
                None => "Google refused the sign-in".to_owned(),
            },
        }
    }

    fn ungranted_why(&self, ungiven: &str) -> String {
        format!(
            "The access to {ungiven} was left unticked, so nothing was \
             connected. Connect again, and tick the boxes for what you want \
             connected"
        )
    }
}

#[cfg(test)]
mod test {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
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
        let any = SignIn::default();
        let url =
            google.authorize_url(&[Grant::Mail], "state", &challenge, &any);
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

        // The error names no issuer, which may be any text.
        let forged = claims("https://marker-5b1c.example.com", "ours");
        let why = google.identity(&id_token(forged)).unwrap_err();
        assert_eq!(why.to_string(), "The ID token's issuer isn't Google");
    }

    /// An error names a code that OAuth's RFC lists, and no other, as
    /// Google's answer may hold anything.
    #[test]
    fn an_error_names_only_known_codes() {
        crate::install_crypto();
        let client = GoogleClient {
            client_id: "ours".to_owned(),
            client_secret: "secret".to_owned(),
        };
        let google = google(client, Endpoints::real());
        let refusal = |error: &str| {
            let body = json!({ "error": error }).to_string();
            Google::refusal(StatusCode::BAD_REQUEST, body.as_bytes())
                .to_string()
        };

        let named = "Google answered 400 Bad Request: invalid_client";
        assert_eq!(refusal("invalid_client"), named);
        assert_eq!(refusal("marker-5b1c"), "Google answered 400 Bad Request");
        let why = google.refusal_why("invalid_scope");
        assert_eq!(why, "Google refused the sign-in (invalid_scope)");
        let why = google.refusal_why("marker-5b1c");
        assert_eq!(why, "Google refused the sign-in");
    }
}
