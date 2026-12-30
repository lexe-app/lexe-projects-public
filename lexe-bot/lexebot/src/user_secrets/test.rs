//! `secret_request` and `shell` with `secrets`, over a fake source of
//! secrets and a test's own server in place of every site.

use std::{
    iter,
    net::{IpAddr, SocketAddr},
    str::FromStr,
    sync::{Mutex, mpsc},
    time::Duration,
};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use lexe_bot_agent::{
    computer::Computer,
    test_utils::{MemoryComputer, RecordingSink},
    tools::{ToolContext, ToolError, shell::ShellTool, truncate},
};
use lexe_bot_core::{
    ids::NodeId,
    log::{Gate, Mode},
    session::ComputerState,
};
use lexe_byte_array::ByteArray;
use reqwest::dns::{Name, Resolve};
use serde_json::{Map, Value, json};
use tokio::net::TcpListener;

use super::{
    request::{NotPublic, PublicOnly, SecretRequest},
    shell::SecretShell,
    *,
};

/// Every secret's value: it holds characters that a URL reserves, and a
/// space.
const VALUE: &str = "sk/4eC3 9H&x=1#?";
/// [`VALUE`] in a URL's path or query.
const ENCODED: &str = "sk%2F4eC3%209H%26x%3D1%23%3F";
/// `stripe-key`'s sites, as its refusals name them.
const SITES: &str = "api.stripe.com, files.stripe.com";
/// The heading of the `<secrets>` section's list.
const HEADING: &str = "The user's secrets right now. lexe.bot rewrites this \
    list each time the user sends a message, so it is newer than everything \
    in the chat below. The user can add, change or delete a secret at any \
    time, also in the middle of a chat: a secret that you used earlier and \
    that is not listed here has since been deleted, and you can no longer \
    use it.";

/// The secrets of a home, each of value [`VALUE`]: `stripe-key` for
/// requests to [`SITES`] and for programs, `github-token` for requests
/// alone, `deploy-key` for programs alone, and `local-key` for requests to
/// `localhost`, which a home never keeps.
struct Fake;

#[async_trait]
impl SecretSource for Fake {
    async fn secret(&self, name: &str) -> Result<Kept, String> {
        let (request, program) = (SecretUse::Request, SecretUse::Program);
        let (uses, sites) = match name {
            "stripe-key" => (
                vec![request, program],
                vec!["api.stripe.com", "files.stripe.com"],
            ),
            "github-token" => (vec![request], vec!["api.github.com"]),
            "deploy-key" => (vec![program], vec![]),
            "local-key" => (vec![request], vec!["localhost"]),
            _ => return Err(format!("No secret is named {name}")),
        };
        let secret = UserSecret {
            home: HomeId::from_array([1; 16]),
            name: name.to_owned(),
            uses,
            sites: sites.into_iter().map(String::from).collect(),
        };
        let value = SecretValue::new(VALUE.to_owned());
        Ok(Kept { secret, value })
    }
}

/// What the test's server got.
#[derive(Clone, Debug)]
struct Got {
    method: Method,
    /// The path and the query.
    target: String,
    host: String,
    authorization: Option<String>,
    body: String,
}

/// The test's server, which keeps what it gets and answers by the path.
struct Site {
    addr: SocketAddr,
    got: Arc<Mutex<Vec<Got>>>,
}

impl Site {
    /// Where `/moved` sends a client.
    const ELSEWHERE: &str = "https://elsewhere.example.com/landing";
    /// The lines of `/lines`.
    const LINES: usize = 3000;

    async fn start() -> Self {
        let got = Arc::new(Mutex::new(Vec::new()));
        let app = Router::new().fallback(Self::answer).with_state(got.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { addr, got }
    }

    fn got(&self) -> Vec<Got> {
        self.got.lock().unwrap().clone()
    }

    async fn answer(
        State(got): State<Arc<Mutex<Vec<Got>>>>,
        method: Method,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        let text = |name| {
            let value = headers.get(name)?;
            Some(value.to_str().unwrap().to_owned())
        };
        got.lock().unwrap().push(Got {
            method,
            target: uri.to_string(),
            host: text(header::HOST).unwrap_or_default(),
            authorization: text(header::AUTHORIZATION),
            body: String::from_utf8(body.to_vec()).unwrap(),
        });
        let plain = [(header::CONTENT_TYPE, "text/plain")];
        match uri.path() {
            "/moved" => {
                let location = [(header::LOCATION, Self::ELSEWHERE)];
                (StatusCode::FOUND, location).into_response()
            }
            "/lines" => {
                let lines = (1..=Self::LINES).map(|n| format!("line {n}\n"));
                (plain, lines.collect::<String>()).into_response()
            }
            "/long" => (plain, "x".repeat(2 << 20)).into_response(),
            "/picture" => {
                let png = [(header::CONTENT_TYPE, "image/png")];
                (png, vec![0_u8; 1000]).into_response()
            }
            _ => {
                let json = [(header::CONTENT_TYPE, "application/json")];
                (StatusCode::CREATED, json, r#"{"id":"ch_1"}"#).into_response()
            }
        }
    }
}

/// Runs `tool` with `input` on `computer`: its result, or why it failed.
async fn run(
    tool: &dyn Tool,
    computer: &dyn Computer,
    input: Value,
) -> Result<String, String> {
    run_in(tool, computer, None, input).await
}

/// Runs `tool` with `input` on `computer` in `chat`, as [`run`] does.
async fn run_in(
    tool: &dyn Tool,
    computer: &dyn Computer,
    chat: Option<NodeId>,
    input: Value,
) -> Result<String, String> {
    let mut sink = RecordingSink::default();
    let item = NodeId::from_array([1; 16]);
    let mut cx = ToolContext::new(computer, &mut sink, item).with_chat(chat);
    match tool.run(input, &mut cx).await {
        Ok(result) => Ok(result),
        Err(ToolError::Failed(why)) => Err(why),
        Err(error) => panic!("{error}"),
    }
}

/// `secret_request` over [`Fake`], reaching sites as `reach` says.
fn secret_request(reach: Reach) -> SecretRequest {
    crate::install_crypto();
    SecretRequest::new(Arc::new(Fake), reach)
}

/// Runs `secret_request` with `input`, `site` in place of every site: its
/// result's JSON, or why it failed, which never holds the value.
async fn request(site: &Site, input: Value) -> Result<Value, String> {
    let tool = secret_request(Reach::Local(site.addr));
    let computer = MemoryComputer::new(ComputerState::Ready);
    let result = run(&tool, &computer, input).await;
    let result = result.inspect_err(|why| helpers::holds_no_value(why))?;
    Ok(serde_json::from_str(&result).unwrap())
}

/// The value goes where `{{secret}}` is, in each place it may: in the URL's
/// path or query, encoded, so that it adds no part to the URL, and as it is
/// in a header's value or the body.
#[tokio::test]
async fn the_value_goes_where_the_placeholder_is() {
    let site = Site::start().await;
    let in_url = json!({
        "secret": "stripe-key",
        "url": "https://api.stripe.com/v1/{{secret}}/charges?key={{secret}}&n=1",
    });
    let in_header = json!({
        "secret": "stripe-key",
        "url": "https://files.stripe.com/v1/files",
        "headers": { "Authorization": "Bearer {{secret}}" },
    });
    let in_body = json!({
        "secret": "stripe-key",
        "url": "https://api.stripe.com/v1/charges",
        "method": "POST",
        "body": r#"{"key":"{{secret}}"}"#,
    });
    for input in [in_url, in_header, in_body] {
        let answer = request(&site, input).await.unwrap();
        let created = json!({
            "status": 201,
            "content_type": { "untrusted": "application/json" },
            "body": { "untrusted": r#"{"id":"ch_1"}"# },
        });
        assert_eq!(answer, created);
    }

    let got = site.got();
    let [url, header, body] = got.as_slice() else {
        panic!("{got:?}")
    };
    assert_eq!(url.method, Method::GET);
    assert_eq!(
        url.target,
        format!("/v1/{ENCODED}/charges?key={ENCODED}&n=1")
    );
    assert_eq!(url.host, "api.stripe.com");
    assert_eq!(header.host, "files.stripe.com");
    assert_eq!(header.authorization, Some(format!("Bearer {VALUE}")));
    assert_eq!(body.method, Method::POST);
    assert_eq!(body.body, format!(r#"{{"key":"{VALUE}"}}"#));
}

/// A request goes only to one of its secret's sites, over HTTPS on the
/// default port, within the caps; each refusal says why in words, before
/// anything is sent.
#[tokio::test]
async fn a_request_goes_only_where_its_secret_may() {
    let site = Site::start().await;
    let elsewhere = format!(
        "stripe-key may go only to an https URL whose host is one of its \
         sites, without a port: {SITES}"
    );
    let at = |url: &str| json!({ "secret": "stripe-key", "url": url });
    let with = |key: &str, value: Value| {
        let mut input = at("https://api.stripe.com/v1/{{secret}}");
        input[key] = value;
        input
    };
    let headers = |count: usize| {
        let header = |n| (format!("x-key-{n}"), json!("{{secret}}"));
        Value::Object((0..count).map(header).collect::<Map<_, _>>())
    };
    let own = |name: &str| with("headers", json!({ name: "1" }));
    let body = |len: usize| with("body", "x".repeat(len).into());

    let refused = [
        (at("https://api.github.com/{{secret}}"), elsewhere.clone()),
        (at("https://stripe.com/{{secret}}"), elsewhere.clone()),
        (
            at("https://api.stripe.com.example.com/{{secret}}"),
            elsewhere.clone(),
        ),
        (at("http://api.stripe.com/{{secret}}"), elsewhere.clone()),
        (
            at("https://api.stripe.com:8443/{{secret}}"),
            elsewhere.clone(),
        ),
        (at("https://54.187.174.169/{{secret}}"), elsewhere.clone()),
        (at("https://[2600:1f14::1]/{{secret}}"), elsewhere.clone()),
        (at("api.stripe.com/{{secret}}"), elsewhere),
        (
            at("https://{{secret}}@api.stripe.com/v1"),
            "Put the secret in a header, not in the URL's user name or \
             password"
                .to_owned(),
        ),
        (
            at("https://api.stripe.com/v1/charges"),
            "Put {{secret}} where stripe-key's value goes: in the URL's path \
             or query, a header's value or the body"
                .to_owned(),
        ),
        (
            json!({ "secret": "deploy-key", "url": "https://a.com/{{secret}}" }),
            "deploy-key isn't for requests, only for programs: call shell \
             with it in `secrets`"
                .to_owned(),
        ),
        (
            json!({ "secret": "nope", "url": "https://a.com/{{secret}}" }),
            "No secret is named nope".to_owned(),
        ),
        (
            with("method", "HEAD".into()),
            "method is GET, POST, PUT, PATCH or DELETE".to_owned(),
        ),
        (
            with("headers", headers(21)),
            "A request has at most 20 headers".to_owned(),
        ),
        (own("Host"), "lexe.bot sets host itself".to_owned()),
        (
            own("content-length"),
            "lexe.bot sets content-length itself".to_owned(),
        ),
        (
            own("Transfer-Encoding"),
            "lexe.bot sets transfer-encoding itself".to_owned(),
        ),
        (
            own("Connection"),
            "lexe.bot sets connection itself".to_owned(),
        ),
        (
            with("headers", json!({ "x key": "1" })),
            "x key isn't a header's name".to_owned(),
        ),
        (
            with("headers", json!({ "X-Key": 1 })),
            "X-Key's value isn't text".to_owned(),
        ),
        (
            body((256 << 10) + 1),
            "A body is at most 256 KiB".to_owned(),
        ),
    ];
    for (input, why) in refused {
        assert_eq!(request(&site, input.clone()).await, Err(why), "{input}");
    }
    assert!(site.got().is_empty());

    // As much as the caps allow goes.
    let mut most = with("headers", headers(20));
    most["method"] = "PUT".into();
    most["body"] = "x".repeat(256 << 10).into();
    assert_eq!(request(&site, most).await.unwrap()["status"], 201);
    assert_eq!(site.got().len(), 1);
}

/// A home sends at most 60 requests in any minute, so one more is refused,
/// in words that say when to try again, and isn't sent.
#[tokio::test(start_paused = true)]
async fn a_home_sends_at_most_60_requests_a_minute() {
    let _still = helpers::still();
    let site = Site::start().await;
    let tool = secret_request(Reach::Local(site.addr));
    let computer = MemoryComputer::new(ComputerState::Ready);
    for _ in 0..60 {
        run(&tool, &computer, helpers::charge()).await.unwrap();
    }
    assert_eq!(site.got().len(), 60);

    let refused = run(&tool, &computer, helpers::charge()).await;
    assert_eq!(refused, Err(helpers::too_many(60)));
    assert_eq!(site.got().len(), 60);
}

/// A request goes again once the oldest counted is a minute old. Until
/// then, the wait is rounded up to whole seconds.
#[tokio::test(start_paused = true)]
async fn a_request_goes_again_once_a_minute_passes() {
    let _still = helpers::still();
    let site = Site::start().await;
    let tool = secret_request(Reach::Local(site.addr));
    let computer = MemoryComputer::new(ComputerState::Ready);
    let charge = || run(&tool, &computer, helpers::charge());
    for _ in 0..60 {
        charge().await.unwrap();
    }

    tokio::time::advance(Duration::from_millis(59_500)).await;
    assert_eq!(charge().await, Err(helpers::too_many(1)));
    tokio::time::advance(Duration::from_millis(500)).await;
    charge().await.unwrap();
    assert_eq!(site.got().len(), 61);
}

/// A request refused before it is sent doesn't count, so 60 requests go
/// after 60 such refusals.
#[tokio::test(start_paused = true)]
async fn a_refused_request_does_not_count() {
    let _still = helpers::still();
    let site = Site::start().await;
    let tool = secret_request(Reach::Local(site.addr));
    let computer = MemoryComputer::new(ComputerState::Ready);
    let refused = [
        // No secret by that name.
        json!({ "secret": "nope", "url": "https://a.com/{{secret}}" }),
        // A host that isn't one of the secret's sites.
        json!({ "secret": "stripe-key", "url": "https://a.com/{{secret}}" }),
        // No `{{secret}}` anywhere.
        json!({ "secret": "stripe-key", "url": "https://api.stripe.com/v1" }),
    ];
    for input in refused.iter().cycle().take(60) {
        let refused = run(&tool, &computer, input.clone()).await;
        assert!(refused.is_err(), "{input}");
    }
    for _ in 0..60 {
        run(&tool, &computer, helpers::charge()).await.unwrap();
    }
    assert_eq!(site.got().len(), 60);
}

/// The count is the home's, so two chats' requests add up.
#[tokio::test(start_paused = true)]
async fn a_homes_chats_share_its_count() {
    let _still = helpers::still();
    let site = Site::start().await;
    let tool = secret_request(Reach::Local(site.addr));
    let computer = MemoryComputer::new(ComputerState::Ready);
    let chats = [2, 3].map(|byte| Some(NodeId::from_array([byte; 16])));
    for chat in chats.into_iter().cycle().take(60) {
        run_in(&tool, &computer, chat, helpers::charge())
            .await
            .unwrap();
    }
    for chat in chats {
        let refused = run_in(&tool, &computer, chat, helpers::charge()).await;
        assert_eq!(refused, Err(helpers::too_many(60)));
    }
    assert_eq!(site.got().len(), 60);
}

/// A redirect is answered as it is, its `Location` framed, and isn't
/// followed.
#[tokio::test]
async fn a_redirect_is_not_followed() {
    let site = Site::start().await;
    let url = "https://api.stripe.com/moved?key={{secret}}";
    let input = json!({ "secret": "stripe-key", "url": url });
    let answer = request(&site, input).await.unwrap();
    let moved = json!({
        "status": 302,
        "location": { "untrusted": Site::ELSEWHERE },
        "redirect": "Not followed",
        "body": { "untrusted": "" },
    });
    assert_eq!(answer, moved);
    assert_eq!(site.got().len(), 1);
}

/// An answer's body is read to 1 MiB and cut as `read` cuts a file; one
/// that isn't text gives its size alone.
#[tokio::test]
async fn an_answer_is_cut_as_read_cuts_a_file() {
    let site = Site::start().await;
    let get = |path: &str| {
        let url = format!("https://api.stripe.com{path}?key={{{{secret}}}}");
        json!({ "secret": "stripe-key", "url": url })
    };

    let lines = request(&site, get("/lines")).await.unwrap();
    let (max, total) = (truncate::MAX_LINES, Site::LINES);
    let shown = lines["body"]["untrusted"].as_str().unwrap();
    assert_eq!(shown.lines().count(), max);
    let cut = format!("Only its first {max} of {total} lines are shown");
    assert_eq!(lines["body"]["cut"], cut);

    let long = request(&site, get("/long")).await.unwrap();
    let (max, read) = (truncate::MAX_BYTES, 1 << 20);
    assert_eq!(long["body"]["untrusted"].as_str().unwrap().len(), max);
    let cut = format!(
        "Only its first {max} of {read} bytes are shown. Only its first 1 \
         MiB was read"
    );
    assert_eq!(long["body"]["cut"], cut);

    let picture = request(&site, get("/picture")).await.unwrap();
    let sized = json!({
        "status": 200,
        "content_type": { "untrusted": "image/png" },
        "body_size": "1000 bytes",
    });
    assert_eq!(picture, sized);
}

/// The resolver admits only addresses on the public internet, of each
/// class, in each form an address of that class takes, and IPv6 only from
/// global unicast.
#[test]
fn only_public_addresses_are_admitted() {
    let refused = [
        // Unspecified and "this network".
        "0.0.0.0",
        "0.1.2.3",
        "::",
        // Loopback.
        "127.0.0.1",
        "127.255.0.9",
        "::1",
        // Private.
        "10.1.2.3",
        "172.16.0.1",
        "172.31.255.255",
        "192.168.1.1",
        // Link-local, the cloud's metadata address among them.
        "169.254.169.254",
        "fe80::1",
        "febf::1",
        // Carrier-grade NAT.
        "100.64.0.1",
        "100.127.255.254",
        // Unique-local.
        "fc00::1",
        "fd12:3456::1",
        // Multicast.
        "224.0.0.1",
        "239.255.255.250",
        "ff02::1",
        // Reserved, and broadcast.
        "240.0.0.1",
        "255.255.255.255",
        // Azure's wire server, as itself and mapped into IPv6.
        "168.63.129.16",
        "::ffff:168.63.129.16",
        // Set aside for protocols, documentation and benchmarks.
        "192.0.0.8",
        "192.0.2.1",
        "198.51.100.7",
        "203.0.113.9",
        "198.18.0.1",
        "198.19.255.254",
        "2001:db8::1",
        "3fff::1",
        // Set aside within global unicast: Teredo and 6to4, each with IPv4
        // of its own in it.
        "2001:0:4136:e378:8000:63bf:3fff:fdd2",
        "2002:a9fe:a9fe::1",
        // Outside global unicast: the discard prefix, and NAT64's prefix
        // for local use.
        "100::1",
        "64:ff9b:1::a9fe:a9fe",
        // IPv4 within IPv6: mapped, compatible, and NAT64's.
        "::ffff:127.0.0.1",
        "::ffff:169.254.169.254",
        "::ffff:10.0.0.1",
        "::127.0.0.1",
        "::8.8.8.8",
        "64:ff9b::a9fe:a9fe",
        "64:ff9b::10.0.0.1",
    ];
    let admitted = [
        "1.1.1.1",
        "54.187.174.169",
        "100.63.255.255",
        "100.128.0.1",
        "172.32.0.1",
        "192.0.1.1",
        "198.20.0.1",
        "223.255.255.255",
        "2606:4700::1111",
        "2600:1f14::1",
        "2001:200::1",
        "::ffff:1.1.1.1",
        "64:ff9b::1.1.1.1",
    ];
    for ip in refused {
        assert!(!PublicOnly::admits(IpAddr::from_str(ip).unwrap()), "{ip}");
    }
    for ip in admitted {
        assert!(PublicOnly::admits(IpAddr::from_str(ip).unwrap()), "{ip}");
    }
}

/// A name with public and other addresses resolves to the public ones
/// alone, and a name with none of them to none.
#[test]
fn a_name_resolves_to_its_public_addresses_alone() {
    let addrs = |ips: &[&str]| {
        let ips = ips.iter().map(|ip| IpAddr::from_str(ip).unwrap());
        ips.map(|ip| SocketAddr::new(ip, 443)).collect::<Vec<_>>()
    };
    let found = [
        "169.254.169.254",
        "1.1.1.1",
        "::1",
        "64:ff9b:1::a9fe:a9fe",
        "2606:4700::1111",
    ];
    let public = PublicOnly::public(addrs(&found).into_iter()).unwrap();
    assert_eq!(public, addrs(&["1.1.1.1", "2606:4700::1111"]));
    let local = addrs(&["127.0.0.1", "fd12::1"]).into_iter();
    assert!(PublicOnly::public(local).is_err());
}

/// The resolver gives no address for a name of this machine's, and the
/// client that reaches public sites makes no connection to it.
#[tokio::test]
async fn this_machine_is_not_reached() {
    let name = Name::from_str("localhost").unwrap();
    let refused = PublicOnly.resolve(name).await.err().unwrap();
    assert!(refused.is::<NotPublic>(), "{refused}");

    let tool = secret_request(Reach::Public);
    let computer = MemoryComputer::new(ComputerState::Ready);
    let url = "https://localhost/v1?key={{secret}}";
    let input = json!({ "secret": "local-key", "url": url });
    let refused = run(&tool, &computer, input).await;
    let why = "localhost isn't on the public internet".to_owned();
    assert_eq!(refused, Err(why));
}

/// `secret_request` and `shell` with `secrets` wait for an approval as
/// `shell` does, in each mode.
#[test]
fn the_tools_wait_as_shell_does() {
    crate::install_crypto();
    let tools = tools(Arc::new(Fake), Reach::Public);
    let names = tools.each_ref().map(|tool| tool.name());
    assert_eq!(names, ["secret_request", "shell"]);
    let input = json!({
        "secret": "stripe-key",
        "url": "https://api.stripe.com/{{secret}}",
        "command": "true",
        "secrets": ["stripe-key"],
    });
    for mode in [Mode::Ask, Mode::Auto, Mode::Unknown] {
        let gate = ShellTool.gate(mode, &input);
        for tool in &tools {
            assert_eq!(tool.gate(mode, &input), gate, "{mode:?}");
        }
    }
    assert_eq!(tools[0].gate(Mode::Ask, &input), Some(Gate::Approval));
    assert_eq!(tools[0].gate(Mode::Auto, &input), None);
}

/// A secret that `shell` names is in that one command's environment, under
/// its name in capitals, if it may go to a program.
#[tokio::test]
async fn a_programs_secrets_are_in_its_command_alone() {
    let shell = SecretShell::new(Arc::new(Fake));
    let computer = MemoryComputer::new(ComputerState::Ready);
    let named =
        |names: Value| json!({ "command": "./deploy", "secrets": names });

    run(
        &shell,
        &computer,
        named(json!(["deploy-key", "stripe-key"])),
    )
    .await
    .unwrap();
    run(&shell, &computer, json!({ "command": "./deploy" }))
        .await
        .unwrap();
    let execs = computer.execs();
    let env = [("DEPLOY_KEY", VALUE), ("STRIPE_KEY", VALUE)]
        .map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(execs[0].env, env);
    assert_eq!(execs[1].env, []);
    assert!(!format!("{:?}", execs[0]).contains(VALUE));

    let refused = [
        (
            json!(["github-token"]),
            "github-token isn't for programs, only for requests to \
             api.github.com: call secret_request with it",
        ),
        (json!(["nope"]), "No secret is named nope"),
        (json!("deploy-key"), "`secrets` is a list of names"),
    ];
    for (names, why) in refused {
        let refused = run(&shell, &computer, named(names)).await;
        assert_eq!(refused, Err(why.to_owned()));
    }
    assert_eq!(computer.execs().len(), 2);
}

/// The `<secrets>` section lists each secret by its name, with its uses in
/// the rules' words and its sites; a use this version doesn't know, not.
#[test]
fn each_secret_is_listed_with_its_uses() {
    let (request, program) = (SecretUse::Request, SecretUse::Program);
    let (page, unknown) = (SecretUse::Page, SecretUse::Unknown);
    let secret = |name: &str, uses: &[SecretUse], sites: &[&str]| UserSecret {
        home: HomeId::from_array([1; 16]),
        name: name.to_owned(),
        uses: uses.to_vec(),
        sites: sites.iter().map(|site| site.to_string()).collect(),
    };
    let kept = [
        secret("stripe-key", &[request, program], &["api.stripe.com"]),
        secret("shop-login", &[page], &["accounts.shop.com", "shop.com"]),
        secret("all", &[request, program, page, unknown], &["a.com"]),
    ];
    let listed = section(kept.iter(), true);
    let lines = format!(
        "{HEADING}\n\
         - stripe-key: for requests to api.stripe.com; programs\n\
         - shop-login: for pages on accounts.shop.com, shop.com\n\
         - all: for requests to a.com; programs; pages on a.com"
    );
    assert!(listed.ends_with(&lines), "{listed}");
    assert!(listed.contains("call browser_type with the secret's name"));
}

/// With no secret kept, the `<secrets>` section ends with the heading and a
/// line saying that the user keeps none.
#[test]
fn an_empty_list_says_none_is_kept() {
    let listed = section(iter::empty::<&UserSecret>(), false);
    let none = format!("{HEADING}\nNone: the user keeps no secret now.");
    assert!(listed.ends_with(&none), "{listed}");
}

#[test]
fn desktop_keeps_the_existing_secrets_section() {
    let rules = "The user keeps secrets here: keys, \
        tokens and passwords, each under a name. You never see a value, \
        only its name, and you use a secret by its name alone:\n\
        - To call one of a secret's sites, call secret_request with the \
        secret's name, and {{secret}} where its value goes: in the URL's \
        path or query, a header's value or the body. lexe.bot makes the \
        request and gives you the answer.\n\
        - For a program on the computer, call shell with the secret's name \
        in `secrets`. The command finds the value in its environment, \
        under the name in capitals with underscores: stripe-key is \
        STRIPE_KEY.\n\
        - To fill a field of a page in your browser with a secret, such as \
        a password, call browser_type with the secret's name in `secret`, \
        in place of `text`. lexe.bot types it, only on a page of one of the \
        secret's sites.\n\
        Never ask the user for a key, a token or a password in the chat, \
        nor to paste one there for you to fill a page with: ask them to add \
        it as a secret in Settings, and to tell you its name. For a sign-in \
        the user would rather do themself, a code sent to them, or a puzzle \
        that tests whether you are human, hand the browser to them with \
        browser_hand_over. When you hand over a sign-in to a site, say once \
        that a password saved as a secret in Settings lets you sign in there \
        yourself next time. Never try to print or read a value; one that \
        shows reads as [secret].";
    let expected =
        format!("{rules}\n\n{HEADING}\nNone: the user keeps no secret now.");
    assert_eq!(section(iter::empty(), true).as_bytes(), expected.as_bytes());
}

#[test]
fn without_a_computer_secrets_keep_request_and_safety_rules() {
    let text = section(iter::empty(), false);
    let expected = "The user keeps secrets here: keys, tokens and passwords, \
        each under a name. You never see a value, only its name, and you use \
        a secret by its name alone:\n\
        - To call one of a secret's sites, call secret_request with the \
        secret's name, and {{secret}} where its value goes: in the URL's \
        path or query, a header's value or the body. lexe.bot makes the \
        request and gives you the answer.\n\
        Never ask the user for a key, a token or a password in the chat. \
        Ask them to add it as a secret in Settings, and to tell you its \
        name. Never try to print or read a value; one that shows reads as \
        [secret].";
    let expected =
        format!("{expected}\n\n{HEADING}\nNone: the user keeps no secret now.");
    assert_eq!(text, expected);
}

mod helpers {
    use super::*;

    /// A request that goes: `stripe-key` in a header, to one of its sites.
    pub(super) fn charge() -> Value {
        json!({
            "secret": "stripe-key",
            "url": "https://api.stripe.com/v1/charges",
            "headers": { "Authorization": "Bearer {{secret}}" },
        })
    }

    /// The refusal of a request past the home's bound, which says to try
    /// again in `secs`.
    pub(super) fn too_many(secs: u64) -> String {
        format!(
            "Too many requests with secrets in the last minute. Try again in \
             {secs} seconds."
        )
    }

    /// With time paused, whenever the runtime would wait, here on the test's
    /// server, tokio moves the clock to the next timer, the request's own
    /// timeout. A running blocking task stops that, so while the result
    /// lives, time moves only by `tokio::time::advance`.
    pub(super) fn still() -> mpsc::Sender<()> {
        let (held, ended) = mpsc::channel::<()>();
        tokio::task::spawn_blocking(move || ended.recv());
        held
    }

    /// Fails unless `text` holds no secret's value, as it is or encoded.
    pub(super) fn holds_no_value(text: &str) {
        assert!(!text.contains(VALUE), "{text}");
        assert!(!text.contains(ENCODED), "{text}");
    }
}
