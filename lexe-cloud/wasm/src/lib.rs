//! The verifier for the web client, built for `wasm32` with `wasm-bindgen`:
//! [`verify`] checks a host's attestation document as `lexe-cloud-attest
//! verify` does, and [`seal_provision`] seals the user's host secret to the
//! host it verified (`lexe_cloud_core::provision`). For the KMS
//! (`lexe_cloud_core::kms`), [`seal_deposit`] and [`check_deposit`]
//! leave the host secret with a KMS host it verified, or withdraw it,
//! [`sign_records`] and [`check_records`] read what the KMS host did with it,
//! and [`follow`] finds where a handoff moved it.
//! [`verify_desktop_mode`] inspects a boot. [`verify_desktop_wake`] also
//! checks a proposed placement against the local account. The browser
//! supplies its own challenge and trust policy. The relay supplies the
//! certificate, document, collateral, proofs and answers to check.

use std::time::SystemTime;

use dcap_qvl::QuoteCollateralV3;
use der::{Decode, Encode};
use lexe_byte_array::ByteArray;
use lexe_cloud_attest::{
    Expect, ReleasePolicy, VerifyError,
    desktop::{self, Assurance, Policy, Requirement},
};
use lexe_cloud_core::{
    admission::DesktopWake,
    attest::{AttestationDoc, Nonce},
    hostd_api::{ContainerService, ProvisionRequest},
    ids::{DataDiskId, InstanceId},
    keys::RootSecret,
    kms::{
        self, CacheError, CachedKey, CachedKeyResponse, CachedKeyState,
        CertKey, Handoffs, KmsHostId, Records, RecordsError, RecordsRequest,
        RecordsResponse, SealedCachedKey, SealingKeyRequest,
        SealingKeyResponse, TargetPolicy,
    },
    log::Floor,
    measure::{Measurements, Platform, Sha256Digest},
    provision::{
        ProvisionKeyRequest, ProvisionKeyResponse, SealError,
        SealedProvisionRequest,
    },
    release::{ImageRelease, VmPolicy},
    role::RecordedRole,
    session::TrustPolicy,
};
use lexe_crypto::rng::{Crng, SysRng};
use lexe_hex::hex;
use lexe_sha256::sha256;
use secrecy::Secret;
use serde::{Deserialize, Serialize};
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
    /// What the host's TPM records of its role, if its quote covers the
    /// register: `None` for a fake host, and for one whose release predates
    /// the register.
    pub role: Option<RecordedRole>,
    /// What proves the host runs in a known cloud, if anything does.
    pub proof_of_cloud: Option<&'static str>,
    /// The TD quote's TCB status, e.g. `UpToDate`.
    pub tcb_status: Option<String>,
    /// The client's new floor, if the release came from the log.
    pub floor: Option<Floor>,
    /// The public key of the certificate the document binds, as a DER
    /// SubjectPublicKeyInfo in hex: what verifies hostd's session signature.
    pub tls_spki: String,
    /// The same key as its uncompressed P-256 point, in hex, as the CLI
    /// prints a KMS host's: how a person tells KMS hosts apart.
    pub cert_key: String,
    /// The host's VM, by its AK certificate, if its evidence names one.
    pub vm: Option<Sha256Digest>,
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
    #[error(transparent)]
    Admission(#[from] desktop::Error),
    #[error("Desktop owner changed")]
    OwnerChanged,
    #[error(transparent)]
    Cache(#[from] CacheError),
    #[error(transparent)]
    Records(#[from] RecordsError),
    #[error("A KMS host releases only by the release log")]
    NotLogPolicy,
}

/// Verifies `doc_json`, an `AttestationDoc` the host served for `nonce_hex`
/// on a TLS connection that presented the certificate `cert_der`, against
/// `policy_json`, a `TrustPolicy`. `collateral_json` is the TD quote's
/// collateral, or `null` for the `fake` policy. With `kms_host`, the host
/// must also be a KMS host, whose TPM records that role. Returns
/// [`Verified`] as JSON, or throws why the host is not trusted.
#[wasm_bindgen]
pub fn verify(
    doc_json: &str,
    nonce_hex: &str,
    cert_der: &[u8],
    policy_json: &str,
    collateral_json: &str,
    kms_host: bool,
) -> Result<String, JsError> {
    let expect = match kms_host {
        true => Expect::KmsHost,
        false => Expect::AnyHost,
    };
    let verified = verify_at(
        doc_json,
        nonce_hex,
        cert_der,
        policy_json,
        collateral_json,
        expect,
        now(),
    )?;
    let verified =
        serde_json::to_string(&verified).expect("Verified serializes to JSON");
    Ok(verified)
}

/// [`verify`], as a host of the role `expect` names, at `now`.
pub fn verify_at(
    doc_json: &str,
    nonce_hex: &str,
    cert_der: &[u8],
    policy_json: &str,
    collateral_json: &str,
    expect: Expect,
    now: SystemTime,
) -> Result<Verified, Error> {
    let report = check_at(
        doc_json,
        parse_nonce(nonce_hex)?,
        cert_der,
        policy_json,
        collateral_json,
        Target::Host(expect),
        now,
    )?;
    Ok(report.host)
}

fn parse_nonce(hex: &str) -> Result<Nonce, Error> {
    hex.parse::<Nonce>()
        .map_err(|e| Error::Malformed("nonce", e.to_string()))
}

fn admission(required: bool) -> Policy {
    if required {
        Policy::Required
    } else {
        Policy::Compatible
    }
}

/// Inspect a desktop host, including a spare. Only `mode` proves desktop
/// mode on this boot. It says nothing about occupancy or a reservation.
#[wasm_bindgen]
pub fn verify_desktop_mode(
    doc_json: &str,
    nonce_hex: &str,
    cert_der: &[u8],
    policy_json: &str,
    collateral_json: &str,
    required: bool,
) -> Result<String, JsError> {
    let report = check_at(
        doc_json,
        parse_nonce(nonce_hex)?,
        cert_der,
        policy_json,
        collateral_json,
        Target::Desktop(if required {
            Requirement::Mode
        } else {
            Requirement::ModeOrLegacy
        }),
        now(),
    )?;
    Ok(report.json())
}

/// Check the proposed IDs and locally derived owner in `wake_json` (a
/// [`DesktopWake`]). Only `wake` proves this reservation on this boot.
/// With `required`, reject legacy and developer hosts.
#[wasm_bindgen]
pub fn verify_desktop_wake(
    doc_json: &str,
    nonce_hex: &str,
    cert_der: &[u8],
    policy_json: &str,
    collateral_json: &str,
    wake_json: &str,
    required: bool,
) -> Result<VerifiedDesktop, JsError> {
    let nonce = parse_nonce(nonce_hex)?;
    let wake = parse::<DesktopWake>("desktop wake", wake_json)?;
    let report = check_at(
        doc_json,
        nonce,
        cert_der,
        policy_json,
        collateral_json,
        Target::Desktop(Requirement::Wake(wake, admission(required))),
        now(),
    )?;
    Ok(VerifiedDesktop {
        report,
        wake,
        nonce,
    })
}

/// One verification, kept intact for the session and provisioning.
/// Neither an inspection nor a serialized report can construct this.
#[wasm_bindgen]
pub struct VerifiedDesktop {
    report: Report,
    wake: DesktopWake,
    nonce: Nonce,
}

#[wasm_bindgen]
impl VerifiedDesktop {
    pub fn report(&self) -> String {
        self.report.json()
    }

    pub fn owner(&self) -> String {
        self.wake.owner.to_string()
    }

    /// The IDs and challenge for both the session and the provision key.
    pub fn key_request(&self) -> String {
        serde_json::to_string(&self.request()).expect("request serializes")
    }

    /// Seal only with this report's certificate, challenge and wake.
    pub fn seal(
        &self,
        response_json: &str,
        root_secret: &[u8],
        expect_existing: bool,
    ) -> Result<String, JsError> {
        let sealed =
            self.seal_for(response_json, root_secret, expect_existing)?;
        Ok(serde_json::to_string(&sealed).expect("sealed request serializes"))
    }
}

impl VerifiedDesktop {
    fn request(&self) -> ProvisionKeyRequest {
        ProvisionKeyRequest::for_wake(self.wake, self.nonce)
    }

    fn seal_for(
        &self,
        response_json: &str,
        root_secret: &[u8],
        expect_existing: bool,
    ) -> Result<SealedProvisionRequest, Error> {
        let root = parse_root_secret(root_secret)?;
        if root.derive_user_pk() != self.wake.owner {
            return Err(Error::OwnerChanged);
        }
        seal(
            &mut SysRng::new(),
            &self.request(),
            response_json,
            &self.report.host.tls_spki,
            &root,
            expect_existing,
        )
    }
}

enum Target {
    Host(Expect),
    Desktop(Requirement),
}

#[derive(Debug, Serialize)]
struct Report {
    #[serde(flatten)]
    host: Verified,
    // None for developer fakes and the original, general host API.
    admission: Option<&'static str>,
}

impl Report {
    fn json(&self) -> String {
        serde_json::to_string(self).expect("report serializes")
    }
}

fn check_at(
    doc_json: &str,
    nonce: Nonce,
    cert_der: &[u8],
    policy_json: &str,
    collateral_json: &str,
    target: Target,
    now: SystemTime,
) -> Result<Report, Error> {
    let doc = parse::<AttestationDoc>("attestation document", doc_json)?;
    let policy = parse::<TrustPolicy>("policy", policy_json)?;
    let collateral =
        parse::<Option<QuoteCollateralV3>>("collateral", collateral_json)?;
    let tls_cert = Sha256Digest::new(sha256::digest(cert_der).to_array());
    let tls_spki = spki(cert_der)?;
    let cert_key = lexe_cloud_attest::cert_key(cert_der)
        .map_err(|e| Error::Malformed("certificate", e.to_string()))?;
    let cert_key = hex::encode(&cert_key);

    let pinned;
    let release_policy = match &policy {
        // Fake evidence proves nothing, not even a role, so only the binding
        // is checked.
        TrustPolicy::Fake => {
            lexe_cloud_attest::check_binding(&doc, &nonce, &tls_cert)?;
            if let Target::Desktop(requirement) = target {
                match requirement {
                    Requirement::Mode | Requirement::Unattended(..) =>
                        return Err(desktop::Error::NotEnforcing.into()),
                    Requirement::ModeOrLegacy => (),
                    Requirement::Wake(_, policy) => {
                        policy.legacy()?;
                    }
                }
            }
            return Ok(Report {
                admission: None,
                host: Verified {
                    release: doc.release,
                    platform: None,
                    image: None,
                    measurements: None,
                    role: None,
                    proof_of_cloud: None,
                    tcb_status: None,
                    floor: None,
                    tls_spki,
                    cert_key,
                    vm: doc.evidence.vm(),
                },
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
    let (verified, admission) = match target {
        Target::Host(expect) => {
            let host = lexe_cloud_attest::verify(
                &doc,
                &nonce,
                &tls_cert,
                release_policy,
                expect,
                &collateral,
                now,
            )?;
            (host, None)
        }
        Target::Desktop(requirement) => {
            let (host, assurance) = desktop::verify(
                &doc,
                &nonce,
                &tls_cert,
                release_policy,
                requirement,
                &collateral,
                now,
            )?;
            let admission = match assurance {
                Assurance::Legacy => "legacy",
                Assurance::Mode => "mode",
                Assurance::Wake(_) => "wake",
            };
            (host, Some(admission))
        }
    };
    let platform = verified.measurements.platform();
    // On Azure, the AK certificate's chain to Microsoft's root is the proof.
    let proof_of_cloud = match platform {
        Platform::AzureCvm => Some("Microsoft Azure vTPM"),
        Platform::Tdx => None,
    };
    Ok(Report {
        admission,
        host: Verified {
            release: verified.version,
            platform: Some(platform),
            image: verified.release,
            measurements: Some(verified.measurements),
            role: verified.role,
            proof_of_cloud,
            tcb_status: Some(verified.quote.tcb_status.to_string()),
            floor: verified.floor,
            tls_spki,
            cert_key,
            vm: doc.evidence.vm(),
        },
    })
}

/// Seals the provision request for `root_secret`, 32 bytes, to the provision
/// key of the host [`verify`] accepted, whose certificate's key is
/// `tls_spki_hex` (its [`Verified::tls_spki`]): the root secret's host secret,
/// with its user key as the owner. `request_json` is the
/// `ProvisionKeyRequest` the client sent, and `response_json` hostd's
/// `ProvisionKeyResponse`. With `expect_existing`, as for a disk this client
/// saw open before, the host refuses a blank disk rather than format it;
/// a disk the host found with data is expected either way, and one it
/// doesn't see yet, as while it attaches, is waited for. Returns the
/// `SealedProvisionRequest` as JSON, or throws, sealing nothing, if the
/// certificate's key didn't sign the response.
#[wasm_bindgen]
pub fn seal_provision(
    request_json: &str,
    response_json: &str,
    tls_spki_hex: &str,
    root_secret: &[u8],
    expect_existing: bool,
) -> Result<String, JsError> {
    let sealed = seal_provision_with(
        &mut SysRng::new(),
        request_json,
        response_json,
        tls_spki_hex,
        root_secret,
        expect_existing,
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
    expect_existing: bool,
) -> Result<SealedProvisionRequest, Error> {
    let request = parse::<ProvisionKeyRequest>("key request", request_json)?;
    seal(
        rng,
        &request,
        response_json,
        tls_spki_hex,
        &parse_root_secret(root_secret)?,
        expect_existing,
    )
}

fn seal(
    rng: &mut impl Crng,
    request: &ProvisionKeyRequest,
    response_json: &str,
    tls_spki_hex: &str,
    root_secret: &RootSecret,
    expect_existing: bool,
) -> Result<SealedProvisionRequest, Error> {
    let response =
        parse::<ProvisionKeyResponse>("provision key", response_json)?;
    let host_pk = host_pk(tls_spki_hex)?;
    let mut provision = ProvisionRequest::new(
        request.container_id,
        request.instance_id,
        request.data_disk_id,
        root_secret,
    );
    provision.expect_existing = expect_existing;
    Ok(response.seal(rng, request, &host_pk, provision)?)
}

/// What a cached key binds, as the web client names it: its desktop's ids, and
/// the container service, if any, to run with it. The host secret comes from
/// the root secret.
#[derive(Deserialize)]
struct CachedKeyTerms {
    instance_id: InstanceId,
    data_disk_id: DataDiskId,
    #[serde(default)]
    service: Option<ContainerService>,
}

/// Seals a cached key to the sealing key of the KMS host [`verify`] accepted,
/// whose certificate's key is `tls_spki_hex`, signed by `root_secret`'s user
/// key. `request_json` is the `SealingKeyRequest` the client sent,
/// `response_json` the KMS host's `SealingKeyResponse`, `policy_json` the
/// `TrustPolicy` the client verified the KMS host by, and `deposit_json` the
/// cached key's `{ instance_id, data_disk_id, service }`, or `null` to
/// withdraw. Returns the `SealedCachedKey` as JSON, or throws, sealing
/// nothing, if the certificate's key didn't sign the response, or if the
/// KMS host would release a cached key by another log than the policy's.
// Exports keep `deposit`, the old word: the web app calls them by name.
#[wasm_bindgen]
pub fn seal_deposit(
    request_json: &str,
    response_json: &str,
    tls_spki_hex: &str,
    policy_json: &str,
    root_secret: &[u8],
    deposit_json: &str,
) -> Result<String, JsError> {
    let sealed = seal_deposit_with(
        &mut SysRng::new(),
        request_json,
        response_json,
        tls_spki_hex,
        policy_json,
        root_secret,
        deposit_json,
    )?;
    let sealed = serde_json::to_string(&sealed)
        .expect("SealedCachedKey serializes to JSON");
    Ok(sealed)
}

/// [`seal_deposit`] with `rng`.
pub fn seal_deposit_with(
    rng: &mut impl Crng,
    request_json: &str,
    response_json: &str,
    tls_spki_hex: &str,
    policy_json: &str,
    root_secret: &[u8],
    deposit_json: &str,
) -> Result<SealedCachedKey, Error> {
    let request = parse::<SealingKeyRequest>("key request", request_json)?;
    let response = parse::<SealingKeyResponse>("sealing key", response_json)?;
    let trusted = match parse::<TrustPolicy>("policy", policy_json)? {
        TrustPolicy::Log { policy, .. } => TargetPolicy::Log(policy),
        TrustPolicy::Fake => TargetPolicy::Fake,
        TrustPolicy::Manifest { .. } => return Err(Error::NotLogPolicy),
    };
    let host_pk = host_pk(tls_spki_hex)?;
    let root_secret = parse_root_secret(root_secret)?;
    let cached_key = cached_key(&root_secret, deposit_json)?;
    let user_key = root_secret.derive_user_key_pair();
    let sealed = response.seal(
        rng,
        &request,
        &host_pk,
        &trusted,
        &user_key,
        cached_key.as_ref(),
    )?;
    Ok(sealed)
}

/// Checks the KMS host's answer, `answer_json`, to the cached key
/// [`seal_deposit`] sealed with the same arguments: the KMS host signed it,
/// and holds that cached key, or none after a withdrawal. Returns the cached
/// key's `Option<CachedKeyState>` as JSON, or throws.
#[wasm_bindgen]
pub fn check_deposit(
    request_json: &str,
    response_json: &str,
    tls_spki_hex: &str,
    root_secret: &[u8],
    deposit_json: &str,
    answer_json: &str,
) -> Result<String, JsError> {
    let state = checked_deposit(
        request_json,
        response_json,
        tls_spki_hex,
        root_secret,
        deposit_json,
        answer_json,
    )?;
    let state = serde_json::to_string(&state)
        .expect("CachedKeyState serializes to JSON");
    Ok(state)
}

/// [`check_deposit`], unserialized.
pub fn checked_deposit(
    request_json: &str,
    response_json: &str,
    tls_spki_hex: &str,
    root_secret: &[u8],
    deposit_json: &str,
    answer_json: &str,
) -> Result<Option<CachedKeyState>, Error> {
    let request = parse::<SealingKeyRequest>("key request", request_json)?;
    let response = parse::<SealingKeyResponse>("sealing key", response_json)?;
    let answer = parse::<CachedKeyResponse>("cached key answer", answer_json)?;
    let host_pk = host_pk(tls_spki_hex)?;
    let root_secret = parse_root_secret(root_secret)?;
    let cached_key = cached_key(&root_secret, deposit_json)?;
    let state = response.check_answer(
        &request,
        &host_pk,
        &answer,
        cached_key.as_ref(),
    )?;
    Ok(state)
}

/// The `RecordsRequest` for `root_secret`'s user, for `nonce_hex`, the nonce
/// the client verified the KMS host with, as JSON.
#[wasm_bindgen]
pub fn sign_records(
    root_secret: &[u8],
    nonce_hex: &str,
) -> Result<String, JsError> {
    let request = records_request(root_secret, nonce_hex)?;
    let request = serde_json::to_string(&request)
        .expect("RecordsRequest serializes to JSON");
    Ok(request)
}

/// [`sign_records`], unserialized.
pub fn records_request(
    root_secret: &[u8],
    nonce_hex: &str,
) -> Result<RecordsRequest, Error> {
    let nonce = parse_nonce(nonce_hex)?;
    let user_key = parse_root_secret(root_secret)?.derive_user_key_pair();
    Ok(RecordsRequest::sign(&user_key, nonce))
}

/// Checks that the KMS host whose certificate's key is `tls_spki_hex`
/// signed `response_json`, its `RecordsResponse` to `request_json`. Returns
/// the `Records` as JSON, or throws.
#[wasm_bindgen]
pub fn check_records(
    request_json: &str,
    response_json: &str,
    tls_spki_hex: &str,
) -> Result<String, JsError> {
    let records = checked_records(request_json, response_json, tls_spki_hex)?;
    let records =
        serde_json::to_string(&records).expect("Records serialize to JSON");
    Ok(records)
}

/// [`check_records`], unserialized.
pub fn checked_records(
    request_json: &str,
    response_json: &str,
    tls_spki_hex: &str,
) -> Result<Records, Error> {
    let request = parse::<RecordsRequest>("records request", request_json)?;
    let response = parse::<RecordsResponse>("records", response_json)?;
    let host_pk = host_pk(tls_spki_hex)?;
    Ok(response.check(&request, &host_pk)?)
}

/// Follows `handoffs_json`, a KMS host's `Handoffs`, from the KMS host a
/// client pinned by `pinned_hex`, its [`Verified::cert_key`]. Returns the
/// KMS host the links lead to as the last names it, `{ cert_key, vm }` as
/// JSON, or `null` if they lead nowhere
/// (`lexe_cloud_core::kms::follow`). Throws if either is malformed.
#[wasm_bindgen]
pub fn follow(
    pinned_hex: &str,
    handoffs_json: &str,
) -> Result<String, JsError> {
    let reached = followed(pinned_hex, handoffs_json)?;
    let reached =
        serde_json::to_string(&reached).expect("KmsHostId serializes to JSON");
    Ok(reached)
}

/// [`follow`], unserialized.
pub fn followed(
    pinned_hex: &str,
    handoffs_json: &str,
) -> Result<Option<KmsHostId>, Error> {
    let pinned = pinned_hex
        .parse::<CertKey>()
        .map_err(|e| Error::Malformed("certificate key", e.to_string()))?;
    let handoffs = parse::<Handoffs>("handoffs", handoffs_json)?;
    Ok(kms::follow(&pinned, &handoffs.links))
}

/// `deposit_json`'s cached key, of `root_secret`'s host secret, or `None` for
/// a withdrawal.
fn cached_key(
    root_secret: &RootSecret,
    deposit_json: &str,
) -> Result<Option<CachedKey>, Error> {
    let terms = parse::<Option<CachedKeyTerms>>("cached key", deposit_json)?;
    Ok(terms.map(|terms| CachedKey {
        instance_id: terms.instance_id,
        data_disk_id: terms.data_disk_id,
        host_secret: root_secret.derive_host_secret(),
        service: terms.service,
    }))
}

fn parse<T: serde::de::DeserializeOwned>(
    what: &'static str,
    json: &str,
) -> Result<T, Error> {
    serde_json::from_str(json)
        .map_err(|e| Error::Malformed(what, e.to_string()))
}

/// The key in `tls_spki_hex`, a [`Verified::tls_spki`]: the SPKI's bit
/// string, the uncompressed point.
fn host_pk(tls_spki_hex: &str) -> Result<Vec<u8>, Error> {
    let malformed = |e: String| Error::Malformed("certificate key", e);
    let spki =
        hex::decode(tls_spki_hex).map_err(|e| malformed(e.to_string()))?;
    let spki = SubjectPublicKeyInfoRef::from_der(&spki)
        .map_err(|e| malformed(e.to_string()))?;
    Ok(spki.subject_public_key.raw_bytes().to_vec())
}

fn parse_root_secret(root_secret: &[u8]) -> Result<RootSecret, Error> {
    let root_secret = <[u8; 32]>::try_from(root_secret)
        .map_err(|e| Error::Malformed("root secret", e.to_string()))?;
    Ok(RootSecret::new(Secret::new(root_secret)))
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
        ids::ContainerId,
        kms::{HandoffLink, SealingKey},
        log::LogPolicy,
        provision::{DataDiskState, ProvisionKey},
        release::ReleaseManifest,
        session::HostSig,
    };
    use lexe_crypto::ed25519;
    use rcgen::{
        CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData,
    };
    use ring::{
        rand::SystemRandom,
        signature::{
            ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _,
        },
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

        let verified = verify_at(
            &doc,
            &nonce,
            &cert_der,
            fake,
            "null",
            Expect::AnyHost,
            now(),
        )
        .unwrap();
        assert_eq!(verified.platform, None);
        assert_eq!(verified.tls_spki, spki);
        // The point ends the SPKI, after the P-256 key's fixed prefix.
        assert_eq!(verified.cert_key.len(), 130);
        assert!(verified.cert_key.starts_with("04"));
        assert!(spki.ends_with(&verified.cert_key));

        // Nor is a role read from it, for a KMS host either.
        let kms = Expect::KmsHost;
        let verified =
            verify_at(&doc, &nonce, &cert_der, fake, "null", kms, now())
                .unwrap();
        assert_eq!(verified.role, None);

        let (other_cert, _) = hostd_cert();
        let err = verify_at(
            &doc,
            &nonce,
            &other_cert,
            fake,
            "null",
            Expect::AnyHost,
            now(),
        )
        .unwrap_err();
        assert!(
            matches!(err, Error::Untrusted(VerifyError::TlsCertMismatch)),
            "{err}"
        );
        let other_nonce = "08".repeat(32);
        let err = verify_at(
            &doc,
            &other_nonce,
            &cert_der,
            fake,
            "null",
            Expect::AnyHost,
            now(),
        )
        .unwrap_err();
        assert!(
            matches!(err, Error::Untrusted(VerifyError::NonceMismatch)),
            "{err}"
        );
    }

    #[test]
    fn only_the_same_wake_can_seal() {
        let root = [5; 32];
        let wake = DesktopWake {
            owner: parse_root_secret(&root).unwrap().derive_user_pk(),
            container_id: ContainerId::from_array([1; 16]),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
        };
        let nonce = Nonce::new([7; 32]);
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let cert = CertificateParams::default().self_signed(&key).unwrap();
        let cert = cert.der().as_ref();
        let signer = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &key.serialize_der(),
            &SystemRandom::new(),
        )
        .unwrap();
        let fake = r#"{"kind":"fake"}"#;
        let doc = fake_doc(cert);
        let check = |nonce, cert: &[u8], requirement| {
            check_at(
                &doc,
                nonce,
                cert,
                fake,
                "null",
                Target::Desktop(requirement),
                now(),
            )
        };
        let (other, _) = hostd_cert();
        for requirement in [
            Requirement::ModeOrLegacy,
            Requirement::Wake(wake, Policy::Compatible),
        ] {
            assert_eq!(
                check(nonce, cert, requirement).unwrap().admission,
                None
            );
            assert!(matches!(
                check(nonce, &other, requirement),
                Err(Error::Untrusted(VerifyError::TlsCertMismatch))
            ));
            assert!(matches!(
                check(Nonce::new([8; 32]), cert, requirement),
                Err(Error::Untrusted(VerifyError::NonceMismatch))
            ));
        }
        for requirement in
            [Requirement::Mode, Requirement::Wake(wake, Policy::Required)]
        {
            assert!(matches!(
                check(nonce, cert, requirement),
                Err(Error::Admission(desktop::Error::NotEnforcing))
            ));
        }

        // Two reports can answer the same challenge. Only one signed the key.
        let verify = |cert: &[u8]| {
            verify_desktop_wake(
                &fake_doc(cert),
                &nonce.to_string(),
                cert,
                fake,
                "null",
                &serde_json::to_string(&wake).unwrap(),
                false,
            )
            .unwrap()
        };
        let host = verify(cert);
        assert_eq!(host.owner(), wake.owner.to_string());
        let request = ProvisionKeyRequest::for_wake(wake, nonce);
        assert_eq!(
            host.key_request(),
            serde_json::to_string(&request).unwrap()
        );
        let issue = |request| {
            let key = ProvisionKey::new(
                &mut SysRng::new(),
                request,
                DataDiskState::Existing,
            );
            let response = key.response(host_sign(&signer, &key.transcript()));
            (key, serde_json::to_string(&response).unwrap())
        };
        let (key, response) = issue(request.clone());
        let sealed = host.seal(&response, &root, false).unwrap();
        let opened = key.open(&serde_json::from_str(&sealed).unwrap()).unwrap();
        assert_eq!(opened.wake(), wake);
        assert!(opened.expect_existing);
        assert!(matches!(
            host.seal_for(&response, &[6; 32], false),
            Err(Error::OwnerChanged)
        ));
        assert!(matches!(
            verify(&other).seal_for(&response, &root, false),
            Err(Error::Seal(SealError::BadSig))
        ));
        for changed in [
            ProvisionKeyRequest {
                container_id: ContainerId::from_array([9; 16]),
                ..request
            },
            ProvisionKeyRequest {
                instance_id: InstanceId::from_array([9; 16]),
                ..request
            },
            ProvisionKeyRequest {
                data_disk_id: DataDiskId::from_array([9; 16]),
                ..request
            },
            ProvisionKeyRequest {
                nonce: Nonce::new([9; 32]),
                ..request
            },
        ] {
            let (_, wrong) = issue(changed);
            assert!(matches!(
                host.seal_for(&wrong, &root, false),
                Err(Error::Seal(SealError::BadSig))
            ));
        }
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

        let err = verify_at(
            &doc,
            &nonce,
            &cert_der,
            &manifest,
            "null",
            Expect::AnyHost,
            now(),
        )
        .unwrap_err();
        assert!(matches!(err, Error::NoCollateral), "{err}");
        let err = verify_at(
            &doc,
            &nonce,
            &cert_der,
            &manifest,
            AZURE_COLLATERAL,
            Expect::AnyHost,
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
            Expect::AnyHost,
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
            Expect::AnyHost,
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
            container_id: ContainerId::from_array([1; 16]),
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
            let (request, response) = (&request, &response);
            seal_provision_with(
                rng,
                request,
                response,
                spki,
                root_secret,
                false,
            )
        };

        // A disk the host found with data is expected even by a client that
        // doesn't know it.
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

        // For a disk the host doesn't see yet, the client says whether it
        // expects data, so hostd formats a blank disk only for a new client.
        for expect_existing in [false, true] {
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
            let sealed = seal_provision_with(
                rng,
                &request,
                &response,
                &spki,
                &[5; 32],
                expect_existing,
            )
            .unwrap();
            let opened = key.open(&sealed).unwrap();
            assert_eq!(opened.expect_existing, expect_existing);
        }
    }

    /// hostd's signature with `signer` over `message`.
    fn host_sign(signer: &EcdsaKeyPair, message: &[u8]) -> HostSig {
        let sig = signer.sign(&SystemRandom::new(), message).unwrap();
        HostSig::try_from_slice(sig.as_ref()).unwrap()
    }

    /// The relay's policy for a host on a release in this log.
    fn log_policy(log_key: u64) -> (TargetPolicy, String) {
        let policy = LogPolicy {
            allow_debug: false,
            floor: None,
            log_key: *ed25519::KeyPair::for_test(log_key).public_key(),
            log_name: "example.com/releases".to_owned(),
            release_key: *ed25519::KeyPair::for_test(2).public_key(),
            witness_keys: Vec::new(),
            witness_threshold: 0,
        };
        // The KMS host's proof, which the policy check doesn't read.
        let note = "release\n\n— example.com/releases AAAAAAAA\n";
        let proof = serde_json::json!({
            "entry": note,
            "proof": { "leaf_index": 0, "hashes": [] },
            "checkpoint": note,
        });
        let relayed = serde_json::json!({
            "kind": "log",
            "policy": policy,
            "proof": proof,
            "revocations": [],
        });
        (TargetPolicy::Log(policy), relayed.to_string())
    }

    /// A cached key sealed here opens with the KMS host's key, as the owner's,
    /// and its answer checks; a withdrawal likewise. Not for a KMS host that
    /// releases by another log than the one the browser trusts hosts by.
    #[test]
    fn caches_with_the_verified_kms_host() {
        let (spki, signer) = hostd_key();
        let (policy, relayed) = log_policy(1);
        let root_secret = [5; 32];
        let owner = RootSecret::new(Secret::new(root_secret)).derive_user_pk();
        let request = SealingKeyRequest {
            owner,
            nonce: Nonce::new([4; 32]),
        };
        let cached_key = serde_json::json!({
            "instance_id": "02".repeat(16),
            "data_disk_id": "03".repeat(16),
            "service": { "name": "lexebot", "config": { "a": 1 } },
        })
        .to_string();

        for cached_key in [cached_key.as_str(), "null"] {
            let key =
                SealingKey::new(&mut SysRng::new(), request.clone(), &policy);
            let sig = host_sign(&signer, &key.transcript());
            let response = key.response(policy.clone(), sig);
            let request = serde_json::to_string(&request).unwrap();
            let response = serde_json::to_string(&response).unwrap();
            let rng = &mut SysRng::new();
            let sealed = seal_deposit_with(
                rng,
                &request,
                &response,
                &spki,
                &relayed,
                &root_secret,
                cached_key,
            )
            .unwrap();

            let transcript = key.transcript();
            let opened = key.open(&sealed).unwrap();
            let state = opened.as_ref().map(|opened| CachedKeyState {
                instance_id: opened.instance_id,
                data_disk_id: opened.data_disk_id,
                service: opened.service.as_ref().map(|s| s.name().to_owned()),
                cached_at: 1,
                expires_at: 2,
            });
            let state = serde_json::to_string(&state).unwrap();
            let message =
                CachedKeyResponse::signed_message(&transcript, &state);
            let answer = CachedKeyResponse {
                sig: host_sign(&signer, &message),
                state: state.clone(),
            };
            let answer = serde_json::to_string(&answer).unwrap();
            let checked = checked_deposit(
                &request,
                &response,
                &spki,
                &root_secret,
                cached_key,
                &answer,
            );
            let checked = serde_json::to_string(&checked.unwrap()).unwrap();
            assert_eq!(checked, state);
        }

        let key = SealingKey::new(&mut SysRng::new(), request.clone(), &policy);
        let sig = host_sign(&signer, &key.transcript());
        let response = key.response(policy, sig);
        let request = serde_json::to_string(&request).unwrap();
        let response = serde_json::to_string(&response).unwrap();
        let (_, other_log) = log_policy(9);
        let seal = |relayed: &str| {
            let rng = &mut SysRng::new();
            let root_secret = &root_secret;
            seal_deposit_with(
                rng,
                &request,
                &response,
                &spki,
                relayed,
                root_secret,
                &cached_key,
            )
        };
        let err = seal(&other_log).unwrap_err();
        assert!(matches!(err, Error::Cache(CacheError::OtherPolicy)));
        let err = seal(r#"{"kind": "fake"}"#).unwrap_err();
        assert!(matches!(err, Error::Cache(CacheError::OtherPolicy)));
        let manifest = serde_json::to_string(&TrustPolicy::Manifest {
            manifest: ReleaseManifest::default(),
            allow_debug: false,
        })
        .unwrap();
        let err = seal(&manifest).unwrap_err();
        assert!(matches!(err, Error::NotLogPolicy), "{err}");
    }

    /// A records request signed here verifies as the owner's, and only the
    /// KMS host's answer to it checks.
    #[test]
    fn reads_records_from_the_verified_kms_host() {
        let (spki, signer) = hostd_key();
        let parsed = records_request(&[5; 32], &"04".repeat(32)).unwrap();
        parsed.verify().unwrap();
        let request = serde_json::to_string(&parsed).unwrap();

        let records = serde_json::to_string(&Records::default()).unwrap();
        let message = RecordsResponse::signed_message(&parsed, &records);
        let response = RecordsResponse {
            sig: host_sign(&signer, &message),
            records: records.clone(),
        };
        let response = serde_json::to_string(&response).unwrap();
        let checked = checked_records(&request, &response, &spki).unwrap();
        assert_eq!(checked, Records::default());

        let (other_spki, _) = hostd_key();
        let err = checked_records(&request, &response, &other_spki);
        assert!(matches!(err, Err(Error::Records(RecordsError::BadSig))));
    }

    /// The web client follows a KMS host's links from its pin, by the
    /// certificate key [`verify`] reports, to the host the last link names.
    #[test]
    fn follows_handoffs_from_the_pin() {
        let hosts = [hostd_key().1, hostd_key().1, hostd_key().1];
        let cert_key = |signer: &EcdsaKeyPair| {
            CertKey::try_from_slice(signer.public_key().as_ref()).unwrap()
        };
        let link = |from: &EcdsaKeyPair, to: &EcdsaKeyPair| {
            let to = KmsHostId {
                cert_key: cert_key(to),
                vm: Sha256Digest::new([3; 32]),
            };
            let message = HandoffLink::signed_message(&cert_key(from), &to, 9);
            HandoffLink {
                from: cert_key(from),
                to,
                at: 9,
                sig: host_sign(from, &message),
            }
        };
        let handoffs = Handoffs {
            links: vec![link(&hosts[0], &hosts[1]), link(&hosts[1], &hosts[2])],
        };
        let handoffs = serde_json::to_string(&handoffs).unwrap();
        let pin = cert_key(&hosts[0]).to_string();

        let reached = followed(&pin, &handoffs).unwrap().unwrap();
        assert_eq!(reached.cert_key, cert_key(&hosts[2]));
        let json = follow(&pin, &handoffs).unwrap();
        assert_eq!(json, serde_json::to_string(&reached).unwrap());
        let none = r#"{"links": []}"#;
        assert_eq!(followed(&pin, none).unwrap(), None);
        assert_eq!(follow(&pin, none).unwrap(), "null");
        let err = followed("04ab", &handoffs).unwrap_err();
        assert!(matches!(err, Error::Malformed("certificate key", _)));
        let err = followed(&pin, "[]").unwrap_err();
        assert!(matches!(err, Error::Malformed("handoffs", _)));
    }
}
