//! What a client is built for.

use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// Where a client connects, and as what.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct Config {
    /// Which deployment: it decides the lexe.cloud release policy that the
    /// cloud home's host must pass, which the client's build pins.
    pub environment: Environment,
    /// lexe.bot's backend, e.g. `https://lexe.bot`, without a trailing slash.
    pub backend_url: String,
    /// lexe.cloud's backend, whose relay reaches the cloud home's host.
    pub cloud_url: String,
    /// This device's name, for the user to tell their devices apart, e.g.
    /// "Phone" or "Firefox on Linux".
    pub device_name: String,
}

/// A deployment of lexe.bot and the lexe.cloud it uses.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum Environment {
    /// Every part on one machine, with a lexe.cloud host whose attestation is
    /// fake.
    Dev,
    Staging,
    Prod,
}
