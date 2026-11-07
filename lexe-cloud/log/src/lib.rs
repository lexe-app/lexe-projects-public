//! Publishes lexe.cloud's release log ([`lexe_cloud_core::log`]) as a
//! directory of static files, and gathers witness cosignatures on its
//! checkpoints.
//!
//! - [`dir`]: the log directory: entries, tiles and the checkpoint.
//! - [`merkle`]: RFC 6962 roots and proofs.
//! - [`sign`]: signing entries, checkpoints and cosignatures.
//! - [`witness`]: the tlog-witness protocol, and a fake witness for tests.

use std::time::{SystemTime, UNIX_EPOCH};

pub mod dir;
pub mod merkle;
pub mod sign;
pub mod witness;

/// Seconds since the Unix epoch.
pub fn unix_now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| d.as_secs())
}
