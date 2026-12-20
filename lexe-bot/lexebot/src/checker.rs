//! What a home tells its clients of the enclaves it calls ([`Enclaves`]):
//! what each service's checker last verified. A checker is a
//! `tinfoil-proxy` ([`crate::proxy`]), a machine home's own or one a cloud
//! home's host runs, which serves what it last verified as its verification
//! document. The home reads the document bounded, and checks the report in
//! it as a client does ([`EnclaveReport::try_from`]).

use std::{
    future,
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use lexe_bot_core::enclave::{
    EnclaveCheck, EnclaveReport, Enclaves, Measurement, Program,
    UncheckedReport,
};
use serde::Deserialize;
use tokio::time::Instant;

use crate::{
    hub::Hub,
    proxy::{Proxied, Proxy, Serves, State},
    start::Place,
    web::search::Server,
};

/// A home's checkers, where it reads what each last verified.
pub struct Checkers {
    models: Checker,
    /// Web search's, unless the home has no web search.
    search: Option<Checker>,
}

/// Where the home reads what a service's checker last verified.
pub enum Checker {
    /// The home calls the service with no checker between.
    Direct,
    /// A machine home's own proxy.
    Proxy(Proxied),
    /// A cloud home's host's checker, at this loopback address.
    Host(SocketAddr),
}

impl Checkers {
    /// The checkers of a home at `place`: on a computer, the proxies it
    /// runs, `proxy` and `search`'s; on a cloud home, its host's, at the
    /// origins of `provider_url` and of `search`'s URL.
    pub fn new(
        place: &Place,
        provider_url: &str,
        proxy: Option<&Proxied>,
        search: Option<&Server>,
    ) -> Self {
        let models = match (proxy, place) {
            (Some(proxied), _) => Checker::Proxy(proxied.clone()),
            (None, Place::Cloud { .. }) => Checker::host(provider_url),
            (None, Place::Machine { .. }) => Checker::Direct,
        };
        let search = search.and_then(|server| match server {
            Server::Proxy(proxied) => Some(Checker::Proxy(proxied.clone())),
            Server::Url(url) => url.as_deref().map(Checker::host),
        });
        Self { models, search }
    }

    /// What a status says before the first read.
    pub fn enclaves(&self) -> Enclaves {
        Enclaves {
            models: self.models.first(),
            search: self.search.as_ref().map(Checker::first),
        }
    }

    /// Keeps `hub` told what each checker last verified.
    pub async fn report(self, hub: &Hub) {
        let Self { models, search } = self;
        let search = async {
            if let Some(search) = search {
                search.report(hub, Serves::Search).await;
            }
        };
        tokio::join!(models.report(hub, Serves::Models), search);
    }
}

impl Checker {
    /// How long a read that verified stays fresh.
    const FRESH: Duration = Duration::from_secs(60);
    /// How long a read that failed stays fresh.
    const RETRY: Duration = Duration::from_secs(5);

    /// The host's checker of the service at `url`, at its origin, if `url`
    /// is plain http at a loopback address, as lexe.cloud's image names its
    /// checkers; otherwise none.
    fn host(url: &str) -> Self {
        Self::origin(url).map_or(Self::Direct, Self::Host)
    }

    /// The loopback address of a plain http `url`, or why it has none.
    pub fn origin(url: &str) -> Result<SocketAddr, &'static str> {
        let url = reqwest::Url::parse(url).map_err(|_| "isn't a URL")?;
        if url.scheme() != "http" {
            return Err("isn't http");
        }
        // An IPv6 address is in brackets.
        let host = url.host_str().unwrap_or_default();
        let ip = host.trim_start_matches('[').trim_end_matches(']');
        let port = url.port_or_known_default().ok_or("has no port")?;
        match ip.parse::<IpAddr>() {
            Ok(ip) if ip.is_loopback() => Ok(SocketAddr::new(ip, port)),
            _ => Err("isn't to a loopback IP address"),
        }
    }

    /// What a status says before the first read.
    fn first(&self) -> EnclaveCheck {
        match self {
            Self::Direct => EnclaveCheck::Direct,
            Self::Proxy(_) | Self::Host(_) => EnclaveCheck::Checking,
        }
    }

    /// Keeps `hub` told what this checker of `serves` last verified. It
    /// reads the checker's document as the checker turns ready, and again
    /// as a client connects once the last read is stale; one read at a
    /// time, and never on a timer.
    async fn report(mut self, hub: &Hub, serves: Serves) {
        if let Self::Direct = self {
            return;
        }
        // A watch keeps a change until a wait for it returns, so a change
        // or a connect that comes while the loop reads, or while the other
        // wait wins the `select!`, is seen at the next one. A change that
        // `at` marked seen would skip the arm that makes the copy stale, so
        // `at` only peeks at the proxy's state.
        let mut connects = hub.connects();
        // Stale from the start, so that the first ready state is read.
        let mut stale_at = Instant::now();
        loop {
            match self.at() {
                Ok(address) if Instant::now() >= stale_at => {
                    let check = Self::read(address).await;
                    let fresh = match check {
                        EnclaveCheck::Verified(_) => Self::FRESH,
                        _ => Self::RETRY,
                    };
                    stale_at = Instant::now() + fresh;
                    hub.set_enclave(serves, check);
                }
                Ok(_) => (),
                Err(check) => hub.set_enclave(serves, check),
            }
            tokio::select! {
                () = self.changed() => stale_at = Instant::now(),
                Ok(()) = connects.changed() => (),
            }
        }
    }

    /// Where the checker's document is now, or what a status says while
    /// there is none.
    fn at(&self) -> Result<SocketAddr, EnclaveCheck> {
        match self {
            Self::Direct => Err(EnclaveCheck::Direct),
            Self::Proxy(proxied) => match proxied.state() {
                State::Starting => Err(EnclaveCheck::Checking),
                State::Ready { address, .. } => Ok(address),
                State::Failed(_) => Err(EnclaveCheck::Failed),
            },
            Self::Host(address) => Ok(*address),
        }
    }

    /// Returns once [`Self::at`] may say otherwise.
    async fn changed(&mut self) {
        match self {
            Self::Proxy(proxied) => proxied.changed().await,
            Self::Direct | Self::Host(_) => future::pending().await,
        }
    }

    /// What the checker at `address` last verified, as its document says.
    async fn read(address: SocketAddr) -> EnclaveCheck {
        let document = Proxy::document(address).await.ok();
        match document.as_deref().and_then(helpers::report) {
            Some(report) => EnclaveCheck::Verified(Box::new(report)),
            None => {
                // A cloud home's log goes to its host's journal, which no
                // part of a document may reach, so this says only that the
                // read failed.
                tracing::debug!("No report from the checker at {address}");
                EnclaveCheck::Failed
            }
        }
    }
}

mod helpers {
    use super::*;

    /// A verification document, in the fields a report takes.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Document {
        enclave_host: String,
        config_repo: String,
        release_tag: Option<String>,
        release_digest: String,
        code_measurement: Measured,
        enclave_measurement: Attested,
        tls_public_key: String,
        hpke_public_key: String,
        security_verified: bool,
        verified_at: String,
        verifier: Program,
        runtime: Runtime,
    }

    /// A measurement, as the document has it.
    #[derive(Deserialize)]
    struct Measured {
        #[serde(rename = "type")]
        kind: String,
        registers: Vec<String>,
    }

    #[derive(Deserialize)]
    struct Attested {
        measurement: Measured,
    }

    #[derive(Deserialize)]
    struct Runtime {
        software: Program,
    }

    impl From<Measured> for Measurement {
        fn from(Measured { kind, registers }: Measured) -> Self {
            Self { kind, registers }
        }
    }

    /// The report in `document`, if a proxy wrote it and verified the
    /// enclave.
    pub(super) fn report(document: &[u8]) -> Option<EnclaveReport> {
        let document = serde_json::from_slice::<Document>(document).ok()?;
        let proxy = document.runtime.software;
        if proxy.name != Proxy::PROGRAM || !document.security_verified {
            return None;
        }
        let verified_at = document
            .verified_at
            .parse::<jiff::Timestamp>()
            .ok()
            .and_then(|at| u64::try_from(at.as_millisecond()).ok())?;
        let report = UncheckedReport {
            host: document.enclave_host,
            repo: document.config_repo,
            release: document.release_tag,
            digest: document.release_digest,
            code: Some(document.code_measurement.into()),
            enclave: Some(document.enclave_measurement.measurement.into()),
            platform: None,
            tls_key: document.tls_public_key,
            hpke_key: Some(document.hpke_public_key),
            verified_at,
            verifier: Some(document.verifier),
            proxy: Some(proxy),
        };
        EnclaveReport::try_from(report).ok()
    }
}

#[cfg(test)]
mod test {
    use std::{
        path::PathBuf,
        sync::{Arc, Mutex},
    };

    use lexe_bot_core::session::{ComputerState, ToClient};
    use serde_json::{Value, json};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        sync::{mpsc, watch},
        task::JoinHandle,
    };

    use super::*;
    use crate::{
        hub::{ClientId, HubKind, Outbound},
        vault::VaultKind,
    };

    /// A document a proxy served, saved whole.
    const DOCUMENT: &str = include_str!("checker/verification-document.json");
    /// When it says the proxy verified the enclave.
    const VERIFIED_AT: u64 = 1_796_774_114_566;

    /// A checker on loopback, which answers each request with its
    /// `response`, and counts them.
    struct FakeChecker {
        address: SocketAddr,
        response: Arc<Mutex<String>>,
        served: watch::Receiver<usize>,
        server: JoinHandle<()>,
    }

    impl FakeChecker {
        async fn start(response: String) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let response = Arc::new(Mutex::new(response));
            let (count, served) = watch::channel(0);
            let answer = response.clone();
            let server = tokio::spawn(async move {
                while let Ok((mut stream, _)) = listener.accept().await {
                    // Up to the end of the request's head.
                    let mut read = Vec::new();
                    let mut buf = [0; 4096];
                    while !read.windows(4).any(|end| end == b"\r\n\r\n") {
                        let Ok(n @ 1..) = stream.read(&mut buf).await else {
                            break;
                        };
                        read.extend_from_slice(&buf[..n]);
                    }
                    let response = answer.lock().unwrap().clone();
                    let _ = stream.write_all(response.as_bytes()).await;
                    count.send_modify(|served| *served += 1);
                }
            });
            Self {
                address,
                response,
                served,
                server,
            }
        }

        /// Answers with `body`, and the status `200 OK`.
        async fn ok(body: &str) -> Self {
            Self::start(response("200 OK", body)).await
        }
    }

    impl Drop for FakeChecker {
        fn drop(&mut self) {
            self.server.abort();
        }
    }

    /// An HTTP response of `status`, with `body`.
    fn response(status: &str, body: &str) -> String {
        let len = body.len();
        format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\n\
             content-length: {len}\r\nconnection: close\r\n\r\n{body}"
        )
    }

    /// A proxy's document is a report, each field from where the document
    /// says it.
    #[tokio::test]
    async fn a_good_document_is_verified() {
        let checker = FakeChecker::ok(DOCUMENT).await;
        let EnclaveCheck::Verified(report) =
            Checker::read(checker.address).await
        else {
            panic!("Not verified");
        };

        let document = serde_json::from_str::<Value>(DOCUMENT).unwrap();
        let measurement = |measured: &Value| {
            let (kind, registers) = (&measured["type"], &measured["registers"]);
            json!({ "kind": kind, "registers": registers })
        };
        let enclave = &document["enclaveMeasurement"]["measurement"];
        let expected = json!({
            "host": document["enclaveHost"],
            "repo": document["configRepo"],
            "release": document["releaseTag"],
            "digest": document["releaseDigest"],
            "code": measurement(&document["codeMeasurement"]),
            "enclave": measurement(enclave),
            "tls_key": document["tlsPublicKey"],
            "hpke_key": document["hpkePublicKey"],
            "verified_at": VERIFIED_AT,
            "verifier": document["verifier"],
            "proxy": document["runtime"]["software"],
        });
        assert_eq!(serde_json::to_value(&*report).unwrap(), expected);
    }

    /// Whatever isn't a proxy's good document, as it answers it, fails the
    /// read, and panics nothing.
    #[tokio::test]
    async fn anything_else_fails() {
        // Nothing listens at a port just freed.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let refused = listener.local_addr().unwrap();
        drop(listener);
        assert_eq!(Checker::read(refused).await, EnclaveCheck::Failed);

        // A redirect to a good document isn't followed.
        let good = FakeChecker::ok(DOCUMENT).await;
        let to = good.address;
        let redirect = format!(
            "HTTP/1.1 302 Found\r\nlocation: http://{to}/verification-document\
             \r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        );
        let oversize = DOCUMENT.to_owned() + &" ".repeat(Proxy::MAX_DOCUMENT);
        let mangled = &DOCUMENT[..DOCUMENT.len() / 2];
        let others = DOCUMENT.replace("\"tinfoil-proxy\"", "\"other-proxy\"");
        assert_ne!(others, DOCUMENT);
        let responses = [
            response("503 Service Unavailable", DOCUMENT),
            redirect,
            response("200 OK", &oversize),
            response("200 OK", mangled),
            response("200 OK", &others),
        ];
        for answer in responses {
            let checker = FakeChecker::start(answer).await;
            assert_eq!(
                Checker::read(checker.address).await,
                EnclaveCheck::Failed
            );
        }
        assert_eq!(*good.served.borrow(), 0);
    }

    /// A read that differs from the last goes to each client in a new
    /// status, and one that doesn't in none.
    #[tokio::test]
    async fn a_changed_document_is_sent_again() {
        let checker = FakeChecker::ok(DOCUMENT).await;
        let (state, proxy) = watch::channel(State::Starting);
        let checkers = Checkers {
            models: Checker::Proxy(Proxied::fake(proxy)),
            search: None,
        };
        let hub = Arc::new(Hub::new(
            ComputerState::Ready,
            checkers.enclaves(),
            None,
            HubKind::Machine,
        ));
        let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        hub.connect(tx);
        let reporting = tokio::spawn({
            let hub = hub.clone();
            async move { checkers.report(&hub).await }
        });

        // Each time the proxy is ready, the home reads its document: the
        // same one twice, then one verified later.
        let ready = State::Ready {
            address: checker.address,
            version: Proxy::VERSION.to_owned(),
        };
        let mut served = checker.served.clone();
        for read in 1..=3 {
            if read == 3 {
                let later = DOCUMENT.replace(
                    "2026-12-08T23:55:14.566645Z",
                    "2026-12-09T00:00:00Z",
                );
                *checker.response.lock().unwrap() = response("200 OK", &later);
            }
            state.send_replace(ready.clone());
            served.wait_for(|served| *served == read).await.unwrap();
        }

        // The first status is the one the client got as it connected.
        let checks = models(&mut rx, 3).await;
        assert_eq!(checks[0], EnclaveCheck::Checking);
        let verified_at = checks[1..]
            .iter()
            .map(|check| match check {
                EnclaveCheck::Verified(report) => report.verified_at,
                check => panic!("Not verified: {check:?}"),
            })
            .collect::<Vec<_>>();
        assert_eq!(verified_at, [VERIFIED_AT, 1_796_774_400_000]);
        reporting.abort();
        assert!(rx.try_recv().is_err());
    }

    /// A proxy that moves as a client connects is read at its new
    /// address, whichever of the two the home sees first.
    #[tokio::test]
    async fn a_proxy_that_moves_is_read_again() {
        let first = FakeChecker::ok(DOCUMENT).await;
        let moved = FakeChecker::ok(DOCUMENT).await;
        let ready = |checker: &FakeChecker| State::Ready {
            address: checker.address,
            version: Proxy::VERSION.to_owned(),
        };
        let (state, proxy) = watch::channel(ready(&first));
        let checkers = Checkers {
            models: Checker::Proxy(Proxied::fake(proxy)),
            search: None,
        };
        let hub = Arc::new(Hub::new(
            ComputerState::Ready,
            checkers.enclaves(),
            None,
            HubKind::Machine,
        ));
        let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        hub.connect(tx);
        let reporting = tokio::spawn({
            let hub = hub.clone();
            async move { checkers.report(&hub).await }
        });

        // Once the first read is told, the home waits; on this one
        // thread, both of these come before it looks again.
        models(&mut rx, 2).await;
        state.send_replace(ready(&moved));
        let (tx, _rx) = mpsc::channel(Hub::CLIENT_QUEUE);
        hub.connect(tx);

        let mut served = moved.served.clone();
        served.wait_for(|served| *served == 1).await.unwrap();
        reporting.abort();
        assert_eq!(*first.served.borrow(), 1);
    }

    /// The models' check in each of the next `n` statuses.
    async fn models(
        rx: &mut mpsc::Receiver<(ClientId, Outbound)>,
        n: usize,
    ) -> Vec<EnclaveCheck> {
        let mut checks = Vec::new();
        while checks.len() < n {
            let (_, message) = rx.recv().await.unwrap();
            if let Outbound::Session(ToClient::Status { enclaves, .. }) =
                message
            {
                checks.push(enclaves.unwrap().models);
            }
        }
        checks
    }

    /// A machine home's checkers are the proxies it runs, and no other; a
    /// cloud home's are its host's, at its URLs that are plain http at a
    /// loopback address.
    #[test]
    fn checkers_are_where_the_home_says() {
        // A provider that isn't Tinfoil's, even on loopback.
        let machine = Place::Machine {
            state_dir: PathBuf::new(),
            vault: VaultKind::Files,
        };
        let url = "http://127.0.0.1:8090/v1";
        let search = Server::Url(Some(url.to_owned()));
        let checkers = Checkers::new(&machine, url, None, Some(&search));
        assert!(matches!(checkers.models, Checker::Direct));

        let cloud = Place::Cloud {
            computer: Some("127.0.0.1:9".parse().unwrap()),
        };
        let at = |checker: Option<Checker>| match checker {
            Some(Checker::Host(address)) => Some(address.to_string()),
            _ => None,
        };
        let cases = [
            ("http://127.0.0.1:8090/v1", Some("127.0.0.1:8090")),
            ("http://[::1]:8091/mcp", Some("[::1]:8091")),
            ("http://127.0.0.1/v1", Some("127.0.0.1:80")),
            ("https://127.0.0.1:8090/v1", None),
            ("http://localhost:8090/v1", None),
            ("http://10.0.0.1:8090/v1", None),
            ("https://inference.tinfoil.sh/v1", None),
        ];
        for (url, expected) in cases {
            let search = Server::Url(Some(url.to_owned()));
            let checkers = Checkers::new(&cloud, url, None, Some(&search));
            let expected = expected.map(str::to_owned);
            assert_eq!(at(Some(checkers.models)), expected, "{url}");
            assert_eq!(at(checkers.search), expected, "{url}");
        }
        let checkers =
            Checkers::new(&cloud, url, None, Some(&Server::Url(None)));
        assert!(checkers.search.is_none());
    }
}
