//! Starts hostd and serves until shutdown.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    future::{self, Ready},
    io,
    net::{IpAddr, SocketAddr},
    path::Path,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, bail, ensure};
use axum::Router;
use axum_server::{
    Handle,
    accept::Accept,
    tls_rustls::{RustlsAcceptor, RustlsConfig},
};
use lexe_cloud_core::{hostd_api::ControlToken, kms::TargetPolicy};
use lexe_sha256::sha256;
use lexe_tokio::{notify_once::NotifyOnce, task::LxTask};
use rustls::ServerConfig;
use secrecy::ExposeSecret;
use serde::de::DeserializeOwned;
use tokio::net::TcpStream;

use crate::{
    api::{self, Release, RouterState},
    azure::AzureCvm,
    cli::{Args, PlatformArg},
    containers::Containers,
    desktop::Servers,
    kms::Kms,
    load::Load,
    platform::Platform,
    provision::ProvisionKeys,
    role::HostRole,
    runner::{FakeRunner, Runner, SystemdRunner},
    service_only::ServiceOnlyHomes,
    services::{ChildServices, SystemdServices},
    session::Sessions,
    tls,
};

pub async fn run(args: Args, mut shutdown: NotifyOnce) -> anyhow::Result<()> {
    let release = helpers::read_json::<Release>(&args.release_file)?;
    let version = &release.version;
    let kind = if release.debug { "debug" } else { "production" };
    tracing::info!("Release {version}, {kind} image");

    let kms_policy = args
        .key_service
        .as_deref()
        .map(helpers::read_json::<TargetPolicy>)
        .transpose()?;
    let fake_policy = matches!(kms_policy, Some(TargetPolicy::Fake));
    ensure!(
        !fake_policy || matches!(args.platform, PlatformArg::None),
        "A fake KMS policy is for --platform none only"
    );

    // A home awake without its desktop runs a service the host has.
    let service_only_services = args
        .service_only_services
        .into_iter()
        .collect::<BTreeSet<_>>();
    for name in &service_only_services {
        ensure!(
            args.services.iter().any(|(service, _)| service == name),
            "--service-only-service {name} is not a --service"
        );
    }

    let (platform, runner, vnc, audio, browser) = match args.platform {
        PlatformArg::AzureCvm => {
            let ca_bundle = args.azure_vtpm_ca.expect("clap requires it");
            let ca_bundle = fs::read(&ca_bundle)
                .context("Failed to read the Azure vTPM CA bundle")?;
            let azure = Arc::new(AzureCvm::new(&ca_bundle)?);
            let platform = Platform::AzureCvm(azure.clone());
            let names = args
                .services
                .into_iter()
                .map(|(name, command)| match command {
                    None => Ok(name),
                    Some(_) =>
                        bail!("--service {name} runs its unit, not a command"),
                })
                .collect::<anyhow::Result<BTreeSet<_>>>()?;
            let services = SystemdServices::new(names);
            let runner = SystemdRunner::new(args.data_disks, azure, services);
            let runner = Runner::Systemd(runner);
            let containers = Servers::Containers;
            (platform, runner, containers, containers, containers)
        }
        PlatformArg::None => {
            tracing::warn!(
                "--platform none: serving FAKE evidence and containers"
            );
            let commands = args
                .services
                .into_iter()
                .map(|(name, command)| match command {
                    Some(command) => Ok((name, command)),
                    None => bail!("--service {name} needs =<command>"),
                })
                .collect::<anyhow::Result<BTreeMap<_, _>>>()?;
            let container_addr = args.fake_desktop.ip();
            let services = ChildServices::new(commands, container_addr)?;
            let runner = Runner::Fake(FakeRunner::new(services)?);
            let vnc = Servers::Fake(args.fake_desktop);
            let audio = Servers::Fake(args.fake_audio);
            let browser = Servers::Fake(args.fake_browser);
            (Platform::Fake, runner, vnc, audio, browser)
        }
    };

    // The control plane's token is in the user data it created the VM
    // with, unless a file gives it.
    let control_token = match (&args.control_token_file, &platform) {
        (Some(path), _) => {
            let token = fs::read_to_string(path)
                .context("Failed to read the control token file")?;
            let token = token.trim();
            ensure!(!token.is_empty(), "Empty control token file");
            Some(ControlToken::new(token.to_owned()))
        }
        (None, Platform::AzureCvm(azure)) => azure
            .user_data()
            .await
            .context("Failed to read the VM's user data")?
            .map(ControlToken::new),
        (None, Platform::Fake) => None,
    };
    let control_token = control_token
        .map(|token| sha256::digest(token.expose_secret().as_bytes()));
    if control_token.is_none() {
        tracing::warn!(
            "No control token: nothing may list or sleep containers"
        );
    }
    let platform = Arc::new(platform);

    // A previous hostd's containers and homes have no keys here anymore, so
    // they go.
    let runner = Arc::new(runner);
    let containers =
        Arc::new(Containers::new(args.slots.clone(), runner.clone()));
    containers.reset().await;
    let service_only = Arc::new(ServiceOnlyHomes::new(
        args.service_only_slots,
        service_only_services,
        runner,
    ));
    service_only.reset().await;

    // The boot's evidence is fetched now so the first client needn't wait,
    // and again on demand if this fails.
    LxTask::spawn("prefetch boot evidence", {
        let platform = platform.clone();
        async move {
            if let Err(e) = platform.prefetch().await {
                tracing::error!("No boot evidence yet: {e:#}");
            }
        }
    })
    .detach();

    let (tls_config, tls_cert, host_key) = tls::generate()?;
    tracing::info!("TLS certificate SHA-256: {tls_cert}");
    let host_key = Arc::new(host_key);
    let kms = kms_policy.map(|policy| {
        const SECS_PER_DAY: u64 = 24 * 60 * 60;
        tracing::info!("Running the KMS");
        let cached_key_lifetime =
            Duration::from_secs(args.deposit_days * SECS_PER_DAY);
        let kms = Kms::new(
            host_key.clone(),
            policy,
            release.version.clone(),
            args.max_deposits,
            cached_key_lifetime,
        );
        Arc::new(kms)
    });

    let role = HostRole::start(platform.role_register()).await;
    let state = RouterState {
        platform,
        release: Arc::new(release),
        tls_cert,
        containers: containers.clone(),
        service_only: service_only.clone(),
        control_token,
        sessions: Arc::new(Sessions::new(host_key.clone())),
        provision_keys: Arc::new(ProvisionKeys::new(host_key)),
        kms,
        role: Arc::new(role),
        vnc,
        audio,
        browser,
        load: Arc::new(Load::new("/".into(), args.slots)),
    };

    const SHUTDOWN_GRACE_PERIOD: Duration = Duration::from_secs(3);
    let handle = Handle::new();
    LxTask::spawn("graceful shutdown", {
        let handle = handle.clone();
        async move {
            shutdown.recv().await;
            tracing::info!("Shutting down");
            handle.graceful_shutdown(Some(SHUTDOWN_GRACE_PERIOD));
        }
    })
    .detach();

    // A real host drops loopback peers. `--platform none` listens on the
    // loopback, for development.
    let acceptor = TcpAcceptor {
        drop_loopback: matches!(args.platform, PlatformArg::AzureCvm),
    };
    let listen = args.listen;
    tracing::info!("Listening on https://{listen}");
    let served =
        serve(listen, acceptor, tls_config, handle, api::router(state))
            .await
            .context("Server error");

    // Containers and homes live only as long as hostd.
    containers.sleep_all().await;
    service_only.sleep_all().await;
    served
}

/// Serves `router` at `listen`, over TLS from `tls_config`, until `handle`
/// shuts it down.
async fn serve(
    listen: SocketAddr,
    acceptor: TcpAcceptor,
    tls_config: Arc<ServerConfig>,
    handle: Handle<SocketAddr>,
    router: Router,
) -> io::Result<()> {
    let tls = RustlsAcceptor::new(RustlsConfig::from_config(tls_config))
        .acceptor(acceptor);
    axum_server::bind(listen)
        .acceptor(tls)
        .handle(handle)
        .serve(router.into_make_service())
        .await
}

/// Takes hostd's TCP connections, before TLS, with Nagle's algorithm off: it
/// would hold the desktop's small messages, such as a sound packet or a key's
/// echo, for a delayed ACK.
#[derive(Clone, Copy)]
struct TcpAcceptor {
    /// Whether it drops connections from loopback peers, unanswered. On a
    /// real host, hostd's clients reach it over the VNet, and the loopback
    /// is open to `lexe-bot` instances, for the proxies on it.
    drop_loopback: bool,
}

impl<S> Accept<TcpStream, S> for TcpAcceptor {
    type Stream = TcpStream;
    type Service = S;
    type Future = Ready<io::Result<(TcpStream, S)>>;

    fn accept(&self, stream: TcpStream, service: S) -> Self::Future {
        future::ready(self.take(stream).map(|stream| (stream, service)))
    }
}

impl TcpAcceptor {
    /// `stream`, ready to serve, or an error, which drops it.
    fn take(self, stream: TcpStream) -> io::Result<TcpStream> {
        if self.drop_loopback {
            let peer = stream.peer_addr()?;
            if is_loopback(peer.ip()) {
                // At debug, so that a home can't fill the journal.
                tracing::debug!("Dropped a connection from loopback {peer}");
                return Err(io::ErrorKind::ConnectionRefused.into());
            }
        }
        stream.set_nodelay(true)?;
        Ok(stream)
    }
}

/// Whether `ip` is a loopback address: 127.0.0.0/8, IPv4-mapped too, or
/// `::1`.
fn is_loopback(ip: IpAddr) -> bool {
    ip.to_canonical().is_loopback()
}

mod helpers {
    use super::*;

    pub(super) fn read_json<T: DeserializeOwned>(
        path: &Path,
    ) -> anyhow::Result<T> {
        let display = path.display();
        let json = fs::read(path)
            .with_context(|| format!("Failed to read {display}"))?;
        serde_json::from_slice(&json)
            .with_context(|| format!("Failed to parse {display}"))
    }
}

#[cfg(test)]
mod test {
    use std::net::Ipv4Addr;

    use rustls::{ClientConnection, RootCertStore};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    /// Loopback peers are 127.0.0.0/8 and `::1`, IPv4-mapped too; the VNet's
    /// and the internet's addresses are not.
    #[test]
    fn loopback_peers() {
        for ip in ["127.0.0.1", "127.1.2.3", "::1", "::ffff:127.0.0.1"] {
            assert!(is_loopback(ip.parse().unwrap()), "{ip}");
        }
        let others = [
            "10.0.0.4",
            "0.0.0.0",
            "8.8.8.8",
            "::ffff:10.0.0.4",
            "2001:db8::1",
        ];
        for ip in others {
            assert!(!is_loopback(ip.parse().unwrap()), "{ip}");
        }
    }

    /// Served as a real host serves it, hostd gives a loopback peer no answer,
    /// not even TLS's, and under `--platform none` it answers. A build has
    /// only the loopback, so `lexebot-network.nix` checks that a peer at
    /// another address gets an answer from a real host.
    #[tokio::test]
    async fn drops_loopback_peers_on_a_real_host() {
        // A real host's acceptor, then `--platform none`'s.
        for (drop_loopback, answered) in [(true, false), (false, true)] {
            let acceptor = TcpAcceptor { drop_loopback };
            assert_eq!(answers(acceptor).await, answered, "{drop_loopback}");
        }
    }

    /// Whether hostd, served on the loopback with `acceptor`, answers a TLS
    /// ClientHello.
    async fn answers(acceptor: TcpAcceptor) -> bool {
        let (tls_config, _, _) = tls::generate().unwrap();
        let handle = Handle::new();
        let listen = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        let served =
            serve(listen, acceptor, tls_config, handle.clone(), Router::new());
        let server = LxTask::spawn("hostd", served);
        let addr = handle.listening().await.unwrap();

        // The hello of a client that trusts no certificate, as only whether
        // the server answers it matters.
        let config = lexe_tls_core::client_config_builder()
            .with_root_certificates(RootCertStore::empty())
            .with_no_client_auth();
        let name = "lexe-cloud-hostd".try_into().unwrap();
        let mut client = ClientConnection::new(Arc::new(config), name).unwrap();
        let mut hello = Vec::new();
        client.write_tls(&mut hello).unwrap();

        // A dropped connection fails the write or the read, or reads nothing.
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let exchange = async {
            stream.write_all(&hello).await?;
            stream.read(&mut [0; 1]).await
        };
        let read = tokio::time::timeout(Duration::from_secs(10), exchange)
            .await
            .expect("Neither answered nor dropped");

        handle.shutdown();
        server.await.unwrap().unwrap();
        matches!(read, Ok(1))
    }
}
