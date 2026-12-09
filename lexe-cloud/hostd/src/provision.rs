//! hostd's half of provisioning through the control plane's relay
//! (`lexe_cloud_core::provision`): `POST /provision/key` issues a container a
//! single-use key, signed by the attested certificate's key, and `POST
//! /provision/sealed` opens the request sealed to it and provisions as
//! `POST /provision` does.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::extract::State;
use lexe_cloud_core::{
    hostd_api::{ContainerStatus, ProvisionRequest},
    ids::ContainerId,
    provision::{
        DataDiskState, OpenError, ProvisionKey, ProvisionKeyRequest,
        ProvisionKeyResponse, SealedProvisionRequest,
    },
    role::Role,
};
use lexe_crypto::rng::SysRng;

use crate::{
    api::{self, HostdApiError, RouterState},
    extract::LxJson,
    tls::HostKey,
};

/// How long an issued key may wait for its sealed request.
const KEY_TTL: Duration = Duration::from_secs(60);
/// How many keys may wait at once, at most one per container: enough for every
/// slot of a shared host, and then some.
const MAX_PENDING: usize = 16;

pub struct ProvisionKeys {
    /// The key of the attested TLS certificate, which signs transcripts.
    host_key: Arc<HostKey>,
    /// Keys issued and not used yet, by container.
    pending: Mutex<HashMap<ContainerId, Pending>>,
}

struct Pending {
    key: ProvisionKey,
    issued_at: Instant,
}

/// Why a key was not issued or a sealed request not opened.
#[derive(Debug, thiserror::Error)]
pub enum ProvisionKeyError {
    #[error("Too many provision keys wait to be used")]
    TooMany,
    #[error(
        "No provision key for container {0}: none was issued, or it expired or \
         was used"
    )]
    NoKey(ContainerId),
    #[error(transparent)]
    Open(#[from] OpenError),
}

impl ProvisionKeys {
    pub fn new(host_key: Arc<HostKey>) -> Self {
        Self {
            host_key,
            pending: Mutex::new(HashMap::new()),
        }
    }

    /// Issues a fresh key for `request`'s container, in place of any it has,
    /// for provisioning that would find `data_disk`.
    pub fn issue(
        &self,
        request: ProvisionKeyRequest,
        data_disk: DataDiskState,
    ) -> Result<ProvisionKeyResponse, ProvisionKeyError> {
        let key = ProvisionKey::new(&mut SysRng::new(), request, data_disk);
        let response = key.response(self.host_key.sign(&key.transcript()));

        let container_id = key.request().container_id;
        let mut pending = self.pending.lock().unwrap();
        pending.retain(|_, pending| pending.issued_at.elapsed() < KEY_TTL);
        if pending.len() >= MAX_PENDING && !pending.contains_key(&container_id)
        {
            return Err(ProvisionKeyError::TooMany);
        }
        let issued_at = Instant::now();
        pending.insert(container_id, Pending { key, issued_at });
        Ok(response)
    }

    /// Opens `sealed` with its container's key, if it was issued within
    /// [`KEY_TTL`]. The key opens one request, whether or not it opens.
    pub fn open(
        &self,
        sealed: &SealedProvisionRequest,
    ) -> Result<ProvisionRequest, ProvisionKeyError> {
        let container_id = sealed.container_id;
        let pending = self.pending.lock().unwrap().remove(&container_id);
        match pending {
            Some(pending) if pending.issued_at.elapsed() < KEY_TTL =>
                Ok(pending.key.open(sealed)?),
            _ => Err(ProvisionKeyError::NoKey(container_id)),
        }
    }
}

/// `POST /provision/key`: refused as provisioning would refuse the request's
/// ids, before anything opens.
pub async fn provision_key(
    State(state): State<RouterState>,
    LxJson(request): LxJson<ProvisionKeyRequest>,
) -> Result<LxJson<ProvisionKeyResponse>, HostdApiError> {
    state.role.take(Role::ContainerHost).await?;
    let data_disk = state.containers.data_disk(&request).await?;
    let container_id = request.container_id;
    let response = state.provision_keys.issue(request, data_disk)?;
    tracing::info!("Issued a provision key for container {container_id}");
    Ok(LxJson(response))
}

/// `POST /provision/sealed`
pub async fn provision_sealed(
    State(state): State<RouterState>,
    LxJson(sealed): LxJson<SealedProvisionRequest>,
) -> Result<LxJson<ContainerStatus>, HostdApiError> {
    let request = state.provision_keys.open(&sealed)?;
    api::provision_container(&state, request).await.map(LxJson)
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use lexe_cloud_core::{
        attest::Nonce,
        ids::{DataDiskId, InstanceId},
    };

    use super::*;
    use crate::session::test::{host_key, root_secret};

    fn request(container: u8) -> ProvisionKeyRequest {
        ProvisionKeyRequest {
            container_id: ContainerId::from_array([container; 16]),
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            nonce: Nonce::new([4; 32]),
        }
    }

    /// The client's half, for `request(container)`.
    fn seal(
        host_key: &HostKey,
        container: u8,
        response: &ProvisionKeyResponse,
    ) -> SealedProvisionRequest {
        let rng = &mut SysRng::new();
        let host_pk = host_key.public_key();
        let request = request(container);
        let provision = ProvisionRequest::new(
            request.container_id,
            request.instance_id,
            request.data_disk_id,
            &root_secret(1),
        );
        response.seal(rng, &request, host_pk, provision).unwrap()
    }

    #[test]
    fn keys_open_once() {
        let host_key = host_key();
        let keys = ProvisionKeys::new(host_key.clone());
        let response = keys.issue(request(1), DataDiskState::Blank).unwrap();
        let sealed = seal(&host_key, 1, &response);

        let opened = keys.open(&sealed).unwrap();
        assert_eq!(opened.container_id, request(1).container_id);
        assert!(!opened.expect_existing);
        let err = keys.open(&sealed).unwrap_err();
        assert!(matches!(err, ProvisionKeyError::NoKey(_)), "{err}");

        // Used, though it failed to open.
        let response = keys.issue(request(1), DataDiskState::Blank).unwrap();
        let mut tampered = seal(&host_key, 1, &response);
        tampered.sealed[40] ^= 1;
        let err = keys.open(&tampered).unwrap_err();
        assert!(matches!(err, ProvisionKeyError::Open(_)), "{err}");
        let sealed = seal(&host_key, 1, &response);
        let err = keys.open(&sealed).unwrap_err();
        assert!(matches!(err, ProvisionKeyError::NoKey(_)), "{err}");
    }

    #[test]
    fn keys_expire_and_are_replaced() {
        let host_key = host_key();
        let keys = ProvisionKeys::new(host_key.clone());

        let response = keys.issue(request(1), DataDiskState::Blank).unwrap();
        let sealed = seal(&host_key, 1, &response);
        let mut pending = keys.pending.lock().unwrap();
        pending.get_mut(&request(1).container_id).unwrap().issued_at -= KEY_TTL;
        drop(pending);
        let err = keys.open(&sealed).unwrap_err();
        assert!(matches!(err, ProvisionKeyError::NoKey(_)), "{err}");

        // A container's new key replaces its old one.
        let _old = keys.issue(request(1), DataDiskState::Blank).unwrap();
        let new = keys.issue(request(1), DataDiskState::Blank).unwrap();
        keys.open(&seal(&host_key, 1, &new)).unwrap();
        let old = keys.issue(request(1), DataDiskState::Blank).unwrap();
        keys.issue(request(1), DataDiskState::Blank).unwrap();
        let err = keys.open(&seal(&host_key, 1, &old)).unwrap_err();
        assert!(matches!(err, ProvisionKeyError::Open(_)), "{err}");
    }

    #[test]
    fn pending_keys_are_bounded() {
        let keys = ProvisionKeys::new(host_key());
        for container in 0..MAX_PENDING as u8 {
            keys.issue(request(container), DataDiskState::Blank)
                .unwrap();
        }
        let more = request(MAX_PENDING as u8);
        let err = keys.issue(more, DataDiskState::Blank).unwrap_err();
        assert!(matches!(err, ProvisionKeyError::TooMany), "{err}");
        // A container that has one may replace it.
        keys.issue(request(0), DataDiskState::Blank).unwrap();

        // Expired keys make room.
        for pending in keys.pending.lock().unwrap().values_mut() {
            pending.issued_at -= KEY_TTL;
        }
        let more = request(MAX_PENDING as u8);
        keys.issue(more, DataDiskState::Blank).unwrap();
    }
}
