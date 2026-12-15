//! [`DesktopClient`]: reaches an account's desktop through lexe.cloud
//! ([`CloudClient`]), as `/app/desktop` does, and opens one of its streams,
//! sealed end to end with the desktop's host:
//!
//! 1. Sign in with the user key.
//! 2. Wake the desktop unless it is awake, and wait for its host.
//! 3. Verify the host's attestation, which lexe.cloud relays, for a fresh
//!    nonce, against the caller's [`Trust`].
//! 4. Agree a session for the stream with the host, which its attested key
//!    signs for that stream alone, and open the stream under it. A host that
//!    doesn't know the desktop yet is first given the host secret, derived from
//!    the root secret and sealed to a key the attested host signed, and starts
//!    the desktop. A start waits only for the screen, so a run that started the
//!    desktop opens the stream again, for about ten seconds, while the host
//!    can't reach the stream's service.
//!
//! The [`cache`] keeps the token, and the host for
//! [`HOST_TTL_SECS`](cache::HOST_TTL_SECS), so that
//! a later run goes from step 1 straight to the session, pinned to the
//! cached host's key. The host secret is sealed only to a host verified in
//! the same run: starting the desktop never rests on the cache. A cached
//! host that no longer has the desktop, or no longer signs as it did, is
//! dropped, and the run goes on from step 2.

use std::{
    future::Future,
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, bail};
use lexe_byte_array::ByteArray;
use lexe_cloud_attest::{Expect, ReleasePolicy};
use lexe_cloud_core::{
    api::{
        AuthRequest, Desktop, DesktopState, SignedPayload, SignedRequest,
        WakeFailure,
    },
    attest::Nonce,
    hostd_api::{ContainerState, ErrorCode, HostdErrorKind, ProvisionRequest},
    keys::{RootSecret, UserPk},
    kms::CertKey,
    log::{Floor, LogPolicy},
    measure::Sha256Digest,
    provision::ProvisionKeyRequest,
    session::{
        self, AgreeError, ClientKey, SessionKey, SessionRequest,
        SessionResponse, StreamKind, TrustPolicy,
    },
};
use lexe_crypto::{
    ed25519,
    rng::{RngExt, SysRng},
};
use lexe_hex::hex;
use lexe_sha256::sha256;
use ring::rand::SystemRandom;

use crate::{
    cache::{self, Cache, Token, VerifiedHost},
    cloud::{CloudClient, CloudError},
    sealed::SealedStream,
};

/// How long the desktop may take to wake, until its host is ready.
const WAKE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How often a waking desktop is looked at, as the web client does.
const WAKE_POLL: Duration = Duration::from_secs(1);
/// How often, and how many times, a desktop that is starting is looked at,
/// as the web client does.
const FOLLOW_POLL: Duration = Duration::from_secs(1);
const FOLLOW_POLLS: u32 = 120;
/// How often, and how many more times, a run that started the desktop opens
/// a stream whose service the host can't reach yet: about ten seconds.
const SERVICE_POLL: Duration = Duration::from_secs(1);
const SERVICE_POLLS: u32 = 10;
/// hostd's error codes, which the relay passes on.
const NO_DESKTOP: ErrorCode = HostdErrorKind::NoDesktop.code();
const NOT_OWNER: ErrorCode = HostdErrorKind::NotOwner.code();
const CONTAINER_NOT_FOUND: ErrorCode = HostdErrorKind::ContainerNotFound.code();

/// An account's desktop at lexe.cloud.
pub struct DesktopClient {
    cloud: CloudClient,
    root_secret: RootSecret,
    user_key: ed25519::KeyPair,
    trust: Trust,
    /// [`Trust::id`].
    trust_id: String,
    cache_path: PathBuf,
    /// The account's entries in the cache.
    account: String,
}

/// What a host must prove before the desktop is opened on it.
pub enum Trust {
    /// A release that the release log proves, by the policy the caller pins.
    Log(LogPolicy),
    /// A dev stack's fake evidence, which binds the host's certificate but
    /// proves nothing of what it runs. Only from a lexe.cloud at a loopback
    /// address: the host secret, sealed to an unproven host, is the host's.
    Fake,
}

/// A desktop's stream.
#[derive(Copy, Clone)]
pub enum Stream {
    /// The browser service.
    Browser,
    /// The browser service, for a port-forward, which keeps the desktop
    /// awake only as it opens: it reports no input, which alone would.
    PortForward,
}

/// How long each part of [`DesktopClient::open`] took, by the wall clock.
#[derive(Debug, Default)]
pub struct Timings {
    /// `None` if a cached token served.
    pub sign_in: Option<Duration>,
    /// Reading the desktop, and waking it if it slept; `None` if a cached
    /// host served.
    pub wake: Option<Duration>,
    /// `None` if a cached host served.
    pub verify: Option<Duration>,
    /// Starting the desktop; `None` if it ran already.
    pub start: Option<Duration>,
    /// Agreeing sessions, and opening the stream.
    pub session: Duration,
}

/// A host verified in this run, which alone is given the host secret.
struct Fresh(VerifiedHost);

impl Trust {
    /// What the cache names this trust by: a host it verified serves only
    /// a run under the same.
    fn id(&self) -> String {
        match self {
            Self::Log(policy) => {
                let json = serde_json::to_vec(policy).expect("Serializes");
                let digest = sha256::digest(&json).to_array();
                format!("log:{}", hex::encode(&digest))
            }
            Self::Fake => "fake".to_owned(),
        }
    }
}

impl Stream {
    /// Its path under the relay's `/relay/{instance_id}/`.
    fn path(self) -> &'static str {
        match self {
            Self::Browser | Self::PortForward => "browser",
        }
    }

    /// The stream a session for it is bound to.
    fn kind(self) -> StreamKind {
        match self {
            Self::Browser | Self::PortForward => StreamKind::Browser,
        }
    }

    /// Whether its client reports its user's input to the relay, which
    /// then alone keeps the desktop awake.
    fn reports_input(self) -> bool {
        matches!(self, Self::PortForward)
    }
}

impl DesktopClient {
    /// The desktop of `root_secret`'s account at `cloud`, whose hosts must
    /// prove what `trust` asks, caching at `cache_path`.
    pub fn new(
        cloud: CloudClient,
        root_secret: RootSecret,
        trust: Trust,
        cache_path: PathBuf,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(
            !matches!(trust, Trust::Fake) || cloud.is_loopback(),
            "A fake host is trusted only from a lexe.cloud at a loopback \
             address"
        );
        let user_key = root_secret.derive_user_key_pair();
        let user_pk = UserPk::from(*user_key.public_key());
        let account = cache::account_key(cloud.api_url(), &user_pk.to_string());
        Ok(Self {
            cloud,
            root_secret,
            user_key,
            trust_id: trust.id(),
            trust,
            cache_path,
            account,
        })
    }

    /// Opens the desktop's `stream`, sealed under a session with its host.
    pub async fn open(
        &self,
        stream: Stream,
    ) -> anyhow::Result<(SealedStream, Timings)> {
        let mut cache = Cache::load(&self.cache_path);
        let cached_token = cache.token(&self.account, now_secs()).is_some();
        let mut opened = self.open_with(&mut cache, stream).await;
        // lexe.cloud no longer takes the cached token.
        let refused =
            |e: &anyhow::Error| code_of(e) == Some(CloudError::UNAUTHORIZED);
        if cached_token && opened.as_ref().is_err_and(refused) {
            cache.set_token(&self.account, None);
            opened = self.open_with(&mut cache, stream).await;
        }
        let saved = cache.save(&self.cache_path);
        let opened = opened?;
        saved?;
        Ok(opened)
    }

    async fn open_with(
        &self,
        cache: &mut Cache,
        stream: Stream,
    ) -> anyhow::Result<(SealedStream, Timings)> {
        let mut timings = Timings::default();
        let token = match cache.token(&self.account, now_secs()) {
            Some(token) => token.token.clone(),
            None => {
                let started = Instant::now();
                let token = self.sign_in().await?;
                timings.sign_in = Some(started.elapsed());
                cache.set_token(&self.account, Some(token.clone()));
                token.token
            }
        };

        // A host verified in a run before, for a session alone.
        let now = now_secs();
        let cached = cache.host(&self.account, &self.trust_id, now).cloned();
        if let Some(host) = cached {
            let started = Instant::now();
            let opened = self.session(&token, &host, stream).await;
            timings.session += started.elapsed();
            match opened {
                Ok(stream) => return Ok((stream, timings)),
                Err(e) if stale(&e) => cache.set_host(&self.account, None),
                Err(e) => return Err(e),
            }
        }

        let started = Instant::now();
        let (desktop, awake) = self.wake(&token).await?;
        timings.wake = Some(started.elapsed());

        let started = Instant::now();
        let host = self.verify(&token, &desktop, cache).await?;
        timings.verify = Some(started.elapsed());
        cache.set_host(&self.account, Some(host.0.clone()));

        // An awake desktop's host likely runs it already.
        if awake {
            let started = Instant::now();
            let opened = self.session(&token, &host.0, stream).await;
            timings.session += started.elapsed();
            match opened {
                Ok(stream) => return Ok((stream, timings)),
                // The host doesn't know the desktop.
                Err(e) if code_of(&e) == Some(NOT_OWNER) => (),
                Err(e) => return Err(e),
            }
        }

        let started = Instant::now();
        let just_started = self.start(&token, &desktop, &host, awake).await?;
        if just_started {
            timings.start = Some(started.elapsed());
        }

        let started = Instant::now();
        let open = || self.session(&token, &host.0, stream);
        let stream =
            open_while_starting(just_started, SERVICE_POLL, open).await?;
        timings.session += started.elapsed();
        Ok((stream, timings))
    }

    /// A bearer token for the user key.
    async fn sign_in(&self) -> anyhow::Result<Token> {
        let payload = SignedPayload::Auth(AuthRequest {
            user_pk: UserPk::from(*self.user_key.public_key()),
            issued_at: now_secs(),
            lifetime_secs: AuthRequest::MAX_LIFETIME_SECS,
        });
        let site = self.cloud.site();
        let request = SignedRequest::sign_for(&self.user_key, &payload, site);
        let response = self
            .cloud
            .auth(&request)
            .await
            .context("Failed to sign in to lexe.cloud")?;
        Ok(Token {
            token: response.token,
            expires_at: response.expires_at,
        })
    }

    /// The desktop once its host is ready, woken if it slept, and whether it
    /// was awake already.
    async fn wake(&self, token: &str) -> anyhow::Result<(Desktop, bool)> {
        let read = || async {
            self.cloud
                .desktop(token)
                .await
                .context("Failed to read your desktop")
        };
        let deadline = Instant::now() + WAKE_TIMEOUT;
        let mut desktop = read().await?;
        let awake = desktop.state == DesktopState::Awake;
        let mut woke = false;
        loop {
            let host_ready =
                desktop.placement.as_ref().is_some_and(|p| p.host_ready);
            match desktop.state {
                DesktopState::Awake => return Ok((desktop, awake)),
                // Its host may start it while its disk attaches.
                DesktopState::Waking if host_ready =>
                    return Ok((desktop, awake)),
                DesktopState::ComingSoon =>
                    bail!("Your desktop can't run yet: no host can run it"),
                DesktopState::Asleep if woke => bail!(
                    "Your desktop didn't wake: {}",
                    unwoken(desktop.wake_failure)
                ),
                DesktopState::Asleep => {
                    desktop = self
                        .cloud
                        .wake(token)
                        .await
                        .context("Failed to wake your desktop")?;
                    woke = true;
                    continue;
                }
                DesktopState::Waking | DesktopState::Sleeping => (),
            }
            anyhow::ensure!(
                Instant::now() < deadline,
                "Your desktop took over {} minutes to wake",
                WAKE_TIMEOUT.as_secs() / 60
            );
            tokio::time::sleep(WAKE_POLL).await;
            desktop = read().await?;
        }
    }

    /// Verifies the desktop's host, for a fresh nonce, by the client's trust.
    async fn verify(
        &self,
        token: &str,
        desktop: &Desktop,
        cache: &mut Cache,
    ) -> anyhow::Result<Fresh> {
        let placement = desktop
            .placement
            .as_ref()
            .context("Your desktop has no host")?;
        let nonce = Nonce::new(SysRng::new().gen_bytes());
        let relayed = self
            .cloud
            .attest(token, &desktop.instance_id, nonce)
            .await
            .context("Failed to fetch your desktop's host's evidence")?;
        let tls_cert =
            Sha256Digest::new(sha256::digest(&relayed.tls_cert).to_array());
        let doc = &relayed.doc;
        let failed = "Your desktop's host failed verification";

        match (&self.trust, relayed.policy) {
            // Fake evidence proves nothing but its binding.
            (Trust::Fake, _) =>
                lexe_cloud_attest::check_binding(doc, &nonce, &tls_cert)
                    .context(failed)?,
            (
                Trust::Log(pinned),
                TrustPolicy::Log {
                    proof, revocations, ..
                },
            ) => {
                // The pinned floor, raised by what this client accepted.
                let mut policy = pinned.clone();
                policy.floor = max_floor(
                    pinned.floor.clone(),
                    cache.floor(pinned).cloned(),
                );
                let collateral = relayed
                    .collateral
                    .context("lexe.cloud sent no collateral for the host")?;
                let release_policy = ReleasePolicy::Logged {
                    policy: &policy,
                    proof: &proof,
                    revocations: &revocations,
                };
                let verified = lexe_cloud_attest::verify(
                    doc,
                    &nonce,
                    &tls_cert,
                    release_policy,
                    // A desktop runs on a container host, never the KMS host.
                    Expect::AnyHost,
                    &collateral,
                    SystemTime::now(),
                )
                .context(failed)?;
                if let Some(floor) = verified.floor {
                    cache.set_floor(pinned, floor);
                }
            }
            (Trust::Log(_), _) =>
                bail!("lexe.cloud proved no release from the release log"),
        }

        let cert_key = lexe_cloud_attest::cert_key(&relayed.tls_cert)
            .context("The host's certificate is malformed")?;
        let cert_key = CertKey::try_from_slice(&cert_key)
            .context("The host's certificate key is not a P-256 point")?;
        Ok(Fresh(VerifiedHost {
            instance_id: desktop.instance_id,
            container_id: placement.container_id,
            cert_key,
            nonce,
            trust: self.trust_id.clone(),
            verified_at: now_secs(),
        }))
    }

    /// Agrees a session for the desktop's `stream` with `host`, which its
    /// attested key must sign for that stream, and opens the stream under it.
    async fn session(
        &self,
        token: &str,
        host: &VerifiedHost,
        stream: Stream,
    ) -> anyhow::Result<SealedStream> {
        let client_key = ClientKey::generate(&SystemRandom::new());
        let request = SessionRequest::sign(
            &self.user_key,
            host.container_id,
            *client_key.pk(),
            host.nonce,
        )
        .bind(stream.kind());
        let failed = "Failed to open a session with your desktop";
        let response = self
            .cloud
            .session(token, &host.instance_id, &request)
            .await
            .context(failed)?;
        let cert_key = host.cert_key.as_slice();
        let key =
            agree(&request, &response, client_key, cert_key).context(failed)?;
        let socket = self
            .cloud
            .open_stream(
                &host.instance_id,
                stream.path(),
                &response.session_id,
                stream.reports_input(),
            )
            .await
            .context(failed)?;
        Ok(SealedStream::new(socket, &key))
    }

    /// Starts the desktop on `host`, unless its host runs it or is starting
    /// it already, as for an unattended wake, and waits until it runs.
    /// Whether it wasn't running.
    async fn start(
        &self,
        token: &str,
        desktop: &Desktop,
        Fresh(host): &Fresh,
        awake: bool,
    ) -> anyhow::Result<bool> {
        if !awake {
            match self.container(token, host).await? {
                Some(ContainerState::Running) => return Ok(false),
                Some(
                    ContainerState::WaitingForDisk | ContainerState::Starting,
                ) => {
                    self.follow(token, host).await?;
                    return Ok(true);
                }
                Some(ContainerState::Failed { .. }) | None => (),
            }
        }

        // The host secret, sealed to a key the host's attested key signed.
        let failed = "Failed to start your desktop";
        let request = ProvisionKeyRequest {
            container_id: host.container_id,
            instance_id: host.instance_id,
            data_disk_id: desktop.data_disk_id,
            nonce: host.nonce,
        };
        let key = self
            .cloud
            .provision_key(token, &request)
            .await
            .context(failed)?;
        let provision = ProvisionRequest::new(
            host.container_id,
            host.instance_id,
            desktop.data_disk_id,
            &self.root_secret,
        );
        let sealed = key
            .seal(
                &mut SysRng::new(),
                &request,
                host.cert_key.as_slice(),
                provision,
            )
            .context(failed)?;

        let started = self.cloud.provision(token, &host.instance_id, &sealed);
        match started.await {
            Ok(status) => match status.state {
                ContainerState::Running => (),
                ContainerState::Failed { message } =>
                    bail!("{failed}. Its host said: {message}"),
                ContainerState::WaitingForDisk | ContainerState::Starting =>
                    self.follow(token, host).await?,
            },
            // The relay stopped waiting for it, and it may yet start.
            Err(e) if e.code() == Some(CloudError::HOST_UNREACHABLE) =>
                self.follow(token, host).await?,
            Err(e) => return Err(anyhow::Error::from(e).context(failed)),
        }
        Ok(true)
    }

    /// Follows the desktop's start on `host` until it runs.
    async fn follow(
        &self,
        token: &str,
        host: &VerifiedHost,
    ) -> anyhow::Result<()> {
        for _ in 0..FOLLOW_POLLS {
            match self.container(token, host).await? {
                Some(ContainerState::Running) => return Ok(()),
                Some(
                    ContainerState::WaitingForDisk | ContainerState::Starting,
                ) => tokio::time::sleep(FOLLOW_POLL).await,
                Some(ContainerState::Failed { message }) => bail!(
                    "Your desktop failed to start. Its host said: {message}"
                ),
                None => bail!("Your desktop stopped as it started"),
            }
        }
        bail!("Your desktop is slow to start. Try again in a moment")
    }

    /// The state of the desktop on `host`, which has it no longer if `None`.
    async fn container(
        &self,
        token: &str,
        host: &VerifiedHost,
    ) -> anyhow::Result<Option<ContainerState>> {
        let status = self.cloud.container(token, &host.instance_id).await;
        match status {
            Ok(status) if status.container_id == host.container_id =>
                Ok(Some(status.state)),
            Ok(_) => Ok(None),
            Err(e) if e.code() == Some(CONTAINER_NOT_FOUND) => Ok(None),
            Err(e) => Err(anyhow::Error::from(e)
                .context("Failed to read your desktop on its host")),
        }
    }
}

/// Opens a stream with `open`. In a run that started the desktop
/// (`just_started`), the stream's service may answer only after the screen,
/// which is all a start waits for: while the host can't reach it
/// (`NoDesktop`), `open` runs again, `poll` apart, at most [`SERVICE_POLLS`]
/// more times. Otherwise its first answer stands.
async fn open_while_starting<T, F, Fut>(
    just_started: bool,
    poll: Duration,
    mut open: F,
) -> anyhow::Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = anyhow::Result<T>>,
{
    let polls = if just_started { SERVICE_POLLS } else { 0 };
    for _ in 0..polls {
        match open().await {
            Err(e) if code_of(&e) == Some(NO_DESKTOP) =>
                tokio::time::sleep(poll).await,
            opened => return opened,
        }
    }
    open().await
}

/// The code of `e`'s answer from lexe.cloud, or its host, if any.
fn code_of(e: &anyhow::Error) -> Option<ErrorCode> {
    e.downcast_ref::<CloudError>().and_then(CloudError::code)
}

/// [`session::agree`], for a request bound to the browser. A host older than
/// the binding signs it for no stream: it is refused in words that say so,
/// and not as [`stale`], since only a newer host can open it.
fn agree(
    request: &SessionRequest,
    response: &SessionResponse,
    client_key: ClientKey,
    cert_key: &[u8],
) -> anyhow::Result<SessionKey> {
    match session::agree(request, response, client_key, cert_key) {
        Err(AgreeError::Unbound) =>
            bail!("Your desktop's host is older than the browser stream"),
        agreed => Ok(agreed?),
    }
}

/// Whether `e`, from a session with a cached host, says the host no longer
/// has the desktop: the desktop went to sleep, or moved, or its hostd
/// restarted, with a new key.
fn stale(e: &anyhow::Error) -> bool {
    let codes = [
        CloudError::NOT_AWAKE,
        CloudError::NOT_FOUND,
        CloudError::REJECTION,
        NOT_OWNER,
    ];
    e.is::<AgreeError>() || code_of(e).is_some_and(|code| codes.contains(&code))
}

/// Why a wake ended with the desktop asleep.
fn unwoken(failure: Option<WakeFailure>) -> &'static str {
    match failure {
        Some(WakeFailure::NoCapacity) =>
            "no host was free. Try again in a few minutes",
        Some(WakeFailure::HostFailed | WakeFailure::Other) =>
            "the host started for it didn't come up. Try again",
        None => "it went back to sleep",
    }
}

/// The higher of two floors in each part, as lexe.bot's client takes them.
fn max_floor(a: Option<Floor>, b: Option<Floor>) -> Option<Floor> {
    match (a, b) {
        (Some(a), Some(b)) => Some(Floor {
            tree_size: a.tree_size.max(b.tree_size),
            version: a.version.max(b.version),
        }),
        (a, b) => a.or(b),
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod test {
    use lexe_cloud_core::{
        ids::ContainerId,
        session::{HostSig, SessionId},
    };
    use ring::signature::{
        ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair,
    };

    use super::*;

    /// Opens with a fake that the host refuses with `code` the first
    /// `refusals` times: what it opened, and how many tries it took.
    async fn open_fake(
        just_started: bool,
        refusals: u32,
        code: ErrorCode,
    ) -> (anyhow::Result<()>, u32) {
        let mut tries = 0;
        let open = || {
            tries += 1;
            let refused = tries <= refusals;
            async move {
                if refused {
                    let msg =
                        "Failed to reach the desktop's browser".to_owned();
                    let status = 502;
                    return Err(CloudError::Api { status, code, msg }.into());
                }
                Ok(())
            }
        };
        let opened = open_while_starting(just_started, Duration::ZERO, open);
        (opened.await, tries)
    }

    /// After a start, a service that isn't up yet is tried again until it
    /// answers.
    #[tokio::test]
    async fn a_started_desktops_service_is_awaited() {
        let (opened, tries) = open_fake(true, 2, NO_DESKTOP).await;
        opened.unwrap();
        assert_eq!(tries, 3);
    }

    /// For a bounded time: then the refusal stands.
    #[tokio::test]
    async fn a_service_that_stays_down_fails() {
        let (opened, tries) = open_fake(true, u32::MAX, NO_DESKTOP).await;
        assert_eq!(code_of(&opened.unwrap_err()), Some(NO_DESKTOP));
        assert_eq!(tries, SERVICE_POLLS + 1);
    }

    /// A desktop that ran already gets no grace, nor does another refusal.
    #[tokio::test]
    async fn other_refusals_fail_at_once() {
        let (opened, tries) = open_fake(false, 1, NO_DESKTOP).await;
        assert_eq!(code_of(&opened.unwrap_err()), Some(NO_DESKTOP));
        assert_eq!(tries, 1);

        let (opened, tries) = open_fake(true, 1, NOT_OWNER).await;
        assert_eq!(code_of(&opened.unwrap_err()), Some(NOT_OWNER));
        assert_eq!(tries, 1);
    }

    /// The host must sign the browser's session for the browser. Signed for
    /// no stream, as by a host older than the browser stream, it is refused
    /// in words that say so, before any stream opens; signed for another
    /// stream, as forged.
    #[test]
    fn only_a_session_signed_for_the_browser_agrees() {
        let rng = SystemRandom::new();
        let alg = &ECDSA_P256_SHA256_FIXED_SIGNING;
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(alg, &rng).unwrap();
        let cert = EcdsaKeyPair::from_pkcs8(alg, pkcs8.as_ref(), &rng).unwrap();
        let root_secret = RootSecret::from_rng(&mut SysRng::new());
        let user_key = root_secret.derive_user_key_pair();

        // The client's request for the browser, signed by the host for
        // `signed`.
        let agree_signed_for = |signed: Option<StreamKind>| {
            let client_key = ClientKey::generate(&rng);
            let request = SessionRequest::sign(
                &user_key,
                ContainerId::from_array([1; 16]),
                *client_key.pk(),
                Nonce::new([3; 32]),
            )
            .bind(Stream::Browser.kind());
            let as_signed = SessionRequest {
                stream: signed,
                ..request.clone()
            };
            let host_pk = *ClientKey::generate(&rng).pk();
            let transcript = session::transcript(&as_signed, &host_pk);
            let sig = cert.sign(&rng, &transcript).unwrap();
            let response = SessionResponse {
                session_id: SessionId::from_array([4; 16]),
                host_pk,
                sig: HostSig::new(sig.as_ref().try_into().unwrap()),
            };
            let cert_key = cert.public_key().as_ref();
            agree(&request, &response, client_key, cert_key)
        };

        agree_signed_for(Some(StreamKind::Browser)).unwrap();

        let err = agree_signed_for(None).unwrap_err();
        let older = "Your desktop's host is older than the browser stream";
        assert_eq!(err.to_string(), older);
        assert!(!stale(&err));

        for other in [StreamKind::Screen, StreamKind::Sound] {
            let err = agree_signed_for(Some(other)).unwrap_err();
            let forged = matches!(err.downcast_ref(), Some(AgreeError::BadSig));
            assert!(forged, "{other:?}: {err}");
        }
    }
}
