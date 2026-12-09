//! The key service (`lexe_cloud_core::key_service`), on a host whose image
//! names a target policy: owners' deposits, kept in memory only, and their
//! release to other hosts, which it verifies first as a client would, by
//! that policy alone; and its handoff of all it holds to the KMS host that
//! replaces it, which it verifies likewise, and as a KMS host.
//!
//! Nothing here outlives hostd: deposits, records, limits, the floor and
//! the keys and nonces it issued all go when it stops, unless it handed them
//! off, and a host secret is zeroized as its deposit is replaced, withdrawn,
//! handed off, forgotten or dropped.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::extract::State;
use lexe_byte_array::ByteArray;
use lexe_cloud_attest::{Expect, ReleasePolicy};
use lexe_cloud_core::{
    attest::Nonce,
    hostd_api::{Empty, ProvisionRequest, ProvisionWait, TenantService},
    ids::{DataDiskId, InstanceId, TenantId},
    key_service::{
        CertKey, DepositKey, DepositKeyRequest, DepositKeyResponse,
        DepositResponse, ForgetRequest, HandoffBeginResponse, HandoffError,
        HandoffHost, HandoffLink, HandoffOwner, HandoffRequest, HandoffState,
        Handoffs, HeldDeposit, KeyHostId, OpenError, Records, RecordsRequest,
        RecordsResponse, ReleaseBeginRequest, ReleaseBeginResponse,
        ReleaseRecord, ReleaseRequest, SealedDeposit, SealedHandoff,
        TakeoverBeginResponse, TakeoverKey, TakeoverKeyRequest,
        TakeoverKeyResponse, TakeoverResponse, TargetAttestation, TargetPolicy,
    },
    keys::{HostSecret, UserPk},
    log::{Floor, LogPolicy},
    measure::Sha256Digest,
    provision::{
        DataDiskState, ProvisionKeyRequest, SealError, SealedProvisionRequest,
    },
    role::Role,
    session::HostSig,
};
use lexe_crypto::{
    hpke,
    rng::{RngExt, SysRng},
};
use lexe_sha256::sha256;
use secrecy::{ExposeSecret, Secret};

use self::helpers::{ago, keep_latest, unix_secs, within_window};
use crate::{
    api::{ControlPlane, HostdApiError, RouterState},
    extract::LxJson,
    tls::HostKey,
};

/// How long a deposit key, a release nonce, or a handoff's nonce or key may
/// wait to be used.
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
/// How many handoff links a key host keeps, the latest.
const MAX_LINKS: usize = 64;

pub struct KeyService {
    /// The key of the attested TLS certificate, which signs every answer
    /// that needs it.
    host_key: Arc<HostKey>,
    /// Its public half, which a link to this host names.
    cert_key: CertKey,
    /// What targets must pass, as the image names it.
    policy: TargetPolicy,
    /// The most owners it holds at once, with a deposit or only records of
    /// one, so also the most deposits.
    max_deposits: usize,
    /// How long it holds a deposit before it drops it.
    deposit_lifetime: Duration,
    state: Mutex<KeyState>,
}

#[allow(clippy::large_enum_variant)] // One per hostd
enum KeyState {
    Serving(Serving),
    /// It handed all it held to another key host, so it holds nothing and
    /// takes nothing until hostd restarts.
    HandedOff {
        /// The links that led to it, oldest first, then its own.
        links: VecDeque<HandoffLink>,
    },
}

struct Serving {
    /// Deposit keys issued and not used yet, at most one per owner.
    deposit_keys: HashMap<UserPk, Issued<DepositKey>>,
    /// Release nonces issued and not used yet, with their owners.
    release_nonces: HashMap<Nonce, Issued<UserPk>>,
    /// The nonce of its own handoff, issued and not used yet.
    handoff_nonce: Option<Issued<Nonce>>,
    /// Its takeover from another key host, between its steps.
    takeover: Option<Issued<Takeover>>,
    held: Holdings,
}

/// What a handoff moves: the deposits, their records, the limits' counts,
/// the floor and the links.
struct Holdings {
    /// Owners with a deposit, or with records of one.
    owners: HashMap<UserPk, Owner>,
    /// When each host, by its VM, was released to within the window.
    hosts: HashMap<Sha256Digest, VecDeque<Instant>>,
    /// The newest release and largest checkpoint accepted: trust never rolls
    /// back, and starts at this host's own release.
    floor: Floor,
    /// The links that led to this host, oldest first.
    links: VecDeque<HandoffLink>,
}

/// A takeover on the new host: the nonce it issued for the old host's
/// document, then the key it signed once it verified the old host.
enum Takeover {
    Nonce(Nonce),
    Key(TakeoverKey),
}

struct Issued<T> {
    value: T,
    at: Instant,
}

#[derive(Default)]
struct Owner {
    /// Boxed, so that the deposit stays where it is as the owners' map
    /// grows, and leaves no copy of its secret behind.
    deposit: Option<Box<HeldDeposit>>,
    /// The latest releases, oldest first.
    records: VecDeque<ReleaseRecord>,
    /// When its releases within the window were sealed.
    released: VecDeque<Instant>,
}

/// A target that passed every check.
#[derive(Debug)]
struct VerifiedTarget {
    /// The release it proved it runs.
    release: semver::Version,
    /// Its VM: the SHA-256 of its AK certificate.
    host: Sha256Digest,
    /// Its certificate's key.
    host_pk: CertKey,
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
    #[error(
        "This key host handed all it held to another, so it holds nothing \
         and takes nothing"
    )]
    HandedOff,
    #[error(
        "This key host holds a deposit, a record or a link, so it takes over \
         from no other"
    )]
    NotEmpty,
    #[error(
        "No such handoff nonce or takeover key: none was issued, or it \
         expired or was used"
    )]
    NoHandoff,
    #[error(
        "This key host is taking over from another, so it serves no client \
         until it has: try again in a minute"
    )]
    TakingOver,
    #[error(transparent)]
    Handoff(#[from] HandoffError),
}

impl KeyService {
    /// A key service whose host runs `release`, which releases to hosts that
    /// pass `policy`, and holds at most `max_deposits` owners, each deposit
    /// for `deposit_lifetime`.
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
        let held = Holdings {
            owners: HashMap::new(),
            hosts: HashMap::new(),
            floor,
            links: VecDeque::new(),
        };
        let state = KeyState::Serving(Serving {
            deposit_keys: HashMap::new(),
            release_nonces: HashMap::new(),
            handoff_nonce: None,
            takeover: None,
            held,
        });
        Self {
            cert_key: host_key.cert_key(),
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
        let keys = &mut state.serving_clients()?.deposit_keys;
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
        let serving = state.serving_clients()?;
        let key = serving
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
        serving.held.drop_expired(now);
        let owners = &mut serving.held.owners;
        match deposit {
            Some(deposit) => {
                // At its most owners, a new one takes the place of the owner
                // with only records whose latest is oldest.
                let new = !owners.contains_key(&owner);
                while new && owners.len() >= self.max_deposits {
                    let oldest = owners
                        .iter()
                        .filter(|(_, o)| o.deposit.is_none())
                        .min_by_key(|(_, o)| o.records.back().map(|r| r.at))
                        .map(|(owner, _)| *owner);
                    let full = KeyServiceError::DepositsFull(owners.len());
                    owners.remove(&oldest.ok_or(full)?);
                }
                let expires_at = now + self.deposit_lifetime.as_secs();
                let held = Box::new(HeldDeposit::new(deposit, now, expires_at));
                let service = held.service.as_ref().map(|s| s.name());
                tracing::info!(%owner, ?service, "Took a deposit");
                owners.entry(owner).or_default().deposit = Some(held);
            }
            None => {
                if let Some(o) = owners.get_mut(&owner) {
                    o.deposit = None;
                    if o.records.is_empty() {
                        owners.remove(&owner);
                    }
                }
                tracing::info!(%owner, "Withdrew a deposit");
            }
        }

        let held = owners.get(&owner).and_then(|o| o.deposit.as_deref());
        let json = serde_json::to_string(&held.map(HeldDeposit::state))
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
            let held = &mut state.serving_clients()?.held;
            held.drop_expired(unix_secs(SystemTime::now()));
            let owner = held.owners.get(&request.owner);
            Records {
                deposit: owner
                    .and_then(|o| o.deposit.as_deref())
                    .map(HeldDeposit::state),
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
        let serving = state.serving_clients()?;
        serving.held.check_owner(&owner, Instant::now())?;
        let nonces = &mut serving.release_nonces;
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
            let serving = state.serving_clients()?;
            let issued = serving.release_nonces.remove(nonce);
            let fresh = issued.filter(|issued| {
                issued.value == *owner && issued.at.elapsed() < ISSUED_TTL
            });
            fresh.ok_or(KeyServiceError::NoReleaseNonce(*owner))?;
            serving.held.check_owner(owner, Instant::now())?;
            serving.held.floor.clone()
        };

        let floor = Some(&floor);
        let target = VerifiedTarget::verify(
            &self.policy,
            floor,
            nonce,
            target,
            Expect::AnyHost,
            now,
        )
        .map_err(KeyServiceError::TargetUntrusted)?;

        let mut state = self.state.lock().unwrap();
        let held = &mut state.serving_clients()?.held;
        let now_instant = Instant::now();
        held.check_owner(owner, now_instant)?;
        held.check_host(&target.host, now_instant)?;
        if let Some(floor) = &target.floor {
            held.check_floor(floor)?;
        }
        let deposit = held
            .owners
            .get(owner)
            .and_then(|o| o.deposit.as_ref())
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
        let host_pk = target.host_pk.as_slice();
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
        held.record(owner, record, now_instant);
        if let Some(floor) = &target.floor {
            held.raise_floor(floor);
        }
        Ok(sealed)
    }

    /// A handoff's first step, on the new host: a nonce for the old host's
    /// document, in place of any takeover in progress. It must hold nothing.
    pub fn takeover_begin(
        &self,
    ) -> Result<TakeoverBeginResponse, KeyServiceError> {
        let mut state = self.state.lock().unwrap();
        let serving = state.serving()?;
        serving.held.check_empty()?;
        let nonce = Nonce::new(SysRng::new().gen_bytes());
        serving.takeover = Some(Issued::now(Takeover::Nonce(nonce)));
        Ok(TakeoverBeginResponse { nonce })
    }

    /// A handoff's second step, on the old host: a nonce for the new host's
    /// document, in place of any it issued.
    pub fn handoff_begin(
        &self,
    ) -> Result<HandoffBeginResponse, KeyServiceError> {
        let mut state = self.state.lock().unwrap();
        let serving = state.serving()?;
        let nonce = Nonce::new(SysRng::new().gen_bytes());
        serving.handoff_nonce = Some(Issued::now(nonce));
        Ok(HandoffBeginResponse { nonce })
    }

    /// A handoff's third step, on the new host, at `now`: a key for the old
    /// host to seal all it holds to. In this order:
    ///
    /// 1. The nonce, which this request uses up whatever follows, must be the
    ///    one it issued at the first step; it must hold nothing.
    /// 2. The old host must pass verification by the policy as a KMS host, for
    ///    the nonce, but at any release: a roll moves from an older one.
    /// 3. Signs a fresh key for both nonces and its policy, and keeps it with
    ///    the old host's certificate key, in place of any takeover in progress,
    ///    if it still holds nothing.
    pub fn takeover_key(
        &self,
        request: &TakeoverKeyRequest,
        now: SystemTime,
    ) -> Result<TakeoverKeyResponse, KeyServiceError> {
        let TakeoverKeyRequest {
            nonce,
            handoff_nonce,
            source,
        } = request;

        {
            let mut state = self.state.lock().unwrap();
            let serving = state.serving()?;
            let issued = serving.takeover.take_if(|issued| {
                matches!(&issued.value, Takeover::Nonce(n) if n == nonce)
            });
            let fresh =
                issued.filter(|issued| issued.at.elapsed() < ISSUED_TTL);
            fresh.ok_or(KeyServiceError::NoHandoff)?;
            serving.held.check_empty()?;
        }

        let source = VerifiedTarget::verify(
            &self.policy,
            None,
            nonce,
            source,
            Expect::KeyHost,
            now,
        )
        .map_err(KeyServiceError::TargetUntrusted)?;

        let rng = &mut SysRng::new();
        let key = TakeoverKey::new(
            rng,
            *handoff_nonce,
            *nonce,
            &self.policy,
            source.host_pk,
        );
        let response = key.response(self.host_key.sign(&key.transcript()));
        let mut state = self.state.lock().unwrap();
        let serving = state.serving()?;
        serving.held.check_empty()?;
        serving.takeover = Some(Issued::now(Takeover::Key(key)));
        Ok(response)
    }

    /// A handoff's fourth step, on the old host, at `now`: seals all it holds
    /// to the new host's key, and holds nothing. In this order:
    ///
    /// 1. The nonce, which this request uses up whatever follows, must be the
    ///    one it issued at the second step.
    /// 2. The new host must pass verification by the policy as a KMS host, at
    ///    no older a release and checkpoint than the floor.
    /// 3. The new host's attested certificate key must have signed its key for
    ///    both nonces and this host's policy.
    /// 4. Under one lock: the new host's release must be no older than the
    ///    floor as it is now, which then rises to it; this host seals all it
    ///    holds, signs its link to the new host, and from then on holds
    ///    nothing. If the seal fails, it holds all it held.
    pub fn handoff(
        &self,
        request: &HandoffRequest,
        now: SystemTime,
    ) -> Result<SealedHandoff, KeyServiceError> {
        let HandoffRequest {
            nonce,
            takeover_nonce,
            target,
            key,
        } = request;

        let floor = {
            let mut state = self.state.lock().unwrap();
            let serving = state.serving()?;
            let issued = serving
                .handoff_nonce
                .take_if(|issued| issued.value == *nonce);
            let fresh =
                issued.filter(|issued| issued.at.elapsed() < ISSUED_TTL);
            fresh.ok_or(KeyServiceError::NoHandoff)?;
            serving.held.floor.clone()
        };

        let floor = Some(&floor);
        let target = VerifiedTarget::verify(
            &self.policy,
            floor,
            nonce,
            target,
            Expect::KeyHost,
            now,
        )
        .map_err(KeyServiceError::TargetUntrusted)?;
        let transcript = key
            .check(nonce, takeover_nonce, &target.host_pk, &self.policy)
            .map_err(|e| KeyServiceError::TargetUntrusted(e.to_string()))?;

        let mut state = self.state.lock().unwrap();
        let held = &mut state.serving()?.held;
        if let Some(floor) = &target.floor {
            held.check_floor(floor)?;
            held.raise_floor(floor);
        }
        let unix_now = unix_secs(SystemTime::now());
        let now_instant = Instant::now();
        let handoff = held.hand_off(unix_now, now_instant);
        let sign = |message: &[u8]| self.host_key.sign(message);
        let rng = &mut SysRng::new();
        let sealed = match key.seal(rng, &transcript, &handoff, sign) {
            Ok(sealed) => sealed,
            Err(e) => {
                held.take_over(handoff, unix_now, now_instant);
                return Err(e.into());
            }
        };

        let to = KeyHostId {
            cert_key: target.host_pk,
            vm: target.host,
        };
        let message =
            HandoffLink::signed_message(&self.cert_key, &to, unix_now);
        let link = HandoffLink {
            from: self.cert_key,
            to,
            at: unix_now,
            sig: self.host_key.sign(&message),
        };
        let deposits = handoff.owners.iter().filter(|o| o.deposit.is_some());
        let deposits = deposits.count();
        let mut links = VecDeque::from(handoff.links);
        links.push_back(link.clone());
        keep_latest(&mut links);
        *state = KeyState::HandedOff { links };
        tracing::info!(deposits, to = %target.host, "Handed off");
        Ok(SealedHandoff { sealed, link })
    }

    /// A handoff's last step, on the new host, at `now`: takes all the old
    /// host held. Its key opens `sealed` until it has taken one, or its minute
    /// ends; the old host it verified must have signed the state inside and
    /// its link to this host. It must hold nothing.
    pub fn takeover(
        &self,
        sealed: &SealedHandoff,
        now: SystemTime,
    ) -> Result<TakeoverResponse, KeyServiceError> {
        let mut state = self.state.lock().unwrap();
        let serving = state.serving()?;
        let key = match &serving.takeover {
            Some(Issued {
                value: Takeover::Key(key),
                at,
            }) if at.elapsed() < ISSUED_TTL => key,
            _ => return Err(KeyServiceError::NoHandoff),
        };
        serving.held.check_empty()?;
        let handoff =
            key.open(sealed, &self.cert_key).map_err(|e| match e {
                HandoffError::BadSig | HandoffError::OtherLink =>
                    KeyServiceError::TargetUntrusted(e.to_string()),
                e => KeyServiceError::Handoff(e),
            })?;

        serving.takeover = None;
        let held = &mut serving.held;
        held.take_over(handoff, unix_secs(now), Instant::now());
        held.links.push_back(sealed.link.clone());
        keep_latest(&mut held.links);
        let deposits = held.deposits();
        let from = &sealed.link.from;
        tracing::info!(deposits, %from, "Took over");
        Ok(TakeoverResponse {
            deposits: deposits as u64,
        })
    }

    /// The most a [`SealedHandoff`] to this host may be, as JSON.
    pub fn takeover_limit(&self) -> usize {
        helpers::takeover_limit(self.max_deposits)
    }

    /// The links that led to this host, oldest first, then its own once it
    /// has handed off.
    pub fn handoffs(&self) -> Result<Handoffs, KeyServiceError> {
        let links = match &mut *self.state.lock().unwrap() {
            KeyState::HandedOff { links } => links.clone(),
            state => state.serving_clients()?.held.links.clone(),
        };
        Ok(Handoffs {
            links: links.into(),
        })
    }

    /// Drops any deposit for each of `request`'s desktops, which the control
    /// plane deleted, as a withdrawal does: its owner keeps its records.
    pub fn forget(
        &self,
        request: &ForgetRequest,
    ) -> Result<(), KeyServiceError> {
        let forgotten = request.instance_ids.iter().collect::<HashSet<_>>();
        let mut state = self.state.lock().unwrap();
        let held = &mut state.serving_clients()?.held;
        held.drop_deposits(
            |deposit| forgotten.contains(&deposit.instance_id),
            "Forgot a deleted desktop's deposit",
        );
        Ok(())
    }
}

impl KeyState {
    /// What it holds while it serves, or that it handed off.
    fn serving(&mut self) -> Result<&mut Serving, KeyServiceError> {
        match self {
            Self::Serving(serving) => Ok(serving),
            Self::HandedOff { .. } => Err(KeyServiceError::HandedOff),
        }
    }

    /// What it holds while it serves clients, which it doesn't while it takes
    /// over from another key host: not until it has taken all the other held,
    /// or its takeover expires.
    fn serving_clients(&mut self) -> Result<&mut Serving, KeyServiceError> {
        let serving = self.serving()?;
        let taking_over = serving.takeover.as_ref();
        if taking_over.is_some_and(|t| t.at.elapsed() < ISSUED_TTL) {
            return Err(KeyServiceError::TakingOver);
        }
        Ok(serving)
    }
}

impl Holdings {
    /// Drops every deposit that has expired at `now`, in seconds since the
    /// Unix epoch.
    fn drop_expired(&mut self, now: u64) {
        self.drop_deposits(
            |held| held.expires_at <= now,
            "Dropped an expired deposit",
        );
    }

    /// Drops every deposit that `drop` picks, logging `why` for each, and
    /// every owner then left with neither a deposit nor records.
    fn drop_deposits(
        &mut self,
        drop: impl Fn(&HeldDeposit) -> bool,
        why: &str,
    ) {
        for (owner, held) in &mut self.owners {
            if held.deposit.as_deref().is_some_and(&drop) {
                held.deposit = None;
                tracing::info!(%owner, "{why}");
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

    /// How many deposits it holds.
    fn deposits(&self) -> usize {
        self.owners.values().filter(|o| o.deposit.is_some()).count()
    }

    /// Checks that it holds no deposit, record or link, as a key host must to
    /// take over from another.
    fn check_empty(&self) -> Result<(), KeyServiceError> {
        let Self {
            owners,
            hosts,
            floor: _,
            links,
        } = self;
        if !owners.is_empty() || !hosts.is_empty() || !links.is_empty() {
            return Err(KeyServiceError::NotEmpty);
        }
        Ok(())
    }

    /// Moves out all it holds at `now`, `unix_now` in seconds since the Unix
    /// epoch, as a handoff carries it: every deposit unexpired, and every
    /// release within its window by how many seconds ago it was sealed. It
    /// keeps its floor.
    fn hand_off(&mut self, unix_now: u64, now: Instant) -> HandoffState {
        self.drop_expired(unix_now);
        let ages = |released: &mut VecDeque<Instant>| {
            within_window(released, now);
            let age = |at: &Instant| now.duration_since(*at).as_secs();
            released.iter().map(age).collect::<Vec<_>>()
        };
        let owners = self
            .owners
            .drain()
            .map(|(owner, mut o)| HandoffOwner {
                owner,
                released: ages(&mut o.released),
                deposit: o.deposit,
                records: o.records.into(),
            })
            .collect();
        let hosts = self
            .hosts
            .drain()
            .map(|(host, mut released)| HandoffHost {
                host,
                released: ages(&mut released),
            })
            .collect();
        HandoffState {
            floor: self.floor.clone(),
            links: std::mem::take(&mut self.links).into(),
            owners,
            hosts,
        }
    }

    /// Takes all `state` holds, at `now`, `unix_now` in seconds since the
    /// Unix epoch: each deposit until the expiry it came with, unless that
    /// has passed, each release counted from when it was sealed, the floor,
    /// part by part where it is higher, and the links.
    fn take_over(&mut self, state: HandoffState, unix_now: u64, now: Instant) {
        let HandoffState {
            floor,
            links,
            owners,
            hosts,
        } = state;
        let window = LIMIT_WINDOW.as_secs();
        let instants = |ages: Vec<u64>| {
            let ages = ages.into_iter().filter(|age| *age < window);
            let mut released = ages
                .map(|age| ago(now, Duration::from_secs(age)))
                .collect::<VecDeque<_>>();
            released.make_contiguous().sort();
            released
        };

        self.owners.reserve(owners.len());
        for handed in owners {
            let deposit = handed.deposit.filter(|d| d.expires_at > unix_now);
            let owner = Owner {
                deposit,
                records: handed.records.into(),
                released: instants(handed.released),
            };
            if owner.deposit.is_some() || !owner.records.is_empty() {
                self.owners.insert(handed.owner, owner);
            }
        }
        for HandoffHost { host, released } in hosts {
            let released = instants(released);
            if !released.is_empty() {
                self.hosts.insert(host, released);
            }
        }
        self.raise_floor(&floor);
        self.links.extend(links);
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
    /// Verifies `target` as a client verifies a host of the role `expect`
    /// names, by `policy` and `floor`, if any, for `nonce`, at `now`.
    fn verify(
        policy: &TargetPolicy,
        floor: Option<&Floor>,
        nonce: &Nonce,
        target: &TargetAttestation,
        expect: Expect,
        now: SystemTime,
    ) -> Result<Self, String> {
        let TargetAttestation { doc, tls_cert, .. } = target;
        let host_pk = lexe_cloud_attest::cert_key(tls_cert)
            .map_err(|e| format!("Malformed certificate: {e}"))?;
        let host_pk = CertKey::try_from_vec(host_pk)
            .map_err(|_| "Not a P-256 certificate key")?;
        let tls_cert = Sha256Digest::new(sha256::digest(tls_cert).to_array());

        let host = doc
            .evidence
            .vm()
            .ok_or("No AK certificate to name the host by")?;
        let (release, floor) = Self::verify_doc(
            policy, floor, nonce, &tls_cert, target, expect, now,
        )?;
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
        floor: Option<&Floor>,
        nonce: &Nonce,
        tls_cert: &Sha256Digest,
        target: &TargetAttestation,
        expect: Expect,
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
            // Fake evidence proves nothing, not even a role, so only the
            // binding is checked.
            TargetPolicy::Fake => {
                lexe_cloud_attest::check_binding(doc, nonce, tls_cert)
                    .map_err(|e| e.to_string())?;
                return Ok((doc.release.clone(), None));
            }
            TargetPolicy::Log(log) => log,
        };
        let policy = LogPolicy {
            floor: floor.cloned(),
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
            doc, nonce, tls_cert, policy, expect, collateral, now,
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
async fn key_service(
    state: &RouterState,
    reads_only: bool,
) -> Result<&Arc<KeyService>, HostdApiError> {
    let key_service = state.key_service.as_ref();
    let key_service = key_service.ok_or(HostdApiError::NoKeyService)?;
    if !reads_only {
        state.role.take(Role::KeyHost).await?;
    }
    Ok(key_service)
}

/// `POST /keys/kms`, with the control plane's token: makes this host a KMS
/// host now, before any client asks it for a key, so that its attestation
/// says so from then on. Again on a KMS host, it does nothing; a tenant host
/// refuses it with 409 `TenantHost`.
pub async fn kms(
    _: ControlPlane,
    State(state): State<RouterState>,
) -> Result<LxJson<Empty>, HostdApiError> {
    key_service(&state, false).await?;
    Ok(LxJson(Empty {}))
}

/// `POST /keys/deposit/key`
pub async fn deposit_key(
    State(state): State<RouterState>,
    LxJson(request): LxJson<DepositKeyRequest>,
) -> Result<LxJson<DepositKeyResponse>, HostdApiError> {
    Ok(LxJson(
        key_service(&state, false).await?.deposit_key(request)?,
    ))
}

/// `POST /keys/deposit`
pub async fn deposit(
    State(state): State<RouterState>,
    LxJson(sealed): LxJson<SealedDeposit>,
) -> Result<LxJson<DepositResponse>, HostdApiError> {
    Ok(LxJson(key_service(&state, false).await?.deposit(&sealed)?))
}

/// `POST /keys/records`, which any host with a key service answers.
pub async fn records(
    State(state): State<RouterState>,
    LxJson(request): LxJson<RecordsRequest>,
) -> Result<LxJson<RecordsResponse>, HostdApiError> {
    Ok(LxJson(key_service(&state, true).await?.records(&request)?))
}

/// `POST /keys/release/begin`
pub async fn release_begin(
    State(state): State<RouterState>,
    LxJson(request): LxJson<ReleaseBeginRequest>,
) -> Result<LxJson<ReleaseBeginResponse>, HostdApiError> {
    Ok(LxJson(key_service(&state, false).await?.begin(&request)?))
}

/// `POST /keys/release`
pub async fn release(
    State(state): State<RouterState>,
    LxJson(request): LxJson<ReleaseRequest>,
) -> Result<LxJson<SealedProvisionRequest>, HostdApiError> {
    off_runtime(&state, move |key_service| {
        key_service.release(&request, SystemTime::now())
    })
    .await
    .map(LxJson)
}

/// `POST /keys/takeover/begin`, with the control plane's token.
pub async fn takeover_begin(
    _: ControlPlane,
    State(state): State<RouterState>,
) -> Result<LxJson<TakeoverBeginResponse>, HostdApiError> {
    Ok(LxJson(key_service(&state, false).await?.takeover_begin()?))
}

/// `POST /keys/handoff/begin`, with the control plane's token.
pub async fn handoff_begin(
    _: ControlPlane,
    State(state): State<RouterState>,
) -> Result<LxJson<HandoffBeginResponse>, HostdApiError> {
    Ok(LxJson(key_service(&state, false).await?.handoff_begin()?))
}

/// `POST /keys/takeover/key`, with the control plane's token.
pub async fn takeover_key(
    _: ControlPlane,
    State(state): State<RouterState>,
    LxJson(request): LxJson<TakeoverKeyRequest>,
) -> Result<LxJson<TakeoverKeyResponse>, HostdApiError> {
    off_runtime(&state, move |key_service| {
        key_service.takeover_key(&request, SystemTime::now())
    })
    .await
    .map(LxJson)
}

/// `POST /keys/handoff`, with the control plane's token.
pub async fn handoff(
    _: ControlPlane,
    State(state): State<RouterState>,
    LxJson(request): LxJson<HandoffRequest>,
) -> Result<LxJson<SealedHandoff>, HostdApiError> {
    off_runtime(&state, move |key_service| {
        key_service.handoff(&request, SystemTime::now())
    })
    .await
    .map(LxJson)
}

/// `POST /keys/takeover`, with the control plane's token.
pub async fn takeover(
    _: ControlPlane,
    State(state): State<RouterState>,
    LxJson(sealed): LxJson<SealedHandoff>,
) -> Result<LxJson<TakeoverResponse>, HostdApiError> {
    off_runtime(&state, move |key_service| {
        key_service.takeover(&sealed, SystemTime::now())
    })
    .await
    .map(LxJson)
}

/// `POST /keys/forget`, with the control plane's token.
pub async fn forget(
    _: ControlPlane,
    State(state): State<RouterState>,
    LxJson(request): LxJson<ForgetRequest>,
) -> Result<LxJson<Empty>, HostdApiError> {
    key_service(&state, false).await?.forget(&request)?;
    Ok(LxJson(Empty {}))
}

/// `GET /keys/handoffs`, which any host with a key service answers.
pub async fn handoffs(
    State(state): State<RouterState>,
) -> Result<LxJson<Handoffs>, HostdApiError> {
    Ok(LxJson(key_service(&state, true).await?.handoffs()?))
}

/// Runs `f` with the host's key service, as a key host, off the async
/// runtime: verifying a host takes some milliseconds of CPU, and a handoff's
/// state up to seconds.
async fn off_runtime<T: Send + 'static>(
    state: &RouterState,
    f: impl FnOnce(&KeyService) -> Result<T, KeyServiceError> + Send + 'static,
) -> Result<T, HostdApiError> {
    let key_service = key_service(state, false).await?.clone();
    let done = tokio::task::spawn_blocking(move || f(&key_service));
    Ok(done.await.expect("The key service panicked")?)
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

    /// The instant `age` before `now`, or the oldest this host can represent,
    /// as `Instant`s may start at its boot.
    pub(super) fn ago(now: Instant, age: Duration) -> Instant {
        if let Some(then) = now.checked_sub(age) {
            return then;
        }
        // Subtracts each step that fits, halving it when it doesn't.
        let (mut then, mut step) = (now, age);
        while !step.is_zero() {
            match then.checked_sub(step) {
                Some(earlier) => then = earlier,
                None => step /= 2,
            }
        }
        then
    }

    /// Drops the oldest of `links` beyond the latest [`MAX_LINKS`].
    pub(super) fn keep_latest(links: &mut VecDeque<HandoffLink>) {
        while links.len() > MAX_LINKS {
            links.pop_front();
        }
    }

    /// The most a [`SealedHandoff`] may be, as JSON, from a key host that
    /// holds at most `max_deposits`: a state with as many owners of the
    /// largest size, each with a deposit with a service config of the largest
    /// size, [`MAX_RECORDS`] records and [`RELEASES_PER_OWNER`] releases,
    /// each to a host of its own, and [`MAX_LINKS`] links, sealed and in
    /// base64, with the new link. Each age is within the window, every other
    /// number the most its type holds, and each version the longest without
    /// a pre-release or build.
    pub(super) fn takeover_limit(max_deposits: usize) -> usize {
        fn json_len(value: &impl serde::Serialize) -> usize {
            serde_json::to_vec(value).expect("Serializes to JSON").len()
        }

        let max = u64::MAX;
        let id = [u8::MAX; 16];
        let digest = Sha256Digest::new([u8::MAX; 32]);
        let version = semver::Version::new(max, max, max);
        let age = LIMIT_WINDOW.as_secs() - 1;
        let name = "a".repeat(TenantService::MAX_NAME_LEN);
        let config = "a".repeat(TenantService::MAX_CONFIG_LEN - "\"\"".len());
        let service = TenantService::new(name, config.into())
            .expect("The largest service is a service");
        let deposit = HeldDeposit {
            instance_id: InstanceId::from_array(id),
            data_disk_id: DataDiskId::from_array(id),
            host_secret: HostSecret::new(Secret::new([u8::MAX; 32])),
            service: Some(service),
            deposited_at: max,
            expires_at: max,
        };
        let record = ReleaseRecord {
            at: max,
            release: version.clone(),
            host: digest,
            tenant_id: TenantId::from_array(id),
        };
        let owner = HandoffOwner {
            owner: UserPk::new([u8::MAX; 32]),
            deposit: Some(Box::new(deposit)),
            records: vec![record; MAX_RECORDS],
            released: vec![age; RELEASES_PER_OWNER],
        };
        let host = HandoffHost {
            host: digest,
            released: vec![age],
        };
        let link = HandoffLink {
            from: CertKey::from_array([u8::MAX; 65]),
            to: KeyHostId {
                cert_key: CertKey::from_array([u8::MAX; 65]),
                vm: digest,
            },
            at: max,
            sig: HostSig::new([u8::MAX; 64]),
        };
        let empty = HandoffState {
            floor: Floor {
                tree_size: max,
                version,
            },
            links: vec![link.clone(); MAX_LINKS],
            owners: Vec::new(),
            hosts: Vec::new(),
        };

        // Each owner and host adds its JSON and a comma.
        let hosts = RELEASES_PER_OWNER * (json_len(&host) + 1);
        let per_owner = json_len(&owner) + 1 + hosts;
        let state = max_deposits
            .saturating_mul(per_owner)
            .saturating_add(json_len(&empty));
        let plaintext = HostSig::LEN.saturating_add(state);
        let sealed = plaintext.saturating_add(hpke::SEAL_OVERHEAD);
        let base64 = sealed.div_ceil(3).saturating_mul(4);
        let framing = SealedHandoff {
            sealed: Vec::new(),
            link,
        };
        json_len(&framing).saturating_add(base64)
    }
}

#[cfg(test)]
mod test {
    use std::path::Path;

    use axum::{http::StatusCode, response::IntoResponse};
    use lexe_cloud_core::{
        attest::{AttestationDoc, Evidence},
        hostd_api::TenantService,
        ids::{DataDiskId, InstanceId, TenantId},
        key_service::{Deposit, DepositError, DepositState, follow},
        log::ReleaseProof,
        provision::{ProvisionKey, ProvisionKeyResponse},
        release::ImageRelease,
    };
    use lexe_cloud_log::dir::LogDir;
    use lexe_crypto::ed25519;
    use tempfile::TempDir;

    use super::*;
    use crate::{platform, session::test::root_secret, tls};

    const ORIGIN: &str = "example.com/releases";
    const DEPOSIT_LIFETIME: Duration = Duration::from_secs(30 * 24 * 60 * 60);
    const AZURE_3_DOC: &str =
        include_str!("../../attest/tests/fixtures/azure-3-doc.json");
    const AZURE_3_MANIFEST: &str =
        include_str!("../../attest/tests/fixtures/azure-3-manifest.json");
    const AZURE_COLLATERAL: &str =
        include_str!("../../attest/tests/fixtures/azure-collateral.json");

    /// A key service, and the host it runs on.
    struct KeyHost {
        service: KeyService,
        host: Target,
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
            let host = Target::new(&SysRng::new().gen_bytes::<16>());
            let release = release.parse().unwrap();
            let service = KeyService::new(
                host.key.clone(),
                policy,
                release,
                max_deposits,
                DEPOSIT_LIFETIME,
            );
            Self { service, host }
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
            let host_pk = self.host.key.public_key();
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
            let host_pk = self.host.key.public_key();
            let rng = &mut SysRng::new();
            let policy = &self.service.policy;
            response
                .seal(rng, request, host_pk, policy, &user_key, deposit)
                .unwrap()
        }

        /// Runs `f` on what the key service holds while it serves.
        fn serving<T>(&self, f: impl FnOnce(&mut Serving) -> T) -> T {
            f(self.service.state.lock().unwrap().serving().unwrap())
        }

        fn records(&self, owner: u8) -> Records {
            self.try_records(owner).unwrap()
        }

        fn try_records(&self, owner: u8) -> Result<Records, KeyServiceError> {
            let user_key = root_secret(owner).derive_user_key_pair();
            let nonce = Nonce::new(SysRng::new().gen_bytes());
            let request = RecordsRequest::sign(&user_key, nonce);
            let response = self.service.records(&request)?;
            let host_pk = self.host.key.public_key();
            Ok(response.check(&request, host_pk).unwrap())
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
        key: Arc<HostKey>,
        ak_cert: Vec<u8>,
    }

    impl Target {
        fn new(ak_cert: &[u8]) -> Self {
            let (cert, _, key) = tls::self_signed().unwrap();
            Self {
                cert: cert.to_vec(),
                key: Arc::new(key),
                ak_cert: ak_cert.to_vec(),
            }
        }

        /// Its VM, by its AK certificate.
        fn vm(&self) -> Sha256Digest {
            Sha256Digest::new(sha256::digest(&self.ak_cert).to_array())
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

    /// A desktop other than [`deposit`]'s.
    fn other_desktop() -> InstanceId {
        InstanceId::from_array([9; 16])
    }

    /// `owner`'s deposit, as [`deposit`]'s but for [`other_desktop`].
    fn other_deposit(owner: u8) -> Deposit {
        Deposit {
            instance_id: other_desktop(),
            ..deposit(owner)
        }
    }

    fn forget<const N: usize>(instance_ids: [InstanceId; N]) -> ForgetRequest {
        ForgetRequest {
            instance_ids: instance_ids.to_vec(),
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
        key_host.serving(|s| {
            s.deposit_keys.get_mut(&owner_pk(1)).unwrap().at -= ISSUED_TTL;
        });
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
        let host_pk = key_host.host.key.public_key();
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
        let key = key_host
            .serving(|s| s.deposit_keys.remove(&owner_pk(1)).unwrap().value);
        let json = serde_json::to_vec(&Some(&deposit)).unwrap();
        let message = SealedDeposit::signed_message(&key.transcript(), &json);
        let plaintext =
            [user_key.sign_raw(&message).as_slice(), json.as_slice()].concat();
        let sealed = response
            .deposit_pk
            .seal(rng, &key.transcript(), &[], &plaintext)
            .unwrap();
        key_host
            .serving(|s| s.deposit_keys.insert(owner_pk(1), Issued::now(key)));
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
        key_host.serving(|s| {
            for issued in s.deposit_keys.values_mut() {
                issued.at -= ISSUED_TTL;
            }
        });
        key_host.deposit_key(MAX_PENDING as u8).unwrap();
    }

    /// At its most owners, the key service refuses a new owner's deposit if
    /// every owner holds one, and never drops another's for it.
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

    /// At its most owners, a new owner's deposit takes the place of the
    /// owner with only records whose latest is oldest, so that a handoff
    /// carries at most that many owners.
    #[test]
    fn new_deposits_drop_the_oldest_records() {
        let key_host =
            KeyHost::with_max_deposits(TargetPolicy::Fake, "0.1.0", 3);
        let record = |at| ReleaseRecord {
            at,
            release: semver::Version::new(0, 1, 0),
            host: Sha256Digest::new([1; 32]),
            tenant_id: TenantId::from_array([1; 16]),
        };
        key_host.deposit(1, Some(&deposit(1))).unwrap();
        // Owner 2's latest record is newer than owner 3's, its first older.
        for (owner, ats) in [(2, [1, 5]), (3, [3, 3])] {
            key_host.serving(|s| {
                let held = s.held.owners.entry(owner_pk(owner)).or_default();
                held.records.extend(ats.map(record));
            });
        }
        let owners = |key_host: &KeyHost| {
            let owners = |s: &mut Serving| {
                s.held.owners.keys().copied().collect::<HashSet<_>>()
            };
            key_host.serving(owners)
        };
        let pks = |owners: [u8; 3]| HashSet::from(owners.map(owner_pk));

        key_host.deposit(4, Some(&deposit(4))).unwrap();
        assert_eq!(owners(&key_host), pks([1, 2, 4]));
        key_host.deposit(5, Some(&deposit(5))).unwrap();
        assert_eq!(owners(&key_host), pks([1, 4, 5]));
        let err = key_host.deposit(6, Some(&deposit(6)));
        assert_err(err, |e| matches!(e, KeyServiceError::DepositsFull(3)));
        assert_eq!(owners(&key_host), pks([1, 4, 5]));

        // A record-only owner that deposits again is no new owner.
        key_host.deposit(1, None).unwrap();
        key_host.serving(|s| {
            let held = s.held.owners.entry(owner_pk(1)).or_default();
            held.records.push_back(record(9));
        });
        key_host.deposit(1, Some(&deposit(1))).unwrap();
        assert_eq!(owners(&key_host), pks([1, 4, 5]));

        let new = KeyHost::fake();
        hand_off(&key_host, &new).unwrap();
        assert_eq!(owners(&new), pks([1, 4, 5]));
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

        key_host.serving(|s| {
            let owner = s.held.owners.get_mut(&owner_pk(1)).unwrap();
            owner.deposit.as_mut().unwrap().expires_at = state.deposited_at;
        });
        let err = key_host.service.begin(&begin);
        assert_err(err, |e| matches!(e, KeyServiceError::NoDeposit(_)));
        assert_eq!(key_host.records(1), Records::default());
    }

    /// Forgetting a desktop drops any deposit for it, as a withdrawal does:
    /// its owner keeps its records. A desktop with none is no matter.
    #[test]
    fn forgetting_drops_a_deleted_desktops_deposit() {
        let key_host = KeyHost::fake();
        let (desktop_1, desktop_2) = (deposit(1).instance_id, other_desktop());
        key_host.deposit(1, Some(&deposit(1))).unwrap();
        key_host.deposit(2, Some(&other_deposit(2))).unwrap();
        key_host.release(1, &Target::new(b"vm-a"), 7).unwrap();

        let unknown = InstanceId::from_array([7; 16]);
        key_host.service.forget(&forget([unknown])).unwrap();
        assert!(key_host.records(1).deposit.is_some());
        key_host
            .service
            .forget(&forget([desktop_1, unknown]))
            .unwrap();
        let records = key_host.records(1);
        assert_eq!(records.deposit, None);
        assert_eq!(records.releases.len(), 1);
        let begin = ReleaseBeginRequest { owner: owner_pk(1) };
        let err = key_host.service.begin(&begin);
        assert_err(err, |e| matches!(e, KeyServiceError::NoDeposit(_)));
        assert!(key_host.records(2).deposit.is_some());

        // Owner 2 is left with nothing to hold.
        key_host.service.forget(&forget([desktop_2])).unwrap();
        let owners = key_host.serving(|s| s.held.owners.len());
        assert_eq!(owners, 1);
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

    /// Pins a release request's names, which the control plane sends.
    #[test]
    fn release_request_json_names() {
        let target = Target::new(b"vm-a");
        let (_, request) = request_for(1, &target, 7, Nonce::new([4; 32]));
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json["tenant_id"], "07".repeat(16));
        let parsed = serde_json::from_value::<ReleaseRequest>(json).unwrap();
        assert_eq!(parsed, request);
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
        key_host.serving(|s| {
            s.release_nonces.get_mut(&nonce).unwrap().at -= ISSUED_TTL;
        });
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
        let vm_a = Sha256Digest::new(sha256::digest(b"vm-a").to_array());
        key_host.serving(|s| {
            s.held.check_owner(&owner_pk(1), later).unwrap();
            s.held.check_host(&vm_a, later).unwrap();
        });
    }

    /// The floor only rises: a target verified at an older floor is refused
    /// once a release raised it, and a release at a smaller checkpoint
    /// raises the version alone.
    #[test]
    fn the_floor_only_rises() {
        let key_host = KeyHost::new(Log::new().policy(), "0.1.0");
        let mut state = key_host.service.state.lock().unwrap();
        let held = &mut state.serving().unwrap().held;
        held.raise_floor(&floor(5, "0.2.0"));
        assert_eq!(held.floor, floor(5, "0.2.0"));

        // Verified against the floor before that raise, then checked under
        // the lock after it.
        let err = held.check_floor(&floor(5, "0.1.0"));
        assert_err(err, |e| matches!(e, KeyServiceError::TargetUntrusted(_)));
        held.check_floor(&floor(9, "0.2.0")).unwrap();

        held.raise_floor(&floor(3, "0.3.0"));
        assert_eq!(held.floor, floor(5, "0.3.0"));
        held.raise_floor(&floor(9, "0.1.0"));
        assert_eq!(held.floor, floor(9, "0.3.0"));
    }

    /// An owner's records keep the latest [`MAX_RECORDS`] releases.
    #[test]
    fn records_keep_the_latest_releases() {
        let key_host = KeyHost::fake();
        key_host.deposit(1, Some(&deposit(1))).unwrap();
        key_host.serving(|s| {
            for at in 0..=MAX_RECORDS as u64 {
                let record = ReleaseRecord {
                    at,
                    release: semver::Version::new(0, 1, 0),
                    host: Sha256Digest::new([1; 32]),
                    tenant_id: TenantId::from_array([1; 16]),
                };
                s.held.record(&owner_pk(1), record, Instant::now());
            }
        });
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

    /// [`verify_azure_3_as`] any host.
    fn verify_azure_3(
        policy: &TargetPolicy,
        floor: &Floor,
        proof: ReleaseProof,
        revocations: Vec<ReleaseProof>,
    ) -> Result<(semver::Version, Option<Floor>), String> {
        verify_azure_3_as(policy, floor, proof, revocations, Expect::AnyHost)
    }

    /// The real document, as the target's for its own challenge, which binds
    /// a stand-in certificate hash, so it is checked as
    /// [`VerifiedTarget::verify_doc`], as `expect` names.
    fn verify_azure_3_as(
        policy: &TargetPolicy,
        floor: &Floor,
        proof: ReleaseProof,
        revocations: Vec<ReleaseProof>,
        expect: Expect,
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
            policy,
            Some(floor),
            &nonce,
            &tls_cert,
            &target,
            expect,
            now,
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

    /// The real document's quote covers no role register: it passes as a
    /// release's target, any host, and not as either side of a handoff, a
    /// KMS host.
    #[test]
    fn handoffs_need_a_recorded_kms_host() {
        let mut log = Log::new();
        let proof = log.append("0.1.0", azure_3_image());
        let policy = log.policy();
        let floor = floor(0, "0.1.0");
        let verify = |expect| {
            verify_azure_3_as(&policy, &floor, proof.clone(), vec![], expect)
        };

        verify(Expect::AnyHost).unwrap();
        let err = verify(Expect::KeyHost).unwrap_err();
        assert!(err.contains("role register"), "{err}");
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
        key_host.serving(|s| s.held.floor = floor(5, "0.1.0"));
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

    // --- Handoffs --- //

    /// A handoff from `old` to `new`, step by step, as the control plane
    /// carries it.
    struct Handoff<'a> {
        old: &'a KeyHost,
        new: &'a KeyHost,
        /// The new host's nonce, from the first step.
        takeover_nonce: Nonce,
        /// The old host's, from the second.
        handoff_nonce: Nonce,
    }

    impl<'a> Handoff<'a> {
        /// The first two steps.
        fn begin(old: &'a KeyHost, new: &'a KeyHost) -> Self {
            Self {
                old,
                new,
                takeover_nonce: new.service.takeover_begin().unwrap().nonce,
                handoff_nonce: old.service.handoff_begin().unwrap().nonce,
            }
        }

        /// The third step, with the old host's document.
        fn key(&self) -> Result<TakeoverKeyResponse, KeyServiceError> {
            let request = TakeoverKeyRequest {
                nonce: self.takeover_nonce,
                handoff_nonce: self.handoff_nonce,
                source: self.old.host.attestation(self.takeover_nonce),
            };
            self.new.service.takeover_key(&request, SystemTime::now())
        }

        /// The fourth step's request, with the new host's document and `key`.
        fn request(&self, key: TakeoverKeyResponse) -> HandoffRequest {
            HandoffRequest {
                nonce: self.handoff_nonce,
                takeover_nonce: self.takeover_nonce,
                target: self.new.host.attestation(self.handoff_nonce),
                key,
            }
        }

        /// The fourth step.
        fn seal(
            &self,
            request: &HandoffRequest,
        ) -> Result<SealedHandoff, KeyServiceError> {
            self.old.service.handoff(request, SystemTime::now())
        }

        /// The third and fourth steps, as they should be.
        fn sealed(&self) -> SealedHandoff {
            self.seal(&self.request(self.key().unwrap())).unwrap()
        }

        /// The last step.
        fn take(
            &self,
            sealed: &SealedHandoff,
        ) -> Result<TakeoverResponse, KeyServiceError> {
            self.new.service.takeover(sealed, SystemTime::now())
        }

        /// A takeover key for the new host's nonce and `handoff_nonce`, for
        /// `policy`, signed by `signer`.
        fn key_by(
            &self,
            handoff_nonce: Nonce,
            policy: &TargetPolicy,
            signer: &HostKey,
        ) -> TakeoverKeyResponse {
            let key = TakeoverKey::new(
                &mut SysRng::new(),
                handoff_nonce,
                self.takeover_nonce,
                policy,
                self.old.host.key.cert_key(),
            );
            key.response(signer.sign(&key.transcript()))
        }
    }

    /// The whole handoff from `old` to `new`.
    fn hand_off(
        old: &KeyHost,
        new: &KeyHost,
    ) -> Result<TakeoverResponse, KeyServiceError> {
        let handoff = Handoff::begin(old, new);
        let sealed = handoff.seal(&handoff.request(handoff.key()?))?;
        handoff.take(&sealed)
    }

    /// `from`'s link to `to`.
    fn link(from: &KeyHost, to: &KeyHost) -> HandoffLink {
        let to = KeyHostId {
            cert_key: to.host.key.cert_key(),
            vm: to.host.vm(),
        };
        let (from, signer) = (from.host.key.cert_key(), &from.host.key);
        let message = HandoffLink::signed_message(&from, &to, 9);
        HandoffLink {
            from,
            to,
            at: 9,
            sig: signer.sign(&message),
        }
    }

    fn handed_off(e: &KeyServiceError) -> bool {
        matches!(e, KeyServiceError::HandedOff)
    }

    fn not_empty(e: &KeyServiceError) -> bool {
        matches!(e, KeyServiceError::NotEmpty)
    }

    fn no_handoff(e: &KeyServiceError) -> bool {
        matches!(e, KeyServiceError::NoHandoff)
    }

    fn untrusted(e: &KeyServiceError) -> bool {
        matches!(e, KeyServiceError::TargetUntrusted(_))
    }

    fn taking_over(e: &KeyServiceError) -> bool {
        matches!(e, KeyServiceError::TakingOver)
    }

    /// A handoff moves every deposit, record and count, and the floor, to
    /// the new host, which then releases them. The old host then holds
    /// nothing and takes nothing, and its links end with its own.
    #[test]
    fn handoffs_move_all_the_old_host_held() {
        let old = KeyHost::fake();
        for owner in 1..=3 {
            old.deposit(owner, Some(&deposit(owner))).unwrap();
        }
        let target = Target::new(b"vm-a");
        old.release(1, &target, 7).unwrap();
        old.release(3, &target, 7).unwrap();
        // Owner 3 keeps its records alone.
        old.deposit(3, None).unwrap();
        old.serving(|s| s.held.floor = floor(7, "0.3.0"));
        let records = [old.records(1), old.records(2), old.records(3)];
        // A deposit key issued before the handoff.
        let (request, response) = old.deposit_key(2).unwrap();
        let late = old.seal(2, &request, &response, Some(&deposit(2)));

        let new = KeyHost::fake();
        assert_eq!(hand_off(&old, &new).unwrap().deposits, 2);
        assert_eq!([new.records(1), new.records(2), new.records(3)], records);
        new.serving(|s| {
            assert_eq!(s.held.floor, floor(7, "0.3.0"));
            assert_eq!(s.held.owners[&owner_pk(1)].released.len(), 1);
            assert_eq!(s.held.owners[&owner_pk(3)].released.len(), 1);
            assert_eq!(s.held.hosts[&target.vm()].len(), 2);
        });

        // The new host releases what it took.
        let (key, sealed) = new.release(1, &target, 8).unwrap();
        let provision = key.open(&sealed).unwrap();
        assert_eq!(
            provision.host_secret.expose_secret(),
            deposit(1).host_secret.expose_secret(),
        );
        assert_eq!(new.records(1).releases.len(), 2);

        // The old host holds nothing and takes nothing.
        assert_err(old.try_records(1), handed_off);
        assert_err(old.release(2, &target, 8), handed_off);
        assert_err(old.deposit_key(2), handed_off);
        assert_err(old.service.deposit(&late), handed_off);
        assert_err(old.service.takeover_begin(), handed_off);
        assert_err(old.service.handoff_begin(), handed_off);
        let nonces = |old, new| Handoff {
            old,
            new,
            takeover_nonce: Nonce::new([1; 32]),
            handoff_nonce: Nonce::new([2; 32]),
        };
        let (from_old, to_old) = (nonces(&old, &new), nonces(&new, &old));
        assert_err(to_old.key(), handed_off);
        let key = TakeoverKeyResponse {
            takeover_pk: hpke::PublicKey::from_array([6; 32]),
            sig: HostSig::new([7; 64]),
        };
        assert_err(from_old.seal(&from_old.request(key)), handed_off);
        let sealed = SealedHandoff {
            sealed: Vec::new(),
            link: link(&new, &old),
        };
        assert_err(to_old.take(&sealed), handed_off);

        // Its link, signed, to the new host: a client's pin leads there.
        let links = old.service.handoffs().unwrap().links;
        let [link] = &links[..] else {
            panic!("{links:?}");
        };
        let old_key = old.host.key.cert_key();
        link.verify(&old_key).unwrap();
        let to = KeyHostId {
            cert_key: new.host.key.cert_key(),
            vm: new.host.vm(),
        };
        assert_eq!(link.to, to);
        assert_eq!(new.service.handoffs().unwrap().links, links);
        assert_eq!(follow(&old_key, &links), Some(to));
    }

    /// A deposit keeps when it was taken and when it expires, unless it
    /// expired on the way, and the new host takes every deposit, whatever
    /// its most.
    #[test]
    fn handoffs_keep_each_deposits_expiry() {
        let old = KeyHost::fake();
        for owner in 1..=3 {
            old.deposit(owner, Some(&deposit(owner))).unwrap();
        }
        let expires_at = unix_secs(SystemTime::now()) + 60;
        old.serving(|s| {
            let owner = s.held.owners.get_mut(&owner_pk(2)).unwrap();
            owner.deposit.as_mut().unwrap().expires_at = expires_at;
        });
        let held = [old.records(1), old.records(3)];

        // Taken two minutes later, past owner 2's expiry.
        let new = KeyHost::with_max_deposits(TargetPolicy::Fake, "0.1.0", 1);
        let sealed = Handoff::begin(&old, &new).sealed();
        let later = SystemTime::now() + Duration::from_secs(120);
        let taken = new.service.takeover(&sealed, later).unwrap();
        assert_eq!(taken.deposits, 2);
        assert_eq!([new.records(1), new.records(3)], held);
        assert_eq!(new.records(2), Records::default());
    }

    /// The new host counts each release the old host sealed within the
    /// hour against its limits, from when it was sealed.
    #[test]
    fn handoffs_keep_the_limits() {
        let old = KeyHost::fake();
        for owner in 1..=3 {
            old.deposit(owner, Some(&deposit(owner))).unwrap();
        }
        let target = Target::new(b"vm-a");
        for owner in [1, 2] {
            for _ in 0..RELEASES_PER_OWNER {
                old.release(owner, &target, 7).unwrap();
            }
        }
        for _ in 0..RELEASES_PER_HOST - 2 * RELEASES_PER_OWNER {
            old.release(3, &target, 7).unwrap();
        }

        let new = KeyHost::fake();
        hand_off(&old, &new).unwrap();
        let begin = ReleaseBeginRequest { owner: owner_pk(1) };
        let err = new.service.begin(&begin);
        assert_err(err, |e| matches!(e, KeyServiceError::OwnerLimit(_)));
        let err = new.release(3, &target, 7);
        assert_err(err, |e| matches!(e, KeyServiceError::HostLimit(_)));
        new.release(3, &Target::new(b"vm-b"), 7).unwrap();

        // An hour later, both have room again.
        let later = Instant::now() + LIMIT_WINDOW;
        new.serving(|s| {
            s.held.check_owner(&owner_pk(1), later).unwrap();
            s.held.check_host(&target.vm(), later).unwrap();
        });
    }

    /// A key host takes over only while it holds nothing: no deposit, record
    /// or link, at each of the first, third and last steps.
    #[test]
    fn takeovers_need_a_host_that_holds_nothing() {
        let holds: [fn(&KeyHost); 3] = [
            |host| {
                let held = HeldDeposit::new(deposit(9), 1, u64::MAX);
                host.serving(|s| {
                    let owner = s.held.owners.entry(owner_pk(9)).or_default();
                    owner.deposit = Some(Box::new(held));
                });
            },
            |host| {
                let record = ReleaseRecord {
                    at: 1,
                    release: semver::Version::new(0, 1, 0),
                    host: Sha256Digest::new([1; 32]),
                    tenant_id: TenantId::from_array([1; 16]),
                };
                host.serving(|s| {
                    let owner = s.held.owners.entry(owner_pk(9)).or_default();
                    owner.records.push_back(record);
                });
            },
            |host| {
                let link = link(&KeyHost::fake(), host);
                host.serving(|s| s.held.links.push_back(link));
            },
        ];
        for hold in holds {
            let new = KeyHost::fake();
            hold(&new);
            assert_err(new.service.takeover_begin(), not_empty);

            let (old, new) = (KeyHost::fake(), KeyHost::fake());
            let handoff = Handoff::begin(&old, &new);
            hold(&new);
            assert_err(handoff.key(), not_empty);

            let (old, new) = (KeyHost::fake(), KeyHost::fake());
            let handoff = Handoff::begin(&old, &new);
            let sealed = handoff.sealed();
            hold(&new);
            assert_err(handoff.take(&sealed), not_empty);
        }
    }

    /// The old host hands off only to a new host that answered its nonce,
    /// once and within the minute, whose attested certificate key signed the
    /// takeover key for both nonces and the old host's own policy. Every
    /// refusal leaves it serving, with every deposit.
    #[test]
    fn the_old_host_hands_off_only_to_a_verified_new_host() {
        let old = KeyHost::fake();
        old.deposit(1, Some(&deposit(1))).unwrap();
        let new = KeyHost::fake();
        let other = KeyHost::fake();

        type Tamper = fn(&Handoff, &KeyHost, &mut HandoffRequest);
        let tamperings: [Tamper; 6] = [
            // A document for another nonce, or another certificate than the
            // document binds.
            |h, _, r| r.target = h.new.host.attestation(Nonce::new([9; 32])),
            |_, other, r| r.target.tls_cert = other.host.cert.clone(),
            // A key signed by another key than the attested one, for other
            // nonces, or for another policy.
            |h, other, r| {
                r.key = h.key_by(
                    h.handoff_nonce,
                    &TargetPolicy::Fake,
                    &other.host.key,
                )
            },
            |h, _, r| {
                let other = Nonce::new([9; 32]);
                r.key = h.key_by(other, &TargetPolicy::Fake, &h.new.host.key)
            },
            |_, _, r| r.takeover_nonce = Nonce::new([9; 32]),
            |h, _, r| {
                let policy = Log::new().policy();
                r.key = h.key_by(h.handoff_nonce, &policy, &h.new.host.key)
            },
        ];
        for tamper in tamperings {
            let handoff = Handoff::begin(&old, &new);
            let mut request = handoff.request(handoff.key().unwrap());
            tamper(&handoff, &other, &mut request);
            assert_err(handoff.seal(&request), untrusted);
            assert!(old.records(1).deposit.is_some());
        }

        // Another nonce than it issued, one it used, or one a minute old.
        let handoff = Handoff::begin(&old, &new);
        let request = handoff.request(handoff.key().unwrap());
        let other_nonce = HandoffRequest {
            nonce: Nonce::new([9; 32]),
            ..request.clone()
        };
        assert_err(handoff.seal(&other_nonce), no_handoff);
        let mut refused = request.clone();
        refused.target.tls_cert = other.host.cert.clone();
        assert_err(handoff.seal(&refused), untrusted);
        assert_err(handoff.seal(&request), no_handoff);
        let handoff = Handoff::begin(&old, &new);
        let request = handoff.request(handoff.key().unwrap());
        old.serving(|s| s.handoff_nonce.as_mut().unwrap().at -= ISSUED_TTL);
        assert_err(handoff.seal(&request), no_handoff);

        assert!(old.records(1).deposit.is_some());
        assert_eq!(hand_off(&old, &new).unwrap().deposits, 1);
    }

    /// The new host takes only a state and link that the old host it
    /// verified signed, with the link to itself, and only once. A failed
    /// open leaves its key to open the old host's.
    #[test]
    fn the_new_host_takes_over_only_from_the_verified_old_host() {
        let old = KeyHost::fake();
        old.deposit(1, Some(&deposit(1))).unwrap();
        let (new, other) = (KeyHost::fake(), KeyHost::fake());
        let handoff = Handoff::begin(&old, &new);
        let key = handoff.key().unwrap();

        // A state sealed to the new host's key, but signed by another host.
        let transcript = key
            .check(
                &handoff.handoff_nonce,
                &handoff.takeover_nonce,
                &new.host.key.cert_key(),
                &TargetPolicy::Fake,
            )
            .unwrap();
        other.deposit(2, Some(&deposit(2))).unwrap();
        let (unix_now, now) = (unix_secs(SystemTime::now()), Instant::now());
        let state = other.serving(|s| s.held.hand_off(unix_now, now));
        let sign = |message: &[u8]| other.host.key.sign(message);
        let rng = &mut SysRng::new();
        let forged = key.seal(rng, &transcript, &state, sign).unwrap();
        let sealed = handoff.seal(&handoff.request(key)).unwrap();
        let forged = SealedHandoff {
            sealed: forged,
            ..sealed.clone()
        };
        assert_err(handoff.take(&forged), untrusted);

        // A link from another key, or to another host.
        for link in [link(&other, &new), link(&old, &other)] {
            let sealed = SealedHandoff {
                link,
                ..sealed.clone()
            };
            assert_err(handoff.take(&sealed), untrusted);
        }

        // Tampered with.
        let mut tampered = sealed.clone();
        tampered.sealed[40] ^= 1;
        let err = handoff.take(&tampered);
        let hpke = |e: &KeyServiceError| {
            matches!(e, KeyServiceError::Handoff(HandoffError::Hpke(_)))
        };
        assert_err(err, hpke);

        // The old host's, once.
        assert_eq!(handoff.take(&sealed).unwrap().deposits, 1);
        assert_eq!(new.records(2), Records::default());
        assert_err(handoff.take(&sealed), no_handoff);
        assert_err(new.service.takeover_begin(), not_empty);
    }

    /// From the first step of its takeover until it has taken all the old
    /// host held, or its takeover expires, the new host serves no client,
    /// which would see it hold nothing.
    #[test]
    fn takeovers_serve_no_client_until_done() {
        let refuses_clients = |host: &KeyHost| {
            assert_err(host.deposit_key(1), taking_over);
            assert_err(host.try_records(1), taking_over);
            let begin = ReleaseBeginRequest { owner: owner_pk(1) };
            assert_err(host.service.begin(&begin), taking_over);
            assert_err(host.service.handoffs(), taking_over);
        };
        let (old, new) = (KeyHost::fake(), KeyHost::fake());
        old.deposit(1, Some(&deposit(1))).unwrap();
        // A deposit key issued before the takeover.
        let (request, response) = new.deposit_key(2).unwrap();
        let early = new.seal(2, &request, &response, Some(&deposit(2)));

        let handoff = Handoff::begin(&old, &new);
        refuses_clients(&new);
        let sealed = handoff.sealed();
        refuses_clients(&new);
        assert_err(new.service.deposit(&early), taking_over);

        // Served once it has taken over.
        handoff.take(&sealed).unwrap();
        assert!(new.records(1).deposit.is_some());
        new.deposit(2, Some(&deposit(2))).unwrap();
        assert_eq!(new.service.handoffs().unwrap().links.len(), 1);

        // Served again once an unfinished takeover expires.
        let newer = KeyHost::fake();
        let _handoff = Handoff::begin(&new, &newer);
        refuses_clients(&newer);
        newer.serving(|s| s.takeover.as_mut().unwrap().at -= ISSUED_TTL);
        newer.deposit(1, Some(&deposit(1))).unwrap();
        assert!(newer.records(1).deposit.is_some());
    }

    /// A deposit forgotten before a handoff is not handed off. Forgets reach
    /// only the key host that holds the deposits: one taking over refuses
    /// them, 503 `TakingOver`, and one that handed off, 409 `HandedOff`, so
    /// the control plane sends them again, to the new host once it serves.
    #[test]
    fn forgets_reach_the_host_that_holds_the_deposits() {
        let (old, new) = (KeyHost::fake(), KeyHost::fake());
        old.deposit(1, Some(&deposit(1))).unwrap();
        old.deposit(2, Some(&other_deposit(2))).unwrap();
        old.service.forget(&forget([other_desktop()])).unwrap();
        let status = |e| HostdApiError::from(e).into_response().status();

        let handoff = Handoff::begin(&old, &new);
        let forget_1 = forget([deposit(1).instance_id]);
        let err = new.service.forget(&forget_1).unwrap_err();
        assert!(taking_over(&err), "{err}");
        assert_eq!(status(err), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(handoff.take(&handoff.sealed()).unwrap().deposits, 1);
        assert_eq!(new.records(2).deposit, None);

        let err = old.service.forget(&forget_1).unwrap_err();
        assert!(handed_off(&err), "{err}");
        assert_eq!(status(err), StatusCode::CONFLICT);
        new.service.forget(&forget_1).unwrap();
        assert_eq!(new.records(1).deposit, None);
    }

    /// The new host's nonce and key each last a minute, and the nonce is
    /// used once.
    #[test]
    fn takeover_nonces_and_keys_last_a_minute() {
        let (old, new) = (KeyHost::fake(), KeyHost::fake());
        let expire = |host: &KeyHost| {
            host.serving(|s| s.takeover.as_mut().unwrap().at -= ISSUED_TTL)
        };

        let handoff = Handoff::begin(&old, &new);
        expire(&new);
        assert_err(handoff.key(), no_handoff);

        let handoff = Handoff::begin(&old, &new);
        handoff.key().unwrap();
        assert_err(handoff.key(), no_handoff);

        let handoff = Handoff::begin(&old, &new);
        let sealed = handoff.sealed();
        expire(&new);
        assert_err(handoff.take(&sealed), no_handoff);
    }

    /// Under a log policy, the old host hands off to no release older than
    /// its floor. The new host takes over from an older release than its
    /// own, as at a roll, but not from a revoked one.
    #[test]
    fn handoffs_by_the_log() {
        let mut log = Log::new();
        let proof = log.append("0.1.0", azure_3_image());
        let logged = |mut attestation: TargetAttestation, proof| {
            attestation.proof = Some(proof);
            attestation.collateral =
                Some(serde_json::from_str(AZURE_COLLATERAL).unwrap());
            attestation
        };

        // The old host, on 0.2.0, and a new host on 0.1.0.
        let (old, new) = (KeyHost::new(log.policy(), "0.2.0"), KeyHost::fake());
        old.deposit(1, Some(&deposit(1))).unwrap();
        let nonce = old.service.handoff_begin().unwrap().nonce;
        let key = TakeoverKeyResponse {
            takeover_pk: hpke::PublicKey::from_array([6; 32]),
            sig: HostSig::new([7; 64]),
        };
        let request = HandoffRequest {
            nonce,
            takeover_nonce: Nonce::new([5; 32]),
            target: logged(new.host.attestation(nonce), proof.clone()),
            key,
        };
        let err = old.service.handoff(&request, SystemTime::now());
        let err = err.unwrap_err().to_string();
        assert!(err.contains("older than release 0.2.0"), "{err}");
        assert!(old.records(1).deposit.is_some());

        // A new host on 0.2.0, and an old one on 0.1.0: its release passes,
        // and its fake evidence then fails.
        let (old, new) = (KeyHost::fake(), KeyHost::new(log.policy(), "0.2.0"));
        let take_from = |proof, revocations| {
            let nonce = new.service.takeover_begin().unwrap().nonce;
            let mut source = logged(old.host.attestation(nonce), proof);
            source.revocations = revocations;
            let request = TakeoverKeyRequest {
                nonce,
                handoff_nonce: Nonce::new([4; 32]),
                source,
            };
            let err = new.service.takeover_key(&request, SystemTime::now());
            err.unwrap_err().to_string()
        };
        let err = take_from(proof, Vec::new());
        assert!(err.contains("malformed certificate"), "{err}");

        // Revoked.
        let revocation = log.revoke(azure_3_image().image_id);
        let err = take_from(log.log.prove(0), vec![revocation]);
        assert!(err.contains("revoked"), "{err}");
    }

    /// A key host keeps the latest [`MAX_LINKS`] links, the new one last.
    #[test]
    fn hosts_keep_the_latest_links() {
        let (old, new) = (KeyHost::fake(), KeyHost::fake());
        let earlier = (0..MAX_LINKS)
            .map(|_| link(&KeyHost::fake(), &old))
            .collect::<Vec<_>>();
        old.serving(|s| s.held.links.extend(earlier.iter().cloned()));
        hand_off(&old, &new).unwrap();

        let links = new.service.handoffs().unwrap().links;
        assert_eq!(links.len(), MAX_LINKS);
        assert_eq!(links[..MAX_LINKS - 1], earlier[1..]);
        assert_eq!(links[MAX_LINKS - 1].from, old.host.key.cert_key());
        assert_eq!(old.service.handoffs().unwrap().links, links);
    }

    /// An age this host's clock can't go back to is as old as it can.
    #[test]
    fn ages_go_back_as_far_as_the_clock() {
        let now = Instant::now();
        let second = Duration::from_secs(1);
        assert_eq!(ago(now, second), now - second);
        let oldest = ago(now, Duration::MAX);
        assert!(oldest.checked_sub(second).is_none());
    }

    // --- A handoff's size --- //

    /// A key host's state, as a handoff moves it: `owners` owners, each with
    /// a deposit whose service config is `config_len` bytes, `records`
    /// records, and [`RELEASES_PER_OWNER`] releases within the hour, each to
    /// a host of its own; and [`MAX_LINKS`] links. Its times and versions are
    /// the largest that serialize if `largest`, or else ordinary.
    fn handoff_state(
        owners: u32,
        config_len: usize,
        records: usize,
        largest: bool,
    ) -> HandoffState {
        let (at, version) = if largest {
            let max = u64::MAX;
            (max, semver::Version::new(max, max, max))
        } else {
            let at = unix_secs(SystemTime::now());
            (at, semver::Version::new(0, 1, 0))
        };
        let config = "a".repeat(config_len - "\"\"".len());
        let service =
            TenantService::new("lexebot".to_owned(), config.into()).unwrap();
        let link = HandoffLink {
            at,
            ..link(&KeyHost::fake(), &KeyHost::fake())
        };
        let id = |index: u32, byte: u8| {
            let mut id = [byte; 32];
            id[..4].copy_from_slice(&index.to_be_bytes());
            id
        };

        let owners = (0..owners)
            .map(|index| {
                let owner = UserPk::new(id(index, 1));
                let deposit = HeldDeposit {
                    instance_id: InstanceId::from_array([2; 16]),
                    data_disk_id: DataDiskId::from_array([3; 16]),
                    host_secret: HostSecret::new(Secret::new(id(index, 4))),
                    service: Some(service.clone()),
                    deposited_at: at,
                    expires_at: u64::MAX,
                };
                let record = ReleaseRecord {
                    at,
                    release: version.clone(),
                    host: Sha256Digest::new(id(index, 5)),
                    tenant_id: TenantId::from_array([6; 16]),
                };
                HandoffOwner {
                    owner,
                    deposit: Some(Box::new(deposit)),
                    records: vec![record; records],
                    released: vec![3000; RELEASES_PER_OWNER],
                }
            })
            .collect::<Vec<_>>();
        let hosts = (0..owners.len() as u32 * RELEASES_PER_OWNER as u32)
            .map(|index| HandoffHost {
                host: Sha256Digest::new(id(index, 7)),
                released: vec![3000],
            })
            .collect();
        HandoffState {
            floor: Floor {
                tree_size: at,
                version,
            },
            links: vec![link; MAX_LINKS],
            owners,
            hosts,
        }
    }

    /// `key_host`, holding `state`.
    fn holding(key_host: KeyHost, state: HandoffState) -> KeyHost {
        let (unix_now, now) = (unix_secs(SystemTime::now()), Instant::now());
        key_host.serving(|s| s.held.take_over(state, unix_now, now));
        key_host
    }

    /// A handoff of the most deposits, each of the largest size, fits the
    /// limit on a takeover's body, with little to spare.
    #[test]
    fn the_largest_handoff_fits_the_limit() {
        let owners = 8;
        let config_len = TenantService::MAX_CONFIG_LEN;
        let state = handoff_state(owners, config_len, MAX_RECORDS, true);
        let (old, new) = (holding(KeyHost::fake(), state), KeyHost::fake());
        let sealed = Handoff::begin(&old, &new).sealed();
        let body = serde_json::to_vec(&sealed).unwrap().len();
        let limit = helpers::takeover_limit(owners as usize);
        assert!(body <= limit, "{body} > {limit}");
        assert!(body * 100 >= limit * 99, "{body} is far below {limit}");
    }

    /// Measures a handoff of 4,096 owners, of ordinary size (a 1 kB config
    /// and 8 records) and of the largest: on each host, how long it takes,
    /// and the most heap it uses above what the host held before. Run alone,
    /// in release mode:
    ///
    /// ```sh
    /// cargo test --release -p lexe-cloud-hostd measure_handoffs -- \
    ///     --ignored --nocapture --test-threads=1
    /// ```
    #[test]
    #[ignore]
    fn measure_handoffs() {
        const OWNERS: u32 = 4096;
        const MB: f64 = 1e6;
        let largest = TenantService::MAX_CONFIG_LEN;
        let sizes = [("ordinary", 1000, 8), ("largest", largest, MAX_RECORDS)];
        for (size, config_len, records) in sizes {
            let before = heap::used();
            let state = handoff_state(OWNERS, config_len, records, false);
            let (old, new) = (holding(KeyHost::fake(), state), KeyHost::fake());
            let held = heap::used() - before;
            let handoff = Handoff::begin(&old, &new);
            let request = handoff.request(handoff.key().unwrap());

            // The old host seals, then serializes its answer, as axum does.
            let (sealed, seal_time, seal_peak) =
                heap::measure(|| handoff.seal(&request).unwrap());
            let (body, json_time, json_peak) =
                heap::measure(|| serde_json::to_vec(&sealed).unwrap());
            let sealed_len = sealed.sealed.len();
            drop(sealed);
            // The new host parses the body, as axum does, and takes over.
            let (taken, new_time, new_peak) = heap::measure(|| {
                let sealed = serde_json::from_slice(&body).unwrap();
                handoff.take(&sealed).unwrap()
            });
            assert_eq!(taken.deposits, u64::from(OWNERS));

            let body_len = body.len();
            let limit = helpers::takeover_limit(OWNERS as usize);
            println!(
                "{size}: {OWNERS} owners held in {:.0} MB; body {:.0} MB \
                 (limit {:.0} MB). Old host: step 4 {seal_time:.2?}, peak \
                 +{:.0} MB; its answer's JSON {json_time:.2?}, peak +{:.0} \
                 MB over the {:.0} MB sealed. New host: {new_time:.2?}, peak \
                 +{:.0} MB.",
                held as f64 / MB,
                body_len as f64 / MB,
                limit as f64 / MB,
                seal_peak as f64 / MB,
                json_peak as f64 / MB,
                sealed_len as f64 / MB,
                new_peak as f64 / MB,
            );
        }
    }

    /// The heap the tests use, counted for [`measure_handoffs`].
    mod heap {
        use std::{
            alloc::{GlobalAlloc, Layout, System},
            sync::atomic::{AtomicUsize, Ordering::Relaxed},
            time::{Duration, Instant},
        };

        struct Counting;

        #[global_allocator]
        static COUNTING: Counting = Counting;
        static USED: AtomicUsize = AtomicUsize::new(0);
        static PEAK: AtomicUsize = AtomicUsize::new(0);

        // SAFETY: each call is `System`'s, counted.
        unsafe impl GlobalAlloc for Counting {
            unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
                let ptr = unsafe { System.alloc(layout) };
                if !ptr.is_null() {
                    grow(layout.size());
                }
                ptr
            }

            unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
                unsafe { System.dealloc(ptr, layout) };
                USED.fetch_sub(layout.size(), Relaxed);
            }

            /// Counted as a new allocation, then the old one freed, as a
            /// realloc that moves holds both for a moment.
            unsafe fn realloc(
                &self,
                ptr: *mut u8,
                layout: Layout,
                new_size: usize,
            ) -> *mut u8 {
                let new = unsafe { System.realloc(ptr, layout, new_size) };
                if !new.is_null() {
                    grow(new_size);
                    USED.fetch_sub(layout.size(), Relaxed);
                }
                new
            }
        }

        fn grow(size: usize) {
            let used = USED.fetch_add(size, Relaxed) + size;
            PEAK.fetch_max(used, Relaxed);
        }

        pub(super) fn used() -> usize {
            USED.load(Relaxed)
        }

        /// Runs `f`: what it returns, how long it took, and the most heap
        /// in use meanwhile above what was in use before.
        pub(super) fn measure<T>(
            f: impl FnOnce() -> T,
        ) -> (T, Duration, usize) {
            let before = used();
            PEAK.store(before, Relaxed);
            let start = Instant::now();
            let value = f();
            (value, start.elapsed(), PEAK.load(Relaxed) - before)
        }
    }
}
