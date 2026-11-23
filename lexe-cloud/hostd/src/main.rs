//! The daemon inside a lexe.cloud host image: serves the attestation
//! document, receives the user's root secret over attested TLS, derives
//! disk keys, runs tenants and brokers desktop sessions.
//!
//! So far it serves the attestation document over its own TLS endpoint,
//! whose certificate the document binds ([`api`]), on provision opens a
//! tenant's volumes ([`storage`]) and starts it in a slot ([`tenants`]), and
//! serves each tenant's desktop and its sound to its owner end to end
//! ([`session`], [`desktop`], [`audio`]). Clients that reach it through the
//! control plane's relay provision with a request sealed to a key it signed
//! ([`provision`]). It runs each tenant's service, if it asks for one
//! ([`services`]), and reports its load to the control plane ([`load`]). On a
//! host whose image names a target policy, it runs the key service
//! ([`key_service`]).

mod api;
mod audio;
mod azure;
mod command;
mod desktop;
mod extract;
mod key_service;
mod load;
mod platform;
mod provision;
mod role;
mod runner;
mod services;
mod session;
mod storage;
mod tenants;
mod tls;
mod tpm;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    net::SocketAddr,
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, bail, ensure};
use axum_server::{
    accept::NoDelayAcceptor,
    tls_rustls::{RustlsAcceptor, RustlsConfig},
};
use clap::{Parser, ValueEnum};
use lexe_cloud_core::{
    hostd_api::{ControlToken, TenantService},
    key_service::TargetPolicy,
};
use lexe_sha256::sha256;
use lexe_tokio::{
    notify_once::NotifyOnce,
    task::{self, LxTask},
};
use secrecy::ExposeSecret;
use tokio::signal::{self, unix::SignalKind};

use crate::{
    api::{Release, RouterState},
    audio::Audio,
    azure::AzureCvm,
    desktop::Vnc,
    key_service::KeyService,
    load::Load,
    platform::Platform,
    provision::ProvisionKeys,
    role::HostRole,
    runner::{FakeRunner, Runner, SystemdRunner},
    services::{ChildServices, SystemdServices},
    session::Sessions,
    tenants::Tenants,
};

/// How long in-flight requests may take to finish once shutdown starts.
const SHUTDOWN_GRACE_PERIOD: Duration = Duration::from_secs(3);

#[derive(Parser)]
#[command(version, about = "lexe.cloud host daemon")]
struct Args {
    /// Where the evidence comes from. `none` serves fake evidence, for
    /// development off a TEE.
    #[arg(long, value_enum)]
    platform: PlatformArg,
    /// PEM bundle of the Azure vTPM CA certificates: the root and the
    /// intermediates above the vTPM's AK certificate.
    #[arg(long, required_if_eq("platform", "azure-cvm"))]
    azure_vtpm_ca: Option<PathBuf>,
    /// The release the host runs, as JSON. The image's Nix module writes it.
    #[arg(long, default_value = "/etc/lexe-cloud/release.json")]
    release_file: PathBuf,
    /// The socket address of the attested TLS endpoint.
    #[arg(long, default_value = "0.0.0.0:7443")]
    listen: SocketAddr,
    /// A tenant slot: a container the host declares. Repeated for each.
    #[arg(long = "slot")]
    slots: Vec<String>,
    /// The directory of attached data disks, one entry per disk.
    #[arg(long, default_value = "/dev/disk/azure/scsi1")]
    data_disks: PathBuf,
    /// The control plane's bearer token, which listing and sleeping tenants
    /// take. Without it, an Azure host reads it from its user data; without
    /// either, nothing may list or sleep tenants.
    #[arg(long)]
    control_token_file: Option<PathBuf>,
    /// With `--platform none`: the VNC server that every tenant's desktop
    /// shows.
    #[arg(long, default_value = "127.0.0.1:5901")]
    fake_desktop: SocketAddr,
    /// With `--platform none`: the sound encoder that every tenant's desktop
    /// plays.
    #[arg(long, default_value = "127.0.0.1:5902")]
    fake_audio: SocketAddr,
    /// A tenant service the host has, repeated for each: its name, which
    /// names its unit (`lexe-cloud-service-<name>@<slot>.service`). With
    /// `--platform none`, `<name>=<command>`: hostd runs the command, with
    /// `sh -c`, as the service.
    #[arg(long = "service", value_parser = parse_service)]
    services: Vec<(String, Option<String>)>,
    /// A `TargetPolicy` as JSON, which the image's Nix module writes: with
    /// it, the host runs the key service, which releases deposits only to
    /// hosts that pass it. `{"kind": "fake"}` is for `--platform none` only.
    #[arg(long)]
    key_service: Option<PathBuf>,
    /// The most owners the key service holds at once, with a deposit or
    /// only records of one.
    #[arg(long, default_value_t = 4096, requires = "key_service")]
    max_deposits: usize,
    /// How many days the key service holds a deposit before it drops it.
    #[arg(long, default_value_t = 30, requires = "key_service")]
    deposit_days: u64,
}

#[derive(Copy, Clone, ValueEnum)]
enum PlatformArg {
    AzureCvm,
    None,
}

/// `--service`: a name, as a [`TenantService`] has, and maybe `=<command>`.
///
/// [`TenantService`]: lexe_cloud_core::hostd_api::TenantService
fn parse_service(arg: &str) -> anyhow::Result<(String, Option<String>)> {
    let (name, command) = match arg.split_once('=') {
        Some((name, command)) => (name, Some(command.to_owned())),
        None => (arg, None),
    };
    TenantService::new(name.to_owned(), serde_json::Value::Null)?;
    Ok((name.to_owned(), command))
}

/// Shuts down on SIGTERM as on Ctrl+C, so that `kill` too sleeps every
/// tenant: with `--platform none`, hostd's own children are the services,
/// which would outlive it otherwise.
fn spawn_sigterm_shutdown(shutdown: &NotifyOnce) -> anyhow::Result<LxTask<()>> {
    let mut sigterm = signal::unix::signal(SignalKind::terminate())
        .context("Failed to handle SIGTERM")?;
    let shutdown = shutdown.clone();
    Ok(LxTask::spawn("sigterm handler", async move {
        sigterm.recv().await;
        tracing::info!("SIGTERM received, starting graceful shutdown");
        shutdown.send();
    }))
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    lexe_logger::init_with_default("info");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("Failed to build Tokio runtime")?;
    rt.block_on(run(args))
}

async fn run(args: Args) -> anyhow::Result<()> {
    let mut shutdown = NotifyOnce::new();
    task::spawn_ctrlc_shutdown(&shutdown).detach();
    spawn_sigterm_shutdown(&shutdown)?.detach();

    let release = fs::read(&args.release_file)
        .context("Failed to read the release file")?;
    let release = serde_json::from_slice::<Release>(&release)
        .context("Malformed release file")?;
    let version = &release.version;
    let kind = if release.debug { "debug" } else { "production" };
    tracing::info!("Release {version}, {kind} image");

    let key_service_policy = match &args.key_service {
        Some(path) => {
            let policy = fs::read(path)
                .context("Failed to read the key service's policy")?;
            let policy = serde_json::from_slice::<TargetPolicy>(&policy)
                .context("Malformed key service policy")?;
            let fake = policy == TargetPolicy::Fake;
            ensure!(
                !fake || matches!(args.platform, PlatformArg::None),
                "A fake key service policy is for --platform none only"
            );
            Some(policy)
        }
        None => None,
    };

    let (platform, runner, vnc, audio) = match args.platform {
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
            (platform, runner, Vnc::Containers, Audio::Containers)
        }
        PlatformArg::None => {
            tracing::warn!(
                "--platform none: serving FAKE evidence and tenants"
            );
            let commands = args
                .services
                .into_iter()
                .map(|(name, command)| match command {
                    Some(command) => Ok((name, command)),
                    None => bail!("--service {name} needs =<command>"),
                })
                .collect::<anyhow::Result<BTreeMap<_, _>>>()?;
            let tenant_addr = args.fake_desktop.ip();
            let services = ChildServices::new(commands, tenant_addr)?;
            let runner = Runner::Fake(FakeRunner::new(services)?);
            let vnc = Vnc::Fake(args.fake_desktop);
            (Platform::Fake, runner, vnc, Audio::Fake(args.fake_audio))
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
        tracing::warn!("No control token: nothing may list or sleep tenants");
    }
    let platform = Arc::new(platform);

    let load = Load::new("/".into(), args.slots.clone());

    // A previous hostd's tenants have no keys here anymore, so they go.
    let tenants = Arc::new(Tenants::new(args.slots, runner));
    tenants.reset().await;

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
    let key_service = key_service_policy.map(|policy| {
        tracing::info!("Running the key service");
        let key_service = KeyService::new(
            host_key.clone(),
            policy,
            release.version.clone(),
            args.max_deposits,
            Duration::from_secs(args.deposit_days * 24 * 60 * 60),
        );
        Arc::new(key_service)
    });
    let state = RouterState {
        platform,
        release: Arc::new(release),
        tls_cert,
        tenants: tenants.clone(),
        control_token,
        sessions: Arc::new(Sessions::new(host_key.clone())),
        provision_keys: Arc::new(ProvisionKeys::new(host_key)),
        key_service,
        role: Arc::new(HostRole::default()),
        vnc,
        audio,
        load: Arc::new(load),
    };

    let handle = axum_server::Handle::new();
    LxTask::spawn("graceful shutdown", {
        let handle = handle.clone();
        async move {
            shutdown.recv().await;
            tracing::info!("Shutting down");
            handle.graceful_shutdown(Some(SHUTDOWN_GRACE_PERIOD));
        }
    })
    .detach();

    // Without Nagle's algorithm on its connections, so that the desktop's
    // small messages, a sound packet or a key's echo, go at once rather than
    // wait on a delayed ACK.
    let tls = RustlsAcceptor::new(RustlsConfig::from_config(tls_config))
        .acceptor(NoDelayAcceptor::new());
    let listen = args.listen;
    tracing::info!("Listening on https://{listen}");
    let served = axum_server::bind(listen)
        .acceptor(tls)
        .handle(handle)
        .serve(api::router(state).into_make_service())
        .await
        .context("Server error");

    // Tenants live only as long as hostd.
    tenants.sleep_all().await;
    served
}
