//! The release manifest and the policy that decides which hosts to trust.
//!
//! Mirrors the node's `releases.json`: each image release lists where it
//! came from and what every platform will measure when it boots. CI
//! predicts the measurements from the image alone, so a verifier needs no
//! live reference host.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::measure::{
    AzureCvmMeasurements, Measurements, Platform, Sha256Digest, TdxMeasurements,
};

/// `releases.json` for lexe.cloud images, keyed by version.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReleaseManifest {
    pub releases: BTreeMap<semver::Version, ImageRelease>,
}

/// One image release: provenance plus the predicted measurements on each
/// platform the image was built for.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct ImageRelease {
    /// SHA-256 of the UKI (`.efi`) that every platform boots.
    pub image_id: Sha256Digest,
    /// Git revision of `public/` the image was built from.
    pub revision: String,
    /// e.g. "2026-11-07"
    pub release_date: String,
    /// Where the build artifacts and reproduction instructions live.
    pub release_url: String,
    /// Debug images carry operator access (SSH) and must never hold user
    /// data; verifiers reject them unless their policy allows debug.
    pub debug: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub azure_cvm: Option<AzureCvmMeasurements>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tdx: Option<TdxMeasurements>,
}

impl ImageRelease {
    /// The predicted measurements on `platform`, if the release supports it.
    pub fn measurements(&self, platform: Platform) -> Option<Measurements> {
        match platform {
            Platform::AzureCvm => self.azure_cvm.map(Measurements::AzureCvm),
            Platform::Tdx => self.tdx.map(Measurements::Tdx),
        }
    }
}

/// A verifier's policy for which hosts to trust. The analogue of the node
/// verifier's `EnclavePolicy`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VmPolicy {
    /// Accept debug images. Development only.
    pub allow_debug: bool,
    /// The releases whose measurements are trusted, by version. If `None`,
    /// any measurements are trusted.
    pub trusted_releases: Option<BTreeMap<semver::Version, ImageRelease>>,
}

impl VmPolicy {
    /// Trust exactly the releases in `manifest`, excluding debug ones.
    pub fn from_manifest(manifest: &ReleaseManifest) -> Self {
        Self {
            allow_debug: false,
            trusted_releases: Some(manifest.releases.clone()),
        }
    }

    /// A policy that trusts any host whose evidence is genuine, whatever it
    /// runs. Only useful for inspecting a host.
    pub fn dangerous_trust_any() -> Self {
        Self {
            allow_debug: true,
            trusted_releases: None,
        }
    }

    /// Verify that a host claiming `version` with live `measurements` is
    /// trustworthy according to this policy, and return the trusted release
    /// it runs, if the policy names releases. A version is not enough on its
    /// own: the measurements must equal the release's prediction for the
    /// host's platform.
    pub fn verify(
        &self,
        version: &semver::Version,
        measurements: &Measurements,
    ) -> Result<Option<&ImageRelease>, UntrustedHost> {
        let Some(trusted) = &self.trusted_releases else {
            return Ok(None);
        };
        let release = trusted
            .get(version)
            .ok_or_else(|| UntrustedHost::UnknownVersion(version.clone()))?;
        if release.debug && !self.allow_debug {
            return Err(UntrustedHost::Debug);
        }
        let predicted = release
            .measurements(measurements.platform())
            .ok_or(UntrustedHost::UnsupportedPlatform)?;
        if predicted != *measurements {
            return Err(UntrustedHost::MeasurementMismatch);
        }
        Ok(Some(release))
    }
}

/// Why a [`VmPolicy`] rejected a host.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum UntrustedHost {
    #[error("Release {0} is not trusted")]
    UnknownVersion(semver::Version),
    #[error("Debug image")]
    Debug,
    #[error("Release has no measurements for the host's platform")]
    UnsupportedPlatform,
    #[error("Live measurements differ from the release's prediction")]
    MeasurementMismatch,
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::measure::Sha384Digest;

    fn release(debug: bool) -> ImageRelease {
        ImageRelease {
            image_id: Sha256Digest::new([1; 32]),
            revision: "0".repeat(40),
            release_date: "2026-11-07".to_owned(),
            release_url: "https://example.invalid/v0.1.0".to_owned(),
            debug,
            azure_cvm: Some(AzureCvmMeasurements {
                pcr4: Sha256Digest::new([4; 32]),
                pcr9: Sha256Digest::new([9; 32]),
                pcr11: Sha256Digest::new([11; 32]),
            }),
            tdx: None,
        }
    }

    /// Pins the manifest format, which CI publishes and verifiers read.
    #[test]
    fn manifest_json_snapshot() {
        let manifest = ReleaseManifest {
            releases: BTreeMap::from([(
                semver::Version::new(0, 1, 0),
                release(false),
            )]),
        };
        let json = serde_json::json!({
            "releases": {
                "0.1.0": {
                    "image-id": "01".repeat(32),
                    "revision": "0".repeat(40),
                    "release-date": "2026-11-07",
                    "release-url": "https://example.invalid/v0.1.0",
                    "debug": false,
                    "azure-cvm": {
                        "pcr4": "04".repeat(32),
                        "pcr9": "09".repeat(32),
                        "pcr11": "0b".repeat(32),
                    },
                },
            },
        });
        assert_eq!(serde_json::to_value(&manifest).unwrap(), json);
        let parsed = serde_json::from_value::<ReleaseManifest>(json);
        assert_eq!(parsed.unwrap(), manifest);
    }

    #[test]
    fn policy_matches_version_and_measurements() {
        let v = semver::Version::new(0, 1, 0);
        let manifest = ReleaseManifest {
            releases: BTreeMap::from([(v.clone(), release(false))]),
        };
        let policy = VmPolicy::from_manifest(&manifest);
        let live = release(false).measurements(Platform::AzureCvm).unwrap();

        assert!(policy.verify(&v, &live).unwrap().is_some());
        assert_eq!(
            policy.verify(&semver::Version::new(0, 2, 0), &live),
            Err(UntrustedHost::UnknownVersion(semver::Version::new(0, 2, 0)))
        );
        let mut wrong = release(false);
        wrong.azure_cvm.as_mut().unwrap().pcr11 = Sha256Digest::new([0; 32]);
        let wrong = wrong.measurements(Platform::AzureCvm).unwrap();
        assert_eq!(
            policy.verify(&v, &wrong),
            Err(UntrustedHost::MeasurementMismatch)
        );
        let tdx = Measurements::Tdx(TdxMeasurements {
            mrtd: Sha384Digest::new([0; 48]),
            rtmr0: Sha384Digest::new([0; 48]),
            rtmr1: Sha384Digest::new([0; 48]),
            rtmr2: Sha384Digest::new([0; 48]),
            rtmr3: Sha384Digest::new([0; 48]),
        });
        assert_eq!(
            policy.verify(&v, &tdx),
            Err(UntrustedHost::UnsupportedPlatform)
        );
    }

    #[test]
    fn debug_releases_need_allow_debug() {
        let v = semver::Version::new(0, 1, 0);
        let manifest = ReleaseManifest {
            releases: BTreeMap::from([(v.clone(), release(true))]),
        };
        let live = release(true).measurements(Platform::AzureCvm).unwrap();
        let mut policy = VmPolicy::from_manifest(&manifest);
        assert_eq!(policy.verify(&v, &live), Err(UntrustedHost::Debug));
        policy.allow_debug = true;
        assert!(policy.verify(&v, &live).unwrap().is_some());
    }
}
