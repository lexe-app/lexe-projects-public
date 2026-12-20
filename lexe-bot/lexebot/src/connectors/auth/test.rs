//! Sign-ins against a fake server and its authorization server.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, Uri, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
};
use serde_json::Value;
use tokio::net::TcpListener;

use super::*;

/// Where the fake's sign-ins return to.
const REDIRECT: &str = "https://backend.example/v1/connect/return";

/// The fake: the documents it serves, what it answers each POST, and the
/// POSTs it got.
#[derive(Default)]
struct Fake {
    /// Documents, by path.
    documents: HashMap<String, Value>,
    /// The answer to a POST, by path.
    posts: HashMap<String, (StatusCode, Value)>,
    /// Each POST's path and its form or JSON body.
    got: Vec<(String, Value)>,
}

type Shared = Arc<Mutex<Fake>>;

/// Serves a fake, and returns it and its base URL.
async fn serve() -> (Shared, String) {
    crate::install_crypto();
    let fake = Shared::default();
    let app = Router::new().fallback(answer).with_state(fake.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (fake, format!("http://{addr}"))
}

async fn answer(
    State(fake): State<Shared>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut fake = fake.lock().unwrap();
    let path = uri.path().to_owned();
    if method == Method::GET {
        return match fake.documents.get(&path) {
            Some(document) => Json(document.clone()).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        };
    }
    let json = headers
        .get(CONTENT_TYPE)
        .is_some_and(|kind| kind == "application/json");
    let got = match json {
        true => serde_json::from_slice(&body).unwrap(),
        false => url::form_urlencoded::parse(&body)
            .map(|(key, value)| (key.into_owned(), Value::from(value)))
            .collect(),
    };
    fake.got.push((path.clone(), got));
    match fake.posts.get(&path) {
        Some((status, answer)) =>
            (*status, Json(answer.clone())).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
}

/// An authorization server's metadata at `base`, as `issuer`, which takes
/// client documents.
fn metadata(base: &str, issuer: &str) -> Value {
    json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{base}/authorize?tenant=t1"),
        "token_endpoint": format!("{base}/token"),
        "revocation_endpoint": format!("{base}/revoke"),
        "response_types_supported": ["code"],
        "code_challenge_methods_supported": ["S256"],
        "scopes_supported": ["read", "write", "send", "offline_access"],
        "client_id_metadata_document_supported": true,
        "authorization_response_iss_parameter_supported": true,
    })
}

impl Fake {
    fn serves(&mut self, path: &str, document: Value) {
        self.documents.insert(path.to_owned(), document);
    }

    fn answers(&mut self, path: &str, status: StatusCode, answer: Value) {
        self.posts.insert(path.to_owned(), (status, answer));
    }
}

fn last(fake: &Shared) -> (String, Value) {
    fake.lock().unwrap().got.last().unwrap().clone()
}

#[tokio::test]
async fn a_client_by_its_document_signs_in() {
    let (fake, base) = serve().await;
    let server = Url::parse(&format!("{base}/mcp")).unwrap();
    let issuer = format!("{base}/as");
    {
        let mut fake = fake.lock().unwrap();
        let resource = json!({
            "resource": server.as_str(),
            "authorization_servers": ["https://elsewhere.example", issuer],
            "scopes_supported": ["read", "write", "send"],
        });
        fake.serves("/meta/mcp", resource);
        let path = "/.well-known/oauth-authorization-server/as";
        fake.serves(path, metadata(&base, &issuer));
        let tokens = json!({
            "access_token": "a1",
            "token_type": "Bearer",
            "expires_in": 3600,
            "refresh_token": "r1",
        });
        fake.answers("/token", StatusCode::OK, tokens);
        fake.answers("/revoke", StatusCode::OK, json!({}));
    }

    // The challenge's metadata URL and scopes, and the pinned issuer.
    let challenge = Challenge {
        resource_metadata: Some(format!("{base}/meta/mcp")),
        scope: Some("read write".to_owned()),
        error: None,
    };
    let found =
        Authority::find(http(), "HEY", &server, &challenge, Some(&issuer));
    let (authority, resource) = found.await.unwrap();
    let expected = Resource {
        resource: server.to_string(),
        scopes: vec!["read".to_owned(), "write".to_owned()],
    };
    assert_eq!(resource, expected);
    assert_eq!(authority.metadata.issuer, issuer);
    assert!(authority.metadata.takes_documents);

    // The sign-in's URL keeps the endpoint's query.
    let client = OAuthClient {
        id: "https://backend.example/v1/connect/client".to_owned(),
        secret: None,
    };
    let sign_in = SignIn {
        client: &client,
        redirect_uri: REDIRECT,
        resource: &resource,
        state: "s1",
        challenge: "c1",
    };
    let url = authority.authorize_url(&sign_in);
    assert_eq!(url.path(), "/authorize");
    let query = url.query_pairs().into_owned().collect::<Vec<_>>();
    let expected = [
        ("tenant", "t1"),
        ("response_type", "code"),
        ("client_id", client.id.as_str()),
        ("redirect_uri", REDIRECT),
        ("state", "s1"),
        ("code_challenge", "c1"),
        ("code_challenge_method", "S256"),
        ("resource", server.as_str()),
        ("scope", "read write offline_access"),
    ];
    let expected = expected.map(|(k, v)| (k.to_owned(), v.to_owned()));
    assert_eq!(query, expected);

    // The answer's `iss` must be the issuer exactly, and is required.
    authority.check_iss(Some(&issuer)).unwrap();
    authority.check_iss(None).unwrap_err();
    let slashed = format!("{issuer}/");
    authority.check_iss(Some(&slashed)).unwrap_err();

    let resource = &resource.resource;
    let redeemed = authority.redeem(&client, resource, REDIRECT, "k1", "v1");
    let tokens = redeemed.await.unwrap();
    assert_eq!(tokens.access_token, "a1");
    assert_eq!(tokens.refresh_token.as_deref(), Some("r1"));
    assert_eq!(tokens.expires_in, Some(3600));
    let form = json!({
        "grant_type": "authorization_code",
        "code": "k1",
        "redirect_uri": REDIRECT,
        "code_verifier": "v1",
        "resource": resource,
        "client_id": client.id,
    });
    assert_eq!(last(&fake), ("/token".to_owned(), form));

    authority.refresh(&client, resource, "r1").await.unwrap();
    let form = json!({
        "grant_type": "refresh_token",
        "refresh_token": "r1",
        "resource": resource,
        "client_id": client.id,
    });
    assert_eq!(last(&fake), ("/token".to_owned(), form));

    assert!(authority.revoke(&client, "r1").await.unwrap());
    let form = json!({
        "token": "r1",
        "token_type_hint": "refresh_token",
        "client_id": client.id,
    });
    assert_eq!(last(&fake), ("/revoke".to_owned(), form));
}

/// A server whose metadata is only at the root, whose issuer's document
/// drops its trailing slash, and which takes registered clients alone and
/// gives no refresh token.
#[tokio::test]
async fn a_registered_client_signs_in_without_a_refresh_token() {
    let (fake, base) = serve().await;
    let server = Url::parse(&format!("{base}/mcp")).unwrap();
    {
        let mut fake = fake.lock().unwrap();
        let resource = json!({
            "resource": server.as_str(),
            "authorization_servers": [format!("{base}/")],
            "scopes_supported": ["tasks:write", "tasks:read"],
        });
        fake.serves("/.well-known/oauth-protected-resource", resource);
        let metadata = json!({
            "issuer": base,
            "authorization_endpoint": format!("{base}/authorize"),
            "token_endpoint": format!("{base}/token"),
            "registration_endpoint": format!("{base}/register"),
            "code_challenge_methods_supported": ["plain", "S256"],
            "grant_types_supported": ["authorization_code"],
            "token_endpoint_auth_methods_supported":
                ["none", "client_secret_basic"],
            "authorization_response_iss_parameter_supported": true,
        });
        fake.serves("/.well-known/oauth-authorization-server", metadata);
        let registered = json!({
            "client_id": "dcr-1",
            "token_endpoint_auth_method": "none",
        });
        fake.answers("/register", StatusCode::CREATED, registered);
        let tokens = json!({
            "access_token": "a2",
            "token_type": "bearer",
            "expires_in": 15_552_000,
        });
        fake.answers("/token", StatusCode::OK, tokens);
    }

    let challenge = Challenge::default();
    let found = Authority::find(http(), "TickTick", &server, &challenge, None);
    let (authority, resource) = found.await.unwrap();
    assert_eq!(resource.scopes, ["tasks:write", "tasks:read"]);
    assert_eq!(authority.metadata.issuer, base);
    assert!(!authority.metadata.takes_documents);
    assert!(!authority.metadata.refreshes);
    // No revocation endpoint: the server can't be told.
    let unknown = OAuthClient {
        id: "x".to_owned(),
        secret: None,
    };
    assert!(!authority.revoke(&unknown, "r").await.unwrap());

    let client = authority.register(REDIRECT).await.unwrap();
    assert_eq!(client.id, "dcr-1");
    assert_eq!(client.secret, None);
    let registration = json!({
        "client_name": "lexe.bot",
        "client_uri": "https://lexe.bot",
        "redirect_uris": [REDIRECT],
        "grant_types": ["authorization_code"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
        "application_type": "web",
    });
    assert_eq!(last(&fake), ("/register".to_owned(), registration));

    let redeemed =
        authority.redeem(&client, &resource.resource, REDIRECT, "k", "v");
    let tokens = redeemed.await.unwrap();
    assert_eq!(tokens.access_token, "a2");
    assert_eq!(tokens.refresh_token, None);
}

#[tokio::test]
async fn metadata_that_doesnt_agree_is_refused() {
    // Each case changes the CIMD server's documents.
    let cases: [(&str, fn(&mut Value, &mut Value)); 7] = [
        ("another resource", |resource, _| {
            resource["resource"] = json!("https://other.example/mcp");
        }),
        ("no sign-in server", |resource, _| {
            resource["authorization_servers"] = json!([]);
        }),
        ("another issuer", |_, metadata| {
            metadata["issuer"] = json!("https://honest.example");
        }),
        ("an issuer two slashes off", |_, metadata| {
            let issuer = metadata["issuer"].as_str().unwrap();
            metadata["issuer"] = json!(format!("{issuer}//"));
        }),
        ("no S256", |_, metadata| {
            metadata["code_challenge_methods_supported"] = json!(["plain"]);
        }),
        ("an endpoint not https", |_, metadata| {
            metadata["token_endpoint"] = json!("http://as.example/token");
        }),
        ("no token endpoint", |_, metadata| {
            metadata.as_object_mut().unwrap().remove("token_endpoint");
        }),
    ];
    for (case, change) in cases {
        let (fake, base) = serve().await;
        let server = Url::parse(&format!("{base}/mcp")).unwrap();
        let mut resource = json!({
            "resource": server.as_str(),
            "authorization_servers": [base],
        });
        let mut metadata = metadata(&base, &base);
        change(&mut resource, &mut metadata);
        {
            let mut fake = fake.lock().unwrap();
            let path = "/.well-known/oauth-protected-resource/mcp";
            fake.serves(path, resource);
            let path = "/.well-known/oauth-authorization-server";
            fake.serves(path, metadata);
        }
        let challenge = Challenge::default();
        let found = Authority::find(http(), "S", &server, &challenge, None);
        assert!(found.await.is_err(), "{case}");
    }

    // A pinned issuer that the server doesn't name.
    let (fake, base) = serve().await;
    let server = Url::parse(&format!("{base}/mcp")).unwrap();
    {
        let mut fake = fake.lock().unwrap();
        let resource = json!({
            "resource": server.as_str(),
            "authorization_servers": [base],
        });
        let path = "/.well-known/oauth-protected-resource/mcp";
        fake.serves(path, resource);
        let path = "/.well-known/oauth-authorization-server";
        fake.serves(path, metadata(&base, &base));
    }
    let pinned = Some("https://app.example");
    let challenge = Challenge::default();
    let found = Authority::find(http(), "S", &server, &challenge, pinned);
    assert!(found.await.is_err());
}

#[tokio::test]
async fn a_refusal_says_what_to_do() {
    let (fake, base) = serve().await;
    let metadata = json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/authorize"),
        "token_endpoint": format!("{base}/token"),
        "registration_endpoint": format!("{base}/register"),
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["client_secret_post"],
    });
    let path = "/.well-known/oauth-authorization-server";
    fake.lock().unwrap().serves(path, metadata);
    let authority = Authority::at(http(), "S", &base).await.unwrap();
    let client = OAuthClient {
        id: "c".to_owned(),
        secret: Some("s3cret".to_owned()),
    };

    let refused = |status, error: &str| {
        let answer = json!({ "error": error, "error_description": "quoted?" });
        fake.lock().unwrap().answers("/token", status, answer);
    };
    refused(StatusCode::BAD_REQUEST, "invalid_grant");
    let error = authority.refresh(&client, "r", "t").await.err().unwrap();
    assert!(matches!(error, AuthError::SignIn(_)), "{error}");
    // The secret goes in the form.
    assert_eq!(last(&fake).1["client_secret"], "s3cret");

    refused(StatusCode::UNAUTHORIZED, "invalid_client");
    let error = authority.refresh(&client, "r", "t").await.err().unwrap();
    assert!(matches!(error, AuthError::Unregistered(_)), "{error}");

    // A code of no RFC's isn't quoted, nor is a description.
    refused(StatusCode::BAD_REQUEST, "marker-9d2e");
    let error = authority.refresh(&client, "r", "t").await.err().unwrap();
    assert_eq!(error.to_string(), "S answered 400 Bad Request");

    // A registration's refusal, and one that asks for a secret.
    let answer = json!({ "error": "invalid_redirect_uri" });
    let status = StatusCode::BAD_REQUEST;
    fake.lock().unwrap().answers("/register", status, answer);
    let error = authority.register(REDIRECT).await.err().unwrap();
    let msg = "S refused lexe.bot (invalid_redirect_uri)";
    assert_eq!(error.to_string(), msg);
    let asked = &last(&fake).1["token_endpoint_auth_method"];
    assert_eq!(asked, "client_secret_post");
    let answer = json!({
        "client_id": "c2",
        "client_secret": "s2",
        "token_endpoint_auth_method": "client_secret_post",
    });
    let status = StatusCode::CREATED;
    fake.lock().unwrap().answers("/register", status, answer);
    let client = authority.register(REDIRECT).await.unwrap();
    assert_eq!(client.secret.as_deref(), Some("s2"));
}

#[test]
fn a_step_up_keeps_the_scopes_asked() {
    let mut resource = Resource {
        resource: "https://m.example/mcp".to_owned(),
        scopes: vec!["read".to_owned(), "write".to_owned()],
    };
    let challenge = Challenge {
        scope: Some("write  admin bad\"scope admin".to_owned()),
        error: Some("insufficient_scope".to_owned()),
        ..Challenge::default()
    };
    resource.step_up(&challenge);
    assert_eq!(resource.scopes, ["read", "write", "admin"]);
}

#[test]
fn metadata_is_looked_for_where_mcp_says() {
    let urls =
        |urls: Vec<Url>| urls.iter().map(Url::to_string).collect::<Vec<_>>();
    let none = Challenge::default();
    let server = Url::parse("https://m.example/public/mcp").unwrap();
    let found = helpers::resource_metadata_urls(&server, &none);
    let expected = [
        "https://m.example/.well-known/oauth-protected-resource/public/mcp",
        "https://m.example/.well-known/oauth-protected-resource",
    ];
    assert_eq!(urls(found), expected);
    let root = Url::parse("https://m.example").unwrap();
    let found = helpers::resource_metadata_urls(&root, &none);
    assert_eq!(urls(found), [expected[1]]);

    let issuer = Url::parse("https://a.example/tenant1/").unwrap();
    let expected = [
        "https://a.example/.well-known/oauth-authorization-server/tenant1",
        "https://a.example/.well-known/openid-configuration/tenant1",
        "https://a.example/tenant1/.well-known/openid-configuration",
    ];
    assert_eq!(urls(helpers::server_metadata_urls(&issuer)), expected);
    let issuer = Url::parse("https://a.example/").unwrap();
    let expected = [
        "https://a.example/.well-known/oauth-authorization-server",
        "https://a.example/.well-known/openid-configuration",
    ];
    assert_eq!(urls(helpers::server_metadata_urls(&issuer)), expected);
}
