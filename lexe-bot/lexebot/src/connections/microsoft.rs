//! Microsoft as a connection's provider: OAuth's authorization code with
//! PKCE (S256) at the identity platform's `common` tenant, which takes
//! personal accounts and work or school ones, as a public client, which
//! has no secret; where Graph is; and the mail ([`outlook`]) and the
//! calendars ([`calendar`]) over it.
//! The pages it follows:
//!
//! - The flow: <https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow>
//! - Its scopes: <https://learn.microsoft.com/en-us/entra/identity-platform/scopes-oidc>
//!   and <https://learn.microsoft.com/en-us/entra/identity-platform/consent-types-developer>
//! - An ID token's claims: <https://learn.microsoft.com/en-us/entra/identity-platform/id-token-claims-reference>
//! - Refresh tokens: <https://learn.microsoft.com/en-us/entra/identity-platform/refresh-tokens>

use async_trait::async_trait;
use lexe_bot_core::{
    api::MicrosoftClient,
    log::{ConnectionProvider, Grant},
};
use reqwest::{StatusCode, Url};
use serde::Deserialize;

use super::{
    Access, OAuthError, OAuthProvider, Redeemed, Refreshed, SignIn,
    oauth::{self, Tokens},
};

pub mod calendar;
pub mod onedrive;
pub mod outlook;
pub mod zones;

mod api;

/// Microsoft, for one home.
pub struct Microsoft {
    client: MicrosoftClient,
    /// The backend's return route.
    redirect_uri: String,
    endpoints: Endpoints,
    http: reqwest::Client,
}

/// Where Microsoft's OAuth and Graph are: Microsoft's own, or fakes under a
/// config's `connect_url`.
pub struct Endpoints {
    authorize: Url,
    token: String,
    /// Graph, before its paths (`/v1.0/...`).
    graph: String,
    /// What an ID token's `iss` is, before `/{tid}/v2.0`.
    issuer: String,
}

/// What `lexebot` reads of an ID token.
#[derive(Deserialize)]
struct Claims {
    iss: String,
    aud: String,
    /// The account's tenant: its organisation, or the one of every
    /// personal account.
    tid: String,
    /// The account's id in its tenant, which `profile` asks for.
    oid: String,
    email: Option<String>,
    /// What the account signs in with, which `profile` asks for.
    preferred_username: Option<String>,
}

impl Endpoints {
    /// Microsoft Graph's own base.
    pub(super) const GRAPH: &str = "https://graph.microsoft.com";

    /// Microsoft's own.
    pub fn real() -> Self {
        let login = "https://login.microsoftonline.com";
        let authorize = format!("{login}/common/oauth2/v2.0/authorize");
        Self {
            authorize: Url::parse(&authorize).expect("A URL"),
            token: format!("{login}/common/oauth2/v2.0/token"),
            graph: Self::GRAPH.to_owned(),
            issuer: login.to_owned(),
        }
    }

    /// The fakes under a config's `connect_url`: each is
    /// `{connect_url}/microsoft` then its path at Microsoft, and that
    /// prefix begins the ID token's issuer.
    pub fn fake(connect_url: &str) -> Result<Self, String> {
        let base = format!("{}/microsoft", connect_url.trim_end_matches('/'));
        let authorize = format!("{base}/common/oauth2/v2.0/authorize");
        Ok(Self {
            authorize: Url::parse(&authorize).map_err(|e| e.to_string())?,
            token: format!("{base}/common/oauth2/v2.0/token"),
            graph: base.clone(),
            issuer: base,
        })
    }
}

impl Microsoft {
    /// Asked with every grant: the account's tenant, id and address, which
    /// the ID token carries, and a refresh token (`offline_access`).
    const IDENTITY: &[&str] = &["openid", "profile", "email", "offline_access"];
    /// Graph's, by the short names that mean Graph's.
    const MAIL: &[&str] = &["Mail.ReadWrite", "Mail.Send"];
    const CALENDAR: &[&str] = &["Calendars.ReadWrite"];
    /// Reads everything the account can, and writes to lexe.bot's own
    /// folder alone.
    const FILES: &[&str] = &["Files.Read", "Files.ReadWrite.AppFolder"];
    /// How a scope of Graph's begins when given in full, as a token's
    /// answer may give it, or percent-encoded, as the flow's page shows it.
    const GRAPH: &[&str] = &[
        "https://graph.microsoft.com/",
        "https%3A%2F%2Fgraph.microsoft.com%2F",
    ];
    /// The codes Microsoft's docs list for its token endpoint's errors
    /// besides RFC 6749's.
    const TOKEN_ERRORS: &[&str] = &[
        "consent_required",
        "interaction_required",
        "invalid_resource",
        "temporarily_unavailable",
    ];

    /// Microsoft with `client`, redirecting to `redirect_uri`, at
    /// `endpoints`.
    pub fn new(
        client: MicrosoftClient,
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
        oauth::post(&self.http, "Microsoft", url, form, Self::refusal).await
    }

    /// The error that `status` and `body`, an OAuth error's, say: one that
    /// asks the user to sign in again refuses the grant for good.
    fn refusal(status: StatusCode, body: &[u8]) -> OAuthError {
        match oauth::token_error(body, Self::TOKEN_ERRORS) {
            Some(
                "invalid_grant" | "interaction_required" | "consent_required",
            ) => OAuthError::Refused(
                "Microsoft no longer accepts lexe.bot's access to this \
                 account, so connect the account again"
                    .to_owned(),
            ),
            Some(error) => OAuthError::Failed(format!(
                "Microsoft answered {status}: {error}"
            )),
            None => OAuthError::Failed(format!("Microsoft answered {status}")),
        }
    }

    /// The account's id and address, from `id_token`, if Microsoft issued
    /// it for this client. The id is the tenant's and the account's in it,
    /// as the claims page keys an account: `oid` is the same in every app,
    /// but not in every tenant.
    fn identity(&self, id_token: &str) -> Result<(String, String), OAuthError> {
        let claims = oauth::claims::<Claims>("Microsoft", id_token)?;
        let issuer = format!("{}/{}/v2.0", self.endpoints.issuer, claims.tid);
        if claims.iss != issuer {
            let why = "The ID token's issuer isn't Microsoft".to_owned();
            return Err(OAuthError::Failed(why));
        }
        if claims.aud != self.client.client_id {
            let why = "The ID token is for another client".to_owned();
            return Err(OAuthError::Failed(why));
        }
        // A work account may have no `email`, and then the name it signs in
        // with is its address.
        let address = claims
            .email
            .or(claims.preferred_username)
            .filter(|address| address.contains('@'))
            .ok_or_else(|| {
                OAuthError::Failed(
                    "Microsoft didn't say the account's address".to_owned(),
                )
            })?;
        Ok((format!("{}/{}", claims.tid, claims.oid), address))
    }

    /// The scopes in `scope`, a token answer's, that the grants need,
    /// spelled as [`OAuthProvider::scopes`] spells them: Microsoft may give
    /// one of Graph's in full, and in any case.
    fn granted(scope: &str) -> Vec<String> {
        let needed = Self::MAIL.iter().chain(Self::CALENDAR).chain(Self::FILES);
        let short = |given: &'_ str| {
            let prefixed = Self::GRAPH.iter().find_map(|prefix| {
                let (head, rest) = given.split_at_checked(prefix.len())?;
                head.eq_ignore_ascii_case(prefix).then_some(rest)
            });
            prefixed.unwrap_or(given).to_owned()
        };
        scope
            .split_whitespace()
            .map(short)
            .filter_map(|given| {
                let mut needed = needed.clone();
                needed.find(|scope| scope.eq_ignore_ascii_case(&given))
            })
            .map(|scope| scope.to_string())
            .collect()
    }
}

#[async_trait]
impl OAuthProvider for Microsoft {
    fn provider(&self) -> ConnectionProvider {
        ConnectionProvider::Microsoft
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
            Grant::Mail | Grant::Calendar | Grant::Files =>
                Some(&self.endpoints.graph),
            Grant::Unknown => None,
        }
    }

    /// Has the user pick the account each time. What they consent to adds
    /// to what the account gave before, so a second grant's token grants
    /// the first's too; a connection keeps only the grants its flows asked.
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
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("response_mode", "query")
            .append_pair("scope", &scope)
            .append_pair("prompt", "select_account")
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
            ("client_id", self.client.client_id.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &self.redirect_uri),
            ("code_verifier", verifier),
        ];
        let tokens = self.post(&form).await?;
        let missing = |what: &str| {
            OAuthError::Failed(format!("Microsoft gave no {what}. Try again"))
        };
        let refresh_token = tokens
            .refresh_token
            .ok_or_else(|| missing("refresh token"))?;
        let id_token = tokens.id_token.ok_or_else(|| missing("ID token"))?;
        let (subject, address) = self.identity(&id_token)?;
        Ok(Redeemed {
            subject,
            address,
            refresh_token,
            access: Access::new(tokens.access_token, tokens.expires_in),
            scopes: Self::granted(tokens.scope.as_deref().unwrap_or_default()),
        })
    }

    /// Each refresh answers a new refresh token, and the old one lives on
    /// until it expires.
    async fn refresh(
        &self,
        refresh_token: &str,
    ) -> Result<Refreshed, OAuthError> {
        let form = [
            ("client_id", self.client.client_id.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ];
        let tokens = self.post(&form).await?;
        Ok(Refreshed {
            access: Access::new(tokens.access_token, tokens.expires_in),
            refresh_token: tokens.refresh_token,
        })
    }

    /// Revokes nothing: Microsoft has no endpoint that revokes a public
    /// client's grant, so the user takes access away at Microsoft.
    async fn revoke(&self, _: &str) -> Result<bool, OAuthError> {
        Ok(false)
    }

    /// Microsoft doesn't say which error a user comes back with whose
    /// organisation must approve lexe.bot first, so `access_denied`, a no,
    /// may be that too.
    fn refusal_why(&self, error: &str) -> String {
        match error {
            "access_denied" =>
                "You said no at Microsoft, or your organisation must approve \
                 lexe.bot first, so nothing was connected. Your \
                 organisation's Microsoft 365 admin can approve lexe.bot"
                    .to_owned(),
            "consent_required" =>
                "Your organisation must approve lexe.bot before this account \
                 can connect, so ask your organisation's Microsoft 365 admin"
                    .to_owned(),
            "temporarily_unavailable" | "server_error" =>
                "Microsoft couldn't sign you in just now. Try again in a few \
                 minutes"
                    .to_owned(),
            // Microsoft's docs list one code besides RFC 6749's.
            error => match oauth::sign_in_error(error, &["invalid_resource"]) {
                Some(error) =>
                    format!("Microsoft refused the sign-in ({error})"),
                None => "Microsoft refused the sign-in".to_owned(),
            },
        }
    }

    /// Microsoft's consent has no box to untick, so a token that lacks a
    /// grant is one whose organisation approved less than lexe.bot asks.
    fn ungranted_why(&self, ungiven: &str) -> String {
        format!(
            "Microsoft gave no access to {ungiven}, so nothing was \
             connected. Your organisation may have approved less than \
             lexe.bot asks for, and your organisation's Microsoft 365 \
             admin can change the approval"
        )
    }
}

#[cfg(test)]
mod test {
    use std::collections::BTreeMap;

    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use lexe_byte_array::ByteArray;
    use lexe_sha256::sha256;
    use serde_json::json;

    use super::*;
    use crate::test_utils::microsoft::{
        Consent, FakeMicrosoft, MicrosoftAccount, Spelling,
    };

    fn microsoft(client: MicrosoftClient, endpoints: Endpoints) -> Microsoft {
        let redirect_uri = "http://127.0.0.1:1/v1/connect/return".to_owned();
        Microsoft::new(client, redirect_uri, endpoints)
    }

    /// Signs in at `fake` for `grants` as its consent says, returning the
    /// code and its verifier.
    async fn sign_in(microsoft: &Microsoft, grants: &[Grant]) -> [String; 2] {
        let verifier = "a".repeat(43);
        let challenge = sha256::digest(verifier.as_bytes());
        let challenge = URL_SAFE_NO_PAD.encode(challenge.as_slice());
        let any = SignIn::default();
        let url = microsoft.authorize_url(grants, "state", &challenge, &any);
        let redirect = FakeMicrosoft::sign_in(&url).await;
        let query = redirect.query_pairs().into_owned();
        let query = query.collect::<BTreeMap<_, _>>();
        assert_eq!(query["state"], "state");
        [query["code"].clone(), verifier]
    }

    /// The URL asks the `common` tenant for the grants' scopes and the
    /// account's, with PKCE, and has the user pick the account.
    #[test]
    fn the_authorize_url_asks_for_the_grants() {
        let client = MicrosoftClient {
            client_id: "ours".to_owned(),
        };
        let microsoft = microsoft(client, Endpoints::real());
        let grants = [Grant::Mail, Grant::Calendar];
        let any = SignIn::default();
        let url = microsoft.authorize_url(&grants, "state", "challenge", &any);
        let url = Url::parse(&url).unwrap();
        let authorize =
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize";
        assert_eq!(url.as_str().split('?').next(), Some(authorize));
        let query = url.query_pairs().into_owned().collect::<BTreeMap<_, _>>();
        let expected = [
            ("client_id", "ours"),
            ("response_type", "code"),
            ("redirect_uri", "http://127.0.0.1:1/v1/connect/return"),
            ("response_mode", "query"),
            (
                "scope",
                "openid profile email offline_access Mail.ReadWrite \
                 Mail.Send Calendars.ReadWrite",
            ),
            ("prompt", "select_account"),
            ("state", "state"),
            ("code_challenge", "challenge"),
            ("code_challenge_method", "S256"),
        ];
        let expected = expected.map(|(k, v)| (k.to_owned(), v.to_owned()));
        assert_eq!(query, BTreeMap::from(expected));

        // Files ask to read the drive, and to write the app's folder alone.
        let url = microsoft.authorize_url(&[Grant::Files], "s", "c", &any);
        let url = Url::parse(&url).unwrap();
        let scope = url.query_pairs().find(|(k, _)| k == "scope").unwrap().1;
        assert_eq!(
            scope,
            "openid profile email offline_access Files.Read \
             Files.ReadWrite.AppFolder"
        );
    }

    /// A hint adds the account it suggests as `login_hint`, and nothing
    /// else to what the URL asks; Microsoft's page has the user pick the
    /// account each time, so a sign-in afresh adds nothing.
    #[test]
    fn a_hint_suggests_the_account() {
        let client = MicrosoftClient {
            client_id: "ours".to_owned(),
        };
        let microsoft = microsoft(client, Endpoints::real());
        let query = |sign_in| {
            let url =
                microsoft.authorize_url(&[Grant::Mail], "s", "c", &sign_in);
            let url = Url::parse(&url).unwrap();
            url.query_pairs().into_owned().collect::<BTreeMap<_, _>>()
        };
        let mut expected = query(SignIn::default());
        let afresh = SignIn {
            hint: None,
            afresh: true,
        };
        assert_eq!(query(afresh), expected);
        let hint = "ada@outlook.com".to_owned();
        expected.insert("login_hint".to_owned(), hint.clone());
        let hinted = SignIn {
            hint: Some(hint),
            afresh: false,
        };
        assert_eq!(query(hinted), expected);
    }

    /// A code redeems once, with its verifier, for the personal account its
    /// ID token names and the scopes given. Each refresh answers a new
    /// refresh token, the old one living on, until the user takes access
    /// away, after which Microsoft refuses it for good. Nothing revokes.
    #[tokio::test]
    async fn a_code_redeems_then_refreshes_rolling_its_token() {
        crate::install_crypto();
        let fake = FakeMicrosoft::start().await;
        let id = "00000000-0000-0000-66f3-3332eca7ea81";
        let ada = MicrosoftAccount::personal(id, "ada@outlook.com");
        fake.consent(Consent::Give(ada.clone()));
        let endpoints = Endpoints::fake(&fake.url).unwrap();
        let microsoft = microsoft(fake.client.clone(), endpoints);

        let [code, _] = sign_in(&microsoft, &[Grant::Mail]).await;
        let wrong = microsoft.redeem(&code, &"b".repeat(43)).await;
        assert!(matches!(wrong, Err(OAuthError::Refused(_))));
        let [code, verifier] = sign_in(&microsoft, &[Grant::Mail]).await;
        let redeemed = microsoft.redeem(&code, &verifier).await.unwrap();
        let subject = format!("{}/{id}", MicrosoftAccount::CONSUMERS);
        assert_eq!(redeemed.subject, subject);
        assert_eq!(redeemed.address, "ada@outlook.com");
        assert_eq!(redeemed.scopes, Microsoft::MAIL);
        let again = microsoft.redeem(&code, &verifier).await;
        assert!(matches!(again, Err(OAuthError::Refused(_))));

        let first = redeemed.refresh_token;
        let rolled = microsoft.refresh(&first).await.unwrap().refresh_token;
        let rolled = rolled.expect("A new refresh token");
        assert_ne!(rolled, first);
        assert!(fake.is_live(&first));
        microsoft.refresh(&rolled).await.unwrap();
        assert_eq!(fake.refreshes(), 2);

        assert!(!microsoft.revoke(&rolled).await.unwrap());
        assert!(fake.is_live(&rolled));
        fake.revoke_account(&ada);
        let refused = microsoft.refresh(&rolled).await;
        assert!(matches!(refused, Err(OAuthError::Refused(_))));
    }

    /// The scopes given are read whether Microsoft spells them as asked or
    /// in full, and a second grant's token grants the first's too.
    #[tokio::test]
    async fn the_scopes_are_read_however_spelled() {
        crate::install_crypto();
        let fake = FakeMicrosoft::start().await;
        let tenant = "72f988bf-86f1-41af-91ab-2d7cd011db47";
        let id = "9f4880d8-80ba-4c40-97bc-f7a23c703084";
        let bob = MicrosoftAccount::work(tenant, id, "bob@contoso.example");
        fake.consent(Consent::Give(bob));
        fake.spell_scopes(Spelling::Full);
        let endpoints = Endpoints::fake(&fake.url).unwrap();
        let microsoft = microsoft(fake.client.clone(), endpoints);

        let [code, verifier] = sign_in(&microsoft, &[Grant::Mail]).await;
        let redeemed = microsoft.redeem(&code, &verifier).await.unwrap();
        assert_eq!(redeemed.scopes, Microsoft::MAIL);
        let [code, verifier] = sign_in(&microsoft, &[Grant::Calendar]).await;
        let mut scopes =
            microsoft.redeem(&code, &verifier).await.unwrap().scopes;
        scopes.sort();
        let both = ["Calendars.ReadWrite", "Mail.ReadWrite", "Mail.Send"];
        assert_eq!(scopes, both);

        let given: [(&str, &[&str]); 5] = [
            ("Mail.ReadWrite Mail.Send openid profile email", &both[1..]),
            (
                "https://graph.microsoft.com/CALENDARS.readwrite",
                &both[..1],
            ),
            ("https%3A%2F%2Fgraph.microsoft.com%2Fmail.send", &both[2..]),
            ("Mail.Read https://outlook.office.com/Mail.Send", &[]),
            ("", &[]),
        ];
        for (scope, expected) in given {
            assert_eq!(Microsoft::granted(scope), expected, "{scope}");
        }
    }

    /// An account is its tenant's and its id there, so the same id in
    /// another tenant is another account. A work account's address is the
    /// name it signs in with when its ID token has no `email`.
    #[test]
    fn an_id_token_names_the_account_in_its_tenant() {
        crate::install_crypto();
        let client = MicrosoftClient {
            client_id: "ours".to_owned(),
        };
        let microsoft = microsoft(client, Endpoints::real());
        let id_token = |claims: serde_json::Value| {
            let claims = URL_SAFE_NO_PAD.encode(claims.to_string());
            format!("e30.{claims}.c2ln")
        };
        let login = "https://login.microsoftonline.com";
        let claims = |tid: &str, aud: &str| {
            json!({
                "iss": format!("{login}/{tid}/v2.0"),
                "aud": aud,
                "tid": tid,
                "oid": "1001",
                "preferred_username": "ada@contoso.example",
            })
        };

        let work = microsoft.identity(&id_token(claims("t1", "ours")));
        let expected = ("t1/1001".to_owned(), "ada@contoso.example".to_owned());
        assert_eq!(work.unwrap(), expected);
        let other = microsoft.identity(&id_token(claims("t2", "ours")));
        assert_eq!(other.unwrap().0, "t2/1001");
        let mut personal = claims(MicrosoftAccount::CONSUMERS, "ours");
        personal["email"] = json!("ada@outlook.com");
        personal["preferred_username"] = json!("+15550100");
        let personal = microsoft.identity(&id_token(personal)).unwrap();
        assert_eq!(personal.1, "ada@outlook.com");

        let mut elsewhere = claims("t1", "ours");
        elsewhere["iss"] = json!(format!("{login}/t2/v2.0"));
        let mut no_address = claims("t1", "ours");
        no_address["preferred_username"] = json!("+15550100");
        let wrong = [elsewhere, claims("t1", "theirs"), no_address];
        for claims in wrong {
            assert!(microsoft.identity(&id_token(claims)).is_err());
        }
        assert!(microsoft.identity("not a token").is_err());

        // The error names no issuer, which may be any text.
        let mut forged = claims("t1", "ours");
        forged["iss"] = json!("https://marker-5b1c.example.com/t1/v2.0");
        let why = microsoft.identity(&id_token(forged)).unwrap_err();
        assert_eq!(why.to_string(), "The ID token's issuer isn't Microsoft");
    }

    /// An error names a code that OAuth's RFC or Microsoft's docs list, and
    /// no other, as Microsoft's answer may hold anything.
    #[test]
    fn an_error_names_only_known_codes() {
        crate::install_crypto();
        let client = MicrosoftClient {
            client_id: "ours".to_owned(),
        };
        let microsoft = microsoft(client, Endpoints::real());
        let refusal = |error: &str| {
            let body = json!({ "error": error }).to_string();
            Microsoft::refusal(StatusCode::BAD_REQUEST, body.as_bytes())
                .to_string()
        };

        let named =
            "Microsoft answered 400 Bad Request: temporarily_unavailable";
        assert_eq!(refusal("temporarily_unavailable"), named);
        let unnamed = "Microsoft answered 400 Bad Request";
        assert_eq!(refusal("marker-5b1c"), unnamed);
        let why = microsoft.refusal_why("invalid_resource");
        assert_eq!(why, "Microsoft refused the sign-in (invalid_resource)");
        let why = microsoft.refusal_why("marker-5b1c");
        assert_eq!(why, "Microsoft refused the sign-in");
    }

    /// An error that asks the user to sign in again refuses the grant for
    /// good; one of Microsoft's own failing is for later.
    #[test]
    fn a_token_error_says_whether_to_connect_again() {
        let body = |error: &str| {
            let description = "AADSTS70008: The provided authorization code \
                               or refresh token has expired.\r\nTrace ID: \
                               x\r\nCorrelation ID: y\r\nTimestamp: z";
            json!({
                "error": error,
                "error_description": description,
                "error_codes": [70008],
                "timestamp": "2016-01-09 02:02:12Z",
                "trace_id": "x",
                "correlation_id": "y",
            })
            .to_string()
        };
        let status = StatusCode::BAD_REQUEST;
        for error in
            ["invalid_grant", "interaction_required", "consent_required"]
        {
            let refusal = Microsoft::refusal(status, body(error).as_bytes());
            assert!(matches!(refusal, OAuthError::Refused(_)), "{error}");
        }
        for error in ["temporarily_unavailable", "server_error"] {
            let refusal = Microsoft::refusal(status, body(error).as_bytes());
            assert!(matches!(refusal, OAuthError::Failed(_)), "{error}");
        }
        let refusal = Microsoft::refusal(status, b"<html>");
        assert!(matches!(refusal, OAuthError::Failed(_)));
    }

    /// A sign-in that comes back refused says why in Microsoft's terms.
    #[tokio::test]
    async fn a_refused_sign_in_says_why() {
        crate::install_crypto();
        let fake = FakeMicrosoft::start().await;
        fake.consent(Consent::Refuse("access_denied"));
        let endpoints = Endpoints::fake(&fake.url).unwrap();
        let microsoft = microsoft(fake.client.clone(), endpoints);
        let any = SignIn::default();
        let url = microsoft.authorize_url(&[Grant::Mail], "state", "c", &any);
        let redirect = FakeMicrosoft::sign_in(&url).await;
        let query = redirect.query_pairs().into_owned();
        let query = query.collect::<BTreeMap<_, _>>();
        assert_eq!(query["error"], "access_denied");
        assert_eq!(query["state"], "state");
        let why = microsoft.refusal_why(&query["error"]);
        assert!(why.contains("organisation must approve"), "{why}");
        let why = microsoft.refusal_why("consent_required");
        assert!(why.contains("admin"), "{why}");
    }
}
