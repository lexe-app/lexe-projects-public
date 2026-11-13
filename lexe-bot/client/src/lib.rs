//! The clients' core: everything the web client and the app know, under UIs
//! that render what it hands them. Compiled natively for the app, behind
//! flutter_rust_bridge, and to wasm32 for the browser, behind lexe-bot-wasm.
//!
//! - [`markdown`]: messages parsed into blocks, as they stream.

pub mod markdown;
