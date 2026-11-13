//! The real client against an in-process fake of lexe.bot's backend and of
//! lexe.cloud with one host: a [`Platform`] whose `fetch` the fakes answer,
//! as the servers would, from the core crates' models.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use futures_channel::mpsc;
use futures_util::StreamExt;
use lexe_bot_core::{
    api::{
        Account as BotAccount, AuthResponse, BotErrorKind, ErrorResponse,
        HomeStatus, HomesResponse, LoginFinishRequest, LoginFinishResponse,
        LoginStartRequest, LoginStartResponse, PutHomeRequest,
        SetPasswordRequest, SignedPayload, SignedRequest, SignupResponse,
        TokenMessage,
    },
    ids::{AccountNumber, HomeId, WriterId},
    keys::{BotSeed, HomeKey, KdfParams, SealedSeed, SessionPsk},
    log::{Body, Home, HomeKind, Record, SignedRecord},
    session::{
        ComputerState, HomeEvent, HomeSession, HomeSessionConfig, PairingCode,
        ToClient, ToHome,
    },
};
use lexe_byte_array::ByteArray;
use lexe_cloud_core::{
    api::{
        AuthResponse as CloudAuthResponse, Desktop, DesktopState, Placement,
        SignedPayload as CloudPayload, SignedRequest as CloudSignedRequest,
        Tier,
    },
    hostd_api::ProvisionRequest,
    ids::{DataDiskId, HostId, InstanceId, TenantId},
    keys::UserPk,
    provision::{
        DataDiskState, ProvisionKey, ProvisionKeyRequest,
        SealedProvisionRequest,
    },
    session::HostSig,
};
use lexe_crypto::{
    ed25519,
    rng::{RngExt, SysRng},
};
use lexe_sha256::sha256;
use rcgen::{CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256};
use ring::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair},
};
use secrecy::ExposeSecret;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tokio::{runtime::Handle, time::timeout};

use crate::{
    client::{Client, Updates},
    config::Config,
    intent::Intent,
    platform::{
        BoxFuture, HttpRequest, HttpResponse, Method, Platform, PlatformError,
        Socket, SocketMessage, native::NativePlatform,
    },
    update::Update,
    view::{
        ComputerView, ErrorKind, HomeState, PairingState, SessionStep,
        SessionView, WakeStep,
    },
};

// --- The fake servers --- //

/// lexe.bot's backend and lexe.cloud, in memory.
#[derive(Default)]
struct Servers {
    /// The invite a signup needs, if any.
    invite: Option<String>,
    /// How many signups to answer that another is under way.
    pending_signups: u32,
    accounts: BTreeMap<AccountNumber, FakeAccount>,
    /// Bearer tokens: lexe.bot's, by account, and lexe.cloud's, by user.
    tokens: BTreeMap<String, Bearer>,
    homes: BTreeMap<HomeId, PutHomeRequest>,
    host: Option<FakeHost>,
    /// The desktop's polls left before its host is ready.
    placing: u32,
    provisioned: Vec<ProvisionRequest>,
    /// The homes whose `botd` is connected, as each knows the account.
    botds: BTreeMap<HomeId, FakeBotd>,
}

/// A `botd`'s end of its sessions.
struct FakeBotd {
    psk: SessionPsk,
    config: HomeSessionConfig,
    /// The code it shows to pair a device.
    code: Option<PairingCode>,
    /// What its sessions received.
    received: Arc<Mutex<Vec<ToHome>>>,
}

struct FakeAccount {
    pk: ed25519::PublicKey,
    kdf: KdfParams,
    auth_hash: [u8; 32],
    sealed_seed: SealedSeed,
}

#[derive(Clone)]
enum Bearer {
    Bot(AccountNumber),
    Cloud,
}

/// hostd: its attested certificate, and the provision key it issued.
struct FakeHost {
    cert_der: Vec<u8>,
    signer: EcdsaKeyPair,
    key: Option<ProvisionKey>,
    instance: InstanceId,
    data_disk: DataDiskId,
    tenant: TenantId,
}

/// lexe.bot's sponsor key on lexe.cloud.
fn sponsor_pk() -> UserPk {
    UserPk::new([0x5a; 32])
}

type Answer = Result<Value, (u16, ErrorResponse)>;

impl Servers {
    /// Answers `request`, made at `now` (unix seconds).
    fn handle(&mut self, request: &HttpRequest, now: u64) -> HttpResponse {
        let token = request.headers.iter().find_map(|(name, value)| {
            let token = value.strip_prefix("Bearer ")?;
            (name == "authorization").then(|| token.to_owned())
        });
        let bearer = token.and_then(|token| self.tokens.get(&token).cloned());
        let body = request.body.clone().unwrap_or_default();
        let path = request.url.split_once("://").unwrap().1;
        let path = &path[path.find('/').unwrap()..];
        let answer = match (request.method, path.split('?').next().unwrap()) {
            (Method::Get, "/v1/cloud/sponsor") =>
                Ok(json!({ "sponsor_pk": sponsor_pk() })),
            (Method::Post, "/v1/signup") => self.signup(&body, now),
            (Method::Post, "/v1/login/start") => self.login_start(&body),
            (Method::Post, "/v1/login/finish") => self.login_finish(&body),
            (Method::Post, "/v1/auth") => self.auth(&body, now),
            (Method::Get, "/v1/account") => self.account(bearer),
            (Method::Put, "/v1/account/password") =>
                self.set_password(bearer, &body),
            (Method::Put, path) if path.starts_with("/v1/homes/") =>
                self.put_home(bearer, path, &body),
            (Method::Get, "/v1/homes") => self.list_homes(bearer),
            (Method::Get, "/v1/models") => bot_account(bearer).map(|_| {
                json!({
                    "models": [
                        { "id": "glm-5.3", "name": "GLM 5.3" },
                        { "id": "kimi-k3", "name": "Kimi K3" },
                    ],
                    "default": "kimi-k3",
                })
            }),
            (Method::Post, path) if path.ends_with("/wake") =>
                self.wake(bearer, path),
            (Method::Post, "/api/v1/auth") => self.cloud_auth(&body, now),
            (Method::Get, "/api/v1/desktop") => self.desktop(bearer),
            (Method::Get, path) if path.ends_with("/attest") =>
                self.attest(request.url.split_once("nonce=").unwrap().1),
            (Method::Post, path) if path.ends_with("/provision/key") =>
                self.provision_key(&body),
            (Method::Post, path) if path.ends_with("/provision") =>
                self.provision(&body),
            _ => Err(refused(404, BotErrorKind::NotFound, path)),
        };
        let (status, body) = match answer {
            Ok(value) => (200, serde_json::to_vec(&value).unwrap()),
            Err((status, error)) =>
                (status, serde_json::to_vec(&error).unwrap()),
        };
        HttpResponse { status, body }
    }

    fn signup(&mut self, body: &[u8], now: u64) -> Answer {
        let signed = parse::<SignedRequest>(body)?;
        let Ok(SignedPayload::Signup(signup)) = signed.verify(now) else {
            return Err(refused(400, BotErrorKind::BadSignedRequest, "signup"));
        };
        if self.invite.is_some() && signup.invite != self.invite {
            let kind = BotErrorKind::InviteRequired;
            return Err(refused(403, kind, "An invite is required"));
        }
        if self.pending_signups > 0 {
            self.pending_signups -= 1;
            let kind = BotErrorKind::SignupPending;
            return Err(refused(409, kind, "Another signup is under way"));
        }
        let cloud = signup.cloud.expect("A cloud home");
        let grant = cloud.grant.verify(now).expect("A signed grant");
        let CloudPayload::SponsorGrant(grant) = grant else {
            panic!("Not a grant");
        };
        assert_eq!(grant.sponsor_pk, sponsor_pk());
        assert_eq!(cloud.grant.user_pk, grant.user_pk);
        let number = AccountNumber::from_rng(&mut SysRng::new());
        self.accounts.insert(
            number,
            FakeAccount {
                pk: signup.pk,
                kdf: signup.kdf,
                auth_hash: signup.auth_secret.sha256(),
                sealed_seed: signup.sealed_seed,
            },
        );
        Ok(json!(SignupResponse { account: number }))
    }

    fn login_start(&mut self, body: &[u8]) -> Answer {
        let request = parse::<LoginStartRequest>(body)?;
        let account = self.accounts.get(&request.account);
        let kdf = account
            .map(|a| a.kdf.clone())
            .unwrap_or_else(|| KdfParams::from_rng(&mut SysRng::new()));
        Ok(json!(LoginStartResponse { kdf }))
    }

    fn login_finish(&mut self, body: &[u8]) -> Answer {
        let request = parse::<LoginFinishRequest>(body)?;
        let account = self
            .accounts
            .get(&request.account)
            .filter(|a| a.auth_hash == request.auth_secret.sha256())
            .ok_or_else(|| refused(401, BotErrorKind::BadLogin, "Bad login"))?;
        Ok(json!(LoginFinishResponse {
            sealed_seed: account.sealed_seed.clone(),
            sealed_wallet_seed: None,
        }))
    }

    fn auth(&mut self, body: &[u8], now: u64) -> Answer {
        let signed = parse::<SignedRequest>(body)?;
        let Ok(SignedPayload::Auth(auth)) = signed.verify(now) else {
            return Err(refused(400, BotErrorKind::BadSignedRequest, "auth"));
        };
        let number = self
            .accounts
            .iter()
            .find(|(_, account)| account.pk == auth.pk)
            .map(|(number, _)| *number)
            .ok_or_else(|| refused(401, BotErrorKind::ClientAuth, "No key"))?;
        let token = lexe_hex::hex::encode(&SysRng::new().gen_bytes::<16>());
        self.tokens.insert(token.clone(), Bearer::Bot(number));
        Ok(json!(AuthResponse {
            token,
            expires_at: now + 600
        }))
    }

    fn account(&mut self, bearer: Option<Bearer>) -> Answer {
        let number = bot_account(bearer)?;
        Ok(json!(BotAccount {
            account: number,
            email: None,
            balance_cents: 500,
            homes: Vec::new(),
        }))
    }

    fn set_password(&mut self, bearer: Option<Bearer>, body: &[u8]) -> Answer {
        let number = bot_account(bearer)?;
        let request = parse::<SetPasswordRequest>(body)?;
        let account = self.accounts.get_mut(&number).unwrap();
        account.kdf = request.kdf;
        account.auth_hash = request.auth_secret.sha256();
        account.sealed_seed = request.sealed_seed;
        Ok(json!({}))
    }

    fn put_home(
        &mut self,
        bearer: Option<Bearer>,
        path: &str,
        body: &[u8],
    ) -> Answer {
        bot_account(bearer)?;
        let home = path.trim_start_matches("/v1/homes/").parse().unwrap();
        let request = parse::<PutHomeRequest>(body)?;
        let status = HomeStatus {
            home,
            kind: request.kind,
            name: request.name.clone(),
            connected: false,
            desktop: None,
        };
        self.homes.insert(home, request);
        Ok(json!(status))
    }

    fn list_homes(&mut self, bearer: Option<Bearer>) -> Answer {
        bot_account(bearer)?;
        let homes = self.homes.iter().map(|(home, put)| HomeStatus {
            home: *home,
            kind: put.kind,
            name: put.name.clone(),
            connected: self.botds.contains_key(home),
            desktop: None,
        });
        Ok(json!(HomesResponse {
            homes: homes.collect()
        }))
    }

    fn wake(&mut self, bearer: Option<Bearer>, path: &str) -> Answer {
        bot_account(bearer)?;
        let home = path
            .trim_start_matches("/v1/homes/")
            .trim_end_matches("/wake")
            .parse::<HomeId>()
            .unwrap();
        let put = &self.homes[&home];
        self.placing = 2;
        Ok(json!(HomeStatus {
            home,
            kind: put.kind,
            name: put.name.clone(),
            connected: false,
            desktop: None,
        }))
    }

    fn cloud_auth(&mut self, body: &[u8], now: u64) -> Answer {
        let signed = parse::<CloudSignedRequest>(body)?;
        let Ok(CloudPayload::Auth(_)) = signed.verify(now) else {
            return Err(refused(400, BotErrorKind::BadSignedRequest, "auth"));
        };
        let token = lexe_hex::hex::encode(&SysRng::new().gen_bytes::<16>());
        self.tokens.insert(token.clone(), Bearer::Cloud);
        Ok(json!(CloudAuthResponse {
            token,
            expires_at: now + 600
        }))
    }

    fn desktop(&mut self, bearer: Option<Bearer>) -> Answer {
        let Some(Bearer::Cloud) = bearer else {
            return Err(refused(401, BotErrorKind::Unauthorized, "token"));
        };
        let host = self.host.get_or_insert_with(FakeHost::new);
        self.placing = self.placing.saturating_sub(1);
        let ready = self.placing == 0;
        Ok(json!(Desktop {
            instance_id: host.instance,
            data_disk_id: host.data_disk,
            tier: Tier::Shared,
            state: match ready {
                true => DesktopState::Awake,
                false => DesktopState::Waking,
            },
            placement: Some(Placement {
                host_id: HostId::from_array([1; 16]),
                tenant_id: host.tenant,
                hostd_url: Some("https://hostd".to_owned()),
                host_ready: ready,
            }),
            created_at: 0,
            sponsored_by: None,
            unattended: false,
        }))
    }

    /// A fake host's document for `nonce`, which only the dev policy takes.
    fn attest(&mut self, nonce: &str) -> Answer {
        let host = self.host.as_ref().unwrap();
        let tls_cert =
            lexe_hex::hex::encode(&sha256::digest(&host.cert_der).to_array());
        let fake = "RkFLRQ==";
        Ok(json!({
            "doc": {
                "version": 1,
                "release": "0.0.0",
                "nonce": nonce,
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
            },
            "tls_cert": base64(&host.cert_der),
            "collateral": null,
            "policy": { "kind": "fake" },
            "newer_release": null,
        }))
    }

    fn provision_key(&mut self, body: &[u8]) -> Answer {
        let request = parse::<ProvisionKeyRequest>(body)?;
        let host = self.host.as_mut().unwrap();
        let key = ProvisionKey::new(
            &mut SysRng::new(),
            request,
            DataDiskState::Blank,
        );
        let sig = host
            .signer
            .sign(&SystemRandom::new(), &key.transcript())
            .unwrap();
        let sig = HostSig::new(sig.as_ref().try_into().unwrap());
        let response = key.response(sig);
        host.key = Some(key);
        Ok(json!(response))
    }

    fn provision(&mut self, body: &[u8]) -> Answer {
        let sealed = parse::<SealedProvisionRequest>(body)?;
        let key = self.host.as_mut().unwrap().key.take().unwrap();
        let request = key.open(&sealed).expect("Sealed to the key");
        self.provisioned.push(request);
        Ok(json!({}))
    }
}

impl FakeHost {
    fn new() -> Self {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let cert = CertificateParams::default().self_signed(&key).unwrap();
        let signer = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &key.serialize_der(),
            &SystemRandom::new(),
        )
        .unwrap();
        Self {
            cert_der: cert.der().to_vec(),
            signer,
            key: None,
            instance: InstanceId::from_array([2; 16]),
            data_disk: DataDiskId::from_array([3; 16]),
            tenant: TenantId::from_array([4; 16]),
        }
    }
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, (u16, ErrorResponse)> {
    serde_json::from_slice(body)
        .map_err(|e| refused(400, BotErrorKind::Rejection, &e.to_string()))
}

fn refused(status: u16, kind: BotErrorKind, msg: &str) -> (u16, ErrorResponse) {
    (status, ErrorResponse::new(kind, msg))
}

fn bot_account(
    bearer: Option<Bearer>,
) -> Result<AccountNumber, (u16, ErrorResponse)> {
    match bearer {
        Some(Bearer::Bot(number)) => Ok(number),
        _ => Err(refused(401, BotErrorKind::Unauthorized, "No token")),
    }
}

fn base64(bytes: &[u8]) -> String {
    #[derive(Serialize)]
    struct B64<'a>(#[serde(with = "lexe_serde::base64_or_bytes")] &'a [u8]);
    serde_json::to_value(B64(bytes))
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned()
}

/// A fake `botd`'s session with one client, until either hangs up.
async fn botd(
    servers: Arc<Mutex<Servers>>,
    home: HomeId,
    mut from_client: mpsc::UnboundedReceiver<SocketMessage>,
    to_client: mpsc::UnboundedSender<SocketMessage>,
) {
    // The relay takes the token, and refuses a home that isn't connected.
    let Some(SocketMessage::Text(first)) = from_client.next().await else {
        return;
    };
    let token = serde_json::from_str::<TokenMessage>(&first).unwrap().token;
    let (mut session, received) = {
        let servers = servers.lock().unwrap();
        assert!(servers.tokens.contains_key(&token));
        let Some(botd) = servers.botds.get(&home) else {
            return;
        };
        let session = HomeSession::new(
            &mut SysRng::new(),
            &botd.psk,
            botd.config.clone(),
        );
        (session, botd.received.clone())
    };
    while let Some(SocketMessage::Binary(message)) = from_client.next().await {
        let event = session.recv(&message).expect("A good session");
        match event {
            Some(HomeEvent::Authenticated { admitted: true, .. })
            | Some(HomeEvent::Paired { .. }) => {
                let status = ToClient::Status {
                    computer: ComputerState::Ready,
                    runs: Vec::new(),
                };
                session.send(&status).unwrap();
            }
            Some(HomeEvent::PairRequested) => {
                let mut servers = servers.lock().unwrap();
                let botd = servers.botds.get_mut(&home).unwrap();
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_secs();
                let _ =
                    session.pair(&mut SysRng::new(), botd.code.as_mut(), now);
            }
            Some(HomeEvent::Message(message)) =>
                received.lock().unwrap().push(message),
            Some(HomeEvent::Authenticated { .. } | HomeEvent::PairFailed)
            | None => (),
        }
        for message in session.outgoing() {
            if to_client
                .unbounded_send(SocketMessage::Binary(message))
                .is_err()
            {
                return;
            }
        }
    }
}

// --- The platform --- //

/// The native platform, with `fetch` answered by [`Servers`].
struct TestPlatform {
    native: NativePlatform,
    servers: Arc<Mutex<Servers>>,
}

impl Platform for TestPlatform {
    fn now_ms(&self) -> u64 {
        self.native.now_ms()
    }

    fn spawn(&self, task: BoxFuture<'static, ()>) {
        self.native.spawn(task)
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        self.native.sleep(duration)
    }

    fn run_blocking(
        &self,
        work: Box<dyn FnOnce() + Send + 'static>,
    ) -> BoxFuture<'static, ()> {
        self.native.run_blocking(work)
    }

    fn fetch(
        &self,
        request: HttpRequest,
    ) -> BoxFuture<'static, Result<HttpResponse, PlatformError>> {
        let now = self.now_ms() / 1000;
        let response = self.servers.lock().unwrap().handle(&request, now);
        Box::pin(async move { Ok(response) })
    }

    /// The relay's client end, to a fake `botd`.
    fn connect(
        &self,
        url: String,
    ) -> BoxFuture<'static, Result<Socket, PlatformError>> {
        let home = url.split_once("home=").unwrap().1.parse::<HomeId>();
        let servers = self.servers.clone();
        let (to_home, from_client) = mpsc::unbounded();
        let (to_client, from_home) = mpsc::unbounded();
        self.native.spawn(Box::pin(async move {
            botd(servers, home.unwrap(), from_client, to_client).await;
        }));
        Box::pin(async move {
            Ok(Socket {
                tx: to_home,
                rx: from_home,
            })
        })
    }

    fn load_log(
        &self,
        after: u64,
        limit: u32,
    ) -> BoxFuture<
        'static,
        Result<Vec<lexe_bot_core::api::LogEntry>, PlatformError>,
    > {
        self.native.load_log(after, limit)
    }

    fn last_log(
        &self,
    ) -> BoxFuture<
        'static,
        Result<Option<lexe_bot_core::api::LogEntry>, PlatformError>,
    > {
        self.native.last_log()
    }

    fn append_log(
        &self,
        entries: Vec<lexe_bot_core::api::LogEntry>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.native.append_log(entries)
    }

    fn load(
        &self,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        self.native.load(key)
    }

    fn store(
        &self,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.native.store(key, value)
    }

    fn keeps_secrets(&self) -> bool {
        true
    }

    fn load_secret(
        &self,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        self.native.load_secret(key)
    }

    fn store_secret(
        &self,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.native.store_secret(key, value)
    }

    fn clear(&self) -> BoxFuture<'static, Result<(), PlatformError>> {
        self.native.clear()
    }
}

// --- The tests --- //

/// The updates a client sends, and the latest session and homes.
struct Watch {
    updates: Updates,
    session: Option<SessionView>,
    homes: Vec<crate::view::HomeView>,
    models: Vec<crate::view::ModelView>,
    password_changed: Option<Option<crate::view::ErrorView>>,
    errors: Vec<crate::view::ErrorView>,
}

impl Watch {
    fn new(client: &Client) -> Self {
        Self {
            updates: client.subscribe(),
            session: None,
            homes: Vec::new(),
            models: Vec::new(),
            password_changed: None,
            errors: Vec::new(),
        }
    }

    /// Applies updates until `done` holds.
    async fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        while !done(self) {
            let next = timeout(Duration::from_secs(60), self.updates.next());
            let update = next.await.unwrap_or_else(|_| panic!("No {what}"));
            match update.expect("The client lives") {
                Update::Session { session } => self.session = Some(session),
                Update::Homes { homes } => self.homes = homes,
                Update::Error { error } => self.errors.push(error),
                Update::PasswordChanged { error } =>
                    self.password_changed = Some(error),
                Update::Models { models } => self.models = models,
                _ => (),
            }
        }
    }

    fn started(&self) -> bool {
        !matches!(self.session, None | Some(SessionView::Starting))
    }

    fn ready(&self) -> bool {
        matches!(self.session, Some(SessionView::Ready { .. }))
    }

    fn signed_out_with(&self, kind: ErrorKind) -> bool {
        matches!(
            &self.session,
            Some(SessionView::SignedOut { error: Some(e) }) if e.kind == kind
        )
    }
}

fn config() -> Config {
    Config::dev(
        "http://bot.test".to_owned(),
        "http://cloud.test".to_owned(),
        "http://127.0.0.1:8080/v1".to_owned(),
        "Test".to_owned(),
    )
}

/// A client on a fresh device, and the servers it talks to.
fn client() -> (Client, Arc<TestPlatform>) {
    let platform = Arc::new(TestPlatform {
        native: NativePlatform::new(Handle::current()),
        servers: Arc::new(Mutex::new(Servers::default())),
    });
    (Client::new(config(), platform.clone()), platform)
}

const PASSWORD: &str = "a long and unusual passphrase";

/// Signs up, and says the recovery code is saved; returns it.
async fn sign_up(client: &Client, watch: &mut Watch) -> String {
    watch.until("start", Watch::started).await;
    client.dispatch(Intent::SignUp {
        password: PASSWORD.to_owned(),
        email: None,
        invite: None,
    });
    watch
        .until("the code", |w| {
            matches!(w.session, Some(SessionView::RecoveryCode { .. }))
        })
        .await;
    let Some(SessionView::RecoveryCode { code, .. }) = watch.session.clone()
    else {
        unreachable!("Just matched");
    };
    client.dispatch(Intent::RecoveryCodeSaved);
    watch.until("ready", Watch::ready).await;
    code
}

impl TestPlatform {
    fn servers(&self) -> MutexGuard<'_, Servers> {
        self.servers.lock().unwrap()
    }
}

/// Puts `home` in the client's model, at sequence number `seq`.
// TODO(ai): The log's own `home` record, once the client syncs it.
fn add_home(client: &Client, home: HomeId, kind: HomeKind, seq: u64) {
    client.inner().update(|state| {
        let account = state.session.account_mut().unwrap();
        let pk = match kind {
            HomeKind::Cloud =>
                *account.keys.agent.derive_home_key(&home).public_key(),
            _ => *HomeKey::from_rng(&mut SysRng::new()).public_key(),
        };
        let record = Record {
            v: Record::VERSION,
            writer: WriterId::from_array([9; 16]),
            n: seq - 1,
            at: 0,
            body: Body::Home(Home {
                home,
                home_kind: kind,
                name: format!("{kind:?}"),
                pk,
                retired: false,
            }),
        };
        let record = SignedRecord::sign(&account.keys.account, record);
        account.state.apply(seq, record);
    });
}

#[tokio::test]
async fn signs_up_locks_and_signs_in() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    assert_eq!(watch.session, Some(SessionView::SignedOut { error: None }));

    client.dispatch(Intent::SignUp {
        password: "password1".to_owned(),
        email: None,
        invite: None,
    });
    watch
        .until("weak password", |w| w.signed_out_with(ErrorKind::Password))
        .await;
    let code = sign_up(&client, &mut watch).await;
    BotSeed::from_recovery_code(&code).unwrap();
    let number = *platform.servers().accounts.keys().next().unwrap();
    // The cloud home is the server's.
    let (_, cloud) = platform.servers().homes.pop_first().unwrap();
    assert_eq!(cloud.kind, HomeKind::Cloud);

    // A restart keeps the account unlocked, where secrets are kept.
    drop(watch);
    drop(client);
    let client = Client::new(config(), platform.clone());
    let mut watch = Watch::new(&client);
    watch.until("ready again", Watch::ready).await;
    watch.until("the models", |w| w.models.len() == 2).await;
    let defaults = watch.models.iter().map(|m| (m.id.as_str(), m.default));
    assert_eq!(
        defaults.collect::<Vec<_>>(),
        [("glm-5.3", false), ("kimi-k3", true)]
    );

    // Locked, it forgets the seed; unlocking takes the password.
    client.dispatch(Intent::Lock);
    watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { error: None, .. }))
        })
        .await;
    client.dispatch(Intent::Unlock {
        password: "not the password".to_owned(),
    });
    watch
        .until("wrong password", |w| {
            matches!(&w.session, Some(SessionView::Locked {
                error: Some(e),
                ..
            }) if e.kind == ErrorKind::BadLogin)
        })
        .await;
    client.dispatch(Intent::Unlock {
        password: PASSWORD.to_owned(),
    });
    watch.until("unlocked", Watch::ready).await;

    // A new password, then signing out and in with it.
    let new_password = "another unusual passphrase, longer";
    client.dispatch(Intent::ChangePassword {
        current: PASSWORD.to_owned(),
        password: new_password.to_owned(),
    });
    watch
        .until("password changed", |w| w.password_changed == Some(None))
        .await;
    client.dispatch(Intent::SignOut);
    watch
        .until("signed out", |w| {
            matches!(w.session, Some(SessionView::SignedOut { error: None }))
        })
        .await;
    assert_eq!(platform.native.load("account".into()).await.unwrap(), None);

    client.dispatch(Intent::SignIn {
        account: number.to_string(),
        password: PASSWORD.to_owned(),
    });
    watch
        .until("bad login", |w| w.signed_out_with(ErrorKind::BadLogin))
        .await;
    client.dispatch(Intent::SignIn {
        account: number.to_string(),
        password: new_password.to_owned(),
    });
    watch
        .until("stretching", |w| {
            matches!(
                w.session,
                Some(SessionView::Working {
                    step: SessionStep::Stretching,
                    ..
                })
            )
        })
        .await;
    watch.until("signed in", Watch::ready).await;
    assert!(watch.errors.is_empty(), "{:?}", watch.errors);
}

/// A signup needs the invite the server asks for, and waits out another
/// signup for the same cloud home.
#[tokio::test]
async fn signs_up_with_an_invite() {
    let (client, platform) = client();
    platform.servers().invite = Some("Let me in".to_owned());
    platform.servers().pending_signups = 2;
    let mut watch = Watch::new(&client);
    watch.until("start", Watch::started).await;
    let sign_up = |invite: Option<&str>| Intent::SignUp {
        password: PASSWORD.to_owned(),
        email: None,
        invite: invite.map(str::to_owned),
    };

    client.dispatch(sign_up(None));
    watch
        .until("no invite", |w| w.signed_out_with(ErrorKind::Invite))
        .await;
    client.dispatch(sign_up(Some("Let me in")));
    watch
        .until("the code", |w| {
            matches!(w.session, Some(SessionView::RecoveryCode { .. }))
        })
        .await;
    assert_eq!(platform.servers().pending_signups, 0);
}

#[tokio::test]
async fn recovers() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    let code = sign_up(&client, &mut watch).await;
    let number = *platform.servers().accounts.keys().next().unwrap();
    client.dispatch(Intent::SignOut);
    watch
        .until("signed out", |w| {
            matches!(w.session, Some(SessionView::SignedOut { .. }))
        })
        .await;

    // Another seed's code is not this account's.
    let other = BotSeed::from_rng(&mut SysRng::new()).recovery_code();
    client.dispatch(Intent::Recover {
        account: number.to_string(),
        code: other.expose_secret().clone(),
        password: "a brand new passphrase, quite long".to_owned(),
    });
    watch
        .until("not this account", |w| {
            w.signed_out_with(ErrorKind::RecoveryCode)
        })
        .await;

    client.dispatch(Intent::Recover {
        account: number.to_string(),
        code: code.to_lowercase().replace('-', " "),
        password: "a brand new passphrase, quite long".to_owned(),
    });
    watch.until("recovered", Watch::ready).await;
    client.dispatch(Intent::Lock);
    watch
        .until("locked", |w| {
            matches!(w.session, Some(SessionView::Locked { .. }))
        })
        .await;
    client.dispatch(Intent::Unlock {
        password: "a brand new passphrase, quite long".to_owned(),
    });
    watch.until("unlocked", Watch::ready).await;
}

/// Waking the cloud home provisions its host with the `lexe-bot` service.
#[tokio::test]
async fn wakes_and_provisions_the_cloud_home() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let home = *platform.servers().homes.keys().next().unwrap();
    let number = *platform.servers().accounts.keys().next().unwrap();

    add_home(&client, home, HomeKind::Cloud, 1);
    client.dispatch(Intent::Wake {
        home: home.to_string(),
    });
    let state = |w: &Watch| w.homes.first().map(|h| h.state.clone());
    watch
        .until("verifying", |w| {
            state(w)
                == Some(HomeState::Waking {
                    step: WakeStep::Verifying,
                })
        })
        .await;
    watch
        .until("starting", |w| {
            state(w)
                == Some(HomeState::Waking {
                    step: WakeStep::Starting,
                })
        })
        .await;

    let servers = platform.servers();
    let [provisioned] = servers.provisioned.as_slice() else {
        panic!("Not provisioned once");
    };
    let keys = client.inner().read(|state| {
        let crate::client::Session::Ready(account) = &state.session else {
            panic!("Not ready");
        };
        (
            account.keys.root.derive_user_pk(),
            *account.keys.account.public_key(),
        )
    });
    assert_eq!(provisioned.owner, keys.0);
    assert!(!provisioned.expect_existing);
    let service = serde_json::to_value(&provisioned.service).unwrap();
    assert_eq!(service["name"], "lexe-bot");
    assert_eq!(
        service["config"],
        json!({
            "backend_url": "http://bot.test",
            "provider_url": "http://127.0.0.1:8080/v1",
            "home": home,
            "account": number,
            "account_pk": keys.1,
        })
    );
}

/// Sessions with homes that are up, and pairing with a machine home.
#[tokio::test]
async fn opens_sessions_and_pairs() {
    let (client, platform) = client();
    let mut watch = Watch::new(&client);
    sign_up(&client, &mut watch).await;
    let cloud = *platform.servers().homes.keys().next().unwrap();
    let machine = HomeId::from_rng(&mut SysRng::new());
    add_home(&client, cloud, HomeKind::Cloud, 1);
    add_home(&client, machine, HomeKind::Machine, 2);

    // Both homes' `botd`s are connected; the machine pairs.
    let (agent, account_pk) = client.inner().read(|state| {
        let crate::client::Session::Ready(account) = &state.session else {
            panic!("Not ready");
        };
        let agent = lexe_bot_core::keys::AgentSecret::new(
            secrecy::Secret::new(*account.keys.agent.expose_secret()),
        );
        (agent, *account.keys.account.public_key())
    });
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let code = PairingCode::from_rng(&mut SysRng::new(), now);
    let shown = code.display();
    let received = Arc::new(Mutex::new(Vec::new()));
    {
        let mut servers = platform.servers();
        servers.homes.insert(
            machine,
            PutHomeRequest {
                kind: HomeKind::Machine,
                name: "Laptop".to_owned(),
            },
        );
        for (home, paired, code) in
            [(cloud, None, None), (machine, Some(Vec::new()), Some(code))]
        {
            servers.botds.insert(
                home,
                FakeBotd {
                    psk: agent.derive_session_psk(&home),
                    config: HomeSessionConfig {
                        home,
                        account_pk,
                        paired,
                    },
                    code,
                    received: received.clone(),
                },
            );
        }
    }
    let state_of = |home: HomeId| {
        move |w: &Watch| {
            let found = w.homes.iter().find(|h| h.id == home.to_string());
            found.map(|h| h.state.clone())
        }
    };
    let online = Some(HomeState::Online {
        computer: ComputerView::Ready,
    });
    let needs_code = |error: bool| {
        move |w: &Watch| match state_of(machine)(w) {
            Some(HomeState::Unpaired {
                pairing: PairingState::NeedsCode { error: e },
            }) => e.is_some() == error,
            _ => false,
        }
    };
    watch
        .until("the cloud online", |w| state_of(cloud)(w) == online)
        .await;
    watch.until("the machine unpaired", needs_code(false)).await;

    client.dispatch(Intent::Pair {
        home: machine.to_string(),
        code: "1234".to_owned(),
    });
    watch.until("a malformed code", needs_code(true)).await;
    let wrong = if shown == "0000 0000" {
        "1111 1111"
    } else {
        "0000 0000"
    };
    client.dispatch(Intent::Pair {
        home: machine.to_string(),
        code: wrong.to_owned(),
    });
    let checking = Some(HomeState::Unpaired {
        pairing: PairingState::Checking,
    });
    watch
        .until("checking", |w| state_of(machine)(w) == checking)
        .await;
    watch.until("a wrong code", needs_code(true)).await;
    client.dispatch(Intent::Pair {
        home: machine.to_string(),
        code: shown,
    });
    watch
        .until("paired", |w| state_of(machine)(w) == online)
        .await;

    // A focus reaches the selected home's session.
    client.dispatch(Intent::Focus { chat: None });
    for _ in 0..100 {
        if !received.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(*received.lock().unwrap(), [ToHome::Focus { chat: None }]);
}
