//! `lexebot`: everything of lexe.bot's about the agent, in one binary that runs
//! on a lexe.cloud host as a tenant service (the *cloud home*) or on the
//! user's own machine (a *machine home*).
//!
//! A home reads the account's log (`log`) and answers each request that
//! devices write there for it, once and in the log's order (`lanes`,
//! `plan`). It runs the harness's turns, with the files the user attaches
//! put on its computer (`uploads`), writing what they make back into the
//! log, and keeps the routines (`schedule`), the agent's memory of the
//! user (`agent_memory`), and what the user set about themselves
//! (`about`). It gives the agent its skills, the methods it
//! reads before a task they cover (`skills`). It streams the turns to the
//! clients that watch them, through the backend's relay (`relay`) or a
//! machine's local socket (`local`), in agent sessions (`hub`). Every model
//! request passes through its inference tap (`tap`), and a machine home's
//! to Tinfoil through Tinfoil's proxy, which checks the enclave (`proxy`);
//! the home tells its clients what each such check verified (`checker`).
//! It connects the user's mail and calendar, keeping their tokens in a
//! vault at the backend (`connections`).
//!
//! It keeps nothing the log doesn't have, except a machine home's paired
//! devices (`pairing`) and a replica of the log's ciphertext, as a cache,
//! and a cloud home's mark of how far it read the log, on its computer
//! (`mark`).

mod about;
pub mod agent;
mod agent_memory;
mod backend;
mod bots;
mod browser;
mod cards;
mod checker;
pub mod cli;
pub mod connections;
// TODO(ai): Remove once the connector tools call the MCP client.
#[allow(dead_code)]
mod connectors;
mod cron;
mod files;
mod first_chat;
pub mod folders;
mod home;
mod html;
mod hub;
mod in_use;
mod incognito;
mod lanes;
pub mod local;
mod log;
pub mod logging;
pub mod login;
mod mark;
mod memory;
// TODO(ai): Remove once requests take the route.
#[allow(dead_code)]
mod outside;
mod pairing;
mod pictures;
mod plan;
mod privacy;
mod private_session;
pub mod proxy;
mod relay;
pub mod release;
mod relocks;
mod replaced;
pub mod run;
pub mod sandbox;
mod schedule;
mod secrets;
pub mod service;
mod share;
mod skills;
pub mod start;
mod tap;
#[cfg(any(test, feature = "test-utils"))]
pub mod test_utils;
#[cfg(test)]
mod tests;
mod time;
mod timings;
mod title;
mod untrusted;
mod update;
mod uploads;
pub mod user_secrets;
pub mod vault;
mod web;

/// Approved connector and account offers use this note so the model
/// suggests next steps after confirming sign-in. Account mismatches keep
/// their own note. Remeasure the wording on the model before changing it.
const CONNECTED_OFFER_NOTE: &str = "If no task of the user's waits on this, \
    tell them it is connected and offer two or three things you can do with \
    it now.";

/// Installs ring as rustls' crypto provider, for TLS to the backend.
pub fn install_crypto() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}
