//! The daemon inside a lexe.cloud host image: serves the attestation
//! document, receives the user's root secret over attested TLS, derives
//! disk keys, runs tenants and brokers desktop sessions.
//!
//! So far it serves the attestation document over its own TLS endpoint,
//! whose certificate the document binds ([`api`]), on provision opens a
//! tenant's volumes ([`storage`]) and starts it in a slot ([`tenants`]), and
//! serves each tenant's desktop to its owner end to end ([`session`],
//! [`desktop`]). Clients that reach it through the control plane's relay
//! provision with a request sealed to a key it signed ([`provision`]). It
//! reports its load to the control plane ([`load`]).

mod api;
mod azure;
mod command;
mod desktop;
mod extract;
mod load;
mod platform;
mod provision;
mod runner;
mod session;
mod storage;
mod tenants;
mod tls;
mod tpm;

use std::{fs, net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Context, ensure};
use axum_server::tls_rustls::RustlsConfig;
use clap::{Parser, ValueEnum};
use lexe_cloud_core::hostd_api::ControlToken;
use lexe_sha256::sha256;
use lexe_tokio::{
    notify_once::NotifyOnce,
    task::{self, LxTask},
};
use secrecy::ExposeSecret;

use crate::{
    api::{Release, RouterState},
    azure::AzureCvm,
    desktop::Vnc,
    load::Load,
    platform::Platform,
    provision::ProvisionKeys,
    runner::{FakeRunner, Runner, SystemdRunner},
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
}

#[derive(Copy, Clone, ValueEnum)]
enum PlatformArg {
    AzureCvm,
    None,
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

    let release = fs::read(&args.release_file)
        .context("Failed to read the release file")?;
    let release = serde_json::from_slice::<Release>(&release)
        .context("Malformed release file")?;
    let version = &release.version;
    let kind = if release.debug { "debug" } else { "production" };
    tracing::info!("Release {version}, {kind} image");

    let (platform, runner, vnc) = match args.platform {
        PlatformArg::AzureCvm => {
            let ca_bundle = args.azure_vtpm_ca.expect("clap requires it");
            let ca_bundle = fs::read(&ca_bundle)
                .context("Failed to read the Azure vTPM CA bundle")?;
            let platform = Platform::AzureCvm(AzureCvm::new(&ca_bundle)?);
            let runner = Runner::Systemd(SystemdRunner::new(args.data_disks));
            (platform, runner, Vnc::Containers)
        }
        PlatformArg::None => {
            tracing::warn!(
                "--platform none: serving FAKE evidence and tenants"
            );
            let runner = Runner::Fake(FakeRunner::default());
            (Platform::Fake, runner, Vnc::Fake(args.fake_desktop))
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
    tenants
        .reset()
        .await
        .context("Failed to reset the tenant slots")?;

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
    let state = RouterState {
        platform,
        release: Arc::new(release),
        tls_cert,
        tenants: tenants.clone(),
        control_token,
        sessions: Arc::new(Sessions::new(host_key.clone())),
        provision_keys: Arc::new(ProvisionKeys::new(host_key)),
        vnc,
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

    let listen = args.listen;
    tracing::info!("Listening on https://{listen}");
    let served =
        axum_server::bind_rustls(listen, RustlsConfig::from_config(tls_config))
            .handle(handle)
            .serve(api::router(state).into_make_service())
            .await
            .context("Server error");

    // Tenants live only as long as hostd.
    tenants.sleep_all().await;
    served
}
