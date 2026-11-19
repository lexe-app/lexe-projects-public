//! lexe.bot's version, and what each of its programs says it is.
//!
//! The app, the web client and `lexebot` each name themselves as a
//! [`Software`]: to the backend on every request, in the [`HEADER`] header
//! or a socket's first message, and to each other as a session opens. The
//! backend refuses a program older than its floor for that name with
//! [`UpdateRequired`](crate::api::BotErrorKind::UpdateRequired).

use std::{convert::Infallible, fmt, str::FromStr};

use serde_with::{DeserializeFromStr, SerializeDisplay};

/// This build's version: lexe.bot's, which all its programs share.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The HTTP header that names the [`Software`] that sent a request.
pub const HEADER: &str = "lexe-bot-client";

/// A program of lexe.bot's, as it names itself: `<name>/<version>
/// (<platform>)`, as `app/0.1.0 (ios)`. Reading one never fails: a string
/// that doesn't parse is [`Self::Unknown`].
#[derive(Clone, Debug, Eq, PartialEq, SerializeDisplay, DeserializeFromStr)]
pub enum Software {
    Known {
        /// [`Self::APP`], [`Self::WEB`] or [`Self::LEXEBOT`].
        name: String,
        version: semver::Version,
        /// Where it runs: `web`, or the OS as Rust names it, as `ios` or
        /// `linux`.
        platform: String,
    },
    /// At most [`Self::MAX_UNKNOWN`] characters of a string that doesn't
    /// parse, each that isn't printable ASCII as `?`, so that it logs
    /// safely.
    Unknown(String),
}

impl Software {
    pub const APP: &str = "app";
    pub const WEB: &str = "web";
    pub const LEXEBOT: &str = "lexebot";
    pub const MAX_UNKNOWN: usize = 64;
    /// The longest name or platform.
    const MAX_PART: usize = 32;

    /// This build of the program `name`, on `platform`.
    pub fn this_build(name: &str, platform: &str) -> Self {
        Self::Known {
            name: name.to_owned(),
            version: VERSION.parse().expect("Cargo's versions are semver"),
            platform: platform.to_owned(),
        }
    }

    /// Its name and version, unless it is [`Self::Unknown`].
    pub fn named(&self) -> Option<(&str, &semver::Version)> {
        match self {
            Self::Known { name, version, .. } => Some((name, version)),
            Self::Unknown(_) => None,
        }
    }

    fn parse(s: &str) -> Option<Self> {
        let (name, rest) = s.split_once('/')?;
        let (version, rest) = rest.split_once(" (")?;
        let platform = rest.strip_suffix(')')?;
        let is_part = |part: &str| {
            (1..=Self::MAX_PART).contains(&part.len())
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        };
        if !is_part(name) || !is_part(platform) {
            return None;
        }
        Some(Self::Known {
            name: name.to_owned(),
            version: version.parse().ok()?,
            platform: platform.to_owned(),
        })
    }
}

impl FromStr for Software {
    type Err = Infallible;

    fn from_str(s: &str) -> Result<Self, Infallible> {
        let unknown = || {
            let printable = s.chars().take(Self::MAX_UNKNOWN).map(|c| {
                match c.is_ascii_graphic() || c == ' ' {
                    true => c,
                    false => '?',
                }
            });
            Self::Unknown(printable.collect())
        };
        Ok(Self::parse(s).unwrap_or_else(unknown))
    }
}

impl fmt::Display for Software {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Known {
                name,
                version,
                platform,
            } => write!(f, "{name}/{version} ({platform})"),
            Self::Unknown(s) => f.write_str(s),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn software_parses_and_prints_the_same() {
        for s in [
            "app/0.1.0 (ios)",
            "web/0.1.0 (web)",
            "lexebot/0.1.0 (linux)",
            "app/2.10.3-rc.1+build.7 (android)",
        ] {
            let software = s.parse::<Software>().unwrap();
            assert!(software.named().is_some(), "{s}");
            assert_eq!(software.to_string(), s);
            let json = serde_json::to_string(&software).unwrap();
            assert_eq!(json, format!("\"{s}\""));
            assert_eq!(
                serde_json::from_str::<Software>(&json).unwrap(),
                software
            );
        }

        let this = Software::this_build(Software::LEXEBOT, "linux");
        assert_eq!(this.to_string(), format!("lexebot/{VERSION} (linux)"));
    }

    #[test]
    fn a_version_with_a_pre_release_or_build_parses() {
        let software = "app/2.10.3-rc.1+build.7 (android)"
            .parse::<Software>()
            .unwrap();
        let (name, version) = software.named().unwrap();
        assert_eq!(name, "app");
        assert_eq!(version.pre.as_str(), "rc.1");
        assert_eq!(version.build.as_str(), "build.7");
        // A pre-release comes before its release, as a floor compares them.
        assert!(*version < semver::Version::new(2, 10, 3));
    }

    /// What doesn't parse, as from a later format or another program, is
    /// kept as unknown rather than failing what carries it.
    #[test]
    fn garbage_is_unknown() {
        for s in [
            "",
            "app",
            "app/0.1.0",
            "app/0.1 (ios)",
            "app/0.1.0 (ios",
            "/0.1.0 (ios)",
            "app/0.1.0 ()",
            "app 0.1.0 (ios)",
            "app/0.1.0 (ios) extra",
            "Mozilla/5.0 (X11; Linux x86_64)",
        ] {
            assert_eq!(s.parse(), Ok(Software::Unknown(s.to_owned())), "{s}");
        }

        let unsafe_text = "app/0.1.0 (i\nos)\u{1b}[31m";
        assert_eq!(
            unsafe_text.parse::<Software>().unwrap(),
            Software::Unknown("app/0.1.0 (i?os)?[31m".to_owned()),
        );
        let long = "x".repeat(1000).parse::<Software>().unwrap();
        assert_eq!(long, Software::Unknown("x".repeat(64)));
        let json = serde_json::from_str::<Software>("\"nonsense\"").unwrap();
        assert_eq!(json, Software::Unknown("nonsense".to_owned()));
    }
}
