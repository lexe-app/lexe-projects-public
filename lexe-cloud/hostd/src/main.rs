//! The daemon inside a lexe.cloud host image: serves the attestation
//! document, receives the user's root secret over attested TLS, derives
//! disk keys, runs tenants and brokers desktop sessions.
//!
//! So far it serves the attestation document over its own TLS endpoint,
//! whose certificate the document binds ([`api`]).

mod api;
mod azure;
mod platform;
mod tls;
mod tpm;

use std::{fs, net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};

use anyhow::Context;
use axum_server::tls_rustls::RustlsConfig;
use clap::{Parser, ValueEnum};
use lexe_tokio::{
    notify_once::NotifyOnce,
    task::{self, LxTask},
};

use crate::{
    api::{Release, RouterState},
    azure::AzureCvm,
    platform::Platform,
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

    let platform = match args.platform {
        PlatformArg::AzureCvm => {
            let ca_bundle = args.azure_vtpm_ca.expect("clap requires it");
            let ca_bundle = fs::read(&ca_bundle)
                .context("Failed to read the Azure vTPM CA bundle")?;
            Platform::AzureCvm(AzureCvm::new(&ca_bundle)?)
        }
        PlatformArg::None => {
            tracing::warn!("--platform none: serving FAKE evidence");
            Platform::Fake
        }
    };
    let platform = Arc::new(platform);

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

    let (tls_config, tls_cert) = tls::generate()?;
    tracing::info!("TLS certificate SHA-256: {tls_cert}");
    let state = RouterState {
        platform,
        release: Arc::new(release),
        tls_cert,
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
    axum_server::bind_rustls(listen, RustlsConfig::from_config(tls_config))
        .handle(handle)
        .serve(api::router(state).into_make_service())
        .await
        .context("Server error")
}
