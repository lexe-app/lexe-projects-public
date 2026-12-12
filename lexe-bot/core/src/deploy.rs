//! lexe.bot's deployments: the origins of each and of the lexe.cloud it uses,
//! and the keys that sign its `lexebot` releases.
//!
//! Installed software pins the origins: an app connects to the origins it was
//! built with, and writes its backend's into each cloud home's config. So once
//! an app ships with prod's, changing one would break every copy installed.

use std::fmt;

use lexe_crypto::ed25519;
use lexe_hex::hex;
use serde::{Deserialize, Serialize};

/// One of lexe.bot's deployments, as a release's manifest names it.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Deployment {
    Staging,
    Prod,
}

/// A deployment's origins, without a trailing slash.
#[derive(Copy, Clone, Debug)]
pub struct Origins {
    /// lexe.bot's backend, which serves the web client too.
    pub backend: &'static str,
    /// lexe.cloud's, which hosts the deployment's cloud homes.
    pub cloud: &'static str,
}

impl Deployment {
    pub const ALL: [Self; 2] = [Self::Staging, Self::Prod];
    const STAGING_RELEASE_KEYS: [ed25519::PublicKey; 1] =
        [ed25519::PublicKey::new(hex::decode_const(
            b"ebcf01a0bb8b093487c5008c4dad844084579d397f2be3017725b9c144393a36",
        ))];
    const PROD_RELEASE_KEYS: [ed25519::PublicKey; 1] =
        [ed25519::PublicKey::new(hex::decode_const(
            b"67050994bad67125af98d4f7435a4f7e74b2e8373798e9ebb51b335eae92157b",
        ))];

    pub const fn origins(self) -> Origins {
        match self {
            Self::Staging => Origins::STAGING,
            Self::Prod => Origins::PROD,
        }
    }

    /// The keys that sign its `lexebot` releases, any one of which a release
    /// needs. So a key is replaced by publishing with both, shipping the new
    /// one, then dropping the old. With none, it publishes no releases.
    pub const fn release_keys(self) -> &'static [ed25519::PublicKey] {
        match self {
            Self::Staging => &Self::STAGING_RELEASE_KEYS,
            Self::Prod => &Self::PROD_RELEASE_KEYS,
        }
    }
}

impl fmt::Display for Deployment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Staging => "staging",
            Self::Prod => "prod",
        })
    }
}

impl Origins {
    pub const STAGING: Self = Self {
        backend: "https://staging.lexe.bot",
        cloud: "https://staging.lexe.cloud",
    };
    /// `lexe.bot` and `lexe.cloud` themselves serve landing pages, so each
    /// backend has a name of its own.
    pub const PROD: Self = Self {
        backend: "https://app.lexe.bot",
        cloud: "https://app.lexe.cloud",
    };
}
