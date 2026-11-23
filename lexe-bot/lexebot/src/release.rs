//! Which release of `lexebot` this build is. The build of a release's
//! tarballs sets `LEXEBOT_COMMIT`, the commit's id, and `LEXEBOT_BUILT`, its
//! committer time in unix seconds. Any other build is no release.

use std::sync::LazyLock;

use lexe_bot_core::{
    release::{Commit, Release},
    version,
};
use lexe_byte_array::ByteArray;
use lexe_hex::hex;

/// What `lexebot --version` and `lexebot status` show: this release's name,
/// or lexe.bot's version and that this build is no release.
pub static VERSION: LazyLock<String> = LazyLock::new(|| shown(this()));

/// This build's commit and committer time, if it is a release's. A value
/// that doesn't parse fails the build.
const BUILD: Option<([u8; 20], u64)> =
    build(option_env!("LEXEBOT_COMMIT"), option_env!("LEXEBOT_BUILT"));

/// The release this build is, if it is one.
pub fn this() -> Option<Release> {
    let (commit, built) = BUILD?;
    Some(Release {
        version: version::VERSION.parse().expect("Cargo's version is semver"),
        commit: Commit::from_array(commit),
        built,
    })
}

fn shown(release: Option<Release>) -> String {
    match release {
        Some(release) => release.name(),
        None => format!("{} (not a release)", version::VERSION),
    }
}

const fn build(
    commit: Option<&str>,
    built: Option<&str>,
) -> Option<([u8; 20], u64)> {
    let (commit, built) = match (commit, built) {
        (Some(commit), Some(built)) => (commit, built),
        (None, None) => return None,
        _ => panic!("A release's build sets LEXEBOT_COMMIT and LEXEBOT_BUILT"),
    };
    let built = match u64::from_str_radix(built, 10) {
        Ok(built) => built,
        Err(_) => panic!("LEXEBOT_BUILT is a time in unix seconds"),
    };
    Some((hex::decode_const(commit.as_bytes()), built))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn shown_versions() {
        let commit = "27347bf13d3d547560aa23bf9f4188d4cf9e13f6";
        let (commit, built) = build(Some(commit), Some("1763856060")).unwrap();
        let release = Release {
            version: "0.1.0".parse().unwrap(),
            commit: Commit::from_array(commit),
            built,
        };
        assert_eq!(built, 1763856060);
        assert_eq!(shown(Some(release)), "0.1.0-27347bf13d3d");

        assert_eq!(build(None, None), None);
        let version = version::VERSION;
        assert_eq!(shown(None), format!("{version} (not a release)"));
    }
}
