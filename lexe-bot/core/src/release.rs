//! `lexebot`'s releases, which `lexebot update` installs on a user's machine:
//! which release a build is ([`Release`]), and the signed manifest that each
//! deployment serves at [`LATEST_PATH`] ([`SignedManifest`]).
//!
//! A release is a tarball for each [`System`], and a [`Manifest`] that names
//! each tarball's SHA-256, signed with the deployment's
//! [release keys](Deployment::release_keys).

use std::{cmp::Ordering, fmt};

use lexe_byte_array::ByteArray;
use lexe_crypto::ed25519;
use lexe_serde::hexstr_or_bytes;
use lexe_sha256::sha256;
use serde::{Deserialize, Serialize};
use serde_with::{DisplayFromStr, serde_as};

use crate::deploy::Deployment;

/// Where a deployment serves its releases, at its backend's origin. A file's
/// relative `url` is relative to this.
pub const RELEASES_PATH: &str = "/releases/";
/// Where a deployment serves its latest release's [`SignedManifest`], at its
/// backend's origin.
pub const LATEST_PATH: &str = "/releases/latest.json";

/// A release of `lexebot`, as its build names it.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Release {
    /// lexe.bot's version, which many releases share.
    #[serde_as(as = "DisplayFromStr")]
    pub version: semver::Version,
    /// The commit it was built from.
    pub commit: Commit,
    /// The commit's committer time, in unix seconds, which orders the
    /// releases of one version.
    pub built: u64,
}

/// A git commit's id.
#[derive(Copy, Clone, Eq, PartialEq, Hash)]
#[derive(Serialize, Deserialize)]
pub struct Commit(#[serde(with = "hexstr_or_bytes")] [u8; 20]);

/// A system that releases are built for.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum System {
    MacosAarch64,
    LinuxX86_64,
    LinuxAarch64,
}

/// `latest.json`: a [`Manifest`] and its signatures, in one file, so that
/// the two can't come from different publishes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SignedManifest {
    /// The manifest's JSON. Each signature signs these bytes, so they are
    /// checked as they came, and parsed only then.
    pub manifest: String,
    pub signatures: Vec<ManifestSignature>,
}

/// A signature of a [`SignedManifest`]'s manifest, kept as text, so that one
/// the verifier can't read is ignored, as one by a key it doesn't hold is.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ManifestSignature {
    /// An Ed25519 public key, hex.
    pub key: String,
    /// An Ed25519 signature of [`SignedManifest::SIGNED_PREFIX`], then the
    /// manifest, hex.
    pub signature: String,
}

/// A release, as its deployment publishes it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    /// [`Manifest::PRODUCT`].
    pub product: String,
    pub deployment: Deployment,
    #[serde(flatten)]
    pub release: Release,
    pub files: Vec<ReleaseFile>,
}

/// A release's tarball for one system.
#[serde_as]
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReleaseFile {
    /// A [`System`]'s name. A reader skips a file of a system it doesn't
    /// know.
    pub system: String,
    /// Relative to the deployment's [`RELEASES_PATH`], or an absolute
    /// `https:` URL.
    pub url: String,
    #[serde_as(as = "DisplayFromStr")]
    pub sha256: sha256::Hash,
    /// In bytes.
    pub size: u64,
}

/// Why a `latest.json` was refused.
#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("It isn't a signed manifest: {0}")]
    Malformed(serde_json::Error),
    #[error("No signature on it verifies under a release key of {0}'s")]
    Unsigned(Deployment),
    #[error("Its manifest is signed but doesn't parse: {0}")]
    Manifest(serde_json::Error),
    #[error("Its manifest is of {0:?}, not of lexebot")]
    Product(String),
    #[error("Its manifest is {theirs}'s, not {ours}'s")]
    Deployment {
        theirs: Deployment,
        ours: Deployment,
    },
}

impl Release {
    /// Its name, for its directory and in messages:
    /// `<version>-<its commit's first 12 hex digits>`.
    pub fn name(&self) -> String {
        let commit = self.commit.to_string();
        format!("{}-{}", self.version, &commit[..12])
    }

    /// Whether it is newer than `other`: of a greater version by semver, or
    /// of the same one and built later.
    pub fn is_newer_than(&self, other: &Self) -> bool {
        let order = self.version.cmp_precedence(&other.version);
        order.then(self.built.cmp(&other.built)) == Ordering::Greater
    }
}

impl System {
    /// The system this build runs on, if releases are built for it.
    pub fn this() -> Option<Self> {
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", "aarch64") => Some(Self::MacosAarch64),
            ("linux", "x86_64") => Some(Self::LinuxX86_64),
            ("linux", "aarch64") => Some(Self::LinuxAarch64),
            _ => None,
        }
    }

    /// Its name in a [`ReleaseFile`].
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MacosAarch64 => "macos-aarch64",
            Self::LinuxX86_64 => "linux-x86_64",
            Self::LinuxAarch64 => "linux-aarch64",
        }
    }
}

impl SignedManifest {
    /// What each signature signs, before the manifest's bytes.
    pub const SIGNED_PREFIX: &[u8] = b"lexebot release manifest v1\n";

    /// `manifest`, signed with each of `keys`.
    pub fn sign(manifest: &Manifest, keys: &[&ed25519::KeyPair]) -> Self {
        let manifest =
            serde_json::to_string(manifest).expect("A manifest serializes");
        let message = Self::message(&manifest);
        let signatures = keys
            .iter()
            .map(|key| ManifestSignature {
                key: key.public_key().to_string(),
                signature: key.sign_raw(&message).to_string(),
            })
            .collect();
        Self {
            manifest,
            signatures,
        }
    }

    /// The manifest in `json`, a `latest.json`, once a signature on it
    /// verifies under one of `keys`, and it is `deployment`'s, of `lexebot`.
    pub fn verify(
        json: &[u8],
        deployment: Deployment,
        keys: &[ed25519::PublicKey],
    ) -> Result<Manifest, ManifestError> {
        let signed = serde_json::from_slice::<Self>(json)
            .map_err(ManifestError::Malformed)?;
        let message = Self::message(&signed.manifest);
        let verifies = |sig: &ManifestSignature| {
            let Ok(key) = sig.key.parse::<ed25519::PublicKey>() else {
                return false;
            };
            let Ok(signature) = sig.signature.parse() else {
                return false;
            };
            keys.contains(&key)
                && ed25519::verify::signed_bytes_by_signer(
                    &key, &message, &signature,
                )
                .is_ok()
        };
        if !signed.signatures.iter().any(verifies) {
            return Err(ManifestError::Unsigned(deployment));
        }

        let manifest = serde_json::from_str::<Manifest>(&signed.manifest)
            .map_err(ManifestError::Manifest)?;
        if manifest.product != Manifest::PRODUCT {
            return Err(ManifestError::Product(manifest.product));
        }
        if manifest.deployment != deployment {
            return Err(ManifestError::Deployment {
                theirs: manifest.deployment,
                ours: deployment,
            });
        }
        Ok(manifest)
    }

    fn message(manifest: &str) -> Vec<u8> {
        [Self::SIGNED_PREFIX, manifest.as_bytes()].concat()
    }
}

impl Manifest {
    pub const PRODUCT: &str = "lexebot";

    /// Its file for `system`, if it has one.
    pub fn file(&self, system: System) -> Option<&ReleaseFile> {
        self.files
            .iter()
            .find(|file| file.system == system.as_str())
    }
}

impl fmt::Display for System {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

lexe_byte_array::impl_byte_array!(Commit, 20);
lexe_byte_array::impl_fromstr_fromhex!(Commit, 20);
lexe_byte_array::impl_debug_display_as_hex!(Commit);

#[cfg(test)]
mod test {
    use serde_json::{Value, json};

    use super::*;

    /// A manifest, and what OpenSSL signs it with: the key from the seed of
    /// 32 7s, over [`SignedManifest::SIGNED_PREFIX`] then these bytes.
    const MANIFEST: &str = r#"{"product":"lexebot","deployment":"staging","version":"0.1.0","commit":"27347bf13d3d547560aa23bf9f4188d4cf9e13f6","built":1763856060,"files":[{"system":"macos-aarch64","url":"0.1.0-27347bf13d3d/lexebot-macos-aarch64.tar.gz","sha256":"abababababababababababababababababababababababababababababababab","size":12345678}]}"#;
    const OPENSSL_KEY: &str =
        "ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c";
    const OPENSSL_SIGNATURE: &str = "697cb7221fcaca5d0cc2f48e847fa7e61573bf5fcd5d5ce0c6e161403e1f696171cdb88c8abd213092e55c6ba29ee10b6f6f066ad8cf11c07d07198ba070ef05";

    fn key() -> ed25519::KeyPair {
        ed25519::KeyPair::from_seed(&[7; 32])
    }

    fn other_key() -> ed25519::KeyPair {
        ed25519::KeyPair::from_seed(&[8; 32])
    }

    /// `manifest`'s JSON, as given, signed with each of `keys`.
    fn signed(manifest: &str, keys: &[&ed25519::KeyPair]) -> Vec<u8> {
        let message = SignedManifest::message(manifest);
        let signatures = keys
            .iter()
            .map(|key| ManifestSignature {
                key: key.public_key().to_string(),
                signature: key.sign_raw(&message).to_string(),
            })
            .collect();
        let signed = SignedManifest {
            manifest: manifest.to_owned(),
            signatures,
        };
        serde_json::to_vec(&signed).unwrap()
    }

    /// [`MANIFEST`] with `edit` applied.
    fn edited(edit: impl FnOnce(&mut Value)) -> String {
        let mut json = serde_json::from_str::<Value>(MANIFEST).unwrap();
        edit(&mut json);
        json.to_string()
    }

    fn verify(json: &[u8]) -> Result<Manifest, ManifestError> {
        let keys = [*key().public_key()];
        SignedManifest::verify(json, Deployment::Staging, &keys)
    }

    /// The file OpenSSL signed verifies, and reads as written.
    #[test]
    fn a_good_file() {
        let json = json!({
            "manifest": MANIFEST,
            "signatures": [{
                "key": OPENSSL_KEY,
                "signature": OPENSSL_SIGNATURE,
            }],
        });
        assert_eq!(key().public_key().to_string(), OPENSSL_KEY);
        let manifest = verify(json.to_string().as_bytes()).unwrap();

        let commit = "27347bf13d3d547560aa23bf9f4188d4cf9e13f6";
        let release = Release {
            version: semver::Version::new(0, 1, 0),
            commit: commit.parse().unwrap(),
            built: 1763856060,
        };
        let file = ReleaseFile {
            system: "macos-aarch64".to_owned(),
            url: "0.1.0-27347bf13d3d/lexebot-macos-aarch64.tar.gz".to_owned(),
            sha256: sha256::Hash::new([0xab; 32]),
            size: 12345678,
        };
        let expected = Manifest {
            product: "lexebot".to_owned(),
            deployment: Deployment::Staging,
            release,
            files: vec![file],
        };
        assert_eq!(manifest, expected);
        assert_eq!(manifest.release.name(), "0.1.0-27347bf13d3d");
        assert_eq!(
            manifest.file(System::MacosAarch64),
            Some(&expected.files[0])
        );
        assert_eq!(manifest.file(System::LinuxX86_64), None);

        // As `sign` writes it, too.
        let signed = SignedManifest::sign(&expected, &[&key()]);
        assert_eq!(signed.manifest, MANIFEST);
        assert_eq!(signed.signatures[0].signature, OPENSSL_SIGNATURE);
    }

    /// A signature covers every byte of the manifest.
    #[test]
    fn a_changed_byte() {
        let json = signed(MANIFEST, &[&key()]);
        let mut signed =
            serde_json::from_slice::<SignedManifest>(&json).unwrap();
        signed.manifest = signed.manifest.replace("1763856060", "1763856061");
        let json = serde_json::to_vec(&signed).unwrap();
        let error = verify(&json).unwrap_err();
        assert!(matches!(error, ManifestError::Unsigned(_)), "{error}");
    }

    /// A signature by a key the verifier doesn't hold is ignored, beside a
    /// good one or alone, as is one that isn't hex.
    #[test]
    fn unknown_keys() {
        let beside = signed(MANIFEST, &[&other_key(), &key()]);
        verify(&beside).unwrap();

        let alone = signed(MANIFEST, &[&other_key()]);
        let error = verify(&alone).unwrap_err();
        assert!(matches!(error, ManifestError::Unsigned(_)), "{error}");

        let mut odd = serde_json::from_slice::<Value>(&beside).unwrap();
        odd["signatures"][0] = json!({ "key": "ml-dsa:00", "signature": "" });
        verify(odd.to_string().as_bytes()).unwrap();
    }

    /// A good signature on another deployment's manifest, of another
    /// product's, or of one that doesn't parse, is refused.
    #[test]
    fn signed_but_refused() {
        let prod = edited(|json| json["deployment"] = json!("prod"));
        let error = verify(&signed(&prod, &[&key()])).unwrap_err();
        assert!(
            matches!(
                error,
                ManifestError::Deployment {
                    theirs: Deployment::Prod,
                    ours: Deployment::Staging,
                },
            ),
            "{error}"
        );

        let other = edited(|json| json["product"] = json!("botd"));
        let error = verify(&signed(&other, &[&key()])).unwrap_err();
        assert!(matches!(error, ManifestError::Product(_)), "{error}");

        let unparsed = edited(|json| json["built"] = json!("yesterday"));
        let error = verify(&signed(&unparsed, &[&key()])).unwrap_err();
        assert!(matches!(error, ManifestError::Manifest(_)), "{error}");

        let error = verify(b"{\"manifest\": 1}").unwrap_err();
        assert!(matches!(error, ManifestError::Malformed(_)), "{error}");
    }

    /// Fields this version doesn't know are ignored, at every level, and so
    /// is a file of a system it doesn't know.
    #[test]
    fn unknown_fields_and_systems() {
        let manifest = edited(|json| {
            json["notes"] = json!("New");
            json["files"][0]["signed_by"] = json!("Apple");
            let windows = json!({
                "system": "windows-x86_64",
                "url": "0.1.0-27347bf13d3d/lexebot-windows-x86_64.zip",
                "sha256": "cd".repeat(32),
                "size": 1,
            });
            json["files"].as_array_mut().unwrap().insert(0, windows);
        });
        let mut json =
            serde_json::from_slice::<Value>(&signed(&manifest, &[&key()]))
                .unwrap();
        json["published"] = json!(1763856100);
        json["signatures"][0]["algorithm"] = json!("ed25519");
        let manifest = verify(json.to_string().as_bytes()).unwrap();

        assert_eq!(manifest.files.len(), 2);
        let file = manifest.file(System::MacosAarch64).unwrap();
        assert_eq!(file.sha256, sha256::Hash::new([0xab; 32]));
    }

    /// Releases order by version, then by when they were built.
    #[test]
    fn newer_releases() {
        let release = |version: &str, built| Release {
            version: version.parse().unwrap(),
            commit: Commit::from_array([0; 20]),
            built,
        };
        let base = release("0.1.0", 100);
        assert!(release("0.1.0", 101).is_newer_than(&base));
        assert!(release("0.2.0", 1).is_newer_than(&base));
        assert!(!release("0.1.0", 100).is_newer_than(&base));
        assert!(!release("0.1.0", 99).is_newer_than(&base));
        assert!(!release("0.1.0-rc.1", 200).is_newer_than(&base));
        assert_eq!(base.name(), "0.1.0-000000000000");
    }
}
