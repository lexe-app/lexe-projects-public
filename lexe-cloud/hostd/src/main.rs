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

    /// Shuts down on SIGTERM as on Ctrl+C, so that `kill` too sleeps every
    /// tenant: with `--platform none`, hostd's own children are the services,
    /// which would outlive it otherwise.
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
