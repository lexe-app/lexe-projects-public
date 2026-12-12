//! The app's Rust side: the clients' core, `lexe-bot-client`, behind UniFFI.
//! [`ffi`] is what Dart calls.

pub mod ffi;

mod logger;
mod secret_store;

uniffi::setup_scaffolding!("app_rs");
