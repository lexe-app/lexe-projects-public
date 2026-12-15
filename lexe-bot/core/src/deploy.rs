//! lexe.bot's deployments: the origins of each and of the lexe.cloud it uses,
//! the keys that sign its `lexebot` releases, and the name of the site at an
//! origin, which a request signed for lexe.cloud there names.
//!
//! Installed software pins the origins: an app connects to the origins it was
//! built with, and writes its backend's into each cloud home's config. So once
//! an app ships with prod's, changing one would break every copy installed.

use std::{fmt, str::FromStr};

use lexe_cloud_core::api::SiteName;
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

/// The [`SiteName`] of the site at `url`, an `http` or `https` URL: its host,
/// and `:port` when the URL has one other than its scheme's.
pub fn site_name(url: &str) -> Result<SiteName, NoSiteName> {
    let (scheme, rest) = url.split_once("://").ok_or(NoSiteName)?;
    let default_port = match scheme.to_ascii_lowercase().as_str() {
        "http" => 80,
        "https" => 443,
        _ => return Err(NoSiteName),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.to_ascii_lowercase();
    // The port follows the last `:`, unless that is in an IPv6 address.
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => {
            let port = port.parse::<u16>().map_err(|_| NoSiteName)?;
            (host, (port != default_port).then_some(port))
        }
        _ => (authority.as_str(), None),
    };
    // The host is an IPv6 address in brackets, or a name.
    let ipv6 = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'));
    let valid_host = match ipv6 {
        Some(ipv6) => !ipv6.contains(['[', ']']),
        None => !host.is_empty() && !host.contains([':', '[', ']']),
    };
    if !valid_host {
        return Err(NoSiteName);
    }
    let name = match port {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    SiteName::from_str(&name).map_err(|_| NoSiteName)
}

/// Why [`site_name`] fails: the URL isn't an `http` or `https` URL whose
/// host a site's name may be.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("Not the http or https URL of a site")]
pub struct NoSiteName;

#[cfg(test)]
mod test {
    use super::*;

    /// As lexe.cloud's own client names them; and each deployment's
    /// lexe.cloud, as it answers to.
    #[test]
    fn a_urls_site_is_its_host_and_any_port_but_its_schemes() {
        for (url, site) in [
            ("https://app.lexe.cloud", "app.lexe.cloud"),
            ("https://app.lexe.cloud:443/", "app.lexe.cloud"),
            ("HTTPS://Staging.Lexe.Cloud/", "staging.lexe.cloud"),
            ("https://lexe.cloud:8443/path", "lexe.cloud:8443"),
            ("http://127.0.0.1:3100", "127.0.0.1:3100"),
            ("http://localhost:5173/", "localhost:5173"),
            ("http://[::1]:8080/", "[::1]:8080"),
            ("http://[::1]", "[::1]"),
            ("http://localhost", "localhost"),
            ("http://localhost:80?a#b", "localhost"),
        ] {
            assert_eq!(site_name(url).unwrap().as_str(), site, "{url}");
        }

        let staging = site_name(Origins::STAGING.cloud).unwrap();
        assert_eq!(staging.as_str(), "staging.lexe.cloud");
        let prod = site_name(Origins::PROD.cloud).unwrap();
        assert_eq!(prod.as_str(), "app.lexe.cloud");
    }

    #[test]
    fn a_url_without_a_host_names_no_site() {
        for url in [
            "app.lexe.cloud",
            "ftp://app.lexe.cloud",
            "https://",
            "https:///path",
            "https://:3100",
            "https://app.lexe.cloud:",
            "https://app.lexe.cloud:65536",
            "https://app.lexe.cloud:443:8443",
            "https://a:b:443",
            "http://[::1",
            "http://::1]:80",
            "http://a]b",
            "http://[::1]x:80",
            "http://[::1]]",
            "http://[[::1]",
            "https://user@app.lexe.cloud",
            "https://app_lexe.cloud",
            "https://\u{e4}pp.lexe.cloud",
        ] {
            assert_eq!(site_name(url), Err(NoSiteName), "{url}");
        }
    }
}
