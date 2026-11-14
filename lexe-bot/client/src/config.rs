//! What a client is built for: everything that differs by deployment and
//! that no server may choose for it.

use lexe_cloud_core::log::LogPolicy;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// Where a client connects, and what it trusts.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct Config {
    pub environment: Environment,
    /// lexe.bot's backend, e.g. `https://lexe.bot`, without a trailing slash.
    pub backend_url: String,
    /// lexe.cloud's, whose relay reaches the cloud home's host.
    pub cloud_url: String,
    /// The release log whose releases a cloud home's host must prove it
    /// runs. `None` trusts a host whose evidence is fake, as in `dev`, and
    /// is refused elsewhere.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub release_log: Option<LogPolicy>,
    /// Where the cloud home's agent reaches the model provider: the
    /// verifying proxy that its host's image serves. The client writes it
    /// into the home's config.
    pub cloud_provider_url: String,
    /// This device's name, for the user to tell their devices apart, e.g.
    /// "Phone" or "Firefox on Linux".
    pub device_name: String,
    /// The most that this device's copy of the log may take, in bytes,
    /// past which the log is refused: [`Self::MAX_REPLICA_BYTES`] unless a
    /// test sets it.
    pub max_replica_bytes: u64,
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

impl Config {
    /// Natively, twice lexe.bot's quota of 1 GiB for an account's log; on
    /// the web, where a browser may give a page less, half of it.
    pub const MAX_REPLICA_BYTES: u64 = match cfg!(target_arch = "wasm32") {
        true => 512 * 1024 * 1024,
        false => 2 * 1024 * 1024 * 1024,
    };

    /// A dev stack's, at the given URLs.
    pub fn dev(
        backend_url: String,
        cloud_url: String,
        cloud_provider_url: String,
        device_name: String,
    ) -> Self {
        Self {
            environment: Environment::Dev,
            backend_url,
            cloud_url,
            release_log: None,
            cloud_provider_url,
            device_name,
            max_replica_bytes: Self::MAX_REPLICA_BYTES,
        }
    }

    /// Staging's, on staging.lexe.cloud.
    pub fn staging(device_name: String) -> Self {
        let release_log = include_str!("config/staging-release-log.json");
        Self {
            environment: Environment::Staging,
            backend_url: "https://staging.lexe.bot".to_owned(),
            cloud_url: "https://staging.lexe.cloud".to_owned(),
            release_log: Some(
                serde_json::from_str(release_log).expect("A log policy"),
            ),
            cloud_provider_url: "http://127.0.0.1:7445/v1".to_owned(),
            device_name,
            max_replica_bytes: Self::MAX_REPLICA_BYTES,
        }
    }

    /// [`Self::staging`], with lexe.bot's backend at `backend_url`: a web
    /// client's is the origin that served its page, which is all that the
    /// page's CSP lets it reach. A home this client provisions is told the
    /// same URL, so it reaches the backend its user's page came from.
    pub fn staging_at(backend_url: String, device_name: String) -> Self {
        Self {
            backend_url,
            ..Self::staging(device_name)
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn staging_pins_a_release_log() {
        let config = Config::staging("Phone".to_owned());
        let log = config.release_log.clone().unwrap();
        assert_eq!(log.log_name, "staging.lexe.cloud/releases");
        assert!(!log.allow_debug);

        let origin = "https://staging.example".to_owned();
        let at = Config::staging_at(origin.clone(), "Phone".to_owned());
        assert_eq!(at.backend_url, origin);
        assert_eq!(
            Config {
                backend_url: config.backend_url.clone(),
                ..at
            },
            config
        );
    }
}
