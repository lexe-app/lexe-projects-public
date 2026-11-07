//! The daemon inside a lexe.cloud host image: serves the attestation
//! document, receives the user's root secret over attested TLS, derives
//! disk keys, runs tenants and brokers desktop sessions.
//!
//! So far it serves the attestation document over its own TLS endpoint,
//! whose certificate the document binds ([`api`]).

mod api;
mod azure;
mod der;
mod platform;
mod tls;
mod tpm;

use std::{io::IsTerminal, net::SocketAddr, path::PathBuf, sync::Arc};

use anyhow::Context;
use axum_server::tls_rustls::RustlsConfig;
use clap::{Parser, ValueEnum};

use crate::{
    api::{AppState, Release},
    azure::AzureCvm,
    platform::Platform,
};

#[derive(Parser)]
#[command(about = "lexe.cloud host daemon")]
struct Args {
    /// Where the evidence comes from. `none` serves fake evidence, for
    /// development off a TEE.
    #[arg(long, value_enum)]
    platform: PlatformArg,
    /// PEM bundle of the Azure vTPM CA certificates: the root and the
    /// intermediates above the vTPM's AK certificate.
    #[arg(long, required_if_eq("platform", "azure-cvm"))]
    azure_vtpm_ca: Option<PathBuf>,
    #[arg(long, default_value = "/etc/lexe-cloud/release.json")]
    release_file: PathBuf,
    #[arg(long, default_value = "0.0.0.0:7443")]
    listen: SocketAddr,
}

#[derive(Copy, Clone, ValueEnum)]
enum PlatformArg {
    AzureCvm,
    None,
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_ansi(std::io::stdout().is_terminal())
        .with_env_filter(
            tracing_subscriber::EnvFilter::builder()
                .with_default_directive(tracing::Level::INFO.into())
                .from_env_lossy(),
        )
        .init();
    let args = Args::parse();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("Failed to build Tokio runtime")?;
    rt.block_on(run(args))
}

async fn run(args: Args) -> anyhow::Result<()> {
    let release = std::fs::read(&args.release_file)
        .context("Failed to read the release file")?;
    let release = serde_json::from_slice::<Release>(&release)
        .context("Malformed release file")?;
    let version = &release.version;
    let kind = if release.debug { "debug" } else { "production" };
    tracing::info!("Release {version}, {kind} image");

    let platform = match args.platform {
        PlatformArg::AzureCvm => {
            let ca_bundle = args.azure_vtpm_ca.expect("clap requires it");
            let ca_bundle = std::fs::read(&ca_bundle)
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
    tokio::spawn({
        let platform = platform.clone();
        async move {
            if let Err(e) = platform.prefetch().await {
                tracing::error!("No boot evidence yet: {e:#}");
            }
        }
    });

    let (tls_config, tls_cert) = tls::generate()?;
    tracing::info!("TLS certificate SHA-256: {tls_cert}");
    let state = AppState {
        platform,
        release: Arc::new(release),
        tls_cert,
    };

    let listen = args.listen;
    tracing::info!("Listening on https://{listen}");
    axum_server::bind_rustls(listen, RustlsConfig::from_config(tls_config))
        .serve(api::router(state).into_make_service())
        .await
        .context("Server error")
}
