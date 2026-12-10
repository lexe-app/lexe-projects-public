//! Publishes lexe.cloud's release log ([`lexe_cloud_core::log`]) as a
//! directory of static files, and gathers witness cosignatures on its
//! checkpoints. The KMS log ([`lexe_cloud_core::kms_log`]) is a directory of
//! the same format, which it audits.
//!
//! - [`audit`]: the KMS log's audit.
//! - [`dir`]: a log directory: entries, tiles and the checkpoint.
//! - [`key`]: secret key files.
//! - [`merkle`]: RFC 6962 roots and proofs.
//! - [`sign`]: signing entries, checkpoints and cosignatures.
//! - [`witness`]: the tlog-witness protocol, and a fake witness for tests.

use std::time::{SystemTime, UNIX_EPOCH};

pub mod audit;
pub mod dir;
pub mod key;
pub mod merkle;
pub mod sign;
pub mod witness;

/// Seconds since the Unix epoch.
pub fn unix_now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| d.as_secs())
}
