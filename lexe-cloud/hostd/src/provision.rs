//! hostd's half of provisioning through the control plane's relay
//! (`lexe_cloud_core::provision`): `POST /provision/key` issues a container a
//! single-use key, signed by the attested certificate's key, and `POST
//! /provision/sealed` opens the request sealed to it and provisions as
//! `POST /provision` does. `POST /service-only/provision/key` and `POST
//! /service-only/provision/sealed` do the same for a home awake without its
//! desktop, which is provisioned only so.

use std::{
    collections::HashMap,
    hash::Hash,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::extract::State;
use lexe_cloud_core::{
    hostd_api::{
        ContainerStatus, ProvisionRequest, ServiceOnlyRequest,
        ServiceOnlyStatus,
    },
    ids::{ContainerId, ServiceOnlyId},
    provision::{
        DataDiskState, OpenError, ProvisionKey, ProvisionKeyRequest,
        ProvisionKeyResponse, SealedProvisionRequest, SealedServiceOnlyRequest,
        ServiceOnlyKey, ServiceOnlyKeyRequest, ServiceOnlyKeyResponse,
    },
};
use lexe_crypto::rng::SysRng;
use lexe_tokio::task::LxTask;

use crate::{
    api::{self, HostdApiError, RouterState},
    extract::LxJson,
    service_only::ServiceOnlyError,
    tls::HostKey,
};

/// How long an issued key may wait for its sealed request.
const KEY_TTL: Duration = Duration::from_secs(60);
/// How many keys of each kind may wait at once, at most one per container or
/// home: enough for every slot of a host, and then some.
const MAX_PENDING: usize = 16;

pub struct ProvisionKeys {
    /// The key of the attested TLS certificate, which signs transcripts.
    host_key: Arc<HostKey>,
    /// Containers' keys.
    pending: PendingKeys<ContainerId, ProvisionKey>,
    /// Homes' keys, awake without their desktop.
    service_only: PendingKeys<ServiceOnlyId, ServiceOnlyKey>,
}

/// Keys issued and not used yet, by whose they are.
struct PendingKeys<I, K>(Mutex<HashMap<I, Pending<K>>>);

struct Pending<K> {
    key: K,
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
    #[error(
        "No provision key for home {0}: none was issued, or it expired or was \
         used"
    )]
    NoServiceOnlyKey(ServiceOnlyId),
    #[error(transparent)]
    Open(#[from] OpenError),
}

impl ProvisionKeys {
    pub fn new(host_key: Arc<HostKey>) -> Self {
        Self {
            host_key,
            pending: PendingKeys::default(),
            service_only: PendingKeys::default(),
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

        self.pending.insert(key.request().container_id, key)?;
        Ok(response)
    }

    /// Opens `sealed` with its container's key, if it was issued within
    /// [`KEY_TTL`]. The key opens one request, whether or not it opens.
    pub fn open(
        &self,
        sealed: &SealedProvisionRequest,
    ) -> Result<ProvisionRequest, ProvisionKeyError> {
        let container_id = sealed.container_id;
        let key = self.pending.take(&container_id);
        let key = key.ok_or(ProvisionKeyError::NoKey(container_id))?;
        Ok(key.open(sealed)?)
    }

    /// Issues a fresh key for `request`'s home, in place of any it has.
    pub fn issue_service_only(
        &self,
        request: ServiceOnlyKeyRequest,
    ) -> Result<ServiceOnlyKeyResponse, ProvisionKeyError> {
        let key = ServiceOnlyKey::new(&mut SysRng::new(), request);
        let response = key.response(self.host_key.sign(&key.transcript()));
        self.service_only.insert(key.request().id, key)?;
        Ok(response)
    }

    /// Opens `sealed` with its home's key, as [`Self::open`] does a
    /// container's.
    pub fn open_service_only(
        &self,
        sealed: &SealedServiceOnlyRequest,
    ) -> Result<ServiceOnlyRequest, ProvisionKeyError> {
        let key = self.service_only.take(&sealed.id);
        let key = key.ok_or(ProvisionKeyError::NoServiceOnlyKey(sealed.id))?;
        Ok(key.open(sealed)?)
    }
}

impl<I: Copy + Eq + Hash, K> PendingKeys<I, K> {
    /// Keeps `key` for `id`, in place of any it has, unless as many as may
    /// wait already do.
    fn insert(&self, id: I, key: K) -> Result<(), ProvisionKeyError> {
        let mut pending = self.0.lock().unwrap();
        pending.retain(|_, pending| pending.issued_at.elapsed() < KEY_TTL);
        if pending.len() >= MAX_PENDING && !pending.contains_key(&id) {
            return Err(ProvisionKeyError::TooMany);
        }
        let issued_at = Instant::now();
        pending.insert(id, Pending { key, issued_at });
        Ok(())
    }

    /// Takes `id`'s key, if it was issued within [`KEY_TTL`].
    fn take(&self, id: &I) -> Option<K> {
        let pending = self.0.lock().unwrap().remove(id)?;
        (pending.issued_at.elapsed() < KEY_TTL).then_some(pending.key)
    }
}

impl<I, K> Default for PendingKeys<I, K> {
    fn default() -> Self {
        Self(Mutex::new(HashMap::new()))
    }
}

/// `POST /provision/key`: refused as provisioning would refuse the request's
/// ids, before anything opens.
pub async fn provision_key(
    State(state): State<RouterState>,
    LxJson(request): LxJson<ProvisionKeyRequest>,
) -> Result<LxJson<ProvisionKeyResponse>, HostdApiError> {
    state.role.key(&request).await?;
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
    state.role.desktop(sealed.container_id).await?;
    let request = state.provision_keys.open(&sealed)?;
    api::provision_container(&state, request).await.map(LxJson)
}

/// `POST /service-only/provision/key`: refused as provisioning would refuse
/// the request's home, before anything opens.
pub async fn service_only_key(
    State(state): State<RouterState>,
    LxJson(request): LxJson<ServiceOnlyKeyRequest>,
) -> Result<LxJson<ServiceOnlyKeyResponse>, HostdApiError> {
    state.role.service_only().await?;
    state.service_only.check_key(&request.id)?;
    let id = request.id;
    let response = state.provision_keys.issue_service_only(request)?;
    tracing::info!("Issued a provision key for home {id}");
    Ok(LxJson(response))
}

/// `POST /service-only/provision/sealed`: starts the home, and answers once
/// its service has started or failed to. The start runs to the end even if
/// the client goes, so that no home is left half started.
pub async fn service_only_sealed(
    State(state): State<RouterState>,
    LxJson(sealed): LxJson<SealedServiceOnlyRequest>,
) -> Result<LxJson<ServiceOnlyStatus>, HostdApiError> {
    state.role.service_only().await?;
    let request = state.provision_keys.open_service_only(&sealed)?;
    let homes = state.service_only.clone();
    let provision = LxTask::spawn("provision service-only", async move {
        homes.provision(&request).await
    });
    let provisioned = provision.await.unwrap_or_else(|e| {
        let e = anyhow::Error::new(e).context("Provisioning panicked");
        Err(ServiceOnlyError::Failed(e))
    });
    Ok(LxJson(provisioned?))
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use lexe_cloud_core::{
        attest::Nonce,
        hostd_api::ContainerService,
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
        let mut pending = keys.pending.0.lock().unwrap();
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
        for pending in keys.pending.0.lock().unwrap().values_mut() {
            pending.issued_at -= KEY_TTL;
        }
        let more = request(MAX_PENDING as u8);
        keys.issue(more, DataDiskState::Blank).unwrap();
    }

    fn service_only_request(home: u8) -> ServiceOnlyKeyRequest {
        ServiceOnlyKeyRequest {
            id: ServiceOnlyId::from_array([home; 16]),
            nonce: Nonce::new([4; 32]),
        }
    }

    /// The device's half, for `service_only_request(home)`.
    fn seal_service_only(
        host_key: &HostKey,
        home: u8,
        response: &ServiceOnlyKeyResponse,
    ) -> SealedServiceOnlyRequest {
        let service = ContainerService::new(
            "lexe-bot".to_owned(),
            serde_json::Value::Null,
        )
        .unwrap();
        let request = service_only_request(home);
        let host_secret = root_secret(1).derive_host_secret();
        let provision =
            ServiceOnlyRequest::new(request.id, service, &host_secret);
        let rng = &mut SysRng::new();
        response
            .seal(rng, &request, host_key.public_key(), provision)
            .unwrap()
    }

    /// A home's key opens one request, and is apart from containers' keys,
    /// even for an id of the same bytes.
    #[test]
    fn service_only_keys_open_once() {
        let host_key = host_key();
        let keys = ProvisionKeys::new(host_key.clone());
        let response =
            keys.issue_service_only(service_only_request(1)).unwrap();
        keys.issue(request(1), DataDiskState::Blank).unwrap();
        let sealed = seal_service_only(&host_key, 1, &response);

        let opened = keys.open_service_only(&sealed).unwrap();
        assert_eq!(opened.id(), &service_only_request(1).id);
        let err = keys.open_service_only(&sealed).unwrap_err();
        assert!(
            matches!(err, ProvisionKeyError::NoServiceOnlyKey(_)),
            "{err}"
        );
        // The container's key is still there.
        assert_eq!(keys.pending.0.lock().unwrap().len(), 1);

        // Expired.
        let response =
            keys.issue_service_only(service_only_request(1)).unwrap();
        let sealed = seal_service_only(&host_key, 1, &response);
        let mut pending = keys.service_only.0.lock().unwrap();
        let id = service_only_request(1).id;
        pending.get_mut(&id).unwrap().issued_at -= KEY_TTL;
        drop(pending);
        let err = keys.open_service_only(&sealed).unwrap_err();
        assert!(
            matches!(err, ProvisionKeyError::NoServiceOnlyKey(_)),
            "{err}"
        );

        // As many may wait as containers' keys may.
        for home in 0..MAX_PENDING as u8 {
            keys.issue_service_only(service_only_request(home)).unwrap();
        }
        let more = service_only_request(MAX_PENDING as u8);
        let err = keys.issue_service_only(more).unwrap_err();
        assert!(matches!(err, ProvisionKeyError::TooMany), "{err}");
    }
}
