//! Types shared by every part of lexe.bot: `botd`, the clients and the
//! backend. No I/O and no async runtime, so that it builds for wasm32.
//!
//! - [`ids`]: identifiers for accounts, homes, chats, nodes, writers, routines
//!   and blobs.

pub mod ids;
