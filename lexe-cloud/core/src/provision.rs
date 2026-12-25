//! Provisioning through the control plane's relay: how a web client, which
//! cannot pin hostd's self-signed certificate, still gives a host the user's
//! host secret, which the relay never sees. The CLI provisions over attested
//! TLS instead (`POST /provision`).
//!
//! 1. The client verifies the host's attestation document for a fresh nonce,
//!    which binds the certificate hostd presents, and so its P-256 key, as for
//!    a desktop session ([`session`](crate::session)).
//! 2. It asks hostd for a key to provision the desktop's ids with
//!    ([`ProvisionKeyRequest`]). hostd answers with a fresh, single-use HPKE
//!    key and what provisioning would do with the data disk, signed with the
//!    certificate's key over the [`transcript`] ([`ProvisionKeyResponse`]).
//! 3. The client checks the signature and seals a [`ProvisionRequest`] for the
//!    same ids to the key, with the transcript as HPKE `info`
//!    ([`SealedProvisionRequest`]). hostd opens it with the key, which it uses
//!    once, and provisions as for `POST /provision`.
//!
//! A home awake without its desktop ([`ServiceOnlyRequest`]) is provisioned
//! the same way, and only so, with its own types: [`ServiceOnlyKeyRequest`],
//! [`ServiceOnlyKeyResponse`] and [`SealedServiceOnlyRequest`], over the
//! [`service_only_transcript`]. Its domain is not [`transcript`]'s, so no key
//! or signature hostd issues for one kind of request serves the other.
//!
//! HPKE is [`lexe_crypto::hpke`]: RFC 9180 single-shot base mode,
//! DHKEM(X25519, HKDF-SHA256), HKDF-SHA256, ChaCha20-Poly1305.
//! [`ProvisionKeyResponse::seal`] is the client's half and [`ProvisionKey`]
//! hostd's, so that the browser (through `lexe-cloud-wasm`) and hostd's tests
//! share one implementation; [`ServiceOnlyKeyResponse::seal`] and
//! [`ServiceOnlyKey`] likewise for a home awake without its desktop.

use lexe_byte_array::ByteArray;
use lexe_crypto::{hpke, rng::Crng};
use lexe_serde::hexstr_or_bytes;
use secrecy::{ExposeSecret, SecretVec};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    admission::DesktopWake,
    attest::Nonce,
    hostd_api::{ProvisionRequest, ServiceOnlyRequest},
    ids::{ContainerId, DataDiskId, InstanceId, ServiceOnlyId},
    keys::secret_json,
    session::HostSig,
};

/// `POST /provision/key` on hostd: a key to seal a [`ProvisionRequest`] for
/// these ids to.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProvisionKeyRequest {
    #[serde(rename = "tenant_id")]
    pub container_id: ContainerId,
    pub instance_id: InstanceId,
    pub data_disk_id: DataDiskId,
    /// The nonce the client verified the host's attestation document with.
    pub nonce: Nonce,
}

/// hostd's answer to a [`ProvisionKeyRequest`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProvisionKeyResponse {
    /// Opens one [`SealedProvisionRequest`] for the request's container,
    /// within a minute.
    pub provision_pk: hpke::PublicKey,
    pub data_disk: DataDiskState,
    /// Over the [`transcript`], by the key of the attested certificate.
    pub sig: HostSig,
}

/// What provisioning would do with the request's data disk.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataDiskState {
    /// Open the attached disk labelled with its id, or the running container's.
    Existing,
    /// Format the blank disk attached for it into a new, empty home, or this
    /// wake did already.
    Blank,
    /// Wait for it: no disk labelled with its id or attached for it yet.
    Absent,
}

/// `POST /provision/sealed` on hostd: a [`ProvisionRequest`], as JSON,
/// sealed to the container's provision key.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SealedProvisionRequest {
    /// Whose provision key opens `sealed`.
    #[serde(rename = "tenant_id")]
    pub container_id: ContainerId,
    /// HPKE's `enc || ct`. Hex.
    #[serde(with = "hexstr_or_bytes")]
    pub sealed: Vec<u8>,
}

/// `POST /service-only/provision/key` on hostd: a key to seal a
/// [`ServiceOnlyRequest`] for home `id` to.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ServiceOnlyKeyRequest {
    pub id: ServiceOnlyId,
    /// The nonce the client verified the host's attestation document with.
    pub nonce: Nonce,
}

/// hostd's answer to a [`ServiceOnlyKeyRequest`].
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ServiceOnlyKeyResponse {
    /// Opens one [`SealedServiceOnlyRequest`] for the request's home, within
    /// a minute.
    pub provision_pk: hpke::PublicKey,
    /// Over the [`service_only_transcript`], by the key of the attested
    /// certificate.
    pub sig: HostSig,
}

/// `POST /service-only/provision/sealed` on hostd: a [`ServiceOnlyRequest`],
/// as JSON, sealed to the home's provision key.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SealedServiceOnlyRequest {
    /// Whose provision key opens `sealed`.
    pub id: ServiceOnlyId,
    /// HPKE's `enc || ct`. Hex.
    #[serde(with = "hexstr_or_bytes")]
    pub sealed: Vec<u8>,
}

/// hostd's single-use key for one [`ProvisionKeyRequest`].
#[derive(Debug)]
pub struct ProvisionKey {
    request: ProvisionKeyRequest,
    data_disk: DataDiskState,
    key_pair: hpke::KeyPair,
}

/// hostd's single-use key for one [`ServiceOnlyKeyRequest`].
#[derive(Debug)]
pub struct ServiceOnlyKey {
    request: ServiceOnlyKeyRequest,
    key_pair: hpke::KeyPair,
}

/// Why the client didn't seal a provision request.
#[derive(Debug, thiserror::Error)]
pub enum SealError {
    #[error("The host's provision key signature does not verify")]
    BadSig,
    #[error("The provision request is not for the key request's ids")]
    OtherIds,
    #[error("Failed to seal the provision request: {0}")]
    Hpke(#[from] hpke::Error),
}

/// Why hostd refused a sealed provision request.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("The provision key is for another container")]
    OtherContainer,
    #[error("The sealed request does not open with the provision key")]
    Hpke(#[from] hpke::Error),
    /// Without serde's message, which may quote the request.
    #[error("Malformed provision request")]
    Malformed,
    #[error("The sealed request is not for the provision key's ids")]
    OtherIds,
}

/// What hostd signs and the client seals with as HPKE `info`: the domain,
/// the attestation nonce, the container, instance and data disk ids, the
/// provision key, and what provisioning would do with the data disk (one
/// byte: 0 existing, 1 blank, 2 absent). Every field has a fixed length.
pub fn transcript(
    request: &ProvisionKeyRequest,
    provision_pk: &hpke::PublicKey,
    data_disk: DataDiskState,
) -> Vec<u8> {
    const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud provision v1";
    let data_disk = match data_disk {
        DataDiskState::Existing => 0u8,
        DataDiskState::Blank => 1u8,
        DataDiskState::Absent => 2u8,
    };
    [
        DOMAIN_SEPARATOR,
        request.nonce.as_slice(),
        request.container_id.as_slice(),
        request.instance_id.as_slice(),
        request.data_disk_id.as_slice(),
        provision_pk.as_slice(),
        &[data_disk],
    ]
    .concat()
}

/// What hostd signs for a home awake without its desktop, and the client
/// seals with as HPKE `info`: the domain, the attestation nonce, the home's
/// id and the provision key. Every field has a fixed length.
pub fn service_only_transcript(
    request: &ServiceOnlyKeyRequest,
    provision_pk: &hpke::PublicKey,
) -> Vec<u8> {
    const DOMAIN_SEPARATOR: &[u8] = b"lexe.cloud service-only provision v1";
    [
        DOMAIN_SEPARATOR,
        request.nonce.as_slice(),
        request.id.as_slice(),
        provision_pk.as_slice(),
    ]
    .concat()
}

/// `value`'s JSON, sealed to `provision_pk` with `transcript` as `info`.
fn seal_json(
    rng: &mut impl Crng,
    provision_pk: &hpke::PublicKey,
    transcript: &[u8],
    value: &impl Serialize,
) -> Result<Vec<u8>, SealError> {
    let plaintext = secret_json(value);
    let sealed =
        provision_pk.seal(rng, transcript, &[], plaintext.expose_secret())?;
    Ok(sealed)
}

/// Opens `sealed` with `key_pair` for `transcript`, as `T`'s JSON.
fn open_json<T: DeserializeOwned>(
    key_pair: &hpke::KeyPair,
    transcript: &[u8],
    sealed: &[u8],
) -> Result<T, OpenError> {
    let plaintext = SecretVec::new(key_pair.open(transcript, &[], sealed)?);
    serde_json::from_slice::<T>(plaintext.expose_secret())
        .map_err(|_| OpenError::Malformed)
}

impl ProvisionKeyResponse {
    /// The client's half: checks that `host_pk`, the attested certificate's
    /// key (an uncompressed SEC1 P-256 point), signed this answer to
    /// `request`, then seals `provision`, which must be for `request`'s ids,
    /// to the provision key. It expects an existing data disk if hostd found
    /// one, so that hostd never formats a blank disk in its place; for an
    /// absent one, `provision` says whether to.
    pub fn seal(
        &self,
        rng: &mut impl Crng,
        request: &ProvisionKeyRequest,
        host_pk: &[u8],
        mut provision: ProvisionRequest,
    ) -> Result<SealedProvisionRequest, SealError> {
        let transcript =
            transcript(request, &self.provision_pk, self.data_disk);
        self.sig
            .verify(host_pk, &transcript)
            .map_err(|_| SealError::BadSig)?;
        if !request.has_ids_of(&provision) {
            return Err(SealError::OtherIds);
        }

        provision.expect_existing |= self.data_disk == DataDiskState::Existing;
        let sealed =
            seal_json(rng, &self.provision_pk, &transcript, &provision)?;
        Ok(SealedProvisionRequest {
            container_id: request.container_id,
            sealed,
        })
    }
}

impl ServiceOnlyKeyResponse {
    /// The client's half: checks that `host_pk`, the attested certificate's
    /// key (an uncompressed SEC1 P-256 point), signed this answer to
    /// `request`, then seals `provision`, which must be for `request`'s
    /// home, to the provision key.
    pub fn seal(
        &self,
        rng: &mut impl Crng,
        request: &ServiceOnlyKeyRequest,
        host_pk: &[u8],
        provision: ServiceOnlyRequest,
    ) -> Result<SealedServiceOnlyRequest, SealError> {
        let transcript = service_only_transcript(request, &self.provision_pk);
        self.sig
            .verify(host_pk, &transcript)
            .map_err(|_| SealError::BadSig)?;
        if *provision.id() != request.id {
            return Err(SealError::OtherIds);
        }

        let sealed =
            seal_json(rng, &self.provision_pk, &transcript, &provision)?;
        Ok(SealedServiceOnlyRequest {
            id: request.id,
            sealed,
        })
    }
}

impl ProvisionKey {
    /// A fresh key for `request`, for provisioning that would find
    /// `data_disk`.
    pub fn new(
        rng: &mut impl Crng,
        request: ProvisionKeyRequest,
        data_disk: DataDiskState,
    ) -> Self {
        Self {
            request,
            data_disk,
            key_pair: hpke::KeyPair::from_rng(rng),
        }
    }

    pub fn request(&self) -> &ProvisionKeyRequest {
        &self.request
    }

    /// What the certificate's key signs for this key.
    pub fn transcript(&self) -> Vec<u8> {
        transcript(&self.request, self.key_pair.public_key(), self.data_disk)
    }

    /// hostd's answer, with `sig` over the [`Self::transcript`].
    pub fn response(&self, sig: HostSig) -> ProvisionKeyResponse {
        ProvisionKeyResponse {
            provision_pk: *self.key_pair.public_key(),
            data_disk: self.data_disk,
            sig,
        }
    }

    /// hostd's half: opens `sealed`, which must be a [`ProvisionRequest`]
    /// for this key's ids. Consumes the key, which opens one request.
    pub fn open(
        self,
        sealed: &SealedProvisionRequest,
    ) -> Result<ProvisionRequest, OpenError> {
        if sealed.container_id != self.request.container_id {
            return Err(OpenError::OtherContainer);
        }
        let provision = open_json::<ProvisionRequest>(
            &self.key_pair,
            &self.transcript(),
            &sealed.sealed,
        )?;

        if !self.request.has_ids_of(&provision) {
            return Err(OpenError::OtherIds);
        }
        Ok(provision)
    }
}

impl ServiceOnlyKey {
    /// A fresh key for `request`.
    pub fn new(rng: &mut impl Crng, request: ServiceOnlyKeyRequest) -> Self {
        Self {
            request,
            key_pair: hpke::KeyPair::from_rng(rng),
        }
    }

    pub fn request(&self) -> &ServiceOnlyKeyRequest {
        &self.request
    }

    /// What the certificate's key signs for this key.
    pub fn transcript(&self) -> Vec<u8> {
        service_only_transcript(&self.request, self.key_pair.public_key())
    }

    /// hostd's answer, with `sig` over the [`Self::transcript`].
    pub fn response(&self, sig: HostSig) -> ServiceOnlyKeyResponse {
        ServiceOnlyKeyResponse {
            provision_pk: *self.key_pair.public_key(),
            sig,
        }
    }

    /// hostd's half: opens `sealed`, which must be a [`ServiceOnlyRequest`]
    /// for this key's home. Consumes the key, which opens one request.
    pub fn open(
        self,
        sealed: &SealedServiceOnlyRequest,
    ) -> Result<ServiceOnlyRequest, OpenError> {
        if sealed.id != self.request.id {
            return Err(OpenError::OtherIds);
        }
        let provision = open_json::<ServiceOnlyRequest>(
            &self.key_pair,
            &self.transcript(),
            &sealed.sealed,
        )?;

        if *provision.id() != self.request.id {
            return Err(OpenError::OtherIds);
        }
        Ok(provision)
    }
}

impl ProvisionKeyRequest {
    /// Ask the attested host for this wake's key. The owner is checked
    /// separately against the reservation and the sealed request.
    pub fn for_wake(wake: DesktopWake, nonce: Nonce) -> Self {
        Self {
            container_id: wake.container_id,
            instance_id: wake.instance_id,
            data_disk_id: wake.data_disk_id,
            nonce,
        }
    }

    /// Whether `provision` is for this request's container, instance and data
    /// disk.
    fn has_ids_of(&self, provision: &ProvisionRequest) -> bool {
        provision.container_id == self.container_id
            && provision.instance_id == self.instance_id
            && provision.data_disk_id == self.data_disk_id
    }
}

#[cfg(test)]
mod test {
    use lexe_crypto::rng::SysRng;
    use lexe_hex::hex;
    use ring::{
        rand::SystemRandom,
        signature::{
            ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _,
        },
    };
    use secrecy::Secret;

    use super::*;
    use crate::{hostd_api::ContainerService, keys::RootSecret};

    fn request() -> ProvisionKeyRequest {
        ProvisionKeyRequest {
            container_id: ContainerId::from_array([1; 16]),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            nonce: Nonce::new([4; 32]),
        }
    }

    fn root_secret() -> RootSecret {
        RootSecret::new(Secret::new([5; 32]))
    }

    /// The client's provision request for [`request`]'s ids.
    fn provision() -> ProvisionRequest {
        let ids = request();
        ProvisionRequest::new(
            ids.container_id,
            ids.instance_id,
            ids.data_disk_id,
            &root_secret(),
        )
    }

    /// hostd's certificate key.
    struct Host {
        key: EcdsaKeyPair,
        rng: SystemRandom,
    }

    impl Host {
        fn new() -> Self {
            let rng = SystemRandom::new();
            let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
            let pkcs8 = EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
            let key =
                EcdsaKeyPair::from_pkcs8(alg, pkcs8.as_ref(), &rng).unwrap();
            Self { key, rng }
        }

        fn pk(&self) -> &[u8] {
            self.key.public_key().as_ref()
        }

        fn sign(&self, message: &[u8]) -> HostSig {
            let sig = self.key.sign(&self.rng, message).unwrap();
            HostSig::try_from_slice(sig.as_ref()).unwrap()
        }

        /// A key for a service-only `request`, and hostd's signed answer.
        fn issue_service_only(
            &self,
            request: ServiceOnlyKeyRequest,
        ) -> (ServiceOnlyKey, ServiceOnlyKeyResponse) {
            let key = ServiceOnlyKey::new(&mut SysRng::new(), request);
            let response = key.response(self.sign(&key.transcript()));
            (key, response)
        }

        /// A key for `request`, and hostd's signed answer.
        fn issue(
            &self,
            request: ProvisionKeyRequest,
            data_disk: DataDiskState,
        ) -> (ProvisionKey, ProvisionKeyResponse) {
            let key = ProvisionKey::new(&mut SysRng::new(), request, data_disk);
            let response = key.response(self.sign(&key.transcript()));
            (key, response)
        }
    }

    fn seal(
        host: &Host,
        response: &ProvisionKeyResponse,
    ) -> Result<SealedProvisionRequest, SealError> {
        response.seal(&mut SysRng::new(), &request(), host.pk(), provision())
    }

    fn service_only_request() -> ServiceOnlyKeyRequest {
        ServiceOnlyKeyRequest {
            id: ServiceOnlyId::from_array([1; 16]),
            nonce: Nonce::new([4; 32]),
        }
    }

    /// The device's request for [`service_only_request`]'s home.
    fn service_only_provision() -> ServiceOnlyRequest {
        let service = ContainerService::new(
            "lexe-bot".to_owned(),
            serde_json::Value::Null,
        )
        .unwrap();
        let host_secret = root_secret().derive_host_secret();
        ServiceOnlyRequest::new(
            service_only_request().id,
            service,
            &host_secret,
        )
    }

    fn seal_service_only(
        host: &Host,
        response: &ServiceOnlyKeyResponse,
    ) -> Result<SealedServiceOnlyRequest, SealError> {
        response.seal(
            &mut SysRng::new(),
            &service_only_request(),
            host.pk(),
            service_only_provision(),
        )
    }

    /// Pins the wire format, which the relay and the web client read.
    #[test]
    fn provision_json_snapshots() {
        let json = serde_json::json!({
            "tenant_id": "01".repeat(16),
            "instance_id": "02".repeat(16),
            "data_disk_id": "03".repeat(16),
            "nonce": "04".repeat(32),
        });
        assert_eq!(serde_json::to_value(request()).unwrap(), json);
        let parsed = serde_json::from_value::<ProvisionKeyRequest>(json);
        assert_eq!(parsed.unwrap(), request());

        let response = ProvisionKeyResponse {
            provision_pk: hpke::PublicKey::from_array([6; 32]),
            data_disk: DataDiskState::Blank,
            sig: HostSig::new([7; 64]),
        };
        let json = serde_json::json!({
            "provision_pk": "06".repeat(32),
            "data_disk": "blank",
            "sig": "07".repeat(64),
        });
        assert_eq!(serde_json::to_value(&response).unwrap(), json);
        let parsed = serde_json::from_value::<ProvisionKeyResponse>(json);
        assert_eq!(parsed.unwrap(), response);
        let existing = serde_json::to_value(DataDiskState::Existing).unwrap();
        assert_eq!(existing, serde_json::json!("existing"));
        let absent = serde_json::to_value(DataDiskState::Absent).unwrap();
        assert_eq!(absent, serde_json::json!("absent"));

        let sealed = SealedProvisionRequest {
            container_id: ContainerId::from_array([1; 16]),
            sealed: vec![8; 3],
        };
        let json = serde_json::json!({
            "tenant_id": "01".repeat(16),
            "sealed": "080808",
        });
        assert_eq!(serde_json::to_value(&sealed).unwrap(), json);
        let parsed = serde_json::from_value::<SealedProvisionRequest>(json);
        assert_eq!(parsed.unwrap(), sealed);
    }

    /// Pins the wire format, which the relay and the device read.
    #[test]
    fn service_only_json_snapshots() {
        let json = serde_json::json!({
            "id": "01".repeat(16),
            "nonce": "04".repeat(32),
        });
        assert_eq!(serde_json::to_value(service_only_request()).unwrap(), json);
        let parsed = serde_json::from_value::<ServiceOnlyKeyRequest>(json);
        assert_eq!(parsed.unwrap(), service_only_request());

        let response = ServiceOnlyKeyResponse {
            provision_pk: hpke::PublicKey::from_array([6; 32]),
            sig: HostSig::new([7; 64]),
        };
        let json = serde_json::json!({
            "provision_pk": "06".repeat(32),
            "sig": "07".repeat(64),
        });
        assert_eq!(serde_json::to_value(&response).unwrap(), json);
        let parsed = serde_json::from_value::<ServiceOnlyKeyResponse>(json);
        assert_eq!(parsed.unwrap(), response);

        let sealed = SealedServiceOnlyRequest {
            id: ServiceOnlyId::from_array([1; 16]),
            sealed: vec![8; 3],
        };
        let json = serde_json::json!({
            "id": "01".repeat(16),
            "sealed": "080808",
        });
        assert_eq!(serde_json::to_value(&sealed).unwrap(), json);
        let parsed = serde_json::from_value::<SealedServiceOnlyRequest>(json);
        assert_eq!(parsed.unwrap(), sealed);
    }

    /// Pins the service-only transcript, which hostd signs and both ends
    /// seal with.
    #[test]
    fn service_only_transcript_snapshot() {
        let pk = hpke::PublicKey::from_array([6; 32]);
        let expected = [
            b"lexe.cloud service-only provision v1".as_slice(),
            &[4; 32],
            &[1; 16],
            &[6; 32],
        ]
        .concat();
        let transcript = service_only_transcript(&service_only_request(), &pk);
        assert_eq!(transcript, expected);
    }

    /// Pins the transcript, which hostd signs and both ends seal with.
    #[test]
    fn transcript_snapshot() {
        let pk = hpke::PublicKey::from_array([6; 32]);
        let expected = [
            b"lexe.cloud provision v1".as_slice(),
            &[4; 32],
            &[1; 16],
            &[2; 16],
            &[3; 16],
            &[6; 32],
            &[1],
        ]
        .concat();
        assert_eq!(transcript(&request(), &pk, DataDiskState::Blank), expected);
        let existing = transcript(&request(), &pk, DataDiskState::Existing);
        assert_eq!(existing.last(), Some(&0));
        let absent = transcript(&request(), &pk, DataDiskState::Absent);
        assert_eq!(absent.last(), Some(&2));
        assert_eq!(absent[..absent.len() - 1], expected[..expected.len() - 1]);
        assert_eq!(
            hex::encode(&existing[..23]),
            hex::encode(b"lexe.cloud provision v1"),
        );
    }

    /// The client's half seals what hostd's half opens, expecting an
    /// existing data disk exactly when hostd found one.
    #[test]
    fn sealed_requests_open_with_their_key() {
        let host = Host::new();
        let states = [
            DataDiskState::Existing,
            DataDiskState::Blank,
            DataDiskState::Absent,
        ];
        for data_disk in states {
            let (key, response) = host.issue(request(), data_disk);
            let sealed = seal(&host, &response).unwrap();
            let opened = key.open(&sealed).unwrap();

            assert_eq!(opened.container_id, request().container_id);
            assert_eq!(opened.instance_id, request().instance_id);
            assert_eq!(opened.data_disk_id, request().data_disk_id);
            let expect_existing = data_disk == DataDiskState::Existing;
            assert_eq!(opened.expect_existing, expect_existing);
            assert_eq!(opened.owner, root_secret().derive_user_pk());
            assert_eq!(
                opened.host_secret.expose_secret(),
                root_secret().derive_host_secret().expose_secret(),
            );
        }
    }

    /// The client seals only a request for the ids it asked a key for.
    #[test]
    fn the_client_seals_only_its_keys_ids() {
        let host = Host::new();
        let (_, response) = host.issue(request(), DataDiskState::Existing);
        let other = ProvisionRequest {
            data_disk_id: DataDiskId::from_array([9; 16]),
            ..provision()
        };
        let rng = &mut SysRng::new();
        let err = response
            .seal(rng, &request(), host.pk(), other)
            .unwrap_err();
        assert!(matches!(err, SealError::OtherIds), "{err}");
    }

    /// A changed nonce, id, key or data disk, or another host's signature,
    /// fails the client's check of the signature.
    #[test]
    fn the_client_checks_the_signed_transcript() {
        let host = Host::new();
        let (_, response) = host.issue(request(), DataDiskState::Existing);
        seal(&host, &response).unwrap();

        let other_host = Host::new();
        let (_, forged) = other_host.issue(request(), DataDiskState::Existing);
        let err = seal(&host, &forged).unwrap_err();
        assert!(matches!(err, SealError::BadSig), "{err}");

        let mut other_key = response.clone();
        other_key.provision_pk =
            *hpke::KeyPair::from_rng(&mut SysRng::new()).public_key();
        let mut blank = response.clone();
        blank.data_disk = DataDiskState::Blank;
        let mut absent = response.clone();
        absent.data_disk = DataDiskState::Absent;
        for tampered in [other_key, blank, absent] {
            let err = seal(&host, &tampered).unwrap_err();
            assert!(matches!(err, SealError::BadSig), "{err}");
        }

        // Signed for other ids or another nonce.
        let others = [
            ProvisionKeyRequest {
                nonce: Nonce::new([9; 32]),
                ..request()
            },
            ProvisionKeyRequest {
                container_id: ContainerId::from_array([9; 16]),
                ..request()
            },
            ProvisionKeyRequest {
                instance_id: InstanceId::from_array([9; 16]),
                ..request()
            },
            ProvisionKeyRequest {
                data_disk_id: DataDiskId::from_array([9; 16]),
                ..request()
            },
        ];
        for other in others {
            let (_, response) = host.issue(other, DataDiskState::Existing);
            let err = seal(&host, &response).unwrap_err();
            assert!(matches!(err, SealError::BadSig), "{err}");
        }
    }

    /// hostd opens only what was sealed to its key for its transcript and
    /// ids.
    #[test]
    fn hostd_opens_only_its_own_requests() {
        let host = Host::new();
        let (key, response) = host.issue(request(), DataDiskState::Existing);
        let sealed = seal(&host, &response).unwrap();

        // Another key, or the same one for another data disk state.
        let (other, _) = host.issue(request(), DataDiskState::Existing);
        let err = other.open(&sealed).unwrap_err();
        assert!(matches!(err, OpenError::Hpke(_)), "{err}");
        let blank = ProvisionKey {
            data_disk: DataDiskState::Blank,
            ..key
        };
        let err = blank.open(&sealed).unwrap_err();
        assert!(matches!(err, OpenError::Hpke(_)), "{err}");

        // Named for another container, or tampered with.
        let (key, response) = host.issue(request(), DataDiskState::Existing);
        let mut other_container = seal(&host, &response).unwrap();
        other_container.container_id = ContainerId::from_array([9; 16]);
        let err = key.open(&other_container).unwrap_err();
        assert!(matches!(err, OpenError::OtherContainer), "{err}");
        let (key, response) = host.issue(request(), DataDiskState::Existing);
        let mut tampered = seal(&host, &response).unwrap();
        tampered.sealed[40] ^= 1;
        let err = key.open(&tampered).unwrap_err();
        assert!(matches!(err, OpenError::Hpke(_)), "{err}");
    }

    /// The device's half seals what hostd's half opens, with the service's
    /// secret and never the host secret.
    #[test]
    fn service_only_requests_open_with_their_key() {
        let host = Host::new();
        let (key, response) = host.issue_service_only(service_only_request());
        let sealed = seal_service_only(&host, &response).unwrap();
        assert_eq!(sealed.id, service_only_request().id);
        let opened = key.open(&sealed).unwrap();

        assert_eq!(opened.id(), &service_only_request().id);
        assert_eq!(opened.service().name(), "lexe-bot");
        let host_secret = root_secret().derive_host_secret();
        let secret = host_secret.derive_service_secret("lexe-bot");
        assert_eq!(
            opened.service_secret().expose_secret(),
            secret.expose_secret(),
        );
    }

    /// The device seals only for the home it asked a key for, and only an
    /// answer the attested key signed for its nonce, home and key.
    #[test]
    fn the_device_checks_service_only_keys() {
        let host = Host::new();
        let (_, response) = host.issue_service_only(service_only_request());
        let other_home = ServiceOnlyKeyRequest {
            id: ServiceOnlyId::from_array([9; 16]),
            ..service_only_request()
        };
        let rng = &mut SysRng::new();
        let err = response
            .seal(rng, &other_home, host.pk(), service_only_provision())
            .unwrap_err();
        // Signed for the other home's request, so the signature fails first.
        assert!(matches!(err, SealError::BadSig), "{err}");
        let (_, other_response) = host.issue_service_only(other_home.clone());
        let err = other_response
            .seal(rng, &other_home, host.pk(), service_only_provision())
            .unwrap_err();
        assert!(matches!(err, SealError::OtherIds), "{err}");

        let other_host = Host::new();
        let (_, forged) = other_host.issue_service_only(service_only_request());
        let err = seal_service_only(&host, &forged).unwrap_err();
        assert!(matches!(err, SealError::BadSig), "{err}");
        let mut other_key = response.clone();
        other_key.provision_pk =
            *hpke::KeyPair::from_rng(&mut SysRng::new()).public_key();
        let err = seal_service_only(&host, &other_key).unwrap_err();
        assert!(matches!(err, SealError::BadSig), "{err}");
        let other_nonce = ServiceOnlyKeyRequest {
            nonce: Nonce::new([9; 32]),
            ..service_only_request()
        };
        let (_, response) = host.issue_service_only(other_nonce);
        let err = seal_service_only(&host, &response).unwrap_err();
        assert!(matches!(err, SealError::BadSig), "{err}");
    }

    /// hostd opens only what was sealed to its key, for its home.
    #[test]
    fn hostd_opens_only_its_own_service_only_requests() {
        let host = Host::new();
        let (key, response) = host.issue_service_only(service_only_request());
        let sealed = seal_service_only(&host, &response).unwrap();
        let (other, _) = host.issue_service_only(service_only_request());
        let err = other.open(&sealed).unwrap_err();
        assert!(matches!(err, OpenError::Hpke(_)), "{err}");

        let mut other_home = sealed.clone();
        other_home.id = ServiceOnlyId::from_array([9; 16]);
        let err = key.open(&other_home).unwrap_err();
        assert!(matches!(err, OpenError::OtherIds), "{err}");

        let (key, response) = host.issue_service_only(service_only_request());
        let mut tampered = seal_service_only(&host, &response).unwrap();
        tampered.sealed[40] ^= 1;
        let err = key.open(&tampered).unwrap_err();
        assert!(matches!(err, OpenError::Hpke(_)), "{err}");

        // A request for another home, sealed to this home's key.
        let (key, _) = host.issue_service_only(service_only_request());
        let service = ContainerService::new(
            "lexe-bot".to_owned(),
            serde_json::Value::Null,
        )
        .unwrap();
        let host_secret = root_secret().derive_host_secret();
        let other = ServiceOnlyRequest::new(
            ServiceOnlyId::from_array([9; 16]),
            service,
            &host_secret,
        );
        let plaintext = serde_json::to_vec(&other).unwrap();
        let sealed = key
            .key_pair
            .public_key()
            .seal(&mut SysRng::new(), &key.transcript(), &[], &plaintext)
            .unwrap();
        let sealed = SealedServiceOnlyRequest {
            id: service_only_request().id,
            sealed,
        };
        let err = key.open(&sealed).unwrap_err();
        assert!(matches!(err, OpenError::OtherIds), "{err}");
    }

    /// No key or signature hostd issues for a desktop serves a home awake
    /// without its desktop, nor the reverse, even for the same nonce, the
    /// same id bytes and the same key: the transcripts' domains differ.
    #[test]
    fn neither_kinds_key_serves_the_other() {
        let host = Host::new();
        let desktop = request();
        let service_only = ServiceOnlyKeyRequest {
            id: ServiceOnlyId::from_array(desktop.container_id.to_array()),
            nonce: desktop.nonce,
        };
        let pk = hpke::PublicKey::from_array([6; 32]);
        for data_disk in [
            DataDiskState::Existing,
            DataDiskState::Blank,
            DataDiskState::Absent,
        ] {
            let desktop = transcript(&desktop, &pk, data_disk);
            assert_ne!(desktop, service_only_transcript(&service_only, &pk));
        }

        // The device's check: a desktop key's signature, as a service-only
        // key's, and the reverse.
        let (_, desktop_response) =
            host.issue(desktop.clone(), DataDiskState::Existing);
        let as_service_only = ServiceOnlyKeyResponse {
            provision_pk: desktop_response.provision_pk,
            sig: desktop_response.sig,
        };
        let err = as_service_only
            .seal(
                &mut SysRng::new(),
                &service_only,
                host.pk(),
                service_only_provision(),
            )
            .unwrap_err();
        assert!(matches!(err, SealError::BadSig), "{err}");
        let (_, service_only_response) =
            host.issue_service_only(service_only.clone());
        for data_disk in [
            DataDiskState::Existing,
            DataDiskState::Blank,
            DataDiskState::Absent,
        ] {
            let as_desktop = ProvisionKeyResponse {
                provision_pk: service_only_response.provision_pk,
                data_disk,
                sig: service_only_response.sig,
            };
            let err = seal(&host, &as_desktop).unwrap_err();
            assert!(matches!(err, SealError::BadSig), "{err}");
        }

        // hostd's half: one key pair as both kinds' key opens neither kind's
        // request sealed for the other.
        let seed = [3; 32];
        let desktop_key = ProvisionKey {
            request: desktop.clone(),
            data_disk: DataDiskState::Existing,
            key_pair: hpke::KeyPair::from_seed(&seed),
        };
        let service_only_key = ServiceOnlyKey {
            request: service_only.clone(),
            key_pair: hpke::KeyPair::from_seed(&seed),
        };
        let desktop_response =
            desktop_key.response(host.sign(&desktop_key.transcript()));
        let sealed_desktop = seal(&host, &desktop_response).unwrap();
        let service_only_response = service_only_key
            .response(host.sign(&service_only_key.transcript()));
        let sealed_service_only = service_only_response
            .seal(
                &mut SysRng::new(),
                &service_only,
                host.pk(),
                service_only_provision(),
            )
            .unwrap();

        let as_service_only = SealedServiceOnlyRequest {
            id: service_only.id,
            sealed: sealed_desktop.sealed,
        };
        let err = service_only_key.open(&as_service_only).unwrap_err();
        assert!(matches!(err, OpenError::Hpke(_)), "{err}");
        let as_desktop = SealedProvisionRequest {
            container_id: desktop.container_id,
            sealed: sealed_service_only.sealed,
        };
        let err = desktop_key.open(&as_desktop).unwrap_err();
        assert!(matches!(err, OpenError::Hpke(_)), "{err}");
    }

    /// A sealed request for other ids than the key's is refused, though it
    /// opens: hostd provisions only the ids it signed for.
    #[test]
    fn sealed_ids_must_be_the_key_requests() {
        let host = Host::new();
        let mut rng = SysRng::new();
        let mismatched = [
            |p: &mut ProvisionRequest| {
                p.instance_id = InstanceId::from_array([9; 16])
            },
            |p: &mut ProvisionRequest| {
                p.data_disk_id = DataDiskId::from_array([9; 16])
            },
            |p: &mut ProvisionRequest| {
                p.container_id = ContainerId::from_array([9; 16])
            },
        ];
        for mismatch in mismatched {
            let (key, _) = host.issue(request(), DataDiskState::Existing);
            let mut provision = provision();
            mismatch(&mut provision);
            let plaintext = serde_json::to_vec(&provision).unwrap();
            let sealed = key
                .key_pair
                .public_key()
                .seal(&mut rng, &key.transcript(), &[], &plaintext)
                .unwrap();
            let sealed = SealedProvisionRequest {
                container_id: request().container_id,
                sealed,
            };
            let err = key.open(&sealed).unwrap_err();
            assert!(matches!(err, OpenError::OtherIds), "{err}");
        }
    }
}
