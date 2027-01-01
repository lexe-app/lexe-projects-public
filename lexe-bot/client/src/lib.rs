//! The clients' core: everything the web client and the app know, under UIs
//! that render what it hands them. Compiled natively for the app, behind
//! UniFFI, and to wasm32 for the browser, behind lexe-bot-wasm.
//!
//! A UI makes a [`Client`](client::Client), sends it the user's
//! [`Intent`](intent::Intent)s, and renders the view models of the
//! [`Update`](update::Update)s it subscribes to. What a client runs on is a
//! [`Platform`](platform::Platform).
//!
//! - [`client`]: the client.
//! - [`config`]: what a client is built for.
//! - [`intent`]: what a user can do.
//! - [`update`]: what changed.
//! - [`view`]: the view models.
//! - [`verification`]: what this device checked of the hosts.
//! - [`copies`]: what this device keeps of them, to open while a home sleeps.
//! - [`files`]: the files on the homes' computers, and their view models.
//! - [`markdown`]: messages parsed into blocks, as they stream.
//! - [`password`]: a new password's check, as the user types it.
//! - [`qr`]: QR codes, which the UIs draw.
//! - [`platform`]: tasks, time, network and storage, natively or in a browser.
//! - `fake`, with the `fake` feature: a client with an in-memory account and a
//!   scripted agent, so that a UI can be built and shown with no server.
//! - `tape`, with the `fake` or `tape` feature: the demo's recorded chats,
//!   which the fake plays and the demo's recorder writes.

// TODO(ai): Remove once the real backend makes clients.
#![cfg_attr(not(feature = "fake"), allow(dead_code))]
// On wasm32 nothing is shared between threads, and the same `Arc`s serve
// both targets.
#![cfg_attr(target_arch = "wasm32", allow(clippy::arc_with_non_send_sync))]

// `Client::tap` streams a signed-in account's chats to the demo's recorder,
// a native tool, so a browser's build must never have it.
#[cfg(all(feature = "tape", target_arch = "wasm32"))]
compile_error!("The `tape` feature is the demo's recorder's alone");

#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!("lexe_bot_client");

pub mod client;
pub mod config;
pub mod copies;
pub mod credit;
pub mod desktop_screen;
pub mod desktop_view;
pub mod files;
pub mod intent;
pub mod live_view;
pub mod markdown;
pub mod password;
pub mod picture;
pub mod platform;
pub mod qr;
pub mod secrets;
pub mod update;
pub mod verification;
pub mod view;
pub mod zones;

mod account;
mod blocks;
mod connections;
mod connectors;
mod cost;
mod email;
mod export;
#[cfg(feature = "fake")]
pub mod fake;
mod feedback;
mod folders;
mod keys;
mod live_output;
mod new_chat;
mod preview;
mod remote;
// The demo's recorder answers a desktop's stream with the decoder.
#[cfg(feature = "tape")]
pub mod rfb;
#[cfg(not(feature = "tape"))]
mod rfb;
mod search;
// TODO(ai): Remove the allowance when a client exposes the preview.
#[allow(dead_code)]
mod snapshot;
#[cfg(any(feature = "fake", feature = "tape"))]
pub mod tape;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod test_utils;
mod tool_title;
