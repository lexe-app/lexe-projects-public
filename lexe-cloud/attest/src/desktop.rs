//! Desktop admission for one measured boot. Only this verifier selects
//! enforcing images. A relay supplies evidence, never the selection.

use std::time::SystemTime;

use dcap_qvl::QuoteCollateralV3;
use lexe_byte_array::ByteArray;
use lexe_cloud_core::{
    admission::{DesktopWake, Mode},
    attest::{AttestationDoc, Evidence, Nonce},
    measure::{AzureCvmMeasurements, Measurements, Sha256Digest},
};
use semver::Version;

use crate::{Expect, ReleasePolicy, Verified, VerifyError};

// Keep every enforcing identity required through rolls and rollbacks.
// A client can pin the completed UKI and its OS measurements. A KMS
// cannot embed the hash of its own image. Instead it names individually
// reviewed versions in its pinned log. Review the signing policy too:
// inclusion does not prove the log contains only one such entry.
const ENFORCING: Selections = Selections {
    clients: &[],
    kms: &[],
};

struct Selections<'a> {
    clients: &'a [Identity],
    kms: &'a [SignedVersion],
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct LogId<'a> {
    origin: &'a str,
    log_key: [u8; 32],
    release_key: [u8; 32],
}

#[derive(Clone, Copy)]
struct SignedVersion {
    log: LogId<'static>,
    version: &'static str,
}

impl SignedVersion {
    fn matches_version(&self, version: &Version) -> bool {
        *version == self.version.parse::<Version>().expect("valid version")
    }
}

#[derive(Clone, Copy)]
struct Identity {
    signed: SignedVersion,
    image_id: Sha256Digest,
    azure: AzureCvmMeasurements,
}

/// Callers choose whether to continue accepting legacy desktops.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Policy {
    Compatible,
    Required,
}

impl Policy {
    /// Older session caches have no reservation or release identity.
    /// Recheck on every open once any client pin is active.
    pub fn can_resume(self) -> bool {
        self == Self::Compatible && ENFORCING.clients.is_empty()
    }

    /// Unverified developer evidence can never satisfy strict admission.
    pub fn legacy(self) -> Result<Assurance, Error> {
        match self {
            Self::Compatible => Ok(Assurance::Legacy),
            Self::Required => Err(Error::NotEnforcing),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Requirement {
    /// For a public inspection, including a spare. Says nothing about
    /// vacancy or the account that may use this boot.
    Mode,
    /// Inspect as for `Mode`, accepting an unselected release without
    /// making any desktop claim.
    ModeOrLegacy,
    /// Before opening or provisioning this desktop.
    Wake(DesktopWake, Policy),
    /// Only for a KMS releasing to a desktop, using the KMS selections.
    Unattended(DesktopWake, Policy),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Assurance {
    Legacy,
    Mode,
    Wake(DesktopWake),
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Verification(#[from] VerifyError),
    #[error("Conflicting desktop release identity")]
    Conflict,
    #[error("Desktop admission requires a logged, enforcing Azure image")]
    NotEnforcing,
    #[error("The quote does not prove desktop mode")]
    Mode,
    #[error("The quote does not reserve this desktop for this owner")]
    Wake,
}

/// Verify one document and check its own signed PCRs. Only a wake checks
/// the reservation. Use the same nonce and TLS identity for the session
/// and provision key, and take the expected owner from the caller's keys.
pub fn verify(
    doc: &AttestationDoc,
    nonce: &Nonce,
    tls_cert: &Sha256Digest,
    policy: ReleasePolicy<'_>,
    requirement: Requirement,
    collateral: &QuoteCollateralV3,
    now: SystemTime,
) -> Result<(Verified, Assurance), Error> {
    let host = crate::verify(
        doc,
        nonce,
        tls_cert,
        policy,
        Expect::AnyHost,
        collateral,
        now,
    )?;
    let log = match policy {
        ReleasePolicy::Pinned(_) => None,
        ReleasePolicy::Logged { policy, .. } => Some(LogId {
            origin: &policy.log_name,
            log_key: policy.log_key.to_array(),
            release_key: policy.release_key.to_array(),
        }),
    };
    let assurance = check(&host, log, &doc.evidence, requirement, &ENFORCING)?;
    Ok((host, assurance))
}

/// A manifest-only connection may provision legacy hosts, but must never
/// bypass the logged wake check for a selected image.
pub fn check_legacy(host: &Verified) -> Result<(), Error> {
    // Without a log, any overlap with a pin is a conflict.
    selected(host, None, ENFORCING.clients).map(|_| ())
}

// Two logs can publish different images with the same version. Accept
// any one complete tuple, never a splice or a renamed measured image.
fn selected(
    host: &Verified,
    log: Option<LogId<'_>>,
    pins: &[Identity],
) -> Result<bool, Error> {
    let mut partial = false;
    for pin in pins {
        let version = pin.signed.matches_version(&host.version);
        let image = host
            .release
            .as_ref()
            .is_some_and(|r| r.image_id == pin.image_id);
        let azure = host.measurements == Measurements::AzureCvm(pin.azure);
        if version && image && azure && log == Some(pin.signed.log) {
            return Ok(true);
        }
        partial |= version || image || azure;
    }
    if partial {
        Err(Error::Conflict)
    } else {
        Ok(false)
    }
}

fn check(
    host: &Verified,
    log: Option<LogId<'_>>,
    evidence: &Evidence,
    requirement: Requirement,
    pins: &Selections<'_>,
) -> Result<Assurance, Error> {
    let enforcing = match requirement {
        // verify() pinned exactly the signed entry, including its UKI
        // and prediction, and checked the live measurements against it.
        Requirement::Unattended(..) => pins.kms.iter().any(|pin| {
            log == Some(pin.log) && pin.matches_version(&host.version)
        }),
        _ => selected(host, log, pins.clients)?,
    };
    if !enforcing {
        return match requirement {
            Requirement::Wake(_, policy)
            | Requirement::Unattended(_, policy) => policy.legacy(),
            Requirement::Mode => Err(Error::NotEnforcing),
            Requirement::ModeOrLegacy => Ok(Assurance::Legacy),
        };
    }
    // Only a verified log proof yields a floor. Even a developer policy
    // that accepts debug images cannot use one for admission.
    if host.floor.is_none()
        || !matches!(host.measurements, Measurements::AzureCvm(_))
        || host.release.as_ref().is_none_or(|r| r.debug)
    {
        return Err(Error::NotEnforcing);
    }
    match requirement {
        Requirement::Mode | Requirement::ModeOrLegacy => {
            if !Mode::Desktop.matches(evidence) {
                return Err(Error::Mode);
            }
            Ok(Assurance::Mode)
        }
        Requirement::Wake(wake, _) | Requirement::Unattended(wake, _) => {
            if !wake.matches(evidence) {
                return Err(Error::Wake);
            }
            Ok(Assurance::Wake(wake))
        }
    }
}

#[cfg(test)]
mod test {
    use lexe_cloud_core::{
        admission::{MODE_PCR, WAKE_PCR},
        attest::qualifying_data,
        ids::{ContainerId, DataDiskId, InstanceId},
        keys::UserPk,
        log::Floor,
        release::{ImageRelease, VmPolicy},
        role::{ROLE_PCR, Role},
    };

    use super::*;
    use crate::{test_utils::*, tpm};

    const NIGHTLY: &str = "0.1.9-nightly.20261226";

    const LOG: LogId = LogId {
        origin: "first",
        log_key: [1; 32],
        release_key: [2; 32],
    };

    fn wake() -> DesktopWake {
        DesktopWake {
            owner: UserPk::new([1; 32]),
            container_id: ContainerId::from_array([2; 16]),
            instance_id: InstanceId::from_array([3; 16]),
            data_disk_id: DataDiskId::from_array([4; 16]),
        }
    }

    // A real legacy Azure verification, with a stand-in logged identity
    // and test AK for exercising the post-verification admission decision.
    fn fixture() -> (Verified, Identity, Evidence) {
        let mut doc = azure_3_doc();
        doc.release = NIGHTLY.parse().unwrap();
        let image = serde_json::from_str::<ImageRelease>(include_str!(
            "../tests/fixtures/azure-3-manifest.json"
        ))
        .unwrap();
        let pin = Identity {
            signed: SignedVersion {
                log: LOG,
                version: NIGHTLY,
            },
            image_id: image.image_id,
            azure: image.azure_cvm.unwrap(),
        };
        let policy = VmPolicy {
            allow_debug: false,
            trusted_releases: Some([(doc.release.clone(), image)].into()),
        };
        let (nonce, cert) = azure_3_challenge();
        let mut host = crate::verify(
            &doc,
            &nonce,
            &cert,
            &policy,
            Expect::AnyHost,
            &azure_collateral(),
            now(),
        )
        .unwrap();
        host.floor = Some(Floor {
            version: doc.release,
            tree_size: 1,
        });
        let Evidence::AzureCvm(azure) = &mut doc.evidence else {
            unreachable!()
        };
        azure.tpm_quote.pcrs.extend([
            (ROLE_PCR, Role::ContainerHost.register_value()),
            (MODE_PCR, Mode::Desktop.register_value()),
            (WAKE_PCR, wake().register_value()),
        ]);
        (host, pin, doc.evidence)
    }

    #[test]
    fn admission_needs_one_complete_signed_selection() {
        let (host, pin, evidence) = fixture();
        let pins = &Selections {
            clients: &[pin],
            kms: &[],
        };
        let (nonce, cert) = azure_3_challenge();
        let binding = qualifying_data(&nonce, &cert);
        let check_quote = |index, value: Option<Sha256Digest>, expect| {
            let mut evidence = evidence.clone();
            let Evidence::AzureCvm(azure) = &mut evidence else {
                unreachable!()
            };
            let mut pcrs = azure.tpm_quote.pcrs.clone();
            if let Some(value) = value {
                pcrs.insert(index, value);
            } else {
                pcrs.remove(&index);
            }
            azure.tpm_quote = tpm::test::signed_quote(&binding, pcrs);
            let ak = test_key().to_public_key();
            let (os, _) =
                tpm::verify_quote(&azure.tpm_quote, &ak, &binding).unwrap();
            assert_eq!(host.measurements, Measurements::AzureCvm(os));
            check(&host, Some(LOG), &evidence, expect, pins)
        };
        let zero = Some(Sha256Digest::new([0; 32]));
        let value = Some(wake().register_value());
        for mode in [Requirement::Mode, Requirement::ModeOrLegacy] {
            for reservation in [zero, value] {
                assert_eq!(
                    check_quote(WAKE_PCR, reservation, mode).unwrap(),
                    Assurance::Mode
                );
            }
            for (i, v) in [
                (WAKE_PCR, None),
                (ROLE_PCR, Some(Role::KmsHost.register_value())),
                (MODE_PCR, Some(Mode::ServiceOnly.register_value())),
            ] {
                assert!(matches!(check_quote(i, v, mode), Err(Error::Mode)));
            }
        }
        for policy in [Policy::Compatible, Policy::Required] {
            let expect = Requirement::Wake(wake(), policy);
            assert_eq!(
                check_quote(WAKE_PCR, value, expect).unwrap(),
                Assurance::Wake(wake())
            );
            for (i, v) in [
                (ROLE_PCR, None),
                (MODE_PCR, None),
                (WAKE_PCR, None),
                (ROLE_PCR, Some(Role::KmsHost.register_value())),
                (MODE_PCR, Some(Mode::ServiceOnly.register_value())),
                (MODE_PCR, zero),
                (WAKE_PCR, zero),
            ] {
                assert!(matches!(check_quote(i, v, expect), Err(Error::Wake)));
            }
            for other in [
                DesktopWake {
                    owner: UserPk::new([9; 32]),
                    ..wake()
                },
                DesktopWake {
                    container_id: ContainerId::from_array([9; 16]),
                    ..wake()
                },
                DesktopWake {
                    instance_id: InstanceId::from_array([9; 16]),
                    ..wake()
                },
                DesktopWake {
                    data_disk_id: DataDiskId::from_array([9; 16]),
                    ..wake()
                },
            ] {
                let expect = Requirement::Wake(other, policy);
                assert!(matches!(
                    check_quote(WAKE_PCR, value, expect),
                    Err(Error::Wake)
                ));
            }
        }
    }

    #[test]
    fn signed_reservations_cannot_be_exchanged() {
        let (_, _, Evidence::AzureCvm(azure)) = fixture() else {
            unreachable!()
        };
        let a = azure.tpm_quote.pcrs;
        let mut b = a.clone();
        let other = DesktopWake {
            data_disk_id: DataDiskId::from_array([9; 16]),
            ..wake()
        };
        b.insert(WAKE_PCR, other.register_value());
        let (nonce, cert) = azure_3_challenge();
        let first = qualifying_data(&nonce, &cert);
        let second = qualifying_data(&Nonce::new([9; 32]), &cert);
        let mut a = tpm::test::signed_quote(&first, a);
        let b = tpm::test::signed_quote(&second, b);
        let ak = test_key().to_public_key();
        tpm::verify_quote(&a, &ak, &first).unwrap();
        tpm::verify_quote(&b, &ak, &second).unwrap();
        assert_eq!(
            tpm::verify_quote(&b, &ak, &first).unwrap_err(),
            VerifyError::TpmExtraDataMismatch
        );
        a.pcrs = b.pcrs;
        assert_eq!(
            tpm::verify_quote(&a, &ak, &first).unwrap_err(),
            VerifyError::PcrDigestMismatch
        );
    }

    #[test]
    fn one_complete_tuple_in_either_order() {
        let (host, a, evidence) = fixture();
        let b = Identity {
            signed: SignedVersion {
                log: LogId {
                    origin: "second",
                    log_key: [3; 32],
                    release_key: [4; 32],
                },
                version: NIGHTLY,
            },
            image_id: Sha256Digest::new([5; 32]),
            azure: AzureCvmMeasurements {
                pcr4: Sha256Digest::new([6; 32]),
                ..a.azure
            },
        };
        let expect = Requirement::Wake(wake(), Policy::Compatible);
        for clients in [[a, b], [b, a]] {
            let pins = Selections {
                clients: &clients,
                kms: &[],
            };
            for (pin, other) in [(a, b), (b, a)] {
                let mut host = host.clone();
                host.release.as_mut().unwrap().image_id = pin.image_id;
                host.measurements = Measurements::AzureCvm(pin.azure);
                let log = Some(pin.signed.log);
                let check = |host: &Verified, log| {
                    check(host, log, &evidence, expect, &pins)
                };
                assert_eq!(check(&host, log).unwrap(), Assurance::Wake(wake()));
                assert!(matches!(
                    check(&host, Some(other.signed.log)),
                    Err(Error::Conflict)
                ));
                let mut alias = host.clone();
                alias.version = Version::new(0, 1, 8);
                assert!(matches!(check(&alias, log), Err(Error::Conflict)));
                host.measurements = Measurements::AzureCvm(other.azure);
                assert!(matches!(check(&host, log), Err(Error::Conflict)));
            }
        }
    }

    #[test]
    fn unattended_requires_its_own_exact_signed_version() {
        let (host, pin, evidence) = fixture();
        let pins = Selections {
            clients: &[],
            kms: &[pin.signed],
        };
        let strict = Requirement::Unattended(wake(), Policy::Required);
        let compatible = Requirement::Unattended(wake(), Policy::Compatible);
        let check = |host: &Verified, log, evidence: &Evidence, expect| {
            check(host, log, evidence, expect, &pins)
        };
        for expect in [strict, compatible] {
            assert_eq!(
                check(&host, Some(LOG), &evidence, expect).unwrap(),
                Assurance::Wake(wake())
            );
            assert!(matches!(
                check(&host, Some(LOG), &azure_3_doc().evidence, expect),
                Err(Error::Wake)
            ));
            let mut debug = host.clone();
            debug.release.as_mut().unwrap().debug = true;
            assert!(check(&debug, Some(LOG), &evidence, expect).is_err());
        }
        for log in [
            None,
            Some(LogId {
                origin: "other",
                ..LOG
            }),
            Some(LogId {
                log_key: [9; 32],
                ..LOG
            }),
            Some(LogId {
                release_key: [9; 32],
                ..LOG
            }),
        ] {
            assert!(check(&host, log, &evidence, strict).is_err());
        }
        for version in [Version::new(0, 1, 8), Version::new(0, 1, 9)] {
            let mut other = host.clone();
            other.version = version;
            assert!(check(&other, Some(LOG), &evidence, strict).is_err());
            assert_eq!(
                check(&other, Some(LOG), &evidence, compatible).unwrap(),
                Assurance::Legacy
            );
        }
        assert!(
            check(
                &host,
                Some(LOG),
                &evidence,
                Requirement::Wake(wake(), Policy::Required)
            )
            .is_err()
        );
    }

    #[test]
    fn no_downgrade_or_assurance_by_alias() {
        let (host, pin, evidence) = fixture();
        let pins = &Selections {
            clients: &[pin],
            kms: &[],
        };
        let compatible = Requirement::Wake(wake(), Policy::Compatible);
        let strict = Requirement::Wake(wake(), Policy::Required);
        assert_eq!(
            check(&host, Some(LOG), &evidence, compatible, &ENFORCING).unwrap(),
            Assurance::Legacy
        );
        assert!(
            check(&host, Some(LOG), &evidence, strict, &ENFORCING).is_err()
        );
        assert!(
            check(&host, Some(LOG), &evidence, Requirement::Mode, &ENFORCING)
                .is_err()
        );

        let inspect = Requirement::ModeOrLegacy;
        assert_eq!(
            check(&host, Some(LOG), &evidence, inspect, &ENFORCING).unwrap(),
            Assurance::Legacy
        );

        for expect in [compatible, strict, Requirement::Mode, inspect] {
            let wrong_log = LogId {
                origin: "other",
                ..LOG
            };
            assert!(matches!(
                check(&host, Some(wrong_log), &evidence, expect, pins),
                Err(Error::Conflict)
            ));
            let reject = |host: &Verified| {
                assert!(
                    check(host, Some(LOG), &evidence, expect, pins).is_err()
                )
            };
            let mut other = host.clone();
            other.version = Version::new(0, 1, 8);
            reject(&other);
            other.release.as_mut().unwrap().image_id =
                Sha256Digest::new([0; 32]);
            reject(&other);
            let mut other = host.clone();
            other.release.as_mut().unwrap().image_id =
                Sha256Digest::new([0; 32]);
            reject(&other);
            let mut other = host.clone();
            other.release.as_mut().unwrap().debug = true;
            reject(&other);
            let mut other = host.clone();
            other.floor = None;
            reject(&other);
            other.release = None;
            reject(&other);
            let mut other = host.clone();
            let Measurements::AzureCvm(os) = &mut other.measurements else {
                unreachable!()
            };
            os.pcr4 = Sha256Digest::new([0; 32]);
            reject(&other);
            assert!(
                check(&host, Some(LOG), &azure_3_doc().evidence, expect, pins)
                    .is_err()
            );
        }
    }
}
