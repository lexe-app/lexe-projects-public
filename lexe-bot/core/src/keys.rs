//! lexe.bot's keys, and the password and recovery code that guard them.
//!
//! ```text
//! password ── Argon2id(KdfParams) → StretchedPassword
//!             ├─ "auth"   → AuthSecret: proves the user to the server
//!             └─ "unlock" → UnlockKey: opens the sealed seed
//!
//! BotSeed S ─┬─ "account key"            → the account key pair
//!            ├─ "copy key"               → CopyKey: seals a device's copies
//!            │                             of files (`copy.rs`)
//!            └─ "lexe.cloud root secret" → R, lexe.cloud's RootSecret,
//!                                          from which lexe.cloud derives
//!                                          its HostSecret H, and from that
//!                                          the AgentSecret A, its service
//!                                          secret for `lexe-bot`
//!
//! AgentSecret A ─┬─ "log key"             → LogKey: seals records, blobs
//!                ├─ "agent key"           → the agent key pair
//!                ├─ "home key" || home    → HomeKey: signs the cloud home's
//!                │                          records
//!                ├─ "session psk" || home → SessionPsk
//!                ├─ "vault key" || home   → VaultKey: seals the cloud
//!                │                          home's vault (`vault.rs`)
//!                ├─ "mark key" || home    → MarkKey: signs the cloud
//!                │                          home's mark (`mark.rs`)
//!                └─ "cache secret"        → CacheSecret
//!
//! AttachSecret K ─┬─ "flow id" → AttachFlow: names a flow that adds a
//!                 │              machine to the account (`attach.rs`)
//!                 └─ "psk"     → the flow's Noise pre-shared key
//!
//! RecoveryCode C ─┬─ "recovery id"  → RecoveryId: names the account at the
//!                 │                    server, which stores its SHA-256
//!                 └─ "recovery key" → RecoveryKey: opens the copy of `S`
//!                                      that the server keeps for the code
//! ```
//!
//! Every arrow but Argon2id's is HKDF-SHA256: extract with the source's
//! salt, then expand with the label (and any id after it) as info. A device
//! holds `S` while unlocked and so can derive everything; a home holds `A`
//! and nothing above it. A machine home's [`HomeKey`] is random instead, so
//! that nothing holding only `A` can write as it. Data sealed under these
//! keys outlives any release, so no salt, label or parameter here may ever
//! change.

use std::{fmt, str::FromStr};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lexe_byte_array::ByteArray;
use lexe_cloud_core::keys::{HostSecret, RootSecret};
use lexe_crypto::{
    aes::AesMasterKey,
    ed25519, hkdf,
    rng::{Crng, RngExt},
};
use lexe_hex::hex::{self, FromHex};
use lexe_serde::hexstr_or_bytes;
use lexe_sha256::sha256;
use lexe_std::array;
use secrecy::{ExposeSecret, Secret, SecretString, SecretVec};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use unicode_normalization::UnicodeNormalization;

use crate::{attach::AttachFlow, ids::HomeId, seal::LogKey};

// --- Password --- //

/// What stretches an account's password: Argon2id's salt and costs. They
/// are stored with the account, so that the costs can rise for new
/// passwords without locking out old ones: a client checks them against a
/// floor that never rises ([`KdfParams::check`]), not against the costs it
/// gives new passwords.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct KdfParams {
    /// The function: Argon2id when absent, as for every password so far.
    #[serde(default, skip_serializing_if = "KdfAlg::is_argon2id")]
    pub alg: KdfAlg,
    /// 16 random bytes, drawn whenever the password is set. Hex.
    #[serde(with = "hexstr_or_bytes")]
    pub salt: [u8; 16],
    /// Memory, in KiB.
    pub m: u32,
    /// Passes over the memory.
    pub t: u32,
    /// Lanes.
    pub p: u32,
}

/// What stretches a password.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KdfAlg {
    /// Argon2id, version 0x13.
    #[default]
    Argon2id,
    /// A later release's, which this version can't stretch with.
    #[serde(other)]
    Unknown,
}

/// [`KdfParams`] that a client refuses to stretch a password with.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum InvalidKdf {
    /// Below the floor. The auth secret they make would be cheap to guess
    /// passwords against, so the server may not ask for them.
    #[error("The password's parameters are too weak")]
    TooWeak,
    #[error("The password's parameters are too costly")]
    TooCostly,
    /// A later release's function, which stretching with Argon2id instead
    /// would make look like a wrong password.
    #[error(
        "A newer version of lexe.bot set this password, so update this app \
         to sign in"
    )]
    UnknownAlg,
}

/// A password stretched by Argon2id, from which the auth secret and the
/// unlock key derive.
pub struct StretchedPassword(Secret<[u8; 32]>);

/// Proves the user to the server at login. The server stores only its
/// SHA-256. Serialized as a 64-character hex string.
pub struct AuthSecret(Secret<[u8; 32]>);

/// Seals and opens the account's seed, which the server keeps sealed.
pub struct UnlockKey(AesMasterKey);

/// A seed sealed under an [`UnlockKey`] or a [`RecoveryKey`] by
/// `lexe_crypto::aes`. Serialized as a hex string.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct SealedSeed(#[serde(with = "hexstr_or_bytes")] pub Vec<u8>);

/// A sealed seed that doesn't open: the wrong password, or not a seed of
/// that kind.
#[derive(Debug, thiserror::Error)]
#[error("Wrong password")]
pub struct WrongPassword;

/// A password that breaks the rules. Its message is for the user.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum PasswordError {
    #[error("Password must not start or end with a space")]
    Whitespace,
    #[error("Password must be at least {} characters", Self::MIN_CHARS)]
    TooShort,
    #[error("Password must be at most {} bytes", Self::MAX_LEN)]
    TooLong,
    #[error(
        "Password is too weak{}",
        warning.as_ref().map(|w| format!(": {w}")).unwrap_or_default()
    )]
    TooWeak {
        /// zxcvbn's reason, if it gives one.
        warning: Option<String>,
    },
}

/// Checks a new password against the rules, on the client: at least 10
/// characters and at most 128 bytes, no whitespace at either end, and a
/// zxcvbn score of 3 or more, all in the NFKC form that is stretched.
/// `user_inputs`, such as the email, count against its strength.
pub fn validate_password(
    password: &str,
    user_inputs: &[&str],
) -> Result<(), PasswordError> {
    let password = StretchedPassword::normalize(password);
    let password = password.expose_secret().as_str();
    if password.trim() != password {
        return Err(PasswordError::Whitespace);
    }
    if password.chars().count() < PasswordError::MIN_CHARS {
        return Err(PasswordError::TooShort);
    }
    if password.len() > PasswordError::MAX_LEN {
        return Err(PasswordError::TooLong);
    }

    let entropy = zxcvbn::zxcvbn(password, user_inputs);
    if entropy.score() < zxcvbn::Score::Three {
        let warning = entropy
            .feedback()
            .and_then(|feedback| feedback.warning())
            .map(|warning| warning.to_string());
        return Err(PasswordError::TooWeak { warning });
    }
    Ok(())
}

impl PasswordError {
    const MIN_CHARS: usize = 10;
    /// Bounds the work of zxcvbn and Argon2.
    const MAX_LEN: usize = 128;
}

impl KdfParams {
    /// lexe.bot's costs for a new password: 64 MiB, 3 passes, 1 lane. They
    /// may rise; [`Self::MIN_M`] and the rest may not.
    pub const M: u32 = 64 * 1024;
    pub const T: u32 = 3;
    pub const P: u32 = 1;

    /// The least a client stretches a password with: the costs every
    /// password has had since the first release. Raising these would lock
    /// out every account whose password was set below them.
    pub const MIN_M: u32 = 64 * 1024;
    pub const MIN_T: u32 = 3;
    pub const MIN_P: u32 = 1;

    /// The most a client spends on a password: 1 GiB, 16 passes, 8 lanes.
    const MAX_M: u32 = 1024 * 1024;
    const MAX_T: u32 = 16;
    const MAX_P: u32 = 8;

    /// lexe.bot's costs, with a fresh salt.
    pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
        Self {
            alg: KdfAlg::Argon2id,
            salt: rng.gen_bytes(),
            m: Self::M,
            t: Self::T,
            p: Self::P,
        }
    }

    /// Checks that the function is one this version knows, and that no
    /// cost is below the floor or far above lexe.bot's, as a client must
    /// before it stretches a password.
    pub fn check(&self) -> Result<(), InvalidKdf> {
        if self.alg != KdfAlg::Argon2id {
            return Err(InvalidKdf::UnknownAlg);
        }
        if self.m < Self::MIN_M || self.t < Self::MIN_T || self.p < Self::MIN_P
        {
            return Err(InvalidKdf::TooWeak);
        }
        if self.m > Self::MAX_M || self.t > Self::MAX_T || self.p > Self::MAX_P
        {
            return Err(InvalidKdf::TooCostly);
        }
        Ok(())
    }
}

impl KdfAlg {
    fn is_argon2id(&self) -> bool {
        *self == Self::Argon2id
    }
}

impl StretchedPassword {
    /// We salt the HKDF for domain separation purposes.
    const HKDF_SALT: [u8; 32] = array::pad(*b"LEXE-REALM::StretchedPassword");

    /// Stretches `password` with `kdf`, if [`KdfParams::check`] passes.
    /// Takes about a second.
    ///
    /// Platforms and keyboards spell the same characters differently, as
    /// "é" either precomposed or as "e" and a combining accent, so the
    /// password is normalized to NFKC first.
    pub fn new(password: &str, kdf: &KdfParams) -> Result<Self, InvalidKdf> {
        kdf.check()?;
        Ok(Self::new_unchecked(password, kdf))
    }

    /// Argon2id (version 0x13) of `password` in NFKC, 32 bytes long.
    fn new_unchecked(password: &str, kdf: &KdfParams) -> Self {
        let password = Self::normalize(password);
        let params = argon2::Params::new(kdf.m, kdf.t, kdf.p, Some(32))
            .expect("Checked params are valid");
        let argon2 = argon2::Argon2::new(
            argon2::Algorithm::Argon2id,
            argon2::Version::V0x13,
            params,
        );
        let mut out = [0u8; 32];
        argon2
            .hash_password_into(
                password.expose_secret().as_bytes(),
                &kdf.salt,
                &mut out,
            )
            .expect("The password, salt and output lengths are valid");
        Self(Secret::new(out))
    }

    fn normalize(password: &str) -> SecretString {
        SecretString::new(password.nfkc().collect())
    }

    pub fn derive_auth_secret(&self) -> AuthSecret {
        AuthSecret(Secret::new(self.derive(b"auth")))
    }

    pub fn derive_unlock_key(&self) -> UnlockKey {
        let key = Secret::new(self.derive(b"unlock"));
        UnlockKey(AesMasterKey::new(key.expose_secret()))
    }

    fn derive(&self, label: &[u8]) -> [u8; 32] {
        helpers::derive_32(&Self::HKDF_SALT, self.0.expose_secret(), &[label])
    }
}

impl AuthSecret {
    pub fn new(bytes: Secret<[u8; 32]>) -> Self {
        Self(bytes)
    }

    /// What the server stores: SHA-256 of the secret.
    pub fn sha256(&self) -> [u8; 32] {
        sha256::digest(self.0.expose_secret()).to_array()
    }
}

impl UnlockKey {
    const SEED_AAD: &[u8] = b"lexe.bot/sealed-seed/v1";
    const CODE_AAD: &[u8] = b"lexe.bot/sealed-recovery-code/v1";

    pub fn seal_seed<R: Crng>(
        &self,
        rng: &mut R,
        seed: &BotSeed,
    ) -> SealedSeed {
        let seed = seed.0.expose_secret();
        SealedSeed(helpers::seal(&self.0, rng, Self::SEED_AAD, seed))
    }

    pub fn open_seed(
        &self,
        sealed: &SealedSeed,
    ) -> Result<BotSeed, WrongPassword> {
        let seed = helpers::open(&self.0, Self::SEED_AAD, &sealed.0);
        seed.map(BotSeed).ok_or(WrongPassword)
    }

    /// Seals `code`, as a device keeps the code of a sign-up or a reset it
    /// hasn't finished.
    pub fn seal_recovery_code<R: Crng>(
        &self,
        rng: &mut R,
        code: &RecoveryCode,
    ) -> SealedRecoveryCode {
        let code = code.0.expose_secret();
        SealedRecoveryCode(helpers::seal(&self.0, rng, Self::CODE_AAD, code))
    }

    pub fn open_recovery_code(
        &self,
        sealed: &SealedRecoveryCode,
    ) -> Result<RecoveryCode, WrongPassword> {
        let code = helpers::open(&self.0, Self::CODE_AAD, &sealed.0);
        code.map(RecoveryCode).ok_or(WrongPassword)
    }
}

// --- Seeds --- //

/// The account's seed `S`: 32 random bytes from which every other key
/// derives. Only the user's devices hold it, and only while unlocked.
pub struct BotSeed(Secret<[u8; 32]>);

/// Text that isn't a seed's text form ([`BotSeed::to_text`]): mistyped, or
/// not one at all.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
#[error("Not a seed")]
pub struct InvalidSeedText;

impl BotSeed {
    /// We salt the HKDF for domain separation purposes.
    const HKDF_SALT: [u8; 32] = array::pad(*b"LEXE-REALM::BotSeed");
    /// The seed and its 3-byte checksum: 280 bits, exactly 56 base32
    /// symbols.
    const TEXT_BYTES: usize = 35;

    pub fn new(bytes: Secret<[u8; 32]>) -> Self {
        Self(bytes)
    }

    pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
        Self(Secret::new(rng.gen_bytes()))
    }

    /// Signs the account's requests to lexe.bot's backend.
    pub fn derive_account_key_pair(&self) -> ed25519::KeyPair {
        let seed = Secret::new(self.derive(b"account key"));
        ed25519::KeyPair::from_seed(seed.expose_secret())
    }

    /// lexe.cloud's root secret `R`, which makes the account a lexe.cloud
    /// user with a desktop of its own.
    pub fn derive_root_secret(&self) -> RootSecret {
        RootSecret::new(Secret::new(self.derive(b"lexe.cloud root secret")))
    }

    /// The agent secret `A` that the account's homes hold, through `R` and
    /// its host secret `H`.
    pub fn derive_agent_secret(&self) -> AgentSecret {
        let host = self.derive_root_secret().derive_host_secret();
        AgentSecret::from_host_secret(&host)
    }

    /// The seed written out, as an operator's key file keeps it: the seed
    /// and the first 3 bytes of its SHA-256, in Crockford base32 and in
    /// groups of four, e.g. `7ZQ4-1M8K-…`. 14 groups.
    pub fn to_text(&self) -> SecretString {
        let seed = self.0.expose_secret();
        let checksum = sha256::digest(seed);
        let mut bytes = [0u8; Self::TEXT_BYTES];
        bytes[..32].copy_from_slice(seed);
        bytes[32..].copy_from_slice(&checksum.as_slice()[..3]);
        let bytes = Secret::new(bytes);
        SecretString::new(crockford::encode(bytes.expose_secret()))
    }

    /// The seed that `text` writes out, as [`Self::to_text`] does. Takes any
    /// case, with or without the dashes and spaces between groups, and reads
    /// `O` as `0` and `I` and `L` as `1`, as Crockford's base32 does.
    pub fn from_text(text: &str) -> Result<Self, InvalidSeedText> {
        let bytes = Secret::new(
            crockford::decode::<{ Self::TEXT_BYTES }>(text)
                .ok_or(InvalidSeedText)?,
        );
        let (seed, checksum) = bytes.expose_secret().split_at(32);
        let expected = sha256::digest(seed);
        if checksum != &expected.as_slice()[..3] {
            return Err(InvalidSeedText);
        }
        let seed = <[u8; 32]>::try_from(seed).expect("Split at 32");
        Ok(Self(Secret::new(seed)))
    }

    pub(crate) fn derive(&self, label: &[u8]) -> [u8; 32] {
        helpers::derive_32(&Self::HKDF_SALT, self.0.expose_secret(), &[label])
    }
}

// --- Recovery code --- //

/// The account's recovery code `C`: 16 random bytes, apart from the seed.
/// The server keeps a copy of the seed sealed under the code's
/// [`RecoveryKey`], which it finds by the code's [`RecoveryId`]. Replacing
/// the code replaces that copy, after which the old code opens nothing.
pub struct RecoveryCode(Secret<[u8; 16]>);

/// Names a [`RecoveryCode`]'s account at the server, which stores only the
/// id's SHA-256. Serialized as a 64-character hex string.
pub struct RecoveryId(Secret<[u8; 32]>);

/// Seals and opens the copy of the seed that a [`RecoveryCode`] opens.
pub struct RecoveryKey(AesMasterKey);

/// A [`RecoveryCode`] sealed under an [`UnlockKey`] by `lexe_crypto::aes`.
/// Serialized as a hex string.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct SealedRecoveryCode(#[serde(with = "hexstr_or_bytes")] pub Vec<u8>);

/// Text that isn't a recovery code. Its message is for the user.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum InvalidRecoveryCode {
    /// Mistyped, or not a code at all.
    #[error("That isn't a recovery code")]
    Invalid,
    /// A seed's text form ([`BotSeed::to_text`]), which recovery codes were
    /// before they could be replaced.
    #[error(
        "This is an old recovery code. Sign in with your password and make \
         a new recovery code in Settings, or reset by email."
    )]
    Old,
}

/// A sealed seed that the recovery key doesn't open: not the copy of the
/// code's account, or not a seed of that kind.
#[derive(Debug, thiserror::Error)]
#[error("The recovery code doesn't open its account's keys")]
pub struct WrongRecoveryCode;

impl RecoveryCode {
    /// We salt the HKDF for domain separation purposes.
    const HKDF_SALT: [u8; 32] = array::pad(*b"LEXE-REALM::RecoveryCode");
    /// The code and its 4-byte checksum: 160 bits, exactly 32 base32
    /// symbols.
    const TEXT_BYTES: usize = 20;

    pub fn new(code: Secret<[u8; 16]>) -> Self {
        Self(code)
    }

    pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
        Self(Secret::new(rng.gen_bytes()))
    }

    /// The code written out for the user: the code and the first 4 bytes of
    /// its SHA-256, in Crockford base32 and in groups of four, e.g.
    /// `7ZQ4-1M8K-…`. 8 groups, and nothing like a wallet's word list.
    pub fn to_text(&self) -> SecretString {
        let code = self.0.expose_secret();
        let checksum = sha256::digest(code);
        let mut bytes = [0u8; Self::TEXT_BYTES];
        bytes[..16].copy_from_slice(code);
        bytes[16..].copy_from_slice(&checksum.as_slice()[..4]);
        let bytes = Secret::new(bytes);
        SecretString::new(crockford::encode(bytes.expose_secret()))
    }

    /// The code that `text` writes out, as [`BotSeed::from_text`] reads a
    /// seed's. A seed's text form is refused as [`InvalidRecoveryCode::Old`].
    pub fn from_text(text: &str) -> Result<Self, InvalidRecoveryCode> {
        let Some(bytes) = crockford::decode::<{ Self::TEXT_BYTES }>(text)
        else {
            return Err(match BotSeed::from_text(text) {
                Ok(_) => InvalidRecoveryCode::Old,
                Err(InvalidSeedText) => InvalidRecoveryCode::Invalid,
            });
        };
        let bytes = Secret::new(bytes);
        let (code, checksum) = bytes.expose_secret().split_at(16);
        let expected = sha256::digest(code);
        if checksum != &expected.as_slice()[..4] {
            return Err(InvalidRecoveryCode::Invalid);
        }
        let code = <[u8; 16]>::try_from(code).expect("Split at 16");
        Ok(Self(Secret::new(code)))
    }

    pub fn derive_recovery_id(&self) -> RecoveryId {
        RecoveryId(Secret::new(self.derive(b"recovery id")))
    }

    pub fn derive_recovery_key(&self) -> RecoveryKey {
        let key = Secret::new(self.derive(b"recovery key"));
        RecoveryKey(AesMasterKey::new(key.expose_secret()))
    }

    fn derive(&self, label: &[u8]) -> [u8; 32] {
        helpers::derive_32(&Self::HKDF_SALT, self.0.expose_secret(), &[label])
    }
}

impl RecoveryId {
    pub fn new(bytes: Secret<[u8; 32]>) -> Self {
        Self(bytes)
    }

    /// What the server stores: SHA-256 of the id.
    pub fn sha256(&self) -> [u8; 32] {
        sha256::digest(self.0.expose_secret()).to_array()
    }
}

impl RecoveryKey {
    const SEED_AAD: &[u8] = b"lexe.bot/recovery-sealed-seed/v1";

    pub fn seal_seed<R: Crng>(
        &self,
        rng: &mut R,
        seed: &BotSeed,
    ) -> SealedSeed {
        let seed = seed.0.expose_secret();
        SealedSeed(helpers::seal(&self.0, rng, Self::SEED_AAD, seed))
    }

    pub fn open_seed(
        &self,
        sealed: &SealedSeed,
    ) -> Result<BotSeed, WrongRecoveryCode> {
        let seed = helpers::open(&self.0, Self::SEED_AAD, &sealed.0);
        seed.map(BotSeed).ok_or(WrongRecoveryCode)
    }
}

// --- Agent --- //

/// The agent secret `A`: lexe.cloud's service secret for the service named
/// `lexe-bot`, derived through `R` and the host secret `H`. Everything a
/// home needs derives from it, and a home holds nothing above it.
/// Serialized as a 64-character hex string.
pub struct AgentSecret(Secret<[u8; 32]>);

/// A home's key pair, which signs what the home writes to the log. The
/// cloud home's derives from `A`; a machine home's is random, made on that
/// machine and never sent anywhere, so that nothing holding only `A` can
/// write as it. Stored as its 32-byte seed, serialized as a 64-character hex
/// string.
pub struct HomeKey(ed25519::KeyPair);

/// The Noise pre-shared key of agent sessions with one home. Serialized as
/// a 64-character hex string.
pub struct SessionPsk(Secret<[u8; 32]>);

/// Names the provider's prompt cache for the account, so that no other
/// account's requests can hit it. Serialized as a 64-character hex string.
pub struct CacheSecret(Secret<[u8; 32]>);

/// What a machine home uses of the keys `A` derives: the log key, its own
/// session psk and the account's cache secret. No other home's key, nor
/// the agent key, derives from these, so a machine may hold them in place
/// of `A`.
#[derive(Debug, Serialize, Deserialize)]
pub struct MachineKeys {
    pub log_key: LogKey,
    pub session_psk: SessionPsk,
    pub cache_secret: CacheSecret,
}

impl AgentSecret {
    /// The lexe.cloud tenant service that `lexebot` runs as, which the client
    /// names when it provisions a host, and whose service secret is `A`.
    pub const SERVICE: &str = "lexe-bot";

    /// We salt the HKDF for domain separation purposes.
    const HKDF_SALT: [u8; 32] = array::pad(*b"LEXE-REALM::AgentSecret");

    /// The agent secret of the account whose host secret is `host`: its
    /// service secret for [`Self::SERVICE`].
    pub fn from_host_secret(host: &HostSecret) -> Self {
        let service = host.derive_service_secret(Self::SERVICE);
        Self(Secret::new(*service.expose_secret()))
    }

    pub fn new(bytes: Secret<[u8; 32]>) -> Self {
        Self(bytes)
    }

    pub fn derive_log_key(&self) -> LogKey {
        LogKey::new(Secret::new(self.derive(&[b"log key"])))
    }

    /// Signs a home's requests to lexe.bot's backend.
    pub fn derive_agent_key_pair(&self) -> ed25519::KeyPair {
        let seed = Secret::new(self.derive(&[b"agent key"]));
        ed25519::KeyPair::from_seed(seed.expose_secret())
    }

    /// The key of the cloud home `home`. A machine home's is random
    /// ([`HomeKey::from_rng`]).
    pub fn derive_home_key(&self, home: &HomeId) -> HomeKey {
        let seed = Secret::new(self.derive(&[b"home key", home.as_slice()]));
        HomeKey::new(seed)
    }

    pub fn derive_session_psk(&self, home: &HomeId) -> SessionPsk {
        SessionPsk(Secret::new(self.derive(&[b"session psk", home.as_slice()])))
    }

    pub fn derive_cache_secret(&self) -> CacheSecret {
        CacheSecret(Secret::new(self.derive(&[b"cache secret"])))
    }

    /// The keys of the machine home `home`.
    pub fn derive_machine_keys(&self, home: &HomeId) -> MachineKeys {
        MachineKeys {
            log_key: self.derive_log_key(),
            session_psk: self.derive_session_psk(home),
            cache_secret: self.derive_cache_secret(),
        }
    }

    pub(crate) fn derive(&self, info: &[&[u8]]) -> [u8; 32] {
        helpers::derive_32(&Self::HKDF_SALT, self.0.expose_secret(), info)
    }
}

impl HomeKey {
    /// The key pair whose seed is `seed`.
    pub fn new(seed: Secret<[u8; 32]>) -> Self {
        Self(ed25519::KeyPair::from_seed(seed.expose_secret()))
    }

    /// A machine home's: a fresh key pair.
    pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
        Self::new(Secret::new(rng.gen_bytes()))
    }

    pub fn key_pair(&self) -> &ed25519::KeyPair {
        &self.0
    }

    pub fn public_key(&self) -> &ed25519::PublicKey {
        self.0.public_key()
    }
}

impl SessionPsk {
    fn new(bytes: Secret<[u8; 32]>) -> Self {
        Self(bytes)
    }
}

impl CacheSecret {
    fn new(bytes: Secret<[u8; 32]>) -> Self {
        Self(bytes)
    }
}

// --- Attaching a machine --- //

/// The secret `K` of a flow that adds a machine to the account
/// ([`attach`](crate::attach)): 16 random bytes that the machine draws, and
/// that travel only in its link's fragment, as unpadded base64url.
pub struct AttachSecret(Secret<[u8; 16]>);

impl AttachSecret {
    /// We salt the HKDF for domain separation purposes.
    const HKDF_SALT: [u8; 32] = array::pad(*b"LEXE-REALM::AttachSecret");
    /// The path of a flow's link, under the web client's origin.
    pub const LINK_PATH: &str = "/add";

    pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
        Self(Secret::new(rng.gen_bytes()))
    }

    /// The flow's id at the backend's mailbox.
    pub fn derive_flow_id(&self) -> AttachFlow {
        AttachFlow::new(self.derive(b"flow id"))
    }

    /// The pre-shared key of the flow's handshake.
    pub fn derive_psk(&self) -> Secret<[u8; 32]> {
        Secret::new(self.derive(b"psk"))
    }

    /// The flow's link at the web client's `origin`, as
    /// `https://lexe.bot/add#<K>`.
    pub fn link(&self, origin: &str) -> SecretString {
        let origin = origin.trim_end_matches('/');
        let fragment = URL_SAFE_NO_PAD.encode(self.0.expose_secret());
        SecretString::new(format!("{origin}{}#{fragment}", Self::LINK_PATH))
    }

    /// The secret of `text`: a flow's link, or its fragment alone. `None`
    /// if it carries none.
    pub fn from_link(text: &str) -> Option<Self> {
        let text = text.trim();
        let fragment = text.rsplit_once('#').map_or(text, |(_, after)| after);
        let bytes = SecretVec::new(URL_SAFE_NO_PAD.decode(fragment).ok()?);
        let secret = <[u8; 16]>::try_from(bytes.expose_secret().as_slice());
        Some(Self(Secret::new(secret.ok()?)))
    }

    fn derive(&self, label: &[u8]) -> [u8; 32] {
        helpers::derive_32(&Self::HKDF_SALT, self.0.expose_secret(), &[label])
    }
}

// --- Boilerplate: ExposeSecret / FromStr / serde / redacted Debug --- //

/// `ExposeSecret` for the secrets of 32 bytes.
macro_rules! impl_expose_secret {
    ($($secret:ident),*) => {
        $(
            impl ExposeSecret<[u8; 32]> for $secret {
                fn expose_secret(&self) -> &[u8; 32] {
                    self.0.expose_secret()
                }
            }
        )*
    };
}

impl_expose_secret!(
    AgentSecret,
    AuthSecret,
    BotSeed,
    CacheSecret,
    RecoveryId,
    SessionPsk
);

/// The seed.
impl ExposeSecret<[u8; 32]> for HomeKey {
    fn expose_secret(&self) -> &[u8; 32] {
        self.0.secret_key()
    }
}

/// Hex `FromStr` and serde for the secrets that travel or are stored.
macro_rules! impl_hex_secret {
    ($($secret:ident),*) => {
        $(
            impl FromStr for $secret {
                type Err = hex::DecodeError;

                fn from_str(s: &str) -> Result<Self, Self::Err> {
                    <[u8; 32]>::from_hex(s)
                        .map(|bytes| Self::new(Secret::new(bytes)))
                }
            }

            impl Serialize for $secret {
                fn serialize<S: Serializer>(
                    &self,
                    serializer: S,
                ) -> Result<S::Ok, S::Error> {
                    hexstr_or_bytes::serialize(
                        self.expose_secret(),
                        serializer,
                    )
                }
            }

            impl<'de> Deserialize<'de> for $secret {
                fn deserialize<D: Deserializer<'de>>(
                    deserializer: D,
                ) -> Result<Self, D::Error> {
                    let bytes = hexstr_or_bytes::deserialize::<_, [u8; 32]>(
                        deserializer,
                    )?;
                    Ok(Self::new(Secret::new(bytes)))
                }
            }
        )*
    };
}

impl_hex_secret!(
    AgentSecret,
    AuthSecret,
    CacheSecret,
    HomeKey,
    LogKey,
    RecoveryId,
    SessionPsk
);

/// Debug impls that never format the secret.
macro_rules! impl_debug_redacted {
    ($($secret:ident),*) => {
        $(
            impl fmt::Debug for $secret {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str(concat!(stringify!($secret), "(..)"))
                }
            }
        )*
    };
}

impl_debug_redacted!(
    AgentSecret,
    AttachSecret,
    AuthSecret,
    BotSeed,
    CacheSecret,
    HomeKey,
    LogKey,
    RecoveryCode,
    RecoveryId,
    RecoveryKey,
    SealedRecoveryCode,
    SealedSeed,
    SessionPsk,
    StretchedPassword,
    UnlockKey
);

/// Crockford's base32: digits and capitals without I, L, O and U, read
/// without regard to case and with the look-alikes mapped.
mod crockford {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    const GROUP: usize = 4;

    /// `bytes` as base32, most significant bit first, in groups of four
    /// symbols separated by dashes. `bytes` must be a multiple of 5 bytes
    /// long, so that no symbol is padded.
    pub(super) fn encode<const N: usize>(bytes: &[u8; N]) -> String {
        const { assert!(N.is_multiple_of(5)) };
        let symbols = N * 8 / 5;
        let mut out = String::with_capacity(symbols + symbols / GROUP);
        let mut acc = 0u16;
        let mut bits = 0;
        for byte in bytes {
            acc = (acc << 8) | u16::from(*byte);
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                if out.len() % (GROUP + 1) == GROUP {
                    out.push('-');
                }
                out.push(char::from(ALPHABET[usize::from((acc >> bits) & 31)]));
            }
        }
        out
    }

    /// The `N` bytes `s` encodes, ignoring dashes and spaces.
    pub(super) fn decode<const N: usize>(s: &str) -> Option<[u8; N]> {
        let mut out = [0u8; N];
        let mut len = 0;
        let mut acc = 0u16;
        let mut bits = 0;
        for c in s.chars().filter(|c| !matches!(c, '-' | ' ')) {
            acc = (acc << 5) | u16::from(symbol(c)?);
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                *out.get_mut(len)? = (acc >> bits) as u8;
                len += 1;
            }
        }
        (len == N && bits == 0).then_some(out)
    }

    fn symbol(c: char) -> Option<u8> {
        let c = match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        ALPHABET
            .iter()
            .position(|a| char::from(*a) == c)
            .map(|i| i as u8)
    }
}

mod helpers {
    use super::*;

    /// HKDF-SHA256 of `ikm` with `salt`, expanded with `info` to 32 bytes.
    pub(super) fn derive_32(
        salt: &[u8; 32],
        ikm: &[u8],
        info: &[&[u8]],
    ) -> [u8; 32] {
        let prk = hkdf::Prk::extract(salt, ikm);
        let mut out = [0u8; 32];
        prk.expand(info, &mut out);
        out
    }

    /// `secret` sealed under `key` by `lexe_crypto::aes`, with `aad`.
    pub(super) fn seal<R: Crng, const N: usize>(
        key: &AesMasterKey,
        rng: &mut R,
        aad: &[u8],
        secret: &[u8; N],
    ) -> Vec<u8> {
        key.encrypt(rng, &[aad], Some(N), &|out| out.extend(secret))
    }

    /// The `N` bytes that `sealed` seals under `key` with `aad`, if it does.
    pub(super) fn open<const N: usize>(
        key: &AesMasterKey,
        aad: &[u8],
        sealed: &[u8],
    ) -> Option<Secret<[u8; N]>> {
        let plaintext = key.decrypt(&[aad], sealed.to_vec()).ok()?;
        let plaintext = SecretVec::new(plaintext);
        let secret = <[u8; N]>::try_from(plaintext.expose_secret().as_slice());
        Some(Secret::new(secret.ok()?))
    }
}

#[cfg(test)]
mod test {
    use lexe_crypto::rng::FastRng;

    use super::*;

    fn bot_seed(byte: u8) -> BotSeed {
        BotSeed::new(Secret::new([byte; 32]))
    }

    fn agent_secret(byte: u8) -> AgentSecret {
        AgentSecret::new(Secret::new([byte; 32]))
    }

    /// The code of bytes 0 to 15.
    fn recovery_code() -> RecoveryCode {
        RecoveryCode(Secret::new(std::array::from_fn(|i| i as u8)))
    }

    /// Cheap enough for tests; [`KdfParams::check`] refuses them.
    fn test_kdf() -> KdfParams {
        KdfParams {
            alg: KdfAlg::Argon2id,
            salt: [1; 16],
            m: 64,
            t: 1,
            p: 1,
        }
    }

    /// Pins the password's stretching and what derives from it. A change
    /// here would lock every account out. Recomputed independently with
    /// Python's `argon2-cffi` and `hmac`.
    #[test]
    fn password_snapshots() {
        let stretched =
            StretchedPassword::new_unchecked("correct horse", &test_kdf());
        assert_eq!(
            hex::encode(stretched.0.expose_secret()),
            "f1bbbd8a6c0b0004ff416fe71708c5c71364bc9cc803468fd3a2cc558d1ca424",
        );
        assert_eq!(
            hex::encode(stretched.derive_auth_secret().expose_secret()),
            "39aa12795e2163d119f67117292bed4d575641fe00ce591886bdbffa2eac9d8f",
        );
        assert_eq!(
            hex::encode(&stretched.derive(b"unlock")),
            "280d403d1d2879c7c4f510f571257f17f52bfbbcbfd6c2d03de8cac049c16e78",
        );
    }

    /// Pins the normalization: two spellings of the same password, one with
    /// a precomposed "é" and a ligature, stretch the same. Recomputed
    /// independently with Python's `unicodedata` and `argon2-cffi`.
    #[test]
    fn passwords_stretch_in_nfkc() {
        let composed = "caf\u{e9} \u{fb01}ve";
        let decomposed = "cafe\u{301} five";
        assert_ne!(composed.as_bytes(), decomposed.as_bytes());
        for password in [composed, decomposed] {
            let stretched =
                StretchedPassword::new_unchecked(password, &test_kdf());
            assert_eq!(
                hex::encode(stretched.0.expose_secret()),
                "44e21256c1bfb32f5b5b5ddeec5ea1ff53a922a2ee56c6b0407833821e766584",
            );
        }
    }

    /// The real costs, once, so that the parameters `check` accepts are
    /// ones Argon2 takes.
    #[test]
    fn stretches_with_lexe_bots_costs() {
        let kdf = KdfParams::from_rng(&mut FastRng::from_u64(1));
        assert_eq!((kdf.m, kdf.t, kdf.p), (65536, 3, 1));
        let a = StretchedPassword::new("correct horse", &kdf).unwrap();
        let b = StretchedPassword::new("correct horsf", &kdf).unwrap();
        assert_ne!(a.0.expose_secret(), b.0.expose_secret());
    }

    /// A later release may raise the costs of new passwords, but meets
    /// accounts whose passwords were set before at the costs of their day:
    /// the floor every client checks stays at the first release's costs,
    /// pinned here apart from the costs themselves.
    #[test]
    fn raised_costs_leave_older_passwords_open() {
        let floor = (KdfParams::MIN_M, KdfParams::MIN_T, KdfParams::MIN_P);
        assert_eq!(floor, (64 * 1024, 3, 1));
        let first_release = KdfParams {
            alg: KdfAlg::Argon2id,
            salt: [1; 16],
            m: 64 * 1024,
            t: 3,
            p: 1,
        };
        first_release.check().unwrap();

        // And a password set at a later release's raised costs opens here.
        let raised = KdfParams {
            m: 256 * 1024,
            t: 4,
            p: 2,
            ..first_release
        };
        raised.check().unwrap();
    }

    /// A later release may stretch new passwords with another function,
    /// which it names in `alg`. This one refuses such parameters in words
    /// that say to update, where stretching with Argon2id instead would
    /// call the right password wrong.
    #[test]
    fn a_later_kdf_function_asks_for_an_update() {
        let later = serde_json::json!({
            "alg": "argon3",
            "salt": "01".repeat(16),
            "m": 64 * 1024,
            "t": 3,
            "p": 1,
        });
        let kdf = serde_json::from_value::<KdfParams>(later).unwrap();
        assert_eq!(kdf.alg, KdfAlg::Unknown);
        assert_eq!(kdf.check(), Err(InvalidKdf::UnknownAlg));
        let err = StretchedPassword::new("correct horse", &kdf).unwrap_err();
        assert!(err.to_string().contains("update this app"), "{err}");

        // Argon2id may be named too, though this version writes it absent.
        let named = serde_json::json!({
            "alg": "argon2id",
            "salt": "01".repeat(16),
            "m": 64,
            "t": 1,
            "p": 1,
        });
        let kdf = serde_json::from_value::<KdfParams>(named).unwrap();
        assert_eq!(kdf, test_kdf());
    }

    #[test]
    fn kdf_params_within_bounds() {
        let ok = KdfParams::from_rng(&mut FastRng::from_u64(1));
        ok.check().unwrap();
        let weak = [
            KdfParams {
                m: KdfParams::MIN_M - 1,
                ..ok.clone()
            },
            KdfParams {
                t: KdfParams::MIN_T - 1,
                ..ok.clone()
            },
            KdfParams { p: 0, ..ok.clone() },
        ];
        for kdf in weak {
            assert_eq!(kdf.check(), Err(InvalidKdf::TooWeak), "{kdf:?}");
            StretchedPassword::new("correct horse", &kdf).unwrap_err();
        }
        let costly = [
            KdfParams {
                m: 1024 * 1024 + 1,
                ..ok.clone()
            },
            KdfParams {
                t: 17,
                ..ok.clone()
            },
            KdfParams { p: 9, ..ok.clone() },
        ];
        for kdf in costly {
            assert_eq!(kdf.check(), Err(InvalidKdf::TooCostly), "{kdf:?}");
        }

        let json = serde_json::json!({
            "salt": "01".repeat(16),
            "m": 64,
            "t": 1,
            "p": 1,
        });
        assert_eq!(serde_json::to_value(test_kdf()).unwrap(), json);
        let parsed = serde_json::from_value::<KdfParams>(json).unwrap();
        assert_eq!(parsed, test_kdf());
    }

    #[test]
    fn auth_secret_hashes_and_never_formats() {
        let secret = AuthSecret::new(Secret::new([0xab; 32]));
        assert_eq!(
            hex::encode(&secret.sha256()),
            "9a2db2e23f1504cd056606553ac049c5e718e8f9ce9233876df1a7a1821af885",
        );
        let json = serde_json::to_value(&secret).unwrap();
        assert_eq!(json, serde_json::json!("ab".repeat(32)));
        let parsed = serde_json::from_value::<AuthSecret>(json).unwrap();
        assert_eq!(parsed.expose_secret(), secret.expose_secret());
        assert_eq!(format!("{secret:?}"), "AuthSecret(..)");
    }

    #[test]
    fn sealed_seeds_open_with_the_right_password_only() {
        let mut rng = FastRng::from_u64(1);
        let unlock = |password| {
            StretchedPassword::new_unchecked(password, &test_kdf())
                .derive_unlock_key()
        };
        let key = unlock("correct horse");
        let seed = bot_seed(7);

        let sealed = key.seal_seed(&mut rng, &seed);
        assert_eq!(sealed.0.len(), 1 + 32 + 32 + 16);
        let opened = key.open_seed(&sealed).unwrap();
        assert_eq!(opened.expose_secret(), seed.expose_secret());

        // Another password.
        unlock("correct horsf").open_seed(&sealed).unwrap_err();

        // Tampered or truncated.
        let mut tampered = sealed.clone();
        tampered.0[40] ^= 1;
        key.open_seed(&tampered).unwrap_err();
        let mut truncated = sealed.clone();
        truncated.0.pop();
        key.open_seed(&truncated).unwrap_err();

        let json = serde_json::to_value(&sealed).unwrap();
        assert_eq!(json, serde_json::json!(hex::encode(&sealed.0)));
    }

    /// Pins the sealed seed's scheme and associated data: a seed, sealed
    /// once outside this code under the unlock key of "correct horse" and
    /// `test_kdf()`, must open forever. It was sealed with Python's
    /// `argon2-cffi`, `hmac` and `cryptography`, as `lexe_crypto::aes` does
    /// it.
    #[test]
    fn sealed_seed_snapshots() {
        let key =
            StretchedPassword::new_unchecked("correct horse", &test_kdf())
                .derive_unlock_key();
        let sealed = SealedSeed(
            hex::decode(
                "0011111111111111111111111111111111111111111111111111111111111111\
                11da03645f86500ce55c79d23775f8f0ae8c53f4b3c4bc592282099bee8785b9\
                0653641ee57ef29692e52129f8a5efd2a1",
            )
            .unwrap(),
        );
        let opened = key.open_seed(&sealed).unwrap();
        assert_eq!(opened.expose_secret(), &[7; 32]);
    }

    /// Pins the seed's derivations. A change here would orphan every
    /// account and its lexe.cloud desktop. Recomputed independently with
    /// Python's `hmac` and `cryptography`.
    #[test]
    fn bot_seed_snapshots() {
        let seed = bot_seed(0);
        assert_eq!(
            seed.derive_account_key_pair().public_key().to_string(),
            "761f1c1391ffe51656d2e0755c0492f1152813c8aa005bfedc1fa7b4bd080e83",
        );
        assert_eq!(
            hex::encode(seed.derive_root_secret().expose_secret()),
            "5046d448493a783e86addb06171f99c3ea1518861fcf180575c90e89cbec9942",
        );
    }

    /// Pins `S → R → H → A`, down to the agent key and a cloud home's key: a
    /// change to any link would cut every home off from its account.
    /// Recomputed independently with Python's `hmac` and `cryptography`, from
    /// lexe.cloud's labels.
    #[test]
    fn bot_seed_to_agent_key_snapshot() {
        let seed = BotSeed::new(Secret::new(std::array::from_fn(|i| i as u8)));
        let root = seed.derive_root_secret();
        assert_eq!(
            hex::encode(root.expose_secret()),
            "eb0f69ad9776637b26861482fc06c1acc5e4da68b9ca193fb37a53649c37eef0",
        );
        let host = root.derive_host_secret();
        assert_eq!(
            hex::encode(host.expose_secret()),
            "3ed1e37bb6bc50454f86a374fd81a7f4a1c3c262ff0fa31313f9240de795763f",
        );
        let agent = AgentSecret::from_host_secret(&host);
        assert_eq!(
            hex::encode(agent.expose_secret()),
            "1d40d711b24882d255726c26d0fdfb58e702ef280112adcb9bc87f3acb186f8b",
        );
        let derived = seed.derive_agent_secret();
        assert_eq!(derived.expose_secret(), agent.expose_secret());
        assert_eq!(
            agent.derive_agent_key_pair().public_key().to_string(),
            "eaf3db55848cd49b290e694df5e237d27cde0945fe0596f667308cb869573f45",
        );
        let home = agent.derive_home_key(&HomeId::from_array([1; 16]));
        assert_eq!(
            hex::encode(home.expose_secret()),
            "072188465e6d0902f7c24d1e45aebffcec1e246d55defdf4100622d3965721e1",
        );
        assert_eq!(
            home.public_key().to_string(),
            "27c370bcee134687e2c37fbb1962364d61346793f42b636ee21a5210f7c85326",
        );
    }

    /// Pins the agent secret's derivations. A change here would lose every
    /// account's chats. Recomputed independently with Python's `hmac` and
    /// `cryptography`.
    #[test]
    fn agent_secret_snapshots() {
        let a = agent_secret(0);
        assert_eq!(
            hex::encode(&a.derive(&[b"log key"])),
            "06992ffbbe8c282e97f4bc95a4bb571f4a1ad76a096115662f4d3d4f36b862f8",
        );
        assert_eq!(
            a.derive_agent_key_pair().public_key().to_string(),
            "377c3c2356b731373675f364c586e7a55939b2f460c2ce5db74e078aeae0a498",
        );
        let home = HomeId::from_array([1; 16]);
        assert_eq!(
            hex::encode(a.derive_session_psk(&home).expose_secret()),
            "0fd027e515a2ebee741d4449b8c2a94427e4ecad94cc8da942a27214675edd36",
        );
        assert_eq!(
            hex::encode(a.derive_cache_secret().expose_secret()),
            "716b5ecb7d7bdfa91dcc1772da3293a9c93b42ec920bdd6b4527d2852968243d",
        );
    }

    /// A machine and a device that derive these differently never meet.
    /// Recomputed independently with Python's `hmac`.
    #[test]
    fn attach_secret_snapshots() {
        let k = AttachSecret(Secret::new([7; 16]));
        assert_eq!(
            serde_json::to_string(&k.derive_flow_id()).unwrap(),
            "\"ea08a93b74b618d542171494476b5f165ed75c9a276ea4a405cc16555b7ef4bb\"",
        );
        assert_eq!(
            hex::encode(k.derive_psk().expose_secret()),
            "45543bfa15584e1b310eb1df39ef9dc99fe57147e0b033bb101e24979bd688ff",
        );
        let link = k.link("https://lexe.bot/");
        assert_eq!(
            link.expose_secret(),
            "https://lexe.bot/add#BwcHBwcHBwcHBwcHBwcHBw",
        );
        assert_eq!(format!("{k:?}"), "AttachSecret(..)");
    }

    #[test]
    fn attach_secrets_come_back_from_their_links() {
        let k = AttachSecret::from_rng(&mut FastRng::from_u64(1));
        let link = k.link("http://127.0.0.1:5173").expose_secret().clone();
        let (_, fragment) = link.rsplit_once('#').unwrap();
        let pasted = format!(" {link}\n");
        for text in [link.as_str(), fragment, &pasted] {
            let back = AttachSecret::from_link(text).unwrap();
            assert_eq!(back.0.expose_secret(), k.0.expose_secret());
        }

        // Empty, short, long, padded, or not base64url.
        let refused = [
            "https://lexe.bot/add",
            "BwcHBwcHBwcHBwcHBwcH",
            "BwcHBwcHBwcHBwcHBwcHBwc",
            "#BwcHBwcHBwcHBwcHBwcHBw==",
            "+wcHBwcHBwcHBwcHBwcHBw",
        ];
        for text in refused {
            assert!(AttachSecret::from_link(text).is_none(), "{text}");
        }
    }

    #[test]
    fn derived_keys_are_distinct_per_label_and_home() {
        let a = agent_secret(1);
        let home1 = HomeId::from_array([1; 16]);
        let home2 = HomeId::from_array([2; 16]);
        let psk1 = a.derive_session_psk(&home1);
        assert_eq!(
            psk1.expose_secret(),
            a.derive_session_psk(&home1).expose_secret(),
        );
        assert_ne!(
            psk1.expose_secret(),
            a.derive_session_psk(&home2).expose_secret(),
        );
        assert_ne!(
            psk1.expose_secret(),
            agent_secret(2).derive_session_psk(&home1).expose_secret(),
        );
        assert_ne!(
            a.derive_cache_secret().expose_secret(),
            a.derive_agent_key_pair().secret_key(),
        );
        assert_ne!(
            a.derive_home_key(&home1).public_key(),
            a.derive_home_key(&home2).public_key(),
        );
        assert_ne!(
            a.derive_home_key(&home1).public_key(),
            a.derive_agent_key_pair().public_key(),
        );
    }

    #[test]
    fn home_keys_round_trip_as_their_seed() {
        let key = HomeKey::from_rng(&mut FastRng::from_u64(1));
        let seed = Secret::new(*key.expose_secret());
        assert_eq!(HomeKey::new(seed).public_key(), key.public_key());

        let hex = hex::encode(key.expose_secret());
        let json = serde_json::to_string(&key).unwrap();
        assert_eq!(json, format!("\"{hex}\""));
        let parsed = serde_json::from_str::<HomeKey>(&json).unwrap();
        assert_eq!(parsed.public_key(), key.public_key());
        let parsed = HomeKey::from_str(&hex).unwrap();
        assert_eq!(parsed.public_key(), key.public_key());
        assert_eq!(format!("{key:?}"), "HomeKey(..)");
    }

    /// A machine's keys are those `A` derives for its home, as
    /// `agent_secret_snapshots` pins them, and travel as hex.
    #[test]
    fn machine_keys_are_as_derived_and_round_trip() {
        let a = agent_secret(0);
        let home = HomeId::from_array([1; 16]);
        let keys = a.derive_machine_keys(&home);
        let json = serde_json::json!({
            "log_key":
            "06992ffbbe8c282e97f4bc95a4bb571f4a1ad76a096115662f4d3d4f36b862f8",
            "session_psk":
            "0fd027e515a2ebee741d4449b8c2a94427e4ecad94cc8da942a27214675edd36",
            "cache_secret":
            "716b5ecb7d7bdfa91dcc1772da3293a9c93b42ec920bdd6b4527d2852968243d",
        });
        assert_eq!(serde_json::to_value(&keys).unwrap(), json);

        let read = serde_json::from_value::<MachineKeys>(json).unwrap();
        assert_eq!(
            read.log_key.expose_secret(),
            a.derive_log_key().expose_secret(),
        );
        assert_eq!(
            read.session_psk.expose_secret(),
            a.derive_session_psk(&home).expose_secret(),
        );
        assert_eq!(
            read.cache_secret.expose_secret(),
            a.derive_cache_secret().expose_secret(),
        );

        let shown = format!("{keys:?}");
        for redacted in ["LogKey(..)", "SessionPsk(..)", "CacheSecret(..)"] {
            assert!(shown.contains(redacted), "{shown}");
        }
    }

    #[test]
    fn agent_secret_round_trips_as_hex() {
        let a = agent_secret(0xab);
        let json = serde_json::to_string(&a).unwrap();
        assert_eq!(json, format!("\"{}\"", "ab".repeat(32)));
        let parsed = serde_json::from_str::<AgentSecret>(&json).unwrap();
        assert_eq!(parsed.expose_secret(), a.expose_secret());
        let parsed = AgentSecret::from_str(&"ab".repeat(32)).unwrap();
        assert_eq!(parsed.expose_secret(), a.expose_secret());
        AgentSecret::from_str(&"ab".repeat(31)).unwrap_err();
        assert_eq!(format!("{a:?}"), "AgentSecret(..)");
    }

    /// Pins the seed's text form, which operators' key files hold.
    /// Recomputed independently with Python's `hashlib`.
    #[test]
    fn seed_text_snapshot() {
        let seed = BotSeed::new(Secret::new(std::array::from_fn(|i| i as u8)));
        assert_eq!(
            seed.to_text().expose_secret(),
            "000G-40R4-0M30-E209-185G-R38E-1W81-\
             24GK-2GAH-C5RR-34D1-P70X-3RFP-63ED",
        );
    }

    #[test]
    fn seed_texts_round_trip_and_catch_typos() {
        let mut rng = FastRng::from_u64(1);
        for _ in 0..100 {
            let seed = BotSeed::from_rng(&mut rng);
            let text = seed.to_text();
            let text = text.expose_secret();
            assert_eq!(text.len(), 56 + 13);
            assert!(text.split('-').all(|group| group.len() == 4), "{text}");

            let parsed = BotSeed::from_text(text).unwrap();
            assert_eq!(parsed.expose_secret(), seed.expose_secret());

            // As a user might type it.
            let typed = text
                .replace('-', " ")
                .to_lowercase()
                .replace('0', "o")
                .replace('1', "l");
            let parsed = BotSeed::from_text(&typed).unwrap();
            assert_eq!(parsed.expose_secret(), seed.expose_secret());
        }

        let text = bot_seed(0).to_text();
        let text = text.expose_secret();
        // A changed symbol fails the checksum, and a missing or extra one
        // fails the length check.
        let first = text.chars().next().unwrap();
        let other = if first == 'A' { 'B' } else { 'A' };
        let changed = format!("{other}{}", &text[1..]);
        let short = &text[1..];
        let long = format!("{text}0");
        for bad in [changed.as_str(), short, &long, "", "U", "not a seed"] {
            assert_eq!(BotSeed::from_text(bad).unwrap_err(), InvalidSeedText);
        }
    }

    /// Pins the recovery code's text form and its derivations. A change here
    /// would strand every user who wrote theirs down. Recomputed
    /// independently with Python's `hashlib` and `hmac`.
    #[test]
    fn recovery_code_snapshots() {
        let code = recovery_code();
        assert_eq!(
            code.to_text().expose_secret(),
            "000G-40R4-0M30-E209-185G-R38E-1YZ4-BJS6",
        );
        let id = code.derive_recovery_id();
        assert_eq!(
            hex::encode(id.expose_secret()),
            "76d7e259c635e6926f226c35c0fc4dc329a530aac672a9a0a8d03ab388d25568",
        );
        assert_eq!(
            hex::encode(&id.sha256()),
            "ec73e4440b422f58cef15e544e02302d6ace84daede2fc4d6cf40bee92ad1e95",
        );
        assert_eq!(
            hex::encode(&code.derive(b"recovery key")),
            "0e9bf6c3bd77a359bd80892fa7cda8af22b4a0a4e852cbb1bb6796e381418dd8",
        );

        let json = serde_json::to_value(&id).unwrap();
        assert_eq!(json, serde_json::json!(hex::encode(id.expose_secret())));
        let parsed = serde_json::from_value::<RecoveryId>(json).unwrap();
        assert_eq!(parsed.expose_secret(), id.expose_secret());
        assert_eq!(format!("{code:?}"), "RecoveryCode(..)");
        assert_eq!(format!("{id:?}"), "RecoveryId(..)");
    }

    /// Pins the copy of the seed that a recovery code opens: a seed sealed
    /// once outside this code under the recovery key of `recovery_code()`
    /// must open forever. It was sealed with Python's `hmac` and
    /// `cryptography`, as `lexe_crypto::aes` does it.
    #[test]
    fn recovery_sealed_seed_snapshot() {
        let sealed = SealedSeed(
            hex::decode(
                "0011111111111111111111111111111111111111111111111111111111111111\
                 1135b975b519696c09772906941e011822cce8debefa0cd69813bcdfebc4a998\
                 36f5779ef654e6fa701db98fbc056a39a3",
            )
            .unwrap(),
        );
        let key = recovery_code().derive_recovery_key();
        let opened = key.open_seed(&sealed).unwrap();
        assert_eq!(opened.expose_secret(), &[7; 32]);
        assert_eq!(format!("{sealed:?}"), "SealedSeed(..)");
    }

    /// Pins how a device keeps the code of a sign-up it hasn't finished: a
    /// code sealed once outside this code under the unlock key of "correct
    /// horse" and `test_kdf()`, with Python's `hmac` and `cryptography`.
    #[test]
    fn sealed_recovery_code_snapshot() {
        let key =
            StretchedPassword::new_unchecked("correct horse", &test_kdf())
                .derive_unlock_key();
        let sealed = SealedRecoveryCode(
            hex::decode(
                "0022222222222222222222222222222222222222222222222222222222222222\
                 2277e7e06319445ad2817949f2ff46dd8405dedfa227e36c9528ab8ed5542330\
                 d5",
            )
            .unwrap(),
        );
        let opened = key.open_recovery_code(&sealed).unwrap();
        assert_eq!(opened.0.expose_secret(), recovery_code().0.expose_secret());
        assert_eq!(format!("{sealed:?}"), "SealedRecoveryCode(..)");
    }

    /// A recovery key opens its own code's copy of the seed alone. Nor does
    /// a key of the same bytes open across the password's and the code's
    /// copies, or a sealed code as a seed.
    #[test]
    fn recovery_keys_open_their_own_copy_only() {
        let mut rng = FastRng::from_u64(1);
        let seed = bot_seed(7);
        let code = RecoveryCode::from_rng(&mut rng);
        let key = code.derive_recovery_key();
        let sealed = key.seal_seed(&mut rng, &seed);
        assert_eq!(sealed.0.len(), 1 + 32 + 32 + 16);
        let opened = key.open_seed(&sealed).unwrap();
        assert_eq!(opened.expose_secret(), seed.expose_secret());
        let other = RecoveryCode::from_rng(&mut rng).derive_recovery_key();
        other.open_seed(&sealed).unwrap_err();

        let as_recovery = RecoveryKey(AesMasterKey::new(&[9; 32]));
        let as_unlock = UnlockKey(AesMasterKey::new(&[9; 32]));
        let by_recovery = as_recovery.seal_seed(&mut rng, &seed);
        as_unlock.open_seed(&by_recovery).unwrap_err();
        let by_unlock = as_unlock.seal_seed(&mut rng, &seed);
        as_recovery.open_seed(&by_unlock).unwrap_err();
        let sealed_code = as_unlock.seal_recovery_code(&mut rng, &code);
        let opened = as_unlock.open_recovery_code(&sealed_code).unwrap();
        assert_eq!(opened.0.expose_secret(), code.0.expose_secret());
        as_unlock
            .open_seed(&SealedSeed(sealed_code.0.clone()))
            .unwrap_err();
    }

    #[test]
    fn recovery_codes_round_trip_and_catch_typos() {
        let mut rng = FastRng::from_u64(1);
        for _ in 0..100 {
            let code = RecoveryCode::from_rng(&mut rng);
            let text = code.to_text();
            let text = text.expose_secret();
            assert_eq!(text.len(), 32 + 7);
            assert!(text.split('-').all(|group| group.len() == 4), "{text}");

            let parsed = RecoveryCode::from_text(text).unwrap();
            assert_eq!(parsed.0.expose_secret(), code.0.expose_secret());

            // As a user might type it.
            let typed = text
                .replace('-', " ")
                .to_lowercase()
                .replace('0', "o")
                .replace('1', "l");
            let parsed = RecoveryCode::from_text(&typed).unwrap();
            assert_eq!(parsed.0.expose_secret(), code.0.expose_secret());
        }

        let text = recovery_code().to_text();
        let text = text.expose_secret();
        // A changed symbol fails the checksum, and a missing or extra one
        // fails the length check.
        let changed = format!("A{}", &text[1..]);
        let short = &text[1..];
        let long = format!("{text}0");
        for bad in [changed.as_str(), short, &long, "", "U", "not a code"] {
            assert_eq!(
                RecoveryCode::from_text(bad).unwrap_err(),
                InvalidRecoveryCode::Invalid,
            );
        }
    }

    /// A seed's text form, which recovery codes were before they could be
    /// replaced, is told apart from a mistyped code, as typed too.
    #[test]
    fn old_recovery_codes_are_told_apart() {
        let text = bot_seed(3).to_text();
        let text = text.expose_secret();
        let typed = text.replace('-', " ").to_lowercase();
        for old in [text.as_str(), &typed] {
            let err = RecoveryCode::from_text(old).unwrap_err();
            assert_eq!(err, InvalidRecoveryCode::Old);
        }
        let changed = format!("A{}", &text[1..]);
        assert_eq!(
            RecoveryCode::from_text(&changed).unwrap_err(),
            InvalidRecoveryCode::Invalid,
        );
        assert_eq!(
            InvalidRecoveryCode::Old.to_string(),
            "This is an old recovery code. Sign in with your password and \
             make a new recovery code in Settings, or reset by email.",
        );
    }

    #[test]
    fn password_rules() {
        validate_password("correct horse battery staple", &[]).unwrap();

        let cases = [
            (" correct horse battery", PasswordError::Whitespace),
            ("correct horse battery\n", PasswordError::Whitespace),
            ("Xk9#mQ2!z", PasswordError::TooShort),
            // 12 bytes, but 4 characters.
            ("鍵錠扉門", PasswordError::TooShort),
        ];
        for (password, err) in cases {
            assert_eq!(
                validate_password(password, &[]),
                Err(err),
                "{password}"
            );
        }
        let short = PasswordError::TooShort.to_string();
        assert_eq!(short, "Password must be at least 10 characters");

        let long = "correct horse battery staple ".repeat(5);
        let long = long.trim();
        assert!(long.len() > 128);
        assert_eq!(validate_password(long, &[]), Err(PasswordError::TooLong));

        for weak in ["password123", "aaaaaaaaaaaa", "qwertyuiop"] {
            let err = validate_password(weak, &[]).unwrap_err();
            assert!(matches!(err, PasswordError::TooWeak { .. }), "{weak}");
        }
        // The user's own details count against it.
        validate_password("maxwellfangsworth", &[]).unwrap();
        let err =
            validate_password("maxwellfangsworth", &["maxwellfangsworth"]);
        assert!(matches!(err, Err(PasswordError::TooWeak { .. })));
    }
}
