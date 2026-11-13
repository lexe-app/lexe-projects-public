//! The verifier for the web client, built for `wasm32` with `wasm-bindgen`:
//! [`verify`] checks a host's attestation document as `lexe-cloud-attest
//! verify` does, and [`seal_provision`] seals the user's host secret to the
//! host it verified (`lexe_cloud_core::provision`). The browser gets
//! everything it checks through the control plane's relay, which is
//! untrusted: the document, the certificate the host presented to the
//! relay, the Intel collateral, the policy, and hostd's provision key.

use std::time::SystemTime;

use dcap_qvl::QuoteCollateralV3;
use der::{Decode, Encode};
use lexe_byte_array::ByteArray;
use lexe_cloud_attest::{ReleasePolicy, VerifyError};
use lexe_cloud_core::{
    attest::{AttestationDoc, Nonce},
    hostd_api::ProvisionRequest,
    keys::RootSecret,
    log::Floor,
    measure::{Measurements, Platform, Sha256Digest},
    provision::{
        DataDiskState, ProvisionKeyRequest, ProvisionKeyResponse, SealError,
        SealedProvisionRequest,
    },
    release::{ImageRelease, VmPolicy},
    session::TrustPolicy,
};
use lexe_crypto::rng::{Crng, SysRng};
use lexe_hex::hex;
use lexe_sha256::sha256;
use secrecy::Secret;
use serde::Serialize;
use wasm_bindgen::prelude::*;
use x509_cert::{Certificate, spki::SubjectPublicKeyInfoRef};

/// What the web client learns about a host that passed [`verify`].
#[derive(Debug, Serialize)]
pub struct Verified {
    /// The release the host claims, which its measurements prove unless the
    /// policy is `fake`.
    pub release: semver::Version,
    /// `None` for `--platform none`'s fake evidence.
    pub platform: Option<Platform>,
    /// The trusted release the measurements match, if the policy names
    /// releases.
    pub image: Option<ImageRelease>,
    pub measurements: Option<Measurements>,
    /// What proves the host runs in a known cloud, if anything does.
    pub proof_of_cloud: Option<&'static str>,
    /// The TD quote's TCB status, e.g. `UpToDate`.
    pub tcb_status: Option<String>,
    /// The client's new floor, if the release came from the log.
    pub floor: Option<Floor>,
    /// The public key of the certificate the document binds, as a DER
    /// SubjectPublicKeyInfo in hex: what verifies hostd's session signature.
    pub tls_spki: String,
}

/// Why [`verify`] rejected a host.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Malformed {0}: {1}")]
    Malformed(&'static str, String),
    #[error("No collateral for the TD quote")]
    NoCollateral,
    #[error(transparent)]
    Untrusted(#[from] VerifyError),
    #[error(transparent)]
    Seal(#[from] SealError),
    /// The host doesn't see the data disk yet, so it would format whatever
    /// blank disk arrived, which only a client that knows it never
    /// provisioned this disk may allow.
    #[error("The host doesn't see the data disk yet")]
    DiskAbsent,
}

/// Verifies `doc_json`, an `AttestationDoc` the host served for `nonce_hex`
/// on a TLS connection that presented the certificate `cert_der`, against
/// `policy_json`, a `TrustPolicy`. `collateral_json` is the TD quote's
/// collateral, or `null` for the `fake` policy. Returns [`Verified`] as JSON,
/// or throws why the host is not trusted.
#[wasm_bindgen]
pub fn verify(
    doc_json: &str,
    nonce_hex: &str,
    cert_der: &[u8],
    policy_json: &str,
    collateral_json: &str,
) -> Result<String, JsError> {
    let verified = verify_at(
        doc_json,
        nonce_hex,
        cert_der,
        policy_json,
        collateral_json,
        now(),
    )?;
    let verified =
        serde_json::to_string(&verified).expect("Verified serializes to JSON");
    Ok(verified)
}

/// [`verify`] at `now`.
pub fn verify_at(
    doc_json: &str,
    nonce_hex: &str,
    cert_der: &[u8],
    policy_json: &str,
    collateral_json: &str,
    now: SystemTime,
) -> Result<Verified, Error> {
    let doc = serde_json::from_str::<AttestationDoc>(doc_json)
        .map_err(|e| Error::Malformed("attestation document", e.to_string()))?;
    let nonce = nonce_hex
        .parse::<Nonce>()
        .map_err(|e| Error::Malformed("nonce", e.to_string()))?;
    let policy = serde_json::from_str::<TrustPolicy>(policy_json)
        .map_err(|e| Error::Malformed("policy", e.to_string()))?;
    let collateral =
        serde_json::from_str::<Option<QuoteCollateralV3>>(collateral_json)
            .map_err(|e| Error::Malformed("collateral", e.to_string()))?;
    let tls_cert = Sha256Digest::new(sha256::digest(cert_der).to_array());
    let tls_spki = spki(cert_der)?;

    let pinned;
    let release_policy = match &policy {
        // Fake evidence proves nothing, so only the binding is checked.
        TrustPolicy::Fake => {
            lexe_cloud_attest::check_binding(&doc, &nonce, &tls_cert)?;
            return Ok(Verified {
                release: doc.release,
                platform: None,
                image: None,
                measurements: None,
                proof_of_cloud: None,
                tcb_status: None,
                floor: None,
                tls_spki,
            });
        }
        TrustPolicy::Manifest {
            manifest,
            allow_debug,
        } => {
            pinned = VmPolicy {
                allow_debug: *allow_debug,
                ..VmPolicy::from_manifest(manifest)
            };
            ReleasePolicy::Pinned(&pinned)
        }
        TrustPolicy::Log {
            policy,
            proof,
            revocations,
        } => ReleasePolicy::Logged {
            policy,
            proof,
            revocations,
        },
    };

    let collateral = collateral.ok_or(Error::NoCollateral)?;
    let verified = lexe_cloud_attest::verify(
        &doc,
        &nonce,
        &tls_cert,
        release_policy,
        &collateral,
        now,
    )?;
    let platform = verified.measurements.platform();
    // On Azure, the AK certificate's chain to Microsoft's root is the proof.
    let proof_of_cloud = match platform {
        Platform::AzureCvm => Some("Microsoft Azure vTPM"),
        Platform::Tdx => None,
    };
    Ok(Verified {
        release: verified.version,
        platform: Some(platform),
        image: verified.release,
        measurements: Some(verified.measurements),
        proof_of_cloud,
        tcb_status: Some(verified.quote.tcb_status.to_string()),
        floor: verified.floor,
        tls_spki,
    })
}

/// Seals the provision request for `root_secret`, 32 bytes, to the provision
/// key of the host [`verify`] accepted, whose certificate's key is
/// `tls_spki_hex` (its [`Verified::tls_spki`]): the root secret's host secret,
/// with its user key as the owner. `request_json` is the
/// `ProvisionKeyRequest` the client sent, and `response_json` hostd's
/// `ProvisionKeyResponse`. Returns the `SealedProvisionRequest` as JSON, or
/// throws, sealing nothing, if the certificate's key didn't sign the
/// response, or if the host doesn't see the data disk yet: this client
/// provisions only a disk the host found.
#[wasm_bindgen]
pub fn seal_provision(
    request_json: &str,
    response_json: &str,
    tls_spki_hex: &str,
    root_secret: &[u8],
) -> Result<String, JsError> {
    let sealed = seal_provision_with(
        &mut SysRng::new(),
        request_json,
        response_json,
        tls_spki_hex,
        root_secret,
    )?;
    let sealed = serde_json::to_string(&sealed)
        .expect("SealedProvisionRequest serializes to JSON");
    Ok(sealed)
}

/// [`seal_provision`] with `rng`.
pub fn seal_provision_with(
    rng: &mut impl Crng,
    request_json: &str,
    response_json: &str,
    tls_spki_hex: &str,
    root_secret: &[u8],
) -> Result<SealedProvisionRequest, Error> {
    let request = serde_json::from_str::<ProvisionKeyRequest>(request_json)
        .map_err(|e| Error::Malformed("key request", e.to_string()))?;
    let response = serde_json::from_str::<ProvisionKeyResponse>(response_json)
        .map_err(|e| Error::Malformed("provision key", e.to_string()))?;
    if response.data_disk == DataDiskState::Absent {
        return Err(Error::DiskAbsent);
    }
    let spki = hex::decode(tls_spki_hex)
        .map_err(|e| Error::Malformed("certificate key", e.to_string()))?;
    let spki = SubjectPublicKeyInfoRef::from_der(&spki)
        .map_err(|e| Error::Malformed("certificate key", e.to_string()))?;
    let root_secret = <[u8; 32]>::try_from(root_secret)
        .map_err(|e| Error::Malformed("root secret", e.to_string()))?;
    let root_secret = RootSecret::new(Secret::new(root_secret));
    let provision = ProvisionRequest::new(
        request.tenant_id,
        request.instance_id,
        request.data_disk_id,
        &root_secret,
    );

    // The key is the SPKI's bit string: the uncompressed point.
    let host_pk = spki.subject_public_key.raw_bytes();
    Ok(response.seal(rng, &request, host_pk, provision)?)
}

/// The certificate's SubjectPublicKeyInfo, DER, hex.
fn spki(cert_der: &[u8]) -> Result<String, Error> {
    let malformed =
        |e: der::Error| Error::Malformed("certificate", e.to_string());
    let cert = Certificate::from_der(cert_der).map_err(malformed)?;
    let spki = cert
        .tbs_certificate()
        .subject_public_key_info()
        .to_der()
        .map_err(malformed)?;
    Ok(hex::encode(&spki))
}

#[cfg(target_arch = "wasm32")]
fn now() -> SystemTime {
    use std::time::{Duration, UNIX_EPOCH};
    // `SystemTime::now` panics on wasm32-unknown-unknown.
    UNIX_EPOCH + Duration::from_millis(js_sys::Date::now() as u64)
}

#[cfg(not(target_arch = "wasm32"))]
fn now() -> SystemTime {
    SystemTime::now()
}

#[cfg(test)]
mod test {
    use std::{
        collections::BTreeMap,
        time::{Duration, UNIX_EPOCH},
    };

    use lexe_byte_array::ByteArray;
    use lexe_cloud_core::{
        ids::{DataDiskId, InstanceId, TenantId},
        provision::{DataDiskState, ProvisionKey},
        release::ReleaseManifest,
        session::HostSig,
    };
    use rcgen::{
        CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData,
    };
    use ring::{
        rand::SystemRandom,
        signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair},
    };
    use secrecy::ExposeSecret;

    use super::*;

    const AZURE_DOC: &str =
        include_str!("../../attest/tests/fixtures/azure-3-doc.json");
    const AZURE_COLLATERAL: &str =
        include_str!("../../attest/tests/fixtures/azure-collateral.json");
    /// The challenge `azure-3-doc.json` answers. Its "certificate" is a
    /// stand-in string, so it has no key to report.
    const AZURE_NONCE: &str =
        "537b95660b3d877b0756f5699daf2f0b633b568e2803570d78826180b1469ab1";

    /// When `azure-collateral.json` and the AK certificate were valid.
    fn azure_now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_794_027_600)
    }

    /// A certificate as hostd makes one, and its SPKI, hex.
    fn hostd_cert() -> (Vec<u8>, String) {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let cert = CertificateParams::default().self_signed(&key).unwrap();
        let spki = hex::encode(&key.subject_public_key_info());
        (cert.der().to_vec(), spki)
    }

    /// A certificate key as hostd makes one: its SPKI, hex, and the key, as
    /// hostd signs with it.
    fn hostd_key() -> (String, EcdsaKeyPair) {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let spki = hex::encode(&key.subject_public_key_info());
        let signer = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &key.serialize_der(),
            &SystemRandom::new(),
        )
        .unwrap();
        (spki, signer)
    }

    /// A fake host's document for nonce `[7; 32]`, bound to `cert_der`.
    fn fake_doc(cert_der: &[u8]) -> String {
        let tls_cert = hex::encode(&sha256::digest(cert_der).to_array());
        let fake = "RkFLRQ==";
        serde_json::json!({
            "version": 1,
            "release": "0.0.0",
            "nonce": "07".repeat(32),
            "tls_cert": tls_cert,
            "evidence": {
                "platform": "azure_cvm",
                "td_quote": fake,
                "hcl_report": fake,
                "ak_cert_chain": [fake],
                "tpm_quote": {
                    "attest": fake,
                    "signature": fake,
                    "pcrs": { "4": "00".repeat(32) },
                },
            },
        })
        .to_string()
    }

    #[test]
    fn fake_policy_checks_only_the_binding() {
        let (cert_der, spki) = hostd_cert();
        let doc = fake_doc(&cert_der);
        let nonce = "07".repeat(32);
        let fake = r#"{"kind": "fake"}"#;

        let verified =
            verify_at(&doc, &nonce, &cert_der, fake, "null", now()).unwrap();
        assert_eq!(verified.platform, None);
        assert_eq!(verified.tls_spki, spki);

        let (other_cert, _) = hostd_cert();
        let err = verify_at(&doc, &nonce, &other_cert, fake, "null", now())
            .unwrap_err();
        assert!(
            matches!(err, Error::Untrusted(VerifyError::TlsCertMismatch)),
            "{err}"
        );
        let other_nonce = "08".repeat(32);
        let err = verify_at(&doc, &other_nonce, &cert_der, fake, "null", now())
            .unwrap_err();
        assert!(
            matches!(err, Error::Untrusted(VerifyError::NonceMismatch)),
            "{err}"
        );
    }

    #[test]
    fn real_policies_check_the_evidence() {
        let (cert_der, _) = hostd_cert();
        let doc = fake_doc(&cert_der);
        let nonce = "07".repeat(32);
        let manifest = serde_json::to_string(&TrustPolicy::Manifest {
            manifest: ReleaseManifest::default(),
            allow_debug: true,
        })
        .unwrap();

        let err = verify_at(&doc, &nonce, &cert_der, &manifest, "null", now())
            .unwrap_err();
        assert!(matches!(err, Error::NoCollateral), "{err}");
        let err = verify_at(
            &doc,
            &nonce,
            &cert_der,
            &manifest,
            AZURE_COLLATERAL,
            now(),
        )
        .unwrap_err();
        assert!(matches!(err, Error::Untrusted(_)), "{err}");
    }

    /// The real Azure document verifies here as in `lexe-cloud-attest`, up
    /// to its stand-in certificate.
    #[test]
    fn real_azure_doc_verifies_until_its_certificate() {
        let doc = serde_json::from_str::<AttestationDoc>(AZURE_DOC).unwrap();
        let lexe_cloud_core::attest::Evidence::AzureCvm(evidence) =
            &doc.evidence
        else {
            panic!("not Azure evidence");
        };
        let pcrs = evidence.tpm_quote.azure_cvm_measurements().unwrap();
        let release = ImageRelease {
            image_id: Sha256Digest::new([1; 32]),
            revision: "0".repeat(40),
            release_date: "2026-11-07".to_owned(),
            release_url: String::new(),
            debug: false,
            azure_cvm: Some(pcrs),
            tdx: None,
        };
        let manifest = ReleaseManifest {
            releases: BTreeMap::from([(
                semver::Version::new(0, 1, 0),
                release,
            )]),
        };
        let policy = TrustPolicy::Manifest {
            manifest: manifest.clone(),
            allow_debug: false,
        };
        let pinned = VmPolicy::from_manifest(&manifest);
        let tls_cert = Sha256Digest::new(
            sha256::digest(b"lexe-cloud-attest test tls cert").to_array(),
        );
        let collateral =
            serde_json::from_str::<QuoteCollateralV3>(AZURE_COLLATERAL)
                .unwrap();
        lexe_cloud_attest::verify(
            &doc,
            &AZURE_NONCE.parse().unwrap(),
            &tls_cert,
            &pinned,
            &collateral,
            azure_now(),
        )
        .unwrap();

        // The stand-in is no certificate, so there is no key to report.
        let policy = serde_json::to_string(&policy).unwrap();
        let err = verify_at(
            AZURE_DOC,
            AZURE_NONCE,
            b"lexe-cloud-attest test tls cert",
            &policy,
            AZURE_COLLATERAL,
            azure_now(),
        )
        .unwrap_err();
        assert!(matches!(err, Error::Malformed("certificate", _)), "{err}");
    }

    /// The browser's sealed request opens with hostd's key, and is sealed
    /// only for the host whose certificate's key signed the key.
    #[test]
    fn seals_provisioning_for_the_verified_host() {
        let (spki, signer) = hostd_key();
        let request = ProvisionKeyRequest {
            tenant_id: TenantId::from_array([1; 16]),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            nonce: Nonce::new([4; 32]),
        };
        let key = ProvisionKey::new(
            &mut SysRng::new(),
            request.clone(),
            DataDiskState::Existing,
        );
        let sig = signer
            .sign(&SystemRandom::new(), &key.transcript())
            .unwrap();
        let response =
            key.response(HostSig::try_from_slice(sig.as_ref()).unwrap());
        let request = serde_json::to_string(&request).unwrap();
        let response = serde_json::to_string(&response).unwrap();
        let seal = |spki: &str, root_secret: &[u8]| {
            let rng = &mut SysRng::new();
            seal_provision_with(rng, &request, &response, spki, root_secret)
        };

        let sealed = seal(&spki, &[5; 32]).unwrap();
        let opened = key.open(&sealed).unwrap();
        assert!(opened.expect_existing);
        let root_secret = RootSecret::new(Secret::new([5; 32]));
        assert_eq!(opened.owner, root_secret.derive_user_pk());
        assert_eq!(
            opened.host_secret.expose_secret(),
            root_secret.derive_host_secret().expose_secret(),
        );

        let (other_spki, _) = hostd_key();
        let err = seal(&other_spki, &[5; 32]).unwrap_err();
        assert!(matches!(err, Error::Seal(SealError::BadSig)), "{err}");
        let err = seal(&spki, &[5; 31]).unwrap_err();
        assert!(matches!(err, Error::Malformed("root secret", _)), "{err}");

        // Nothing for a disk the host doesn't see: whatever blank disk
        // arrived would be formatted.
        let key = ProvisionKey::new(
            &mut SysRng::new(),
            serde_json::from_str(&request).unwrap(),
            DataDiskState::Absent,
        );
        let sig = signer
            .sign(&SystemRandom::new(), &key.transcript())
            .unwrap();
        let response =
            key.response(HostSig::try_from_slice(sig.as_ref()).unwrap());
        let response = serde_json::to_string(&response).unwrap();
        let rng = &mut SysRng::new();
        let err =
            seal_provision_with(rng, &request, &response, &spki, &[5; 32])
                .unwrap_err();
        assert!(matches!(err, Error::DiskAbsent), "{err}");
    }
}
