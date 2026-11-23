//! `lexebot`: everything of lexe.bot's about the agent, in one binary that runs
//! on a lexe.cloud host as a tenant service (the *cloud home*) or on the
//! user's own machine (a *machine home*).
//!
//! A home reads the account's log (`log`) and answers each request that
//! devices write there for it, once and in the log's order (`lanes`,
//! `plan`). It runs the harness's turns, writing what they make back into
//! the log, and keeps the routines (`schedule`). It streams the turns to
//! the clients that watch them, through the backend's relay (`relay`) or
//! a machine's local socket (`local`), in agent sessions (`hub`). Every
//! model request passes through its inference tap (`tap`), and a machine
//! home's to Tinfoil through Tinfoil's proxy, which checks the enclave
//! (`proxy`). It connects the user's mail and calendar, keeping their tokens
//! in a vault at the backend (`connections`).
//!
//! It keeps nothing the log doesn't have, except a machine home's paired
//! devices (`pairing`) and a replica of the log's ciphertext, as a cache,
//! and a cloud home's mark of how far it read the log, on its computer
//! (`mark`).

use std::sync::LazyLock;

use lexe_bot_core::version;

pub mod agent;
mod backend;
pub mod cli;
pub mod connections;
mod cron;
mod files;
mod home;
mod hub;
mod in_use;
mod lanes;
pub mod local;
mod log;
pub mod logging;
pub mod login;
mod mark;
mod memory;
mod pairing;
mod plan;
pub mod proxy;
mod relay;
pub mod run;
pub mod sandbox;
mod schedule;
mod secrets;
pub mod service;
pub mod start;
mod tap;
#[cfg(any(test, feature = "test-utils"))]
pub mod test_utils;
#[cfg(test)]
mod tests;
mod time;
mod timings;
pub mod vault;

/// This build's version, as `--version` and `lexebot status` say it:
/// lexe.bot's, then the first 12 hex digits of the commit that
/// `LEXEBOT_BUILD_COMMIT` named at compile time, if set, as
/// `0.1.0 (0123456789ab)`.
pub static VERSION: LazyLock<String> = LazyLock::new(|| {
    let version = version::VERSION;
    match option_env!("LEXEBOT_BUILD_COMMIT") {
        Some(commit) => {
            let commit = commit.get(..12).unwrap_or(commit);
            format!("{version} ({commit})")
        }
        None => version.to_owned(),
    }
});

/// Installs ring as rustls' crypto provider, for TLS to the backend.
pub fn install_crypto() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}
