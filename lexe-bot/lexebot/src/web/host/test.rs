//! Tests the host's fetch for a home without a computer. A local site
//! stands in for every name, and the tests check the addresses refused,
//! whether in the address asked for or in a redirect.

use std::{io, net::SocketAddr};

use axum::{
    Router,
    body::Body,
    extract::Path,
    http::header,
    response::{Html, Redirect},
    routing::get,
};
use futures_util::stream;
use lexe_bot_agent::{computer::NoComputer, tools::Tool};
use reqwest::dns::{Name, Resolving};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::*;
use crate::web::{
    Fetcher,
    test::{PAGE, assert_unheard, run},
};

/// Resolves example.com to the test's site, and every other name to its
/// public addresses, as on a host.
struct SiteOrPublic(SocketAddr);

impl Resolve for SiteOrPublic {
    fn resolve(&self, name: Name) -> Resolving {
        match name.as_str() {
            "example.com" => Everywhere(self.0).resolve(name),
            _ => PublicOnly.resolve(name),
        }
    }
}

/// A local site: a page, a redirect to it, a redirect to each of `to` by
/// its place, a redirect to itself, a PDF, a page over
/// [`ReadPage::MAX_PAGE`] by its length and one without a length, and one
/// that never answers.
async fn site(to: Vec<String>) -> SocketAddr {
    let large = || async { "a".repeat(ReadPage::MAX_PAGE + 1) };
    let streamed = || async {
        let mib = (0..5).map(|_| Ok::<_, io::Error>(vec![b'a'; 1 << 20]));
        Body::from_stream(stream::iter(mib))
    };
    let pdf = || async {
        ([(header::CONTENT_TYPE, "application/pdf")], "%PDF-1.7\n")
    };
    let site = Router::new()
        .route("/page", get(|| async { Html(PAGE) }))
        .route("/old", get(|| async { Redirect::temporary("/page") }))
        .route(
            "/to/{n}",
            get(move |Path(n): Path<usize>| async move {
                Redirect::temporary(&to[n])
            }),
        )
        .route("/loop", get(|| async { Redirect::temporary("/loop") }))
        .route("/doc.pdf", get(pdf))
        .route("/large", get(large))
        .route("/streamed", get(streamed))
        .route("/slow", get(std::future::pending::<&'static str>));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, site).await.unwrap() });
    addr
}

/// `read_page` on a home without a computer, whose fetches reach `site` at
/// every name.
fn read_page(site: SocketAddr) -> ReadPage {
    crate::install_crypto();
    let host = HostFetcher::new(Reach::Local(site));
    ReadPage::new(false, Fetcher::Host(host))
}

/// What `tool` reads of `url`, with no computer to fetch it on.
async fn read(tool: &ReadPage, url: &str) -> Result<Value, String> {
    run(tool, &NoComputer, json!({ "url": url })).await
}

/// A listener on loopback, like the host's own services, which no fetch
/// may reach, and its port.
fn own_listener() -> (std::net::TcpListener, u16) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

/// The host reads a page, following its redirect, and says what isn't a
/// page or is too large without a word of the shell, which a home without
/// a computer lacks. The tool needs no computer and runs no program.
#[tokio::test]
async fn the_host_reads_a_page() {
    let tool = read_page(site(Vec::new()).await);
    assert!(!tool.needs_computer() && !tool.runs_programs());

    let page = read(&tool, "http://example.com/old").await.unwrap();
    let url = json!({ "untrusted": "http://example.com/page" });
    assert_eq!(page["url"], url);
    assert_eq!(page["redirects"], 1);
    assert_eq!(page["title"], json!({ "untrusted": "Quokkas & friends" }));
    let text = page["text"]["untrusted"].as_str().unwrap();
    let link = "Rottnest (http://example.com/islands/rottnest)";
    assert!(text.contains(link), "{text}");

    let pdf = read(&tool, "http://example.com/doc.pdf").await.unwrap();
    assert_eq!(pdf["type"], json!({ "untrusted": "application/pdf" }));
    assert_eq!(pdf["unread"], ReadPage::UNREAD_NO_COMPUTER);
    let missing = read(&tool, "http://example.com/missing").await;
    assert_eq!(missing.unwrap_err(), "The site answered 404 Not Found");
    let larger = "The page is larger than 4 MiB, more than read_page reads.";
    for path in ["/large", "/streamed"] {
        let url = format!("http://example.com{path}");
        assert_eq!(read(&tool, &url).await.unwrap_err(), larger, "{path}");
    }
}

/// An address off the public internet in place of a name isn't fetched,
/// whether it is the page's or a redirect's: neither the host's own
/// listener, in any form of its address, nor the cloud's metadata or
/// platform address, nor the host's network or its containers'.
#[tokio::test]
async fn the_host_fetches_no_address_off_the_public_internet() {
    let (own, port) = own_listener();
    let refused = [
        (format!("http://127.0.0.1:{port}/"), "127.0.0.1"),
        (format!("http://127.9.9.9:{port}/"), "127.9.9.9"),
        // Other spellings of 127.0.0.1, which the URL parser turns into
        // 127.0.0.1.
        (format!("http://2130706433:{port}/"), "127.0.0.1"),
        (format!("http://0x7f.0.0.1:{port}/"), "127.0.0.1"),
        (format!("http://0177.0.0.1:{port}/"), "127.0.0.1"),
        (format!("http://127.1:{port}/"), "127.0.0.1"),
        // Linux connects the unspecified address to the host itself.
        (format!("http://0.0.0.0:{port}/"), "0.0.0.0"),
        (format!("http://[::]:{port}/"), "[::]"),
        (format!("http://[::1]:{port}/"), "[::1]"),
        // IPv6 that carries 127.0.0.1: mapped, compatible, and NAT64's.
        (
            format!("http://[::ffff:127.0.0.1]:{port}/"),
            "[::ffff:7f00:1]",
        ),
        (format!("http://[::127.0.0.1]:{port}/"), "[::7f00:1]"),
        (
            format!("http://[64:ff9b::7f00:1]:{port}/"),
            "[64:ff9b::7f00:1]",
        ),
        (
            "http://169.254.169.254/metadata".to_owned(),
            "169.254.169.254",
        ),
        ("http://168.63.129.16/".to_owned(), "168.63.129.16"),
        ("http://10.0.0.4/".to_owned(), "10.0.0.4"),
        ("http://100.64.0.2/".to_owned(), "100.64.0.2"),
        ("http://172.16.0.1/".to_owned(), "172.16.0.1"),
        ("http://192.168.1.1/".to_owned(), "192.168.1.1"),
        ("http://[fd00::1]/".to_owned(), "[fd00::1]"),
        ("http://[fe80::1]/".to_owned(), "[fe80::1]"),
    ];
    let to = refused.iter().map(|(url, _)| url.clone());
    let tool = read_page(site(to.collect::<Vec<_>>()).await);
    for (n, (url, host)) in refused.iter().enumerate() {
        let why = format!(
            "Couldn't fetch the page: {host} isn't on the public internet"
        );
        let redirect = format!("http://example.com/to/{n}");
        for url in [url, &redirect] {
            assert_eq!(read(&tool, url).await.unwrap_err(), why, "{url}");
        }
    }
    assert_unheard(&own);
}

/// A name is fetched only at its public addresses, checked at each
/// connection, a redirect's included, so `localhost` isn't fetched.
#[tokio::test]
async fn a_name_off_the_public_internet_isnt_fetched() {
    crate::install_crypto();
    let (own, port) = own_listener();
    let local = format!("http://localhost:{port}/");
    let site = site(vec![local.clone()]).await;
    let host = HostFetcher::resolving(SiteOrPublic(site), usize::MAX);
    let tool = ReadPage::new(false, Fetcher::Host(host));
    let why = "Couldn't fetch the page: localhost isn't on the public internet";
    for url in [local.as_str(), "http://example.com/to/0"] {
        assert_eq!(read(&tool, url).await.unwrap_err(), why, "{url}");
    }
    assert_unheard(&own);
}

/// The host follows at most 10 redirects, each only to an http or https
/// address.
#[tokio::test]
async fn the_host_follows_redirects_within_bounds() {
    let tool = read_page(site(vec!["file:///etc/passwd".to_owned()]).await);
    let looped = read(&tool, "http://example.com/loop").await.unwrap_err();
    let more = "Couldn't fetch the page: it redirected more than 10 times";
    assert_eq!(looped, more);
    let file = read(&tool, "http://example.com/to/0").await.unwrap_err();
    let elsewhere = "Couldn't fetch the page: a redirect led to a file \
                     address, which isn't http or https";
    assert_eq!(file, elsewhere);
}

/// A fetch fails once it takes longer than its bound.
#[tokio::test(start_paused = true)]
async fn the_hosts_fetch_is_bounded_in_time() {
    let tool = read_page(site(Vec::new()).await);
    let slow = read(&tool, "http://example.com/slow").await.unwrap_err();
    assert_eq!(slow, "The page took longer than 30 seconds to fetch");
}
