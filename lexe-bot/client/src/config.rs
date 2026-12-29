//! What a client is built for: everything that differs by deployment and
//! that no server may choose for it.

use lexe_bot_core::{
    api::Offer, deploy::Deployment, feedback, version::Software,
};
use lexe_byte_array::ByteArray;
use lexe_cloud_core::log::LogPolicy;
use lexe_crypto::hpke;
use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// Where a client connects, and what it trusts.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(TS))]
pub struct Config {
    pub environment: Environment,
    /// lexe.bot's backend, e.g. `https://app.lexe.bot`, without a trailing
    /// slash. A deployment has one, which its web and app clients both take
    /// from here, so that the cloud home's config they write is the same.
    pub backend_url: String,
    /// lexe.cloud's, whose relay reaches the cloud home's host.
    pub cloud_url: String,
    /// The release log whose releases a cloud home's host must prove it
    /// runs. `None` trusts a host whose evidence is fake, as in `dev`, and
    /// is refused elsewhere.
    #[cfg_attr(feature = "ts", ts(type = "unknown"))]
    pub release_log: Option<LogPolicy>,
    /// This device's name, for the user to tell their devices apart, e.g.
    /// "Phone" or "Firefox on Linux".
    pub device_name: String,
    /// What this client says it is to lexe.bot's backend and to homes: this
    /// build's version, with the name and platform its frontend gives, as
    /// `app/0.1.0 (ios)`.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub software: Software,
    /// Where this client's user pays for the plan and extra credits. A
    /// refusal for want of credit asks for a payment only where the client
    /// takes one.
    pub pays: Pays,
    /// The most that this device's copy of the log may take, in bytes,
    /// past which the log is refused: [`Self::MAX_REPLICA_BYTES`] unless a
    /// test sets it.
    pub max_replica_bytes: u64,
    /// Whether this client may start a cloud home without its computer, as
    /// lexe.bot picks at each wake, and so tells each cloud home how far it
    /// read the log, which a home started so waits for before it writes.
    /// On in staging, where such starts are tried; off in prod until they
    /// are tried end to end.
    pub without_computer: bool,
    /// Whether this client shows bots: above the chats, on a bot's page and
    /// on the Bots page, which takes the Routines page's place. Off until
    /// homes move routines into bots (`LEXE_BOT_BOTS`).
    pub bots: bool,
    /// Whether this client's screens show connectors, which it tells each
    /// home, whose agent offers one only where a device shows it. Its
    /// embedder says so.
    pub shows_connectors: bool,
    /// Whether this client's composer shows a new chat's reasoning effort,
    /// and sends the one it shows. Then a new chat names its effort
    /// outright once this device has read the account's settings, and none
    /// is its model's own default. Elsewhere, and until then, a new chat
    /// that names none gets the settings'. Its embedder says so.
    pub shows_effort: bool,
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

/// Where a client's user pays for the plan and extra credits.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
#[cfg_attr(feature = "ts", derive(TS))]
#[serde(rename_all = "snake_case")]
pub enum Pays {
    /// Here, by card and by wallet: on the web, and in the apps outside the
    /// stores.
    Here,
    /// Through Apple's In-App Purchase, where the server's offer sells
    /// through Apple: the iOS app.
    ThroughApple,
    /// Elsewhere, on the web: the stores' builds that sell nothing.
    Elsewhere,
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
        device_name: String,
        software: Software,
    ) -> Self {
        Self {
            environment: Environment::Dev,
            backend_url,
            cloud_url,
            release_log: None,
            device_name,
            software,
            pays: Pays::Here,
            max_replica_bytes: Self::MAX_REPLICA_BYTES,
            without_computer: false,
            bots: false,
            shows_connectors: false,
            shows_effort: false,
        }
    }

    /// `deployment`'s, at its origins, pinning the release log of its
    /// lexe.cloud: the file that lexe.cloud's images for that deployment
    /// build into their key service.
    pub fn deployed(
        deployment: Deployment,
        device_name: String,
        software: Software,
    ) -> Self {
        let (environment, release_log) = match deployment {
            Deployment::Staging => (
                Environment::Staging,
                include_str!(
                    "../../../lexe-cloud/nix/hosts/staging-log-policy.json"
                ),
            ),
            Deployment::Prod => (
                Environment::Prod,
                include_str!(
                    "../../../lexe-cloud/nix/hosts/prod-log-policy.json"
                ),
            ),
        };
        let origins = deployment.origins();
        Self {
            environment,
            backend_url: origins.backend.to_owned(),
            cloud_url: origins.cloud.to_owned(),
            release_log: Some(
                serde_json::from_str(release_log).expect("A log policy"),
            ),
            device_name,
            software,
            pays: Pays::Here,
            max_replica_bytes: Self::MAX_REPLICA_BYTES,
            without_computer: deployment == Deployment::Staging,
            bots: false,
            shows_connectors: false,
            shows_effort: false,
        }
    }
}

impl Environment {
    /// The key its feedback is sealed to, if it has one.
    pub(crate) fn feedback_key(self) -> Option<hpke::PublicKey> {
        let key = match self {
            Self::Dev => Some(feedback::DEV_KEY),
            Self::Staging => Some(feedback::STAGING_KEY),
            Self::Prod => feedback::PROD_KEY,
        };
        key.map(hpke::PublicKey::from_array)
    }
}

impl Pays {
    /// Where the user pays, given the server's `offer`: through Apple only
    /// while the offer sells through Apple, and otherwise elsewhere.
    pub(crate) fn given(self, offer: &Offer) -> Self {
        match self {
            Self::ThroughApple if offer.apple.is_none() => Self::Elsewhere,
            pays => pays,
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// Each deployment's config is of that deployment, at its origins, and
    /// pins the release log its lexe.cloud names, which takes no debug
    /// release.
    #[test]
    fn each_deployment_pins_its_release_log() {
        for deployment in Deployment::ALL {
            let app = Software::this_build(Software::APP, "ios");
            let config = Config::deployed(deployment, "Phone".to_owned(), app);
            assert_eq!(
                serde_json::to_value(config.environment).unwrap(),
                serde_json::to_value(deployment).unwrap(),
            );
            let origins = deployment.origins();
            assert_eq!(config.backend_url, origins.backend);
            assert_eq!(config.cloud_url, origins.cloud);

            let log = config.release_log.unwrap();
            let cloud = origins.cloud.strip_prefix("https://").unwrap();
            assert_eq!(log.log_name, format!("{cloud}/releases"));
            assert!(!log.allow_debug);
        }
    }

    /// Prod's clients start no cloud home without its computer until such
    /// starts are tried end to end there; staging's do.
    #[test]
    fn prod_starts_no_home_without_its_computer_yet() {
        let deployed = |deployment| {
            let app = Software::this_build(Software::APP, "ios");
            Config::deployed(deployment, "Phone".to_owned(), app)
        };
        assert!(deployed(Deployment::Staging).without_computer);
        assert!(!deployed(Deployment::Prod).without_computer);
    }

    /// Each environment seals its feedback to a key of its own.
    #[test]
    fn each_environment_has_its_feedback_key() {
        let dev = Environment::Dev.feedback_key().unwrap();
        let staging = Environment::Staging.feedback_key().unwrap();
        let prod = Environment::Prod.feedback_key().unwrap();
        assert_ne!(dev, staging);
        assert_ne!(staging, prod);
        assert_ne!(dev, prod);
    }
}
