//! Stand-ins for tests, and for running `lexebot` alone: a fake backend, a
//! fake of Google's OAuth, one of Tinfoil's search server ([`search`]), a
//! site that `secret_request` reaches in place of every site ([`site`]),
//! connections a test sets, an account with a device that writes as a user
//! would, and the wiring that gives a home the agent crate's scripted
//! harness and in-memory computer; and a reader of the mail it writes
//! ([`mime`]).

pub mod backend;
pub mod connections;
pub mod dropbox;
pub mod google;
pub mod mail;
pub mod microsoft;
pub mod mime;
pub mod search;
pub mod site;

use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

use async_trait::async_trait;
use lexe_bot_agent::{
    agent::AgentHarness,
    computer::Computer,
    harness::Turn,
    provider::{
        self, Event, Provider, ProviderError, Response, ResponseStream, Stop,
        openai::OpenAi,
    },
    test_utils::ScriptedHarness,
    tools::Tool,
};
use lexe_bot_core::{
    api::{
        self, BotErrorKind, HomeConfig, LogEntry, PurgeRequest, SealedHusk,
        SealedRecord,
    },
    ids::{AccountNumber, HomeId, ModelId, WriterId},
    keys::{AgentSecret, BotSeed, HomeKey, KdfParams, StretchedPassword},
    log::{
        Body, DeviceSig, Home, HomeKind, Privacy, PrivacyChange, Prompt,
        Record, RecordRef, SignedRecord, Usage, erase, model::Model,
    },
    mark::Mark,
    seal::LogKey,
    session::{Relock, SeenMark},
};
use lexe_byte_array::ByteArray;
use lexe_crypto::{ed25519, rng::SysRng};
use lexe_sha256::sha256;
use secrecy::{ExposeSecret, Secret};
use serde_json::{Map, Value, json};
use tracing::{
    Dispatch,
    subscriber::{DefaultGuard, NoSubscriber},
};

use self::backend::{FakeBackend, Password};
use crate::{
    agent::{self, Agent, RealWiring, Site, Watch, Wiring},
    pairing::Pairing,
    proxy::Proxy,
    sandbox::{Machine, Sandbox, Walls},
    start::MachineFiles,
    tap::{Connect, Tap},
    title,
    user_secrets::Reach,
};

/// The account of a test: its keys, all from a fixed seed.
pub struct Account {
    pub number: AccountNumber,
    /// Its homes' provider, which none listens at unless a test sets it: a
    /// machine home's config names it.
    pub provider_url: String,
    /// The config's: where the fakes of the OAuth providers are, if any.
    pub connect_url: Option<String>,
    seed: BotSeed,
}

impl Account {
    pub fn new() -> Self {
        Self {
            number: AccountNumber::new(1_234_567_894).expect("10 digits"),
            provider_url: "http://127.0.0.1:1/v1".to_owned(),
            connect_url: None,
            seed: BotSeed::new(Secret::new([1; 32])),
        }
    }

    /// What the backend keeps of the account's password, `password`, as
    /// signup leaves it.
    pub fn password(&self, password: &str) -> Password {
        let mut rng = SysRng::new();
        let kdf = KdfParams::from_rng(&mut rng);
        let stretched =
            StretchedPassword::new(password, &kdf).expect("Fresh costs");
        Password {
            account: self.number,
            email: None,
            kdf,
            auth_hash: stretched.derive_auth_secret().sha256(),
            sealed_seed: stretched
                .derive_unlock_key()
                .seal_seed(&mut rng, &self.seed),
        }
    }

    /// The account as a reset by email leaves it: its number, under a new
    /// seed.
    pub fn reset(&self) -> Self {
        Self {
            seed: BotSeed::new(Secret::new([2; 32])),
            provider_url: self.provider_url.clone(),
            connect_url: self.connect_url.clone(),
            ..*self
        }
    }

    /// The keys it signs in with: its devices' and its homes'.
    pub fn keys(&self) -> Vec<ed25519::PublicKey> {
        let agent_key = self.agent_secret().derive_agent_key_pair();
        vec![*self.account_key().public_key(), *agent_key.public_key()]
    }

    pub fn account_key(&self) -> ed25519::KeyPair {
        self.seed.derive_account_key_pair()
    }

    pub fn agent_secret(&self) -> AgentSecret {
        self.seed.derive_agent_secret()
    }

    pub fn log_key(&self) -> LogKey {
        self.agent_secret().derive_log_key()
    }

    /// The key that home `home`, a home of kind `kind`, signs with.
    pub fn home_key(&self, home: &HomeId, kind: HomeKind) -> HomeKey {
        home_key(&self.agent_secret(), home, kind)
    }

    /// The config a client writes for `home`.
    pub fn config(&self, backend_url: &str, home: HomeId) -> HomeConfig {
        HomeConfig {
            config_version: HomeConfig::VERSION,
            backend_url: backend_url.to_owned(),
            provider_url: Some(self.provider_url.clone()),
            home,
            account: self.number,
            account_pk: *self.account_key().public_key(),
            connect_url: self.connect_url.clone(),
        }
    }

    /// Writes a machine home's state directory at `dir`, for `home`, with
    /// the file vault: the home's keys and its home key.
    pub fn write_state_dir(&self, dir: &Path, backend_url: &str, home: HomeId) {
        let keys = self.agent_secret().derive_machine_keys(&home);
        let keys = serde_json::to_vec(&keys).unwrap();
        self.write_machine(dir, backend_url, home, MachineFiles::KEYS, keys);
    }

    /// [`Self::write_state_dir`], with the vault as a machine kept it
    /// before it signed in with its home key: `A` and the home key.
    pub fn write_old_state_dir(
        &self,
        dir: &Path,
        backend_url: &str,
        home: HomeId,
    ) {
        let secret = self.agent_secret();
        let secret = lexe_hex::hex::encode(secret.expose_secret());
        let (name, secret) = (MachineFiles::SECRET, secret.into_bytes());
        self.write_machine(dir, backend_url, home, name, secret);
    }

    /// Writes a machine home's config, its home key, and `secret` in file
    /// `name`, all a vault of files holds but the home key.
    fn write_machine(
        &self,
        dir: &Path,
        backend_url: &str,
        home: HomeId,
        name: &str,
        secret: Vec<u8>,
    ) {
        use std::os::unix::fs::PermissionsExt;
        fs::create_dir_all(dir).unwrap();
        let config =
            serde_json::to_vec(&self.config(backend_url, home)).unwrap();
        fs::write(dir.join(MachineFiles::CONFIG), config).unwrap();
        let home_key = self.home_key(&home, HomeKind::Machine);
        let home_key = lexe_hex::hex::encode(home_key.expose_secret());
        let files = [(name, secret), (MachineFiles::HOME_KEY, home_key.into())];
        for (name, contents) in files {
            let path = dir.join(name);
            fs::write(&path, contents).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))
                .unwrap();
        }
        let _ = fs::remove_file(dir.join(MachineFiles::REPLICA));
    }

    /// Writes a tenant service's credentials directory at `dir`, for
    /// `home`.
    pub fn write_credentials(
        &self,
        dir: &Path,
        backend_url: &str,
        home: HomeId,
    ) {
        fs::create_dir_all(dir).unwrap();
        // Its host's image names its provider.
        let config = HomeConfig {
            provider_url: None,
            ..self.config(backend_url, home)
        };
        let config = serde_json::to_vec(&config).unwrap();
        fs::write(dir.join("config"), config).unwrap();
        let hex = lexe_hex::hex::encode(self.agent_secret().expose_secret());
        fs::write(dir.join("secret"), hex).unwrap();
    }
}

impl Default for Account {
    fn default() -> Self {
        Self::new()
    }
}

/// A device of the account, which writes straight into the fake's log.
pub struct Device {
    pub writer: WriterId,
    /// The log's epoch, which it writes in.
    pub epoch: u32,
    key: LogKey,
    /// Signs its records: the account key, unless it writes as a home.
    signer: ed25519::KeyPair,
    /// Its own key, which signs its records first. `None` for a home, for a
    /// forger without one, and for a device of a release from before
    /// devices signed.
    pub own_key: Option<ed25519::KeyPair>,
    /// Gives the homes' keys.
    agent: AgentSecret,
    n: u64,
}

impl Device {
    pub fn new(account: &Account) -> Self {
        let mut rng = SysRng::new();
        let writer = WriterId::from_rng(&mut rng);
        Self {
            own_key: Some(ed25519::KeyPair::from_rng(&mut rng)),
            ..Self::with_signer(account, writer, account.account_key())
        }
    }

    /// Pairs it with the machine home whose state directory is `dir`, which
    /// doesn't run.
    pub fn pair(&self, dir: &Path) {
        let own_key = self.own_key.as_ref().expect("A device's own key");
        let path = dir.join(MachineFiles::PAIRED);
        let mut pairing = Pairing::open(&path).unwrap();
        pairing.paired(*own_key.public_key()).unwrap();
    }

    /// A writer of the account's log as home `home`, of kind `kind`, with
    /// its key.
    pub fn as_home(account: &Account, home: HomeId, kind: HomeKind) -> Self {
        let key = account.home_key(&home, kind);
        let signer = ed25519::KeyPair::from_seed(key.expose_secret());
        Self::with_signer(account, WriterId::from(home), signer)
    }

    /// A writer of the account's log as home `home`, of kind `kind`, after
    /// the home's records that `backend` has.
    pub fn as_home_after(
        account: &Account,
        home: HomeId,
        kind: HomeKind,
        backend: &FakeBackend,
    ) -> Self {
        let mut device = Self::as_home(account, home, kind);
        device.epoch = backend.epochs().append;
        let written = records(backend, account).into_iter();
        let mine = written.filter(|record| record.writer == device.writer);
        device.n = mine.map(|record| record.n + 1).max().unwrap_or(0);
        device
    }

    /// A writer of the account's log as `writer`, signing with `signer`.
    pub fn with_signer(
        account: &Account,
        writer: WriterId,
        signer: ed25519::KeyPair,
    ) -> Self {
        Self {
            writer,
            epoch: 0,
            key: account.log_key(),
            signer,
            own_key: None,
            agent: account.agent_secret(),
            n: 0,
        }
    }

    /// Seals `body` as this device's next record, without appending it.
    pub fn seal(&mut self, body: Body) -> (RecordRef, SealedRecord) {
        let sealed = self.seal_next(body);
        self.n += 1;
        sealed
    }

    /// Seals `body` as this device's next record, which it doesn't count
    /// until the log has it.
    fn seal_next(&self, body: Body) -> (RecordRef, SealedRecord) {
        self.seal_at(body, crate::time::now_ms())
    }

    /// Seals `body` as [`Self::seal_next`] does, as written at `at`, in
    /// unix milliseconds.
    fn seal_at(&self, body: Body, at: u64) -> (RecordRef, SealedRecord) {
        (self.next_ref(), self.seal_signed(&self.sign_at(body, at)))
    }

    /// Turns the lock on in this device's next record, returning it as the
    /// device sends it to a cloud home, and as it seals it for the log.
    pub fn relock(&mut self) -> (RecordRef, Relock, SealedRecord) {
        let change = PrivacyChange::TeeOnly(true);
        let body = Body::Privacy(Privacy::V1 {
            after: None,
            change,
        });
        let (re, signed) =
            (self.next_ref(), self.sign_at(body, crate::time::now_ms()));
        self.n += 1;
        let relock = Relock::new(&signed).unwrap();
        (re, relock, self.seal_signed(&signed))
    }

    /// Forgets its last `count` records, as a device that loses those it
    /// hasn't sent does.
    pub fn forget(&mut self, count: u64) {
        self.n -= count;
    }

    fn next_ref(&self) -> RecordRef {
        RecordRef {
            writer: self.writer,
            n: self.n,
        }
    }

    fn seal_signed(&self, signed: &SignedRecord) -> SealedRecord {
        let sealed = self.key.seal_signed(&mut SysRng::new(), signed);
        SealedRecord(sealed.unwrap())
    }

    /// Signs `body` as this device's next record, written at `at`.
    fn sign_at(&self, body: Body, at: u64) -> SignedRecord {
        let record = Record {
            v: Record::VERSION,
            epoch: self.epoch,
            writer: self.writer,
            n: self.n,
            at,
            body,
            device: None,
        };
        match &self.own_key {
            Some(own_key) =>
                SignedRecord::sign_from_device(&self.signer, own_key, record),
            None => SignedRecord::sign(&self.signer, record),
        }
    }

    pub fn write(&mut self, backend: &FakeBackend, body: Body) -> RecordRef {
        let (re, sealed) = self.seal(body);
        backend.append(vec![sealed]);
        re
    }

    /// Appends `body` as this device's next record, as written at `at`, in
    /// unix milliseconds.
    pub fn write_at(
        &mut self,
        backend: &FakeBackend,
        body: Body,
        at: u64,
    ) -> RecordRef {
        let (re, sealed) = self.seal_at(body, at);
        self.n += 1;
        backend.append(vec![sealed]);
        re
    }

    /// Appends a record whose body is `body`'s JSON, as this device's next,
    /// as a later version that knows more kinds may write it.
    pub fn write_json(
        &mut self,
        backend: &FakeBackend,
        body: Value,
    ) -> RecordRef {
        let re = RecordRef {
            writer: self.writer,
            n: self.n,
        };
        let mut record = json!({
            "v": Record::VERSION,
            "epoch": self.epoch,
            "writer": re.writer,
            "n": re.n,
            "at": crate::time::now_ms(),
            "body": body,
        });
        if let Some(own_key) = &self.own_key {
            let json = serde_json::to_vec(&record).unwrap();
            let sig = DeviceSig::sign(own_key, &json);
            record["device"] = serde_json::to_value(sig).unwrap();
        }
        self.n += 1;
        let json = serde_json::to_vec(&record).unwrap();
        let sealed = self
            .key
            .seal_record_json(&mut SysRng::new(), &self.signer, &json)
            .unwrap();
        backend.append(vec![SealedRecord(sealed)]);
        re
    }

    /// Erases what the fake's log owes, a batch at a time, as a device does,
    /// planning again if the log moves on meanwhile, and returns the
    /// sequence numbers of the records it erased.
    pub fn erase(
        &mut self,
        backend: &FakeBackend,
        account: &Account,
    ) -> Vec<u64> {
        let mut erased = Vec::new();
        while let Some(erasure) = self.plan(backend, account) {
            let seqs = erasure.husks.iter().map(|(seq, _)| *seq);
            let seqs = seqs.collect::<Vec<_>>();
            match self.purge(backend, erasure) {
                Ok(_) => erased.extend(seqs),
                Err(BotErrorKind::LogMoved) => (),
                Err(kind) => panic!("The purge was refused: {kind:?}"),
            }
        }
        erased
    }

    /// What the fake's log owes to erase first, as a device plans it, unless
    /// it owes nothing.
    pub fn plan(
        &self,
        backend: &FakeBackend,
        account: &Account,
    ) -> Option<Erasure> {
        let log = backend.log();
        let (model, _) = read_log(&log, backend.epochs().read, account);
        let owed = model.owed().batch();
        if owed.is_empty() {
            return None;
        }
        let husks = owed.seqs().iter().map(|&seq| {
            let sealed = &log[seq as usize - 1].data.0;
            let signed = self.key.open_record(sealed).unwrap();
            let hash = sha256::digest(sealed).to_array();
            let husk = erase::husk(&signed, seq, hash).expect("Owed");
            (seq, husk)
        });
        Some(Erasure {
            after: log.len() as u64,
            husks: husks.collect(),
            purge: owed.purge(),
        })
    }

    /// Sends `erasure` as this device's purge, which its key signs with
    /// each husk, and returns the purge's sequence number.
    pub fn purge(
        &mut self,
        backend: &FakeBackend,
        erasure: Erasure,
    ) -> Result<u64, BotErrorKind> {
        let Erasure {
            after,
            husks,
            purge,
        } = erasure;
        let mut rng = SysRng::new();
        let husks = husks
            .into_iter()
            .map(|(seq, husk)| {
                let data = self.key.seal_record(&mut rng, &self.signer, &husk);
                let data = SealedRecord(data.unwrap());
                SealedHusk { seq, data }
            })
            .collect();
        let blobs = match &purge {
            Body::Purge { blobs, .. } => blobs.clone(),
            _ => Vec::new(),
        };
        let (_, purge) = self.seal_next(purge);
        let request = PurgeRequest {
            epoch: self.epoch,
            after,
            purge,
            husks,
            blobs,
        };
        let purged = backend.purge(request)?;
        self.n += 1;
        Ok(purged.seq)
    }

    /// Adds home `home` to the account, with the key a test's home of its
    /// kind has. A machine home's is registered with the backend.
    pub fn add_home(
        &mut self,
        backend: &FakeBackend,
        home: HomeId,
        home_kind: HomeKind,
        name: &str,
    ) {
        let pk = *home_key(&self.agent, &home, home_kind).public_key();
        if home_kind == HomeKind::Machine {
            backend.register_home_key(home, pk);
        }
        self.add_home_with(backend, home, home_kind, name, pk);
    }

    /// Writes home `home`'s record, with key `pk`, and registers nothing.
    pub fn add_home_with(
        &mut self,
        backend: &FakeBackend,
        home: HomeId,
        home_kind: HomeKind,
        name: &str,
        pk: ed25519::PublicKey,
    ) {
        let body = Body::Home(Home {
            home,
            home_kind: home_kind.into(),
            name: name.to_owned(),
            pk,
            retired: false,
            rest: Map::new(),
        });
        self.write(backend, body);
    }
}

/// What a device sends to erase what the log owes ([`Device::plan`]): the
/// husks, unsealed, by the sequence number each stands at, and the purge
/// that names them, planned on the log through `after`.
pub struct Erasure {
    pub after: u64,
    pub husks: Vec<(u64, Record)>,
    pub purge: Body,
}

/// The fake's log, read into a model as a client would.
pub fn model(backend: &FakeBackend, account: &Account) -> Model {
    read(backend, account).0
}

/// The records of the fake's log that the model accepted, in order.
pub fn records(backend: &FakeBackend, account: &Account) -> Vec<Record> {
    read(backend, account).1
}

/// How far a device that read the fake's log through record `seq` read it,
/// as it tells a cloud home.
pub fn seen(backend: &FakeBackend, account: &Account, seq: u64) -> SeenMark {
    let key = account.log_key();
    let account_pk = *account.account_key().public_key();
    let log = backend.log();
    let hash = log[..seq as usize]
        .iter()
        .fold(Mark::START, |chain, entry| {
            let sealed = &entry.data.0;
            let opened = key.open_record(sealed).ok();
            let entry = erase::entry_hash(
                &account_pk,
                entry.seq,
                sealed,
                opened.as_ref(),
            );
            Mark::chain(&chain, &entry)
        });
    let epoch = backend.epochs().read;
    SeenMark { epoch, seq, hash }
}

/// The fake's log read into a model, and the records it accepted.
fn read(backend: &FakeBackend, account: &Account) -> (Model, Vec<Record>) {
    read_log(&backend.log(), backend.epochs().read, account)
}

/// `log`, of `epoch`, read into a model, and the records it accepted.
fn read_log(
    log: &[LogEntry],
    epoch: u32,
    account: &Account,
) -> (Model, Vec<Record>) {
    let key = account.log_key();
    let account_pk = *account.account_key().public_key();
    let mut model = Model::new(account_pk, epoch);
    let mut accepted = Vec::new();
    for entry in log {
        match key.open_record(&entry.data.0) {
            Ok(record) => accepted.extend(model.apply(entry.seq, record).ok()),
            Err(_) => drop(model.apply_unreadable(entry.seq)),
        }
    }
    let records = accepted.into_iter().map(|accepted| accepted.record);
    (model, records.collect())
}

/// The key that home `home` of kind `kind`, of the account with agent
/// secret `agent`, signs with. A machine home's is its own, as if random,
/// and nothing derives it from `agent`.
fn home_key(agent: &AgentSecret, home: &HomeId, kind: HomeKind) -> HomeKey {
    match kind {
        HomeKind::Machine => {
            let seed = [b"lexebot test machine home key", home.as_slice()];
            let seed = sha256::digest_many(&seed).to_array();
            HomeKey::new(Secret::new(seed))
        }
        _ => agent.derive_home_key(home),
    }
}

/// A real model's provider, from the environment: the key in
/// `TINFOIL_API_KEY`, Tinfoil unless `PROVIDER_URL` names another, and
/// GLM-5.3 unless `TINFOIL_MODEL` names another. Returns its URL, for the
/// config, and what `home/start` gives for it.
pub fn real_provider() -> Option<(String, api::Provider)> {
    let key = env::var("TINFOIL_API_KEY").ok()?;
    let url = env::var("PROVIDER_URL")
        .unwrap_or_else(|_| Proxy::TINFOIL_URL.to_owned());
    let model = env::var("TINFOIL_MODEL");
    let model = ModelId::from(model.as_deref().unwrap_or("glm-5-3"));
    let provider = api::Provider {
        key,
        models: vec![model.clone()],
        default_model: model,
        sees_images: Vec::new(),
        levels: BTreeMap::new(),
        efforts: BTreeMap::new(),
    };
    Some((url, provider))
}

/// Whether `body`, a chat completions request's, asks for a chat's title,
/// which a test's script leaves aside
/// ([`ScriptedEndpoint::set_aside`](lexe_bot_agent::test_utils::endpoint::ScriptedEndpoint::set_aside)).
pub fn is_title(body: &Value) -> bool {
    body["messages"][0]["content"] == title::INSTRUCTION
}

/// The lines logged at info and above on a test's thread, as `lexebot`
/// writes them.
#[derive(Clone, Default)]
pub struct Lines(Arc<Mutex<Vec<u8>>>);

impl Lines {
    /// Collects the lines logged on this thread until the guard drops.
    pub fn capture() -> (Self, DefaultGuard) {
        Self::capture_at(tracing::Level::INFO)
    }

    pub fn capture_at(level: tracing::Level) -> (Self, DefaultGuard) {
        // While tracing knows of only one dispatcher, the first thread to
        // reach a callsite decides for every thread whether it logs there,
        // so another test's thread, which logs nowhere, could turn a
        // callsite off for this one. With a second dispatcher, each thread's
        // own decides, so one is kept for good.
        static SECOND: LazyLock<Dispatch> =
            LazyLock::new(|| Dispatch::new(NoSubscriber::default()));
        LazyLock::force(&SECOND);

        let lines = Self::default();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(level)
            .with_writer({
                let lines = lines.clone();
                move || lines.clone()
            })
            .finish();
        (lines, tracing::subscriber::set_default(subscriber))
    }

    /// The lines so far.
    pub fn lines(&self) -> Vec<String> {
        let text = self.0.lock().unwrap();
        let text = String::from_utf8_lossy(&text);
        text.lines().map(str::to_owned).collect()
    }
}

impl io::Write for Lines {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Gives a home a harness and a computer of the test's, and a provider that
/// answers anything with fixed usage, but a title request with none.
pub struct TestWiring {
    pub harness: Arc<dyn Agent>,
    pub computer: Arc<dyn Computer>,
}

#[async_trait]
impl Wiring for TestWiring {
    fn connect(&self, _: &str) -> Connect {
        Arc::new(|_| Arc::new(FixedProvider))
    }

    async fn walls(&self, _: &Path, _: Option<&Path>) -> anyhow::Result<Walls> {
        Ok(no_walls())
    }

    fn harness(
        &self,
        _: Arc<Tap>,
        _: Vec<Arc<dyn Tool>>,
        _: &Site,
        _: bool,
    ) -> Arc<dyn Agent> {
        self.harness.clone()
    }

    fn computer(&self, _: &Site) -> (Arc<dyn Computer>, Option<Watch>) {
        (self.computer.clone(), None)
    }
}

/// Gives a home the agent crate's own harness, with the home's tools,
/// whose model is the endpoint at `url`, and a computer of the test's.
pub struct EndpointWiring {
    pub url: String,
    pub computer: Arc<dyn Computer>,
}

#[async_trait]
impl Wiring for EndpointWiring {
    fn connect(&self, _: &str) -> Connect {
        Arc::new(|_| Arc::new(FixedProvider))
    }

    async fn walls(&self, _: &Path, _: Option<&Path>) -> anyhow::Result<Walls> {
        Ok(no_walls())
    }

    fn harness(
        &self,
        _: Arc<Tap>,
        tools: Vec<Arc<dyn Tool>>,
        site: &Site,
        bots: bool,
    ) -> Arc<dyn Agent> {
        let provider = Arc::new(OpenAi::new(&self.url, None));
        let tools = agent::with_builtin(tools).collect();
        let models = agent::models(&[], &[], bots);
        site.harness(AgentHarness::new(provider, tools, models))
    }

    fn computer(&self, _: &Site) -> (Arc<dyn Computer>, Option<Watch>) {
        (self.computer.clone(), None)
    }
}

/// As [`EndpointWiring`], on a machine whose user's home folder is `home`:
/// the home has the machine's walls, with the sandbox off, and its tools.
pub struct MachineWiring {
    pub endpoint: EndpointWiring,
    pub home: PathBuf,
}

#[async_trait]
impl Wiring for MachineWiring {
    fn connect(&self, url: &str) -> Connect {
        self.endpoint.connect(url)
    }

    async fn walls(
        &self,
        state_dir: &Path,
        _: Option<&Path>,
    ) -> anyhow::Result<Walls> {
        Walls::build(&Machine::of(&self.home, state_dir), false).await
    }

    fn harness(
        &self,
        tap: Arc<Tap>,
        tools: Vec<Arc<dyn Tool>>,
        site: &Site,
        bots: bool,
    ) -> Arc<dyn Agent> {
        let tools = match site {
            Site::Machine(walls) => {
                let tools = agent::with_builtin(tools);
                agent::machine_tools(walls, tools)
            }
            Site::Cloud(_) => tools,
        };
        self.endpoint.harness(tap, tools, site, bots)
    }

    fn computer(&self, site: &Site) -> (Arc<dyn Computer>, Option<Watch>) {
        self.endpoint.computer(site)
    }
}

/// Gives a home the agent crate's own harness, with the home's tools, which
/// calls the model through the home's tap, as `lexebot run`'s does, and a
/// computer of the test's.
pub struct TapWiring {
    pub computer: Arc<dyn Computer>,
    /// Where `secret_request`, and the fetches of a home without a
    /// computer, reach the sites.
    pub sites: Reach,
}

#[async_trait]
impl Wiring for TapWiring {
    fn connect(&self, url: &str) -> Connect {
        RealWiring::default().connect(url)
    }

    async fn walls(&self, _: &Path, _: Option<&Path>) -> anyhow::Result<Walls> {
        Ok(no_walls())
    }

    fn harness(
        &self,
        tap: Arc<Tap>,
        tools: Vec<Arc<dyn Tool>>,
        site: &Site,
        bots: bool,
    ) -> Arc<dyn Agent> {
        let tools = agent::with_builtin(tools).collect();
        let models = agent::models(tap.models(), tap.sees_images(), bots);
        site.harness(AgentHarness::new(tap, tools, models))
    }

    fn computer(&self, _: &Site) -> (Arc<dyn Computer>, Option<Watch>) {
        (self.computer.clone(), None)
    }

    fn sites(&self) -> Reach {
        self.sites.clone()
    }
}

/// No sandbox: a test's computer is its own.
fn no_walls() -> Walls {
    Walls {
        home: PathBuf::new(),
        protected: Vec::new(),
        sandbox: Sandbox::Off("A test's wiring".to_owned()),
        env: Vec::new(),
        folders: None,
    }
}

/// The scripted harness, with a fixed prompt, and the request a turn would
/// make: its model and its root as the cache key.
#[async_trait]
impl Agent for ScriptedHarness {
    fn prompt(&self) -> Prompt {
        Prompt {
            system: "You are helpful.".to_owned(),
            tools: Vec::new(),
        }
    }

    async fn request(
        &self,
        turn: &Turn,
        _: &dyn Computer,
    ) -> Option<provider::Request> {
        Some(provider::Request {
            model: turn.model.clone(),
            messages: Vec::new(),
            tools: Vec::new(),
            max_tokens: None,
            cache_key: turn.path.first().map(|node| node.id.to_string()),
            cache_secret: None,
            params: Default::default(),
        })
    }
}

/// Answers every request with nothing, and with the same usage unless it
/// asks for a title.
struct FixedProvider;

#[async_trait]
impl Provider for FixedProvider {
    async fn stream(
        &self,
        request: provider::Request,
    ) -> Result<ResponseStream, ProviderError> {
        let usage = Usage {
            input_tokens: 100,
            output_tokens: 1,
            cached_tokens: 0,
        };
        let titles = matches!(
            request.messages.first(),
            Some(provider::Message::System { text })
                if text == title::INSTRUCTION
        );
        let response = Response {
            model: request.model,
            text: String::new(),
            reasoning: None,
            calls: Vec::new(),
            usage: (!titles).then_some(usage),
            stop: Stop::End,
        };
        let events = [Ok(Event::Done(response))];
        Ok(ResponseStream::new(futures_util::stream::iter(events)))
    }
}
