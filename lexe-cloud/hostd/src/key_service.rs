//! The key service (`lexe_cloud_core::key_service`), on a host whose image
//! names a target policy: owners' deposits, kept in memory only, and their
//! release to other hosts, which it verifies first as a client would, by
//! that policy alone.
//!
//! Nothing here outlives hostd: deposits, records, limits, the floor and
//! the keys and nonces it issued all go when it stops, and a host secret is
//! zeroized as its deposit is replaced, withdrawn or dropped.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::extract::State;
use lexe_byte_array::ByteArray;
use lexe_cloud_attest::ReleasePolicy;
use lexe_cloud_core::{
    attest::Nonce,
    hostd_api::{ProvisionRequest, ProvisionWait},
    key_service::{
        Deposit, DepositKey, DepositKeyRequest, DepositKeyResponse,
        DepositResponse, DepositState, OpenError, Records, RecordsRequest,
        RecordsResponse, ReleaseBeginRequest, ReleaseBeginResponse,
        ReleaseRecord, ReleaseRequest, SealedDeposit, TargetAttestation,
        TargetPolicy,
    },
    keys::{HostSecret, UserPk},
    log::{Floor, LogPolicy},
    measure::Sha256Digest,
    provision::{
        DataDiskState, ProvisionKeyRequest, SealError, SealedProvisionRequest,
    },
};
use lexe_crypto::rng::{RngExt, SysRng};
use lexe_sha256::sha256;
use secrecy::{ExposeSecret, Secret};

use self::helpers::{unix_secs, within_window};
use crate::{
    api::{HostdApiError, RouterState},
    extract::LxJson,
    role::Role,
    tls::HostKey,
};

/// How long a deposit key or a release nonce may wait to be used.
const ISSUED_TTL: Duration = Duration::from_secs(60);
/// How many deposit keys, and how many release nonces, may wait at once.
const MAX_PENDING: usize = 16;
/// How many releases an owner's records keep, the latest.
const MAX_RECORDS: usize = 64;
/// The window the release limits count in.
const LIMIT_WINDOW: Duration = Duration::from_secs(60 * 60);
/// The most releases of one owner's deposit in [`LIMIT_WINDOW`].
const RELEASES_PER_OWNER: usize = 6;
/// The most releases to one host, by its VM, in [`LIMIT_WINDOW`]: a shared
/// host's 4 slots, each woken 4 times.
const RELEASES_PER_HOST: usize = 16;

pub struct KeyService {
    /// The key of the attested TLS certificate, which signs every answer
    /// that needs it.
    host_key: Arc<HostKey>,
    /// What targets must pass, as the image names it.
    policy: TargetPolicy,
    /// The most deposits it holds at once.
    max_deposits: usize,
    /// How long it holds a deposit before it drops it.
    deposit_lifetime: Duration,
    state: Mutex<KeyState>,
}

struct KeyState {
    /// Deposit keys issued and not used yet, at most one per owner.
    deposit_keys: HashMap<UserPk, Issued<DepositKey>>,
    /// Release nonces issued and not used yet, with their owners.
    release_nonces: HashMap<Nonce, Issued<UserPk>>,
    /// Owners with a deposit, or with records of one.
    owners: HashMap<UserPk, Owner>,
    /// When each host, by its VM, was released to within the window.
    hosts: HashMap<Sha256Digest, VecDeque<Instant>>,
    /// The newest release and largest checkpoint accepted: trust never rolls
    /// back, and starts at this host's own release.
    floor: Floor,
}

struct Issued<T> {
    value: T,
    at: Instant,
}

#[derive(Default)]
struct Owner {
    deposit: Option<Held>,
    /// The latest releases, oldest first.
    records: VecDeque<ReleaseRecord>,
    /// When its releases within the window were sealed.
    released: VecDeque<Instant>,
}

/// A deposit, and when it was taken and is dropped, in seconds since the
/// Unix epoch.
struct Held {
    deposit: Deposit,
    deposited_at: u64,
    expires_at: u64,
}

/// A target that passed every check.
#[derive(Debug)]
struct VerifiedTarget {
    /// The release it proved it runs.
    release: semver::Version,
    /// Its VM: the SHA-256 of its AK certificate.
    host: Sha256Digest,
    /// Its certificate's key, an uncompressed SEC1 P-256 point.
    host_pk: Vec<u8>,
    /// The floor once its release is accepted; `None` under the fake policy.
    floor: Option<Floor>,
}

/// Why the key service refused a request.
#[derive(Debug, thiserror::Error)]
pub enum KeyServiceError {
    #[error("Too many deposit keys or release nonces wait to be used")]
    TooMany,
    #[error(
        "No deposit key for owner {0}: none was issued, or it expired or was \
         used"
    )]
    NoDepositKey(UserPk),
    #[error(
        "No such release nonce for owner {0}: none was issued, or it expired \
         or was used"
    )]
    NoReleaseNonce(UserPk),
    #[error(transparent)]
    Open(#[from] OpenError),
    #[error("Not signed by the owner")]
    NotOwner,
    #[error("The key service holds {0} deposits, its most; it takes no more")]
    DepositsFull(usize),
    #[error("The key service holds no deposit for owner {0}")]
    NoDeposit(UserPk),
    #[error(
        "Owner {0}'s deposit was released {RELEASES_PER_OWNER} times in the \
         last hour, its most"
    )]
    OwnerLimit(UserPk),
    #[error(
        "Host {0} was released to {RELEASES_PER_HOST} times in the last \
         hour, its most"
    )]
    HostLimit(Sha256Digest),
    #[error("The target host failed verification: {0}")]
    TargetUntrusted(String),
    #[error(
        "The target host would format a blank data disk, which a deposit \
         never does"
    )]
    BlankDisk,
}

impl KeyService {
    /// A key service whose host runs `release`, which releases to hosts that
    /// pass `policy`, and holds at most `max_deposits`, each for
    /// `deposit_lifetime`.
    pub fn new(
        host_key: Arc<HostKey>,
        policy: TargetPolicy,
        release: semver::Version,
        max_deposits: usize,
        deposit_lifetime: Duration,
    ) -> Self {
        let floor = Floor {
            tree_size: 0,
            version: release,
        };
        let state = KeyState {
            deposit_keys: HashMap::new(),
            release_nonces: HashMap::new(),
            owners: HashMap::new(),
            hosts: HashMap::new(),
            floor,
        };
        Self {
            host_key,
            policy,
            max_deposits,
            deposit_lifetime,
            state: Mutex::new(state),
        }
    }

    /// Issues a fresh deposit key for `request`'s owner, in place of any it
    /// has.
    pub fn deposit_key(
        &self,
        request: DepositKeyRequest,
    ) -> Result<DepositKeyResponse, KeyServiceError> {
        let key = DepositKey::new(&mut SysRng::new(), request, &self.policy);
        let sig = self.host_key.sign(&key.transcript());
        let response = key.response(self.policy.clone(), sig);

        let owner = *key.owner();
        let mut state = self.state.lock().unwrap();
        let keys = &mut state.deposit_keys;
        keys.retain(|_, issued| issued.at.elapsed() < ISSUED_TTL);
        if keys.len() >= MAX_PENDING && !keys.contains_key(&owner) {
            return Err(KeyServiceError::TooMany);
        }
        keys.insert(owner, Issued::now(key));
        Ok(response)
    }

    /// Opens `sealed` with its owner's deposit key, which then opens nothing
    /// else whether or not this succeeds, and holds the deposit in place of
    /// any the owner had, or withdraws it. Answers with what it then holds,
    /// signed over the key's transcript.
    pub fn deposit(
        &self,
        sealed: &SealedDeposit,
    ) -> Result<DepositResponse, KeyServiceError> {
        let owner = sealed.owner;
        let mut state = self.state.lock().unwrap();
        let key = state
            .deposit_keys
            .remove(&owner)
            .filter(|issued| issued.at.elapsed() < ISSUED_TTL)
            .ok_or(KeyServiceError::NoDepositKey(owner))?
            .value;
        let transcript = key.transcript();
        let deposit = key.open(sealed).map_err(|e| match e {
            OpenError::BadUserSig => KeyServiceError::NotOwner,
            e => KeyServiceError::Open(e),
        })?;

        let now = unix_secs(SystemTime::now());
        state.drop_expired(now);
        match deposit {
            Some(deposit) => {
                let holds = |o: &Owner| o.deposit.is_some();
                let new = !state.owners.get(&owner).is_some_and(holds);
                let count = state.owners.values().filter(|o| holds(o)).count();
                if new && count >= self.max_deposits {
                    return Err(KeyServiceError::DepositsFull(count));
                }
                let held = Held {
                    deposit,
                    deposited_at: now,
                    expires_at: now + self.deposit_lifetime.as_secs(),
                };
                let service = held.deposit.service.as_ref().map(|s| s.name());
                tracing::info!(%owner, ?service, "Took a deposit");
                state.owners.entry(owner).or_default().deposit = Some(held);
            }
            None => {
                if let Some(o) = state.owners.get_mut(&owner) {
                    o.deposit = None;
                    if o.records.is_empty() {
                        state.owners.remove(&owner);
                    }
                }
                tracing::info!(%owner, "Withdrew a deposit");
            }
        }

        let held = state.owners.get(&owner).and_then(|o| o.deposit.as_ref());
        let json = serde_json::to_string(&held.map(Held::state))
            .expect("A deposit state serializes");
        let message = DepositResponse::signed_message(&transcript, &json);
        Ok(DepositResponse {
            sig: self.host_key.sign(&message),
            state: json,
        })
    }

    /// The owner's deposit and records, for `request`, which the owner must
    /// have signed.
    pub fn records(
        &self,
        request: &RecordsRequest,
    ) -> Result<RecordsResponse, KeyServiceError> {
        request.verify().map_err(|_| KeyServiceError::NotOwner)?;
        let records = {
            let mut state = self.state.lock().unwrap();
            state.drop_expired(unix_secs(SystemTime::now()));
            let owner = state.owners.get(&request.owner);
            Records {
                deposit: owner
                    .and_then(|o| o.deposit.as_ref())
                    .map(Held::state),
                releases: owner
                    .map(|o| o.records.iter().cloned().collect())
                    .unwrap_or_default(),
            }
        };
        let records =
            serde_json::to_string(&records).expect("Records serialize");
        let message = RecordsResponse::signed_message(request, &records);
        Ok(RecordsResponse {
            sig: self.host_key.sign(&message),
            records,
        })
    }

    /// A nonce for one release of the owner's deposit, if it has one and is
    /// within its limit.
    pub fn begin(
        &self,
        request: &ReleaseBeginRequest,
    ) -> Result<ReleaseBeginResponse, KeyServiceError> {
        let owner = request.owner;
        let mut state = self.state.lock().unwrap();
        state.check_owner(&owner, Instant::now())?;
        let nonces = &mut state.release_nonces;
        nonces.retain(|_, issued| issued.at.elapsed() < ISSUED_TTL);
        if nonces.len() >= MAX_PENDING {
            return Err(KeyServiceError::TooMany);
        }
        let nonce = Nonce::new(SysRng::new().gen_bytes());
        nonces.insert(nonce, Issued::now(owner));
        Ok(ReleaseBeginResponse { nonce })
    }

    /// Releases the owner's deposit to the target, at `now`, as a provision
    /// request sealed to the target's provision key. In this order:
    ///
    /// 1. The nonce, which this request uses up whatever follows, must be the
    ///    owner's; the owner must hold a deposit and be within its limit.
    /// 2. The target must pass verification by the policy, as a client verifies
    ///    a host, for the nonce, at no older a release and checkpoint than the
    ///    floor ([`VerifiedTarget::verify`]).
    /// 3. Under one lock with what follows: the owner must still hold a
    ///    deposit, and both the owner and the target's VM be within their
    ///    limits, and the target's release must be no older than the floor as
    ///    it is now, which another release may have raised meanwhile.
    /// 4. The provision key must not be for a blank disk, and must be the
    ///    attested target's, for the request's tenant, the deposit's instance
    ///    and data disk, and the nonce.
    /// 5. Seals the request, which expects an existing data disk and runs the
    ///    deposit's tenant service, then counts and records the release, and
    ///    raises the floor, which only ever rises.
    pub fn release(
        &self,
        request: &ReleaseRequest,
        now: SystemTime,
    ) -> Result<SealedProvisionRequest, KeyServiceError> {
        let ReleaseRequest {
            owner,
            nonce,
            tenant_id,
            target,
            provision_key,
        } = request;

        let floor = {
            let mut state = self.state.lock().unwrap();
            let issued = state.release_nonces.remove(nonce);
            let fresh = issued.filter(|issued| {
                issued.value == *owner && issued.at.elapsed() < ISSUED_TTL
            });
            fresh.ok_or(KeyServiceError::NoReleaseNonce(*owner))?;
            state.check_owner(owner, Instant::now())?;
            state.floor.clone()
        };

        let target =
            VerifiedTarget::verify(&self.policy, &floor, nonce, target, now)
                .map_err(KeyServiceError::TargetUntrusted)?;

        let mut state = self.state.lock().unwrap();
        let now_instant = Instant::now();
        state.check_owner(owner, now_instant)?;
        state.check_host(&target.host, now_instant)?;
        if let Some(floor) = &target.floor {
            state.check_floor(floor)?;
        }
        let deposit = state
            .owners
            .get(owner)
            .and_then(|o| o.deposit.as_ref())
            .map(|held| &held.deposit)
            .expect("check_owner checked it");

        if provision_key.data_disk == DataDiskState::Blank {
            return Err(KeyServiceError::BlankDisk);
        }
        let key_request = ProvisionKeyRequest {
            tenant_id: *tenant_id,
            instance_id: deposit.instance_id,
            data_disk_id: deposit.data_disk_id,
            nonce: *nonce,
        };
        let provision = ProvisionRequest {
            tenant_id: *tenant_id,
            instance_id: deposit.instance_id,
            data_disk_id: deposit.data_disk_id,
            expect_existing: true,
            owner: *owner,
            host_secret: HostSecret::new(Secret::new(
                *deposit.host_secret.expose_secret(),
            )),
            service: deposit.service.clone(),
            wait: ProvisionWait::Claimed,
        };
        let rng = &mut SysRng::new();
        let host_pk = &target.host_pk;
        let sealed = provision_key
            .seal(rng, &key_request, host_pk, provision)
            .map_err(|e| match e {
                SealError::BadSig => KeyServiceError::TargetUntrusted(
                    "The provision key is not the attested host's for this \
                     desktop and nonce"
                        .to_owned(),
                ),
                e => KeyServiceError::TargetUntrusted(e.to_string()),
            })?;

        let record = ReleaseRecord {
            at: unix_secs(SystemTime::now()),
            release: target.release.clone(),
            host: target.host,
            tenant_id: *tenant_id,
        };
        tracing::info!(
            %owner, %tenant_id, host = %target.host, release = %target.release,
            "Released a deposit"
        );
        state.record(owner, record, now_instant);
        if let Some(floor) = &target.floor {
            state.raise_floor(floor);
        }
        Ok(sealed)
    }
}

impl KeyState {
    /// Drops every deposit that has expired at `now`, in seconds since the
    /// Unix epoch.
    fn drop_expired(&mut self, now: u64) {
        let expired = |held: &Held| held.expires_at <= now;
        for (owner, held) in &mut self.owners {
            if held.deposit.as_ref().is_some_and(expired) {
                held.deposit = None;
                tracing::info!(%owner, "Dropped an expired deposit");
            }
        }
        let empty = |o: &Owner| o.deposit.is_none() && o.records.is_empty();
        self.owners.retain(|_, owner| !empty(owner));
    }

    /// Checks that `owner` holds a deposit, unexpired, and is within its
    /// limit at `now`.
    fn check_owner(
        &mut self,
        owner: &UserPk,
        now: Instant,
    ) -> Result<(), KeyServiceError> {
        self.drop_expired(unix_secs(SystemTime::now()));
        let held = self.owners.get_mut(owner).filter(|o| o.deposit.is_some());
        let held = held.ok_or(KeyServiceError::NoDeposit(*owner))?;
        if within_window(&mut held.released, now) >= RELEASES_PER_OWNER {
            return Err(KeyServiceError::OwnerLimit(*owner));
        }
        Ok(())
    }

    /// Checks that `host` is within its limit at `now`.
    fn check_host(
        &mut self,
        host: &Sha256Digest,
        now: Instant,
    ) -> Result<(), KeyServiceError> {
        self.hosts
            .retain(|_, released| within_window(released, now) > 0);
        let released = self.hosts.get(host).map_or(0, VecDeque::len);
        if released >= RELEASES_PER_HOST {
            return Err(KeyServiceError::HostLimit(*host));
        }
        Ok(())
    }

    /// Checks that a target verified at `floor` is no older than the floor
    /// is now.
    fn check_floor(&self, floor: &Floor) -> Result<(), KeyServiceError> {
        if floor.version < self.floor.version {
            let msg = format!(
                "Release {} is older than release {}, accepted since",
                floor.version, self.floor.version,
            );
            return Err(KeyServiceError::TargetUntrusted(msg));
        }
        Ok(())
    }

    /// Raises the floor to `floor`, part by part, where it is higher.
    fn raise_floor(&mut self, floor: &Floor) {
        let Floor { tree_size, version } = floor;
        self.floor.tree_size = self.floor.tree_size.max(*tree_size);
        if *version > self.floor.version {
            self.floor.version = version.clone();
        }
    }

    /// Counts a release of `owner`'s deposit at `now` against both limits,
    /// and records it.
    fn record(&mut self, owner: &UserPk, record: ReleaseRecord, now: Instant) {
        self.hosts.entry(record.host).or_default().push_back(now);
        let owner = self.owners.entry(*owner).or_default();
        owner.released.push_back(now);
        owner.records.push_back(record);
        if owner.records.len() > MAX_RECORDS {
            owner.records.pop_front();
        }
    }
}

impl Held {
    fn state(&self) -> DepositState {
        let Deposit {
            instance_id,
            data_disk_id,
            host_secret: _,
            service,
        } = &self.deposit;
        DepositState {
            instance_id: *instance_id,
            data_disk_id: *data_disk_id,
            service: service.as_ref().map(|s| s.name().to_owned()),
            deposited_at: self.deposited_at,
            expires_at: self.expires_at,
        }
    }
}

impl<T> Issued<T> {
    fn now(value: T) -> Self {
        Self {
            value,
            at: Instant::now(),
        }
    }
}

impl VerifiedTarget {
    /// Verifies `target` as a client verifies a host, by `policy` and `floor`,
    /// for `nonce`, at `now`.
    fn verify(
        policy: &TargetPolicy,
        floor: &Floor,
        nonce: &Nonce,
        target: &TargetAttestation,
        now: SystemTime,
    ) -> Result<Self, String> {
        let TargetAttestation { doc, tls_cert, .. } = target;
        let host_pk = lexe_cloud_attest::cert_key(tls_cert)
            .map_err(|e| format!("Malformed certificate: {e}"))?;
        let tls_cert = Sha256Digest::new(sha256::digest(tls_cert).to_array());

        let host = doc
            .evidence
            .vm()
            .ok_or("No AK certificate to name the host by")?;
        let (release, floor) =
            Self::verify_doc(policy, floor, nonce, &tls_cert, target, now)?;
        Ok(Self {
            release,
            host,
            host_pk,
            floor,
        })
    }

    /// [`Self::verify`]'s check of the document, which binds `tls_cert`: the
    /// release it proves, and the floor once that release is accepted.
    fn verify_doc(
        policy: &TargetPolicy,
        floor: &Floor,
        nonce: &Nonce,
        tls_cert: &Sha256Digest,
        target: &TargetAttestation,
        now: SystemTime,
    ) -> Result<(semver::Version, Option<Floor>), String> {
        let TargetAttestation {
            doc,
            collateral,
            proof,
            revocations,
            ..
        } = target;
        let log = match policy {
            // Fake evidence proves nothing, so only the binding is checked.
            TargetPolicy::Fake => {
                lexe_cloud_attest::check_binding(doc, nonce, tls_cert)
                    .map_err(|e| e.to_string())?;
                return Ok((doc.release.clone(), None));
            }
            TargetPolicy::Log(log) => log,
        };
        let policy = LogPolicy {
            floor: Some(floor.clone()),
            ..log.clone()
        };
        let proof = proof.as_ref().ok_or("No release proof")?;
        let collateral = collateral.as_ref().ok_or("No collateral")?;
        let policy = ReleasePolicy::Logged {
            policy: &policy,
            proof,
            revocations,
        };
        let verified = lexe_cloud_attest::verify(
            doc, nonce, tls_cert, policy, collateral, now,
        )
        .map_err(|e| e.to_string())?;
        let floor = verified.floor.expect("A logged release has a floor");
        Ok((verified.version, Some(floor)))
    }
}

// --- Routes --- //

/// The host's key service, or 404 `NoKeyService` without one. Unless
/// `reads_only`, the host is a key host from then on, or else 409
/// `TenantHost` if it runs tenants.
fn key_service(
    state: &RouterState,
    reads_only: bool,
) -> Result<&Arc<KeyService>, HostdApiError> {
    let key_service = state.key_service.as_ref();
    let key_service = key_service.ok_or(HostdApiError::NoKeyService)?;
    if !reads_only {
        state.role.take(Role::KeyHost)?;
    }
    Ok(key_service)
}

/// `POST /keys/deposit/key`
pub async fn deposit_key(
    State(state): State<RouterState>,
    LxJson(request): LxJson<DepositKeyRequest>,
) -> Result<LxJson<DepositKeyResponse>, HostdApiError> {
    Ok(LxJson(key_service(&state, false)?.deposit_key(request)?))
}

/// `POST /keys/deposit`
pub async fn deposit(
    State(state): State<RouterState>,
    LxJson(sealed): LxJson<SealedDeposit>,
) -> Result<LxJson<DepositResponse>, HostdApiError> {
    Ok(LxJson(key_service(&state, false)?.deposit(&sealed)?))
}

/// `POST /keys/records`, which any host with a key service answers.
pub async fn records(
    State(state): State<RouterState>,
    LxJson(request): LxJson<RecordsRequest>,
) -> Result<LxJson<RecordsResponse>, HostdApiError> {
    Ok(LxJson(key_service(&state, true)?.records(&request)?))
}

/// `POST /keys/release/begin`
pub async fn release_begin(
    State(state): State<RouterState>,
    LxJson(request): LxJson<ReleaseBeginRequest>,
) -> Result<LxJson<ReleaseBeginResponse>, HostdApiError> {
    Ok(LxJson(key_service(&state, false)?.begin(&request)?))
}

/// `POST /keys/release`: verified off the async runtime, as a target's
/// evidence takes some milliseconds of CPU.
pub async fn release(
    State(state): State<RouterState>,
    LxJson(request): LxJson<ReleaseRequest>,
) -> Result<LxJson<SealedProvisionRequest>, HostdApiError> {
    let key_service = key_service(&state, false)?.clone();
    let release = tokio::task::spawn_blocking(move || {
        key_service.release(&request, SystemTime::now())
    });
    let sealed = release.await.expect("Release panicked")?;
    Ok(LxJson(sealed))
}

mod helpers {
    use super::*;

    /// Drops the times in `released` before the window ending `now`, and
    /// returns how many are left.
    pub(super) fn within_window(
        released: &mut VecDeque<Instant>,
        now: Instant,
    ) -> usize {
        while released
            .front()
            .is_some_and(|at| now.duration_since(*at) >= LIMIT_WINDOW)
        {
            released.pop_front();
        }
        released.len()
    }

    pub(super) fn unix_secs(time: SystemTime) -> u64 {
        time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
    }
}

#[cfg(test)]
mod test {
    use std::path::Path;

    use lexe_cloud_core::{
        attest::{AttestationDoc, Evidence},
        hostd_api::TenantService,
        ids::{DataDiskId, InstanceId, TenantId},
        key_service::DepositError,
        log::ReleaseProof,
        provision::{ProvisionKey, ProvisionKeyResponse},
        release::ImageRelease,
    };
    use lexe_cloud_log::dir::LogDir;
    use lexe_crypto::ed25519;
    use tempfile::TempDir;

    use super::*;
    use crate::{
        platform,
        session::test::{host_key, root_secret},
        tls,
    };

    const ORIGIN: &str = "example.com/releases";
    const DEPOSIT_LIFETIME: Duration = Duration::from_secs(30 * 24 * 60 * 60);
    const AZURE_3_DOC: &str =
        include_str!("../../attest/tests/fixtures/azure-3-doc.json");
    const AZURE_3_MANIFEST: &str =
        include_str!("../../attest/tests/fixtures/azure-3-manifest.json");
    const AZURE_COLLATERAL: &str =
        include_str!("../../attest/tests/fixtures/azure-collateral.json");

    /// A key service, and the key that signs for it.
    struct KeyHost {
        service: KeyService,
        host_key: Arc<HostKey>,
    }

    impl KeyHost {
        fn new(policy: TargetPolicy, release: &str) -> Self {
            Self::with_max_deposits(policy, release, 4096)
        }

        fn with_max_deposits(
            policy: TargetPolicy,
            release: &str,
            max_deposits: usize,
        ) -> Self {
            let host_key = host_key();
            let release = release.parse().unwrap();
            let service = KeyService::new(
                host_key.clone(),
                policy,
                release,
                max_deposits,
                DEPOSIT_LIFETIME,
            );
            Self { service, host_key }
        }

        fn fake() -> Self {
            Self::new(TargetPolicy::Fake, "0.1.0")
        }

        /// The client's half of a deposit by `owner`, through both routes,
        /// checked as the client checks it.
        fn deposit(
            &self,
            owner: u8,
            deposit: Option<&Deposit>,
        ) -> Result<Option<DepositState>, KeyServiceError> {
            let (request, response) = self.deposit_key(owner)?;
            let sealed = self.seal(owner, &request, &response, deposit);
            let answer = self.service.deposit(&sealed)?;
            let host_pk = self.host_key.public_key();
            let state = response
                .check_answer(&request, host_pk, &answer, deposit)
                .unwrap();
            Ok(state)
        }

        fn deposit_key(
            &self,
            owner: u8,
        ) -> Result<(DepositKeyRequest, DepositKeyResponse), KeyServiceError>
        {
            let request = DepositKeyRequest {
                owner: owner_pk(owner),
                nonce: Nonce::new(SysRng::new().gen_bytes()),
            };
            let response = self.service.deposit_key(request.clone())?;
            Ok((request, response))
        }

        /// `owner`'s deposit, sealed to the key in `response`.
        fn seal(
            &self,
            owner: u8,
            request: &DepositKeyRequest,
            response: &DepositKeyResponse,
            deposit: Option<&Deposit>,
        ) -> SealedDeposit {
            let user_key = root_secret(owner).derive_user_key_pair();
            let host_pk = self.host_key.public_key();
            let rng = &mut SysRng::new();
            let policy = &self.service.policy;
            response
                .seal(rng, request, host_pk, policy, &user_key, deposit)
                .unwrap()
        }

        fn records(&self, owner: u8) -> Records {
            let user_key = root_secret(owner).derive_user_key_pair();
            let nonce = Nonce::new(SysRng::new().gen_bytes());
            let request = RecordsRequest::sign(&user_key, nonce);
            let response = self.service.records(&request).unwrap();
            let host_pk = self.host_key.public_key();
            response.check(&request, host_pk).unwrap()
        }

        /// A release of `owner`'s deposit to `target`, for `tenant`, with the
        /// request as `tamper` leaves it. Returns the target's key and what
        /// the key service sealed to it.
        fn release_with(
            &self,
            owner: u8,
            target: &Target,
            tenant: u8,
            tamper: impl FnOnce(&mut ReleaseRequest),
        ) -> Result<(ProvisionKey, SealedProvisionRequest), KeyServiceError>
        {
            let begin = ReleaseBeginRequest {
                owner: owner_pk(owner),
            };
            let nonce = self.service.begin(&begin)?.nonce;
            let (key, mut request) = request_for(owner, target, tenant, nonce);
            tamper(&mut request);
            let sealed = self.service.release(&request, SystemTime::now())?;
            Ok((key, sealed))
        }

        fn release(
            &self,
            owner: u8,
            target: &Target,
            tenant: u8,
        ) -> Result<(ProvisionKey, SealedProvisionRequest), KeyServiceError>
        {
            self.release_with(owner, target, tenant, |_| ())
        }
    }

    /// A host to release to: its certificate and its key, under fake
    /// evidence from the AK certificate `ak_cert`.
    struct Target {
        cert: Vec<u8>,
        key: HostKey,
        ak_cert: Vec<u8>,
    }

    impl Target {
        fn new(ak_cert: &[u8]) -> Self {
            let (cert, _, key) = tls::self_signed().unwrap();
            Self {
                cert: cert.to_vec(),
                key,
                ak_cert: ak_cert.to_vec(),
            }
        }

        /// Its document for `nonce`, with nothing else to prove it by.
        fn attestation(&self, nonce: Nonce) -> TargetAttestation {
            let mut evidence = platform::fake_evidence();
            let Evidence::AzureCvm(azure) = &mut evidence else {
                unreachable!()
            };
            azure.ak_cert_chain = vec![self.ak_cert.clone()];
            let tls_cert = sha256::digest(&self.cert).to_array();
            let doc = AttestationDoc {
                version: AttestationDoc::VERSION,
                release: semver::Version::new(0, 1, 0),
                nonce,
                tls_cert: Sha256Digest::new(tls_cert),
                evidence,
            };
            TargetAttestation {
                doc,
                tls_cert: self.cert.clone(),
                collateral: None,
                proof: None,
                revocations: Vec::new(),
            }
        }

        /// Its signed provision key for `tenant` and [`deposit`]'s ids.
        fn provision_key(
            &self,
            tenant: u8,
            nonce: Nonce,
            data_disk: DataDiskState,
        ) -> (ProvisionKey, ProvisionKeyResponse) {
            let request = ProvisionKeyRequest {
                tenant_id: TenantId::from_array([tenant; 16]),
                instance_id: deposit(0).instance_id,
                data_disk_id: deposit(0).data_disk_id,
                nonce,
            };
            let rng = &mut SysRng::new();
            let key = ProvisionKey::new(rng, request, data_disk);
            let response = key.response(self.key.sign(&key.transcript()));
            (key, response)
        }
    }

    /// The control plane's request for a release of `owner`'s deposit to
    /// `target`, for `tenant`, with `nonce`, and the target's key.
    fn request_for(
        owner: u8,
        target: &Target,
        tenant: u8,
        nonce: Nonce,
    ) -> (ProvisionKey, ReleaseRequest) {
        let (key, provision_key) =
            target.provision_key(tenant, nonce, DataDiskState::Existing);
        let request = ReleaseRequest {
            owner: owner_pk(owner),
            nonce,
            tenant_id: TenantId::from_array([tenant; 16]),
            target: target.attestation(nonce),
            provision_key,
        };
        (key, request)
    }

    fn owner_pk(owner: u8) -> UserPk {
        root_secret(owner).derive_user_pk()
    }

    /// `owner`'s deposit, for desktop `02…` and disk `03…`, with the tenant
    /// service `lexebot`.
    fn deposit(owner: u8) -> Deposit {
        let service = TenantService::new("lexebot".to_owned(), "cfg".into());
        Deposit {
            instance_id: InstanceId::from_array([2; 16]),
            data_disk_id: DataDiskId::from_array([3; 16]),
            host_secret: root_secret(owner).derive_host_secret(),
            service: Some(service.unwrap()),
        }
    }

    #[track_caller]
    fn assert_err<T: std::fmt::Debug>(
        result: Result<T, KeyServiceError>,
        expected: impl Fn(&KeyServiceError) -> bool,
    ) {
        let err = result.unwrap_err();
        assert!(expected(&err), "Unexpected error: {err}");
    }

    #[test]
    fn deposits_and_withdrawals_answer_what_is_held() {
        let key_host = KeyHost::fake();
        assert_eq!(key_host.records(1), Records::default());

        let state = key_host.deposit(1, Some(&deposit(1))).unwrap().unwrap();
        assert_eq!(state.instance_id, deposit(1).instance_id);
        assert_eq!(state.service.as_deref(), Some("lexebot"));
        let records = key_host.records(1);
        assert_eq!(records.deposit, Some(state));
        assert_eq!(key_host.records(2), Records::default());

        assert_eq!(key_host.deposit(1, None).unwrap(), None);
        assert_eq!(key_host.records(1), Records::default());
        // Withdrawing what isn't there holds nothing still.
        assert_eq!(key_host.deposit(1, None).unwrap(), None);
    }

    /// A sealed deposit opens once, with its own owner's key from this key
    /// service, within a minute: it can't be replayed, swapped between
    /// owners, or opened by another key host.
    #[test]
    fn deposits_open_once_with_their_owners_key() {
        let key_host = KeyHost::fake();
        let deposit = deposit(1);

        // Replayed.
        let (request, response) = key_host.deposit_key(1).unwrap();
        let sealed = key_host.seal(1, &request, &response, Some(&deposit));
        key_host.service.deposit(&sealed).unwrap();
        let replayed = key_host.service.deposit(&sealed);
        assert_err(replayed, |e| matches!(e, KeyServiceError::NoDepositKey(_)));

        // Swapped to another owner, who has a key, or who hasn't.
        let (request, response) = key_host.deposit_key(1).unwrap();
        let mut swapped = key_host.seal(1, &request, &response, Some(&deposit));
        swapped.owner = owner_pk(2);
        let err = key_host.service.deposit(&swapped);
        assert_err(err, |e| matches!(e, KeyServiceError::NoDepositKey(_)));
        key_host.deposit_key(2).unwrap();
        let err = key_host.service.deposit(&swapped);
        assert_err(err, |e| matches!(e, KeyServiceError::Open(_)));
        assert_eq!(key_host.records(2).deposit, None);

        // Sealed to another key host's key.
        let other = KeyHost::fake();
        let (request, response) = other.deposit_key(1).unwrap();
        let sealed = other.seal(1, &request, &response, Some(&deposit));
        key_host.deposit_key(1).unwrap();
        let err = key_host.service.deposit(&sealed);
        assert_err(err, |e| matches!(e, KeyServiceError::Open(_)));

        // Expired, or replaced by the owner's next key, which it then used.
        let (request, response) = key_host.deposit_key(1).unwrap();
        let sealed = key_host.seal(1, &request, &response, None);
        let mut state = key_host.service.state.lock().unwrap();
        state.deposit_keys.get_mut(&owner_pk(1)).unwrap().at -= ISSUED_TTL;
        drop(state);
        let err = key_host.service.deposit(&sealed);
        assert_err(err, |e| matches!(e, KeyServiceError::NoDepositKey(_)));
        let (request, response) = key_host.deposit_key(1).unwrap();
        let old = key_host.seal(1, &request, &response, None);
        key_host.deposit_key(1).unwrap();
        let err = key_host.service.deposit(&old);
        assert_err(err, |e| matches!(e, KeyServiceError::Open(_)));

        // Every refusal left the first deposit as it was.
        assert!(key_host.records(1).deposit.is_some());
    }

    /// A deposit sealed to the owner's key but signed by anyone else, as
    /// the control plane or a host that once had the host secret would.
    #[test]
    fn deposits_must_be_signed_by_their_owner() {
        let key_host = KeyHost::fake();
        let (request, response) = key_host.deposit_key(1).unwrap();
        let user_key = root_secret(2).derive_user_key_pair();
        let rng = &mut SysRng::new();
        let host_pk = key_host.host_key.public_key();
        let policy = &key_host.service.policy;
        let deposit = deposit(1);
        let sealed = response.seal(
            rng,
            &request,
            host_pk,
            policy,
            &user_key,
            Some(&deposit),
        );
        assert!(matches!(sealed, Err(DepositError::NotOwner)));

        // Sealed as the client's half would, with another user's signature.
        let mut forged = key_host.service.state.lock().unwrap();
        let key = forged.deposit_keys.remove(&owner_pk(1)).unwrap().value;
        drop(forged);
        let json = serde_json::to_vec(&Some(&deposit)).unwrap();
        let message = SealedDeposit::signed_message(&key.transcript(), &json);
        let plaintext =
            [user_key.sign_raw(&message).as_slice(), json.as_slice()].concat();
        let sealed = response
            .deposit_pk
            .seal(rng, &key.transcript(), &[], &plaintext)
            .unwrap();
        let mut state = key_host.service.state.lock().unwrap();
        state.deposit_keys.insert(owner_pk(1), Issued::now(key));
        drop(state);
        let forged = SealedDeposit {
            owner: owner_pk(1),
            sealed,
        };
        let err = key_host.service.deposit(&forged);
        assert_err(err, |e| matches!(e, KeyServiceError::NotOwner));
        assert_eq!(key_host.records(1).deposit, None);
    }

    #[test]
    fn deposit_keys_are_bounded() {
        let key_host = KeyHost::fake();
        for owner in 0..MAX_PENDING as u8 {
            key_host.deposit_key(owner).unwrap();
        }
        let err = key_host.deposit_key(MAX_PENDING as u8);
        assert_err(err, |e| matches!(e, KeyServiceError::TooMany));
        // An owner that has one may replace it, and expired ones make room.
        key_host.deposit_key(0).unwrap();
        for issued in key_host
            .service
            .state
            .lock()
            .unwrap()
            .deposit_keys
            .values_mut()
        {
            issued.at -= ISSUED_TTL;
        }
        key_host.deposit_key(MAX_PENDING as u8).unwrap();
    }

    /// At its most deposits, the key service refuses a new owner's, and
    /// never drops another's for it.
    #[test]
    fn deposits_stop_at_the_cap() {
        let key_host =
            KeyHost::with_max_deposits(TargetPolicy::Fake, "0.1.0", 2);
        key_host.deposit(1, Some(&deposit(1))).unwrap();
        key_host.deposit(2, Some(&deposit(2))).unwrap();
        let err = key_host.deposit(3, Some(&deposit(3)));
        assert_err(err, |e| matches!(e, KeyServiceError::DepositsFull(2)));
        assert!(key_host.records(1).deposit.is_some());
        assert!(key_host.records(2).deposit.is_some());
        assert_eq!(key_host.records(3).deposit, None);

        // An owner may replace its own, and a withdrawal makes room.
        key_host.deposit(1, Some(&deposit(1))).unwrap();
        key_host.deposit(2, None).unwrap();
        key_host.deposit(3, Some(&deposit(3))).unwrap();
    }

    /// A deposit lasts its lifetime: its state says until when, and then it
    /// is dropped, so no release of it begins.
    #[test]
    fn deposits_expire() {
        let key_host = KeyHost::fake();
        let state = key_host.deposit(1, Some(&deposit(1))).unwrap().unwrap();
        let lifetime = DEPOSIT_LIFETIME.as_secs();
        assert_eq!(state.expires_at, state.deposited_at + lifetime);
        let begin = ReleaseBeginRequest { owner: owner_pk(1) };
        key_host.service.begin(&begin).unwrap();

        let mut held = key_host.service.state.lock().unwrap();
        let owner = held.owners.get_mut(&owner_pk(1)).unwrap();
        owner.deposit.as_mut().unwrap().expires_at = state.deposited_at;
        drop(held);
        let err = key_host.service.begin(&begin);
        assert_err(err, |e| matches!(e, KeyServiceError::NoDeposit(_)));
        assert_eq!(key_host.records(1), Records::default());
    }

    #[test]
    fn records_are_read_only_by_their_owner() {
        let key_host = KeyHost::fake();
        key_host.deposit(1, Some(&deposit(1))).unwrap();
        let user_key = root_secret(2).derive_user_key_pair();
        let nonce = Nonce::new([4; 32]);
        let mut request = RecordsRequest::sign(&user_key, nonce);
        request.owner = owner_pk(1);
        let err = key_host.service.records(&request);
        assert_err(err, |e| matches!(e, KeyServiceError::NotOwner));
    }

    /// A release seals the deposit to the target's provision key: the
    /// owner's host secret, for the deposit's desktop and service, expecting
    /// its disk, and the release shows in the owner's records.
    #[test]
    fn releases_seal_the_deposit_for_the_target() {
        let key_host = KeyHost::fake();
        key_host.deposit(1, Some(&deposit(1))).unwrap();
        let target = Target::new(b"vm-a");

        let (key, sealed) = key_host.release(1, &target, 7).unwrap();
        let provision = key.open(&sealed).unwrap();
        assert_eq!(provision.tenant_id, TenantId::from_array([7; 16]));
        assert_eq!(provision.instance_id, deposit(1).instance_id);
        assert_eq!(provision.data_disk_id, deposit(1).data_disk_id);
        assert!(provision.expect_existing);
        assert_eq!(provision.owner, owner_pk(1));
        assert_eq!(
            provision.host_secret.expose_secret(),
            deposit(1).host_secret.expose_secret(),
        );
        assert_eq!(provision.service, deposit(1).service);
        assert_eq!(provision.wait, ProvisionWait::Claimed);

        let records = key_host.records(1);
        let [record] = &records.releases[..] else {
            panic!("{records:?}");
        };
        assert_eq!(record.release, semver::Version::new(0, 1, 0));
        assert_eq!(record.tenant_id, TenantId::from_array([7; 16]));
        let vm_a = Sha256Digest::new(sha256::digest(b"vm-a").to_array());
        assert_eq!(record.host, vm_a);

        // The records outlive a withdrawal, and only then go.
        key_host.deposit(1, None).unwrap();
        assert_eq!(key_host.records(1).releases.len(), 1);
    }

    /// The nonce must be the owner's, fresh and unused, and the owner must
    /// hold a deposit, at `begin` and still at the release.
    #[test]
    fn releases_need_the_owners_nonce_and_deposit() {
        let key_host = KeyHost::fake();
        let target = Target::new(b"vm-a");
        let begin = ReleaseBeginRequest { owner: owner_pk(1) };
        let err = key_host.service.begin(&begin);
        assert_err(err, |e| matches!(e, KeyServiceError::NoDeposit(_)));
        key_host.deposit(1, Some(&deposit(1))).unwrap();
        key_host.deposit(2, Some(&deposit(2))).unwrap();

        let other_owners = |r: &mut ReleaseRequest| r.owner = owner_pk(2);
        let err = key_host.release_with(1, &target, 7, other_owners);
        assert_err(err, |e| matches!(e, KeyServiceError::NoReleaseNonce(_)));
        let unknown = |r: &mut ReleaseRequest| r.nonce = Nonce::new([9; 32]);
        let err = key_host.release_with(1, &target, 7, unknown);
        assert_err(err, |e| matches!(e, KeyServiceError::NoReleaseNonce(_)));

        // Used, whether or not the release succeeded, or expired.
        let release = |request: &ReleaseRequest| {
            key_host.service.release(request, SystemTime::now())
        };
        let nonce = key_host.service.begin(&begin).unwrap().nonce;
        let (_, request) = request_for(1, &target, 7, nonce);
        release(&request).unwrap();
        let err = release(&request);
        assert_err(err, |e| matches!(e, KeyServiceError::NoReleaseNonce(_)));
        let nonce = key_host.service.begin(&begin).unwrap().nonce;
        let (_, mut request) = request_for(1, &target, 7, nonce);
        request.target.doc.nonce = Nonce::new([9; 32]);
        release(&request).unwrap_err();
        let (_, request) = request_for(1, &target, 7, nonce);
        let err = release(&request);
        assert_err(err, |e| matches!(e, KeyServiceError::NoReleaseNonce(_)));
        let nonce = key_host.service.begin(&begin).unwrap().nonce;
        let mut state = key_host.service.state.lock().unwrap();
        state.release_nonces.get_mut(&nonce).unwrap().at -= ISSUED_TTL;
        drop(state);
        let (_, request) = request_for(1, &target, 7, nonce);
        let err = release(&request);
        assert_err(err, |e| matches!(e, KeyServiceError::NoReleaseNonce(_)));

        // Withdrawn between the nonce and the release.
        let nonce = key_host.service.begin(&begin).unwrap().nonce;
        key_host.deposit(1, None).unwrap();
        let (_, request) = request_for(1, &target, 7, nonce);
        let err = release(&request);
        assert_err(err, |e| matches!(e, KeyServiceError::NoDeposit(_)));
    }

    #[test]
    fn release_nonces_are_bounded() {
        let key_host = KeyHost::fake();
        key_host.deposit(1, Some(&deposit(1))).unwrap();
        let begin = ReleaseBeginRequest { owner: owner_pk(1) };
        for _ in 0..MAX_PENDING {
            key_host.service.begin(&begin).unwrap();
        }
        let err = key_host.service.begin(&begin);
        assert_err(err, |e| matches!(e, KeyServiceError::TooMany));
    }

    /// The target must have answered the nonce, on the connection whose
    /// certificate signed the provision key, for the deposit's desktop and
    /// an existing disk, and name its VM.
    #[test]
    fn releases_go_only_to_the_attested_target_for_the_desktop() {
        let key_host = KeyHost::fake();
        key_host.deposit(1, Some(&deposit(1))).unwrap();
        let target = Target::new(b"vm-a");
        let untrusted = |e: &KeyServiceError| {
            matches!(e, KeyServiceError::TargetUntrusted(_))
        };

        let tamperings: [fn(&mut ReleaseRequest); 7] = [
            // A document for another nonce.
            |r| r.target.doc.nonce = Nonce::new([9; 32]),
            // Another certificate than the document binds.
            |r| r.target.tls_cert = Target::new(b"vm-a").cert,
            // A provision key from another host, or the right host's for
            // another tenant than the request's.
            |r| {
                let other = Target::new(b"vm-a");
                let nonce = r.nonce;
                r.provision_key =
                    other.provision_key(7, nonce, DataDiskState::Existing).1;
            },
            |r| r.tenant_id = TenantId::from_array([8; 16]),
            // A key whose answer was tampered with.
            |r| r.provision_key.data_disk = DataDiskState::Absent,
            // No AK certificate, or a TDX document, which names no VM.
            |r| {
                let Evidence::AzureCvm(azure) = &mut r.target.doc.evidence
                else {
                    unreachable!()
                };
                azure.ak_cert_chain.clear();
            },
            |r| {
                let td_quote = platform::FAKE_EVIDENCE.to_vec();
                let tdx = lexe_cloud_core::attest::TdxEvidence { td_quote };
                r.target.doc.evidence = Evidence::Tdx(tdx);
            },
        ];
        for tamper in tamperings {
            let err = key_host.release_with(1, &target, 7, tamper);
            assert_err(err, untrusted);
        }

        // A provision key for another desktop's ids.
        let err = key_host.release_with(1, &target, 7, |r| {
            let request = ProvisionKeyRequest {
                tenant_id: r.tenant_id,
                instance_id: InstanceId::from_array([9; 16]),
                data_disk_id: deposit(1).data_disk_id,
                nonce: r.nonce,
            };
            let key = ProvisionKey::new(
                &mut SysRng::new(),
                request,
                DataDiskState::Existing,
            );
            r.provision_key = key.response(target.key.sign(&key.transcript()));
        });
        assert_err(err, untrusted);

        // A blank disk, which the deposit never formats.
        let err = key_host.release_with(1, &target, 7, |r| {
            let nonce = r.nonce;
            r.provision_key =
                target.provision_key(7, nonce, DataDiskState::Blank).1;
        });
        assert_err(err, |e| matches!(e, KeyServiceError::BlankDisk));

        // Absent is fine: provisioning then waits for the disk, and refuses
        // a blank one.
        key_host
            .release_with(1, &target, 7, |r| {
                let nonce = r.nonce;
                r.provision_key =
                    target.provision_key(7, nonce, DataDiskState::Absent).1;
            })
            .unwrap();
        assert_eq!(key_host.records(1).releases.len(), 1);
    }

    /// At most [`RELEASES_PER_OWNER`] of an owner's deposit, and
    /// [`RELEASES_PER_HOST`] to a host's VM, within the hour.
    #[test]
    fn releases_are_limited_per_owner_and_host() {
        let key_host = KeyHost::fake();
        for owner in 1..=4 {
            key_host.deposit(owner, Some(&deposit(owner))).unwrap();
        }
        let target = Target::new(b"vm-a");
        for _ in 0..RELEASES_PER_OWNER {
            key_host.release(1, &target, 7).unwrap();
        }
        let begin = ReleaseBeginRequest { owner: owner_pk(1) };
        let err = key_host.service.begin(&begin);
        assert_err(err, |e| matches!(e, KeyServiceError::OwnerLimit(_)));

        // Checked again at the release: one begun within the limit.
        let nonce = key_host
            .service
            .begin(&ReleaseBeginRequest { owner: owner_pk(2) });
        let nonce = nonce.unwrap().nonce;
        for _ in 0..RELEASES_PER_OWNER {
            key_host.release(2, &target, 7).unwrap();
        }
        let err = key_host.release_with(2, &target, 7, |r| r.nonce = nonce);
        assert_err(err, |e| matches!(e, KeyServiceError::OwnerLimit(_)));

        // The host's limit, whoever's deposits go there.
        let host_left = RELEASES_PER_HOST - 2 * RELEASES_PER_OWNER;
        for _ in 0..host_left {
            key_host.release(3, &target, 7).unwrap();
        }
        let err = key_host.release(3, &target, 7);
        assert_err(err, |e| matches!(e, KeyServiceError::HostLimit(_)));
        // Another VM is counted on its own, by its AK certificate.
        key_host.release(3, &Target::new(b"vm-b"), 7).unwrap();
        assert_eq!(key_host.records(1).releases.len(), RELEASES_PER_OWNER);

        // An hour later, both have room again.
        let later = Instant::now() + LIMIT_WINDOW;
        let mut state = key_host.service.state.lock().unwrap();
        state.check_owner(&owner_pk(1), later).unwrap();
        let vm_a = Sha256Digest::new(sha256::digest(b"vm-a").to_array());
        state.check_host(&vm_a, later).unwrap();
    }

    /// The floor only rises: a target verified at an older floor is refused
    /// once a release raised it, and a release at a smaller checkpoint
    /// raises the version alone.
    #[test]
    fn the_floor_only_rises() {
        let key_host = KeyHost::new(Log::new().policy(), "0.1.0");
        let mut state = key_host.service.state.lock().unwrap();
        state.raise_floor(&floor(5, "0.2.0"));
        assert_eq!(state.floor, floor(5, "0.2.0"));

        // Verified against the floor before that raise, then checked under
        // the lock after it.
        let err = state.check_floor(&floor(5, "0.1.0"));
        assert_err(err, |e| matches!(e, KeyServiceError::TargetUntrusted(_)));
        state.check_floor(&floor(9, "0.2.0")).unwrap();

        state.raise_floor(&floor(3, "0.3.0"));
        assert_eq!(state.floor, floor(5, "0.3.0"));
        state.raise_floor(&floor(9, "0.1.0"));
        assert_eq!(state.floor, floor(9, "0.3.0"));
    }

    /// An owner's records keep the latest [`MAX_RECORDS`] releases.
    #[test]
    fn records_keep_the_latest_releases() {
        let key_host = KeyHost::fake();
        key_host.deposit(1, Some(&deposit(1))).unwrap();
        let mut state = key_host.service.state.lock().unwrap();
        for at in 0..=MAX_RECORDS as u64 {
            let record = ReleaseRecord {
                at,
                release: semver::Version::new(0, 1, 0),
                host: Sha256Digest::new([1; 32]),
                tenant_id: TenantId::from_array([1; 16]),
            };
            state.record(&owner_pk(1), record, Instant::now());
        }
        drop(state);
        let releases = key_host.records(1).releases;
        assert_eq!(releases.len(), MAX_RECORDS);
        assert_eq!(releases[0].at, 1);
    }

    // --- The release log --- //

    /// A release log in a temporary directory, and its keys.
    struct Log {
        _dir: TempDir,
        log: LogDir,
        log_key: ed25519::KeyPair,
        release_key: ed25519::KeyPair,
    }

    impl Log {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let log_key = ed25519::KeyPair::for_test(1);
            let log = LogDir::init(dir.path(), ORIGIN, &log_key).unwrap();
            Self {
                _dir: dir,
                log,
                log_key,
                release_key: ed25519::KeyPair::for_test(2),
            }
        }

        /// The key service's policy for this log, with no witnesses.
        fn policy(&self) -> TargetPolicy {
            TargetPolicy::Log(LogPolicy {
                allow_debug: false,
                floor: None,
                log_key: *self.log_key.public_key(),
                log_name: ORIGIN.to_owned(),
                release_key: *self.release_key.public_key(),
                witness_keys: Vec::new(),
                witness_threshold: 0,
            })
        }

        /// Appends `version`, and returns its proof.
        fn append(
            &mut self,
            version: &str,
            image: ImageRelease,
        ) -> ReleaseProof {
            let (release_key, log_key) = (&self.release_key, &self.log_key);
            let version = version.parse().unwrap();
            let index = self
                .log
                .append_release(version, image, 1, release_key, log_key)
                .unwrap();
            self.log.prove(index)
        }

        fn revoke(&mut self, image_id: Sha256Digest) -> ReleaseProof {
            let (release_key, log_key) = (&self.release_key, &self.log_key);
            let reason = "CVE-2026-0001".to_owned();
            let index = self
                .log
                .revoke(image_id, reason, 2, release_key, log_key)
                .unwrap();
            self.log.prove(index)
        }
    }

    /// The fixture's release, 0.1.0, which predicts `azure-3-doc.json`'s
    /// PCRs.
    fn azure_3_image() -> ImageRelease {
        let mut json =
            serde_json::from_str::<serde_json::Value>(AZURE_3_MANIFEST)
                .unwrap();
        json.as_object_mut().unwrap().remove("version");
        serde_json::from_value(json).unwrap()
    }

    /// The real document, as the target's for its own challenge, which binds
    /// a stand-in certificate hash, so it is checked as
    /// [`VerifiedTarget::verify_doc`].
    fn verify_azure_3(
        policy: &TargetPolicy,
        floor: &Floor,
        proof: ReleaseProof,
        revocations: Vec<ReleaseProof>,
    ) -> Result<(semver::Version, Option<Floor>), String> {
        let doc = serde_json::from_str::<AttestationDoc>(AZURE_3_DOC).unwrap();
        let tls_cert =
            "750b4f33676b7ab91f404a066e89abde7a1c39fc366e69c0eaf702d0abab6067"
                .parse::<Sha256Digest>()
                .unwrap();
        let nonce = doc.nonce;
        let target = TargetAttestation {
            doc,
            tls_cert: Vec::new(),
            collateral: Some(serde_json::from_str(AZURE_COLLATERAL).unwrap()),
            proof: Some(proof),
            revocations,
        };
        // Within the fixtures' validity; see `attest/tests/fixtures`.
        let now = UNIX_EPOCH + Duration::from_secs(1_794_027_600);
        VerifiedTarget::verify_doc(
            policy, floor, &nonce, &tls_cert, &target, now,
        )
    }

    fn floor(tree_size: u64, version: &str) -> Floor {
        Floor {
            tree_size,
            version: version.parse().unwrap(),
        }
    }

    /// A real host passes by its release's proof from the log, and the floor
    /// then rises to it. Not one whose release is revoked, older than the
    /// floor, or proven at an older checkpoint than the floor.
    #[test]
    fn real_hosts_pass_by_their_release_in_the_log() {
        let mut log = Log::new();
        let proof = log.append("0.1.0", azure_3_image());
        let policy = log.policy();

        let verified =
            verify_azure_3(&policy, &floor(0, "0.1.0"), proof.clone(), vec![]);
        assert_eq!(
            verified.unwrap(),
            (semver::Version::new(0, 1, 0), Some(floor(1, "0.1.0")))
        );

        // Older than the key host's own release, or a smaller checkpoint
        // than it accepted before: stale.
        let err =
            verify_azure_3(&policy, &floor(0, "0.2.0"), proof.clone(), vec![]);
        assert!(err.unwrap_err().contains("older than release 0.2.0"));
        let err =
            verify_azure_3(&policy, &floor(2, "0.1.0"), proof.clone(), vec![]);
        assert!(err.unwrap_err().contains("smaller than tree size 2"));

        // Revoked.
        let revocation = log.revoke(azure_3_image().image_id);
        let proof = log.log.prove(0);
        let err = verify_azure_3(
            &policy,
            &floor(0, "0.1.0"),
            proof,
            vec![revocation],
        );
        assert!(err.unwrap_err().contains("revoked"));
    }

    /// A proof that the log's keys didn't sign, or for a debug image.
    #[test]
    fn forged_proofs_and_debug_images_fail() {
        let mut log = Log::new();
        let proof = log.append("0.1.0", azure_3_image());

        let mut other = Log::new();
        other.log_key = ed25519::KeyPair::for_test(8);
        other.release_key = ed25519::KeyPair::for_test(9);
        let forged = other_log(&mut other, azure_3_image());
        let err =
            verify_azure_3(&log.policy(), &floor(0, "0.1.0"), forged, vec![]);
        assert!(err.unwrap_err().contains("no signature from the log key"));

        let mut tampered = proof.clone();
        tampered.proof.leaf_index += 1;
        let err =
            verify_azure_3(&log.policy(), &floor(0, "0.1.0"), tampered, vec![]);
        assert!(err.unwrap_err().starts_with("Release proof rejected"));

        let debug = ImageRelease {
            debug: true,
            ..azure_3_image()
        };
        let proof = log.append("0.2.0", debug);
        let err =
            verify_azure_3(&log.policy(), &floor(0, "0.1.0"), proof, vec![]);
        assert!(err.unwrap_err().contains("Debug image"));
    }

    /// A proof from a log made with `log`'s keys, under its own origin.
    fn other_log(log: &mut Log, image: ImageRelease) -> ReleaseProof {
        let dir = tempfile::tempdir().unwrap();
        let path: &Path = dir.path();
        log.log = LogDir::init(path, ORIGIN, &log.log_key).unwrap();
        log._dir = dir;
        log.append("0.1.0", image)
    }

    /// Through the route, under a log policy: a host whose evidence fails,
    /// and one whose proof the floor makes stale, are refused, and neither
    /// counts as a release.
    #[test]
    fn release_by_the_log_refuses_failing_hosts() {
        let mut log = Log::new();
        let proof = log.append("0.1.0", azure_3_image());
        let key_host = KeyHost::new(log.policy(), "0.1.0");
        key_host.deposit(1, Some(&deposit(1))).unwrap();
        let target = Target::new(b"vm-a");
        let collateral = serde_json::from_str(AZURE_COLLATERAL).unwrap();
        let with_proof = |r: &mut ReleaseRequest| {
            r.target.proof = Some(proof.clone());
            r.target.collateral = Some(collateral);
        };

        // Fake evidence, though the release is logged.
        let err = key_host.release_with(1, &target, 7, with_proof);
        let err = err.unwrap_err();
        assert!(err.to_string().contains("malformed certificate"), "{err}");

        // No proof, or a stale one.
        let err = key_host.release_with(1, &target, 7, |_| ());
        assert!(err.unwrap_err().to_string().contains("No release proof"));
        key_host.service.state.lock().unwrap().floor = floor(5, "0.1.0");
        let err = key_host.release_with(1, &target, 7, |r| {
            r.target.proof = Some(proof.clone());
            r.target.collateral =
                Some(serde_json::from_str(AZURE_COLLATERAL).unwrap());
        });
        let err = err.unwrap_err();
        assert!(
            err.to_string().contains("smaller than tree size 5"),
            "{err}"
        );

        assert!(key_host.records(1).releases.is_empty());
    }
}
