//! The daemon inside a lexe.cloud host image. It serves the attestation
//! document, receives each tenant's host secret, derives disk keys from it,
//! runs tenants and brokers desktop sessions. On a host whose image names a
//! target policy, it also runs the key service.

use anyhow::Context;
use clap::Parser;
use lexe_tokio::{
    notify_once::NotifyOnce,
    task::{self, LxTask},
};
use tokio::signal::{self, unix::SignalKind};

use crate::cli::Args;

mod api;
mod audio;
mod azure;
mod browser;
mod cli;
mod command;
mod desktop;
mod extract;
mod key_service;
mod load;
mod platform;
mod provision;
mod role;
mod run;
mod runner;
mod services;
mod session;
mod storage;
mod tenants;
mod tls;
mod tpm;

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    lexe_logger::init_with_default("info");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("Failed to build Tokio runtime")?;
    rt.block_on(async {
        let shutdown = NotifyOnce::new();
        task::spawn_ctrlc_shutdown(&shutdown).detach();
        helpers::spawn_sigterm_shutdown(&shutdown)?.detach();

        run::run(args, shutdown).await
    })
}

mod helpers {
    use super::*;

    /// Shuts down gracefully on SIGTERM, as on Ctrl+C, which sleeps every
    /// tenant. Otherwise, with `--platform none`, a hostd stopped by `kill`
    /// would leave the tenants' services, its own children, running.
    pub(super) fn spawn_sigterm_shutdown(
        shutdown: &NotifyOnce,
    ) -> anyhow::Result<LxTask<()>> {
        let mut sigterm = signal::unix::signal(SignalKind::terminate())
            .context("Failed to handle SIGTERM")?;
        let shutdown = shutdown.clone();
        Ok(LxTask::spawn("sigterm handler", async move {
            sigterm.recv().await;
            tracing::info!("SIGTERM received, starting graceful shutdown");
            shutdown.send();
        }))
    }
}
