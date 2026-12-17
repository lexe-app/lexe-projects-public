//! A home's vault: the secrets of its connections and connectors and the
//! secrets the user keeps there, as one JSON document, which the backend
//! keeps sealed under the home's [`VaultKey`].
//!
//! `{ "format": 1, "entries": [...] }`. A home that rewrites the vault keeps
//! what it doesn't know as it came: an entry of a kind or provider it doesn't
//! know, a field it doesn't know in an entry it does, and one beside the
//! entries. A vault of another format opens as [`VaultError::Format`], and
//! its home writes no vault until it is updated, so that nothing it doesn't
//! know is overwritten.

use std::{fmt, mem};

use lexe_byte_array::ByteArray;
use lexe_crypto::{aes::AesMasterKey, rng::Crng};
use secrecy::{ExposeSecret, Secret};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{
    ids::{ConnectionId, ConnectorId, HomeId},
    keys::AgentSecret,
    log::{ConnectionProvider, Lossless, SecretUse, model::Model},
    seal::{self, OpenError, TooLong},
};

/// The most a sealed vault may take: 64 KiB.
pub const MAX_VAULT_LEN: usize = 64 * 1024;

/// Seals and opens one home's vault.
pub struct VaultKey(AesMasterKey);

/// A vault's document, but for its format, which sealing writes and opening
/// checks.
#[derive(Clone, Default, PartialEq)]
pub struct Vault {
    pub entries: Vec<VaultEntry>,
    /// Fields this version doesn't know, kept as they came.
    pub rest: Map<String, Value>,
}

/// A connection's secrets, a secret of the user's, a connector's sign-in, a
/// client registered for connectors, or an entry this version can't read,
/// kept whole.
#[derive(Clone, PartialEq)]
pub enum VaultEntry {
    /// `"kind": "oauth"`.
    OAuth(OAuthEntry),
    /// `"kind": "secret"`.
    Secret(SecretEntry),
    /// `"kind": "connector"`.
    Connector(ConnectorEntry),
    /// `"kind": "dcr_client"`.
    DcrClient(DcrClientEntry),
    Unknown(Value),
}

/// An OAuth connection's secrets.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct OAuthEntry {
    pub connection: ConnectionId,
    pub provider: ConnectionProvider,
    /// The account's id at the provider: its ID token's `sub`.
    pub subject: String,
    /// Secret.
    pub refresh_token: String,
    /// The scopes the provider gave.
    pub scopes: Vec<String>,
    /// Fields this version doesn't know, kept as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// A secret of the user's, which its `secret` record names
/// ([`UserSecret`](crate::log::UserSecret)).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SecretEntry {
    pub name: String,
    /// Secret.
    pub value: String,
    pub uses: Vec<Lossless<SecretUse>>,
    pub sites: Vec<String>,
    /// Fields this version doesn't know, kept as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// A connector's sign-in at its server's authorization server.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectorEntry {
    pub connector: ConnectorId,
    /// The authorization server's `issuer`, as its metadata gives it;
    /// empty for a token the person pasted, which none made.
    pub issuer: String,
    /// The `resource` its tokens are for: the server's canonical address.
    pub resource: String,
    /// The client that signed in: lexe.bot's, by its client document's
    /// address, or one registered at the issuer, whose `dcr_client` entry
    /// holds it; empty for a pasted token.
    pub client_id: String,
    /// Secret. `None` if the server gave none.
    pub refresh_token: Option<String>,
    /// Kept only when no refresh token came, until it expires; a pasted
    /// token never does.
    pub access_token: Option<KeptToken>,
    /// The scopes the server gave.
    pub scopes: Vec<String>,
    /// Fields this version doesn't know, kept as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// An access token kept in the vault.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct KeptToken {
    /// Secret.
    pub token: String,
    /// When it expires, in unix milliseconds; `None` if the server didn't
    /// say.
    pub expires_at: Option<u64>,
}

/// A client this home registered at an authorization server, which every
/// connector signing in there shares.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DcrClientEntry {
    pub issuer: String,
    pub redirect_uri: String,
    pub client_id: String,
    /// Secret, if the server gave one, though the home asks for none.
    pub client_secret: Option<String>,
    /// When the secret expires, in unix seconds as the server says; `None`
    /// or `0` for never.
    pub client_secret_expires_at: Option<u64>,
    /// Fields this version doesn't know, kept as they came.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// Why a vault didn't open.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum VaultError {
    #[error(transparent)]
    Open(#[from] OpenError),
    /// Opens, but isn't a vault.
    #[error("Malformed vault")]
    Malformed,
    /// A format this version doesn't know.
    #[error("A vault of format {0}, which this lexebot doesn't know")]
    Format(u64),
}

impl VaultKey {
    // Every sealed vault depends on these two: a change to either leaves
    // them all unopenable.
    /// The HKDF info under `A`, before the home's id.
    const LABEL: &[u8] = b"vault key";
    /// The associated data, before the version (8 bytes, big-endian).
    const AAD: &[u8] = b"lexe.bot/vault/v1";

    /// The key of home `home`'s vault.
    pub fn derive(secret: &AgentSecret, home: &HomeId) -> Self {
        let key = Self::derive_bytes(secret, home);
        Self(AesMasterKey::new(key.expose_secret()))
    }

    fn derive_bytes(secret: &AgentSecret, home: &HomeId) -> Secret<[u8; 32]> {
        Secret::new(secret.derive(&[Self::LABEL, home.as_slice()]))
    }

    /// `vault`, sealed as its version `version`, if it fits in
    /// [`MAX_VAULT_LEN`].
    pub fn seal<R: Crng>(
        &self,
        rng: &mut R,
        version: u64,
        vault: &Vault,
    ) -> Result<Vec<u8>, TooLong> {
        let json = Secret::new(vault.to_json());
        let aad = [Self::AAD, &version.to_be_bytes()];
        seal::seal(&self.0, rng, &aad, json.expose_secret(), MAX_VAULT_LEN)
    }

    /// The vault `sealed` holds, if it was sealed as version `version`: so
    /// an old vault doesn't open as a newer version.
    pub fn open(
        &self,
        version: u64,
        sealed: &[u8],
    ) -> Result<Vault, VaultError> {
        let aad = [Self::AAD, &version.to_be_bytes()];
        let json = seal::open(&self.0, &aad, sealed, MAX_VAULT_LEN)?;
        Vault::from_json(Secret::new(json).expose_secret())
    }
}

impl Vault {
    /// The only format this version reads and writes.
    pub const FORMAT: u64 = 1;

    /// Takes out the entries of connections that the log, as `model` reads
    /// it, doesn't show as `home`'s, or shows disconnected, so that a vault
    /// the server rolled back brings no disconnected connection back, and
    /// returns them, for their tokens to be revoked. Entries this version
    /// can't read stay.
    pub fn prune(&mut self, model: &Model, home: &HomeId) -> Vec<OAuthEntry> {
        let exists = |entry: &OAuthEntry| {
            model
                .connection(&entry.connection)
                .is_some_and(|connection| {
                    connection.home == *home
                        && !connection.state.is_disconnected()
                })
        };
        let mut pruned = Vec::new();
        for entry in mem::take(&mut self.entries) {
            match entry {
                VaultEntry::OAuth(entry) if !exists(&entry) =>
                    pruned.push(entry),
                entry => self.entries.push(entry),
            }
        }
        pruned
    }

    /// Squares the user's secrets with the log, as `model` reads it: drops
    /// each that the log doesn't show `home` keeping, and gives the others
    /// the uses and sites the log shows, so that a vault the server rolled
    /// back brings back no deleted secret, nor a use the user took away.
    /// Returns whether it changed anything.
    pub fn square_secrets(&mut self, model: &Model, home: &HomeId) -> bool {
        let before = self.entries.len();
        let mut changed = false;
        self.entries.retain_mut(|entry| {
            let VaultEntry::Secret(entry) = entry else {
                return true;
            };
            let Some(kept) = model
                .secret(home, &entry.name)
                .filter(|secret| !secret.is_deleted())
            else {
                return false;
            };
            let uses = entry.uses.iter().map(|used| **used);
            if !uses.eq(kept.uses.iter().copied()) {
                entry.uses =
                    kept.uses.iter().map(|used| (*used).into()).collect();
                changed = true;
            }
            if entry.sites != kept.sites {
                entry.sites = kept.sites.clone();
                changed = true;
            }
            true
        });
        changed || self.entries.len() != before
    }

    /// Takes out the entries of connectors that the log, as `model` reads
    /// it, doesn't show as `home`'s, or shows removed, as [`Self::prune`]
    /// does connections', and returns them, for their sign-ins to be
    /// revoked.
    pub fn prune_connectors(
        &mut self,
        model: &Model,
        home: &HomeId,
    ) -> Vec<ConnectorEntry> {
        let exists = |entry: &ConnectorEntry| {
            model.connector(&entry.connector).is_some_and(|connector| {
                connector.home == *home && !connector.state.is_removed()
            })
        };
        let mut pruned = Vec::new();
        for entry in mem::take(&mut self.entries) {
            match entry {
                VaultEntry::Connector(entry) if !exists(&entry) =>
                    pruned.push(entry),
                entry => self.entries.push(entry),
            }
        }
        pruned
    }

    /// The user's secrets.
    pub fn secrets(&self) -> impl Iterator<Item = &SecretEntry> {
        self.entries.iter().filter_map(|entry| match entry {
            VaultEntry::Secret(entry) => Some(entry),
            _ => None,
        })
    }

    /// The connectors' sign-ins.
    pub fn connectors(&self) -> impl Iterator<Item = &ConnectorEntry> {
        self.entries.iter().filter_map(|entry| match entry {
            VaultEntry::Connector(entry) => Some(entry),
            _ => None,
        })
    }

    /// The clients registered for connectors.
    pub fn dcr_clients(&self) -> impl Iterator<Item = &DcrClientEntry> {
        self.entries.iter().filter_map(|entry| match entry {
            VaultEntry::DcrClient(client) => Some(client),
            _ => None,
        })
    }

    /// The client registered at `issuer` for `redirect_uri`, if any.
    pub fn dcr_client(
        &self,
        issuer: &str,
        redirect_uri: &str,
    ) -> Option<&DcrClientEntry> {
        self.dcr_clients().find(|client| {
            client.issuer == issuer && client.redirect_uri == redirect_uri
        })
    }

    fn to_json(&self) -> Vec<u8> {
        #[derive(Serialize)]
        struct Document<'a> {
            format: u64,
            entries: &'a [VaultEntry],
            #[serde(flatten)]
            rest: &'a Map<String, Value>,
        }
        let document = Document {
            format: Self::FORMAT,
            entries: &self.entries,
            rest: &self.rest,
        };
        serde_json::to_vec(&document).expect("Vaults serialize")
    }

    /// The vault in `json`, whose format is checked first, as another
    /// format's entries may not parse.
    fn from_json(json: &[u8]) -> Result<Self, VaultError> {
        let Ok(Value::Object(mut fields)) = serde_json::from_slice(json) else {
            return Err(VaultError::Malformed);
        };
        let format = fields
            .remove("format")
            .and_then(|format| format.as_u64())
            .ok_or(VaultError::Malformed)?;
        if format != Self::FORMAT {
            return Err(VaultError::Format(format));
        }
        let entries = fields.remove("entries").ok_or(VaultError::Malformed)?;
        let entries = serde_json::from_value(entries)
            .map_err(|_| VaultError::Malformed)?;
        Ok(Self {
            entries,
            rest: fields,
        })
    }
}

impl VaultEntry {
    const OAUTH: &str = "oauth";
    const SECRET: &str = "secret";
    const CONNECTOR: &str = "connector";
    const DCR_CLIENT: &str = "dcr_client";
}

impl SecretEntry {
    /// Whether it may be used as `used`.
    pub fn is_for(&self, used: SecretUse) -> bool {
        self.uses.iter().any(|kept| **kept == used)
    }
}

impl ConnectorEntry {
    /// Whether it keeps a token the person pasted.
    pub fn is_pasted(&self) -> bool {
        self.issuer.is_empty()
    }
}

impl Serialize for VaultEntry {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Tagged<'a, T> {
            kind: &'static str,
            #[serde(flatten)]
            entry: &'a T,
        }
        match self {
            Self::OAuth(entry) => Tagged {
                kind: Self::OAUTH,
                entry,
            }
            .serialize(serializer),
            Self::Secret(entry) => Tagged {
                kind: Self::SECRET,
                entry,
            }
            .serialize(serializer),
            Self::Connector(entry) => Tagged {
                kind: Self::CONNECTOR,
                entry,
            }
            .serialize(serializer),
            Self::DcrClient(entry) => Tagged {
                kind: Self::DCR_CLIENT,
                entry,
            }
            .serialize(serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

/// An entry whose kind or provider this version doesn't know, or that
/// doesn't parse as its kind, is kept whole as [`VaultEntry::Unknown`].
impl<'de> Deserialize<'de> for VaultEntry {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        // The entry's fields but its kind, if it is of kind `kind`.
        let of_kind = |kind: &str| {
            let fields = value.as_object()?;
            if fields.get("kind").and_then(Value::as_str) != Some(kind) {
                return None;
            }
            let mut fields = fields.clone();
            fields.remove("kind");
            Some(Value::Object(fields))
        };
        let oauth = of_kind(Self::OAUTH)
            .and_then(|fields| {
                serde_json::from_value::<OAuthEntry>(fields).ok()
            })
            .filter(|entry| entry.provider != ConnectionProvider::Unknown)
            .map(Self::OAuth);
        let secret = || {
            let fields = of_kind(Self::SECRET)?;
            serde_json::from_value::<SecretEntry>(fields).ok()
        };
        let connector = || {
            let fields = of_kind(Self::CONNECTOR)?;
            serde_json::from_value::<ConnectorEntry>(fields).ok()
        };
        let dcr_client = || {
            let fields = of_kind(Self::DCR_CLIENT)?;
            serde_json::from_value::<DcrClientEntry>(fields).ok()
        };
        let known = oauth
            .or_else(|| secret().map(Self::Secret))
            .or_else(|| connector().map(Self::Connector))
            .or_else(|| dcr_client().map(Self::DcrClient));
        Ok(known.unwrap_or(Self::Unknown(value)))
    }
}

// --- Redacted Debug --- //

/// Redacts what this version doesn't know, which may be secret.
impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Vault")
            .field("entries", &self.entries)
            .finish_non_exhaustive()
    }
}

/// Redacts an entry this version can't read, which may be secret.
impl fmt::Debug for VaultEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OAuth(entry) => entry.fmt(f),
            Self::Secret(entry) => entry.fmt(f),
            Self::Connector(entry) => entry.fmt(f),
            Self::DcrClient(entry) => entry.fmt(f),
            Self::Unknown(_) => f.write_str("Unknown(..)"),
        }
    }
}

/// Redacts the value, and what this version doesn't know.
impl fmt::Debug for SecretEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretEntry")
            .field("name", &self.name)
            .field("uses", &self.uses)
            .field("sites", &self.sites)
            .finish_non_exhaustive()
    }
}

/// Redacts the token, and what this version doesn't know.
impl fmt::Debug for OAuthEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthEntry")
            .field("connection", &self.connection)
            .field("provider", &self.provider)
            .field("scopes", &self.scopes)
            .finish_non_exhaustive()
    }
}

/// Redacts the tokens, and what this version doesn't know.
impl fmt::Debug for ConnectorEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectorEntry")
            .field("connector", &self.connector)
            .field("issuer", &self.issuer)
            .field("resource", &self.resource)
            .field("client_id", &self.client_id)
            .field("scopes", &self.scopes)
            .finish_non_exhaustive()
    }
}

/// Redacts the secret, and what this version doesn't know.
impl fmt::Debug for DcrClientEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DcrClientEntry")
            .field("issuer", &self.issuer)
            .field("redirect_uri", &self.redirect_uri)
            .field("client_id", &self.client_id)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod test {
    use lexe_crypto::{
        ed25519,
        rng::{FastRng, FixedRng},
    };
    use lexe_hex::hex;
    use serde_json::json;

    use super::*;
    use crate::{
        ids::WriterId,
        log::{
            Body, Connection, ConnectionState, Connector, ConnectorState,
            Grant, Home, HomeKind, Record, SignedRecord, UserSecret,
        },
    };

    fn agent_secret() -> AgentSecret {
        AgentSecret::new(Secret::new([0; 32]))
    }

    fn home() -> HomeId {
        HomeId::from_array([1; 16])
    }

    fn key() -> VaultKey {
        VaultKey::derive(&agent_secret(), &home())
    }

    fn oauth(connection: u8) -> OAuthEntry {
        OAuthEntry {
            connection: ConnectionId::from_array([connection; 16]),
            provider: ConnectionProvider::Google,
            subject: "110169484474386276334".to_owned(),
            refresh_token: "1//0refresh".to_owned(),
            scopes: vec!["openid".to_owned(), "email".to_owned()],
            rest: Map::new(),
        }
    }

    fn secret(name: &str, uses: &[SecretUse], sites: &[&str]) -> SecretEntry {
        SecretEntry {
            name: name.to_owned(),
            value: "sk_live_0123456789".to_owned(),
            uses: uses.iter().map(|used| (*used).into()).collect(),
            sites: sites.iter().map(|site| site.to_string()).collect(),
            rest: Map::new(),
        }
    }

    fn connector(connector: u8) -> ConnectorEntry {
        ConnectorEntry {
            connector: ConnectorId::from_array([connector; 16]),
            issuer: "https://app.hey.com".to_owned(),
            resource: "https://mcp.hey.com/mcp".to_owned(),
            client_id: "https://app.lexe.bot/v1/connect/client".to_owned(),
            refresh_token: Some("hey-refresh".to_owned()),
            access_token: None,
            scopes: vec!["read".to_owned(), "write".to_owned()],
            rest: Map::new(),
        }
    }

    fn dcr_client() -> DcrClientEntry {
        DcrClientEntry {
            issuer: "https://auth.atlassian.com".to_owned(),
            redirect_uri: "https://app.lexe.bot/v1/connect/return".to_owned(),
            client_id: "dcr-client-1".to_owned(),
            client_secret: Some("dcr-secret".to_owned()),
            client_secret_expires_at: Some(0),
            rest: Map::new(),
        }
    }

    fn vault(entries: Vec<VaultEntry>) -> Vault {
        Vault {
            entries,
            rest: Map::new(),
        }
    }

    fn json_of(vault: &Vault) -> Value {
        serde_json::from_slice(&vault.to_json()).unwrap()
    }

    fn from(value: Value) -> Result<Vault, VaultError> {
        Vault::from_json(&serde_json::to_vec(&value).unwrap())
    }

    /// Pins the key's derivation. Recomputed independently with Python's
    /// `hmac`, as HKDF-SHA256 under the agent secret's salt.
    #[test]
    fn vault_key_snapshot() {
        let key = VaultKey::derive_bytes(&agent_secret(), &home());
        assert_eq!(
            hex::encode(key.expose_secret()),
            "d40d2d5ffeb03dc9048bad6e002f37b3613e2138cabef9e834ba0d7d76d6fccf",
        );
        let other = HomeId::from_array([2; 16]);
        let other = VaultKey::derive_bytes(&agent_secret(), &other);
        assert_ne!(other.expose_secret(), key.expose_secret());
    }

    /// Pins the document's JSON.
    #[test]
    fn vault_json_snapshot() {
        let vault = vault(vec![VaultEntry::OAuth(oauth(7))]);
        let json = json!({
            "format": 1,
            "entries": [{
                "kind": "oauth",
                "connection": "07".repeat(16),
                "provider": "google",
                "subject": "110169484474386276334",
                "refresh_token": "1//0refresh",
                "scopes": ["openid", "email"],
            }],
        });
        assert_eq!(json_of(&vault), json);
        assert_eq!(from(json).unwrap(), vault);
    }

    /// A vault a newer `lexebot` wrote, rewritten by this one with a token
    /// replaced, keeps all that this one doesn't know.
    #[test]
    fn a_rewrite_keeps_what_it_doesnt_know() {
        let newer = json!({
            "format": 1,
            "entries": [
                {
                    "kind": "oauth",
                    "connection": "07".repeat(16),
                    "provider": "google",
                    "subject": "110169484474386276334",
                    "refresh_token": "1//0refresh",
                    "scopes": ["openid"],
                    "dpop_key": { "kty": "EC", "d": "secret" },
                },
                {
                    "kind": "oauth",
                    "connection": "08".repeat(16),
                    "provider": "fastmail",
                    "subject": "u1",
                    "refresh_token": "fm-refresh",
                    "scopes": [],
                },
                {
                    "kind": "password",
                    "connection": "09".repeat(16),
                    "imap": "imap.mail.me.com:993",
                    "password": "abcd-efgh-ijkl-mnop",
                },
                { "kind": "oauth", "provider": "google" },
                "not even an object",
            ],
            "hints": { "refreshed_at": 1_700_000_000 },
        });
        let mut vault = from(newer.clone()).unwrap();
        let kinds = vault
            .entries
            .iter()
            .map(|entry| matches!(entry, VaultEntry::OAuth(_)))
            .collect::<Vec<_>>();
        assert_eq!(kinds, [true, false, false, false, false]);

        let VaultEntry::OAuth(google) = &mut vault.entries[0] else {
            unreachable!()
        };
        google.refresh_token = "1//0replaced".to_owned();
        let mut expected = newer;
        expected["entries"][0]["refresh_token"] = json!("1//0replaced");
        assert_eq!(json_of(&vault), expected);
    }

    /// A vault of a format this version doesn't know never parses as one it
    /// does, and nothing else but a vault opens.
    #[test]
    fn only_a_vault_of_its_format_opens() {
        let later = json!({ "format": 2, "entries": { "anything": true } });
        assert_eq!(from(later), Err(VaultError::Format(2)));
        let cases = [
            json!({ "entries": [] }),
            json!({ "format": "1", "entries": [] }),
            json!({ "format": 1 }),
            json!([]),
        ];
        for case in cases {
            assert_eq!(
                from(case.clone()),
                Err(VaultError::Malformed),
                "{case}"
            );
        }
        assert_eq!(Vault::from_json(b"{"), Err(VaultError::Malformed));
    }

    /// A vault opens only under its home's key, as the version it was sealed
    /// as, and unchanged: so the server can't serve an old vault as a newer
    /// version, nor one home's as another's.
    #[test]
    fn a_vault_opens_only_as_sealed() {
        let mut rng = FastRng::from_u64(1);
        let vault = vault(vec![VaultEntry::OAuth(oauth(7))]);
        let sealed = key().seal(&mut rng, 3, &vault).unwrap();
        assert_eq!(key().open(3, &sealed).unwrap(), vault);

        let decrypt = Err(VaultError::Open(OpenError::Decrypt));
        assert_eq!(key().open(4, &sealed), decrypt);
        let other =
            VaultKey::derive(&agent_secret(), &HomeId::from_array([2; 16]));
        assert_eq!(other.open(3, &sealed), decrypt);
        for byte in [0, sealed.len() / 2, sealed.len() - 1] {
            let mut tampered = sealed.clone();
            tampered[byte] ^= 1;
            assert_eq!(key().open(3, &tampered), decrypt, "{byte}");
        }
        let truncated = &sealed[..sealed.len() - 1];
        assert_eq!(key().open(3, truncated), decrypt);
    }

    #[test]
    fn a_vault_is_at_most_64_kib() {
        let mut rng = FastRng::from_u64(1);
        let mut big = oauth(7);
        big.refresh_token = "a".repeat(MAX_VAULT_LEN);
        let big = vault(vec![VaultEntry::OAuth(big)]);
        let error = key().seal(&mut rng, 1, &big).unwrap_err();
        assert_eq!(error.max, MAX_VAULT_LEN);
        let long = vec![0; MAX_VAULT_LEN + 1];
        let too_long = Err(VaultError::Open(OpenError::TooLong));
        assert_eq!(key().open(1, &long), too_long);
    }

    /// Pins the sealing and the vault key's derivation with a vault sealed
    /// once, which must open forever. Opened independently with Python's
    /// `cryptography`, as `lexe_crypto::aes` does it.
    #[test]
    fn sealed_vault_snapshot() {
        let sealed = hex::decode(
            "0009090909090909090909090909090909090909090909090909090909090909\
             09c2566da0c4433c84f141c184190f0fc3540c214d428fe103b6c89b2ed4e1bb\
             880bea484e0f7dbd581338d0b424a92073c6e7a0d9da5e8a84107fbdf026df16\
             5d7e25d4a5fe86c4006b687650016956ab416aacd9c86ffc3d7b5b2e4a77d690\
             eb004a47dc41d4bae8842c2d56ac1366d488b6ab7ebe27720771bc3c4e4530ad\
             bc5c7ddaeca2d0cca2c74e995e3def08868ae6bd36f90c367990d5a886028e58\
             a721499b3e9ef5852c08c25d345c40c1c78afdaaf7814c4bba86e210d2208273\
             c4625d8cbe241b08589edfdd3860e2f30afa8238d2a22ac3eccb0e77a5c4f17c\
             30",
        )
        .unwrap();
        let vault = vault(vec![VaultEntry::OAuth(oauth(7))]);
        assert_eq!(key().open(1, &sealed).unwrap(), vault);
        let mut rng = FixedRng(sealed[1..33].to_vec());
        assert_eq!(key().seal(&mut rng, 1, &vault).unwrap(), sealed);
    }

    /// An old vault's entries for connections that the log shows
    /// disconnected, or doesn't show as its home's, are taken out; the rest
    /// stay.
    #[test]
    fn the_log_decides_which_connections_exist() {
        let account = ed25519::KeyPair::from_seed(&[3; 32]);
        let other_home = HomeId::from_array([2; 16]);
        let home_key = |home: HomeId| {
            ed25519::KeyPair::from_seed(&[home.as_array()[0] + 3; 32])
        };
        let mut model = Model::new(*account.public_key(), 0);
        let mut apply = |key: &ed25519::KeyPair, writer: WriterId, body| {
            let n = model.next_n(&writer);
            let record = Record {
                v: Record::VERSION,
                epoch: 0,
                writer,
                n,
                at: 0,
                body,
                device: None,
            };
            let seq = model.seq() + 1;
            model.apply(seq, SignedRecord::sign(key, record)).unwrap();
        };

        // A device adds both homes, and each writes its connections.
        let device = WriterId::from_array([0xd0; 16]);
        for home in [home(), other_home] {
            let record = Home {
                home,
                home_kind: HomeKind::Cloud.into(),
                name: "Cloud".to_owned(),
                pk: *home_key(home).public_key(),
                retired: false,
                rest: Map::new(),
            };
            apply(&account, device, Body::Home(record));
        }
        let connected = ConnectionState::Connected;
        let broken = ConnectionState::Broken {
            why: "Refused".to_owned(),
        };
        let gone = ConnectionState::Disconnected { revoked: true };
        let records = [
            (home(), 1, connected.clone()),
            (home(), 2, broken),
            (home(), 3, connected.clone()),
            (home(), 3, gone),
            (other_home, 4, connected),
        ];
        for (home, id, state) in records {
            let connection = Connection {
                id: ConnectionId::from_array([id; 16]),
                home,
                provider: ConnectionProvider::Google,
                address: "alice@gmail.com".to_owned(),
                grants: vec![Grant::Mail],
                state,
            };
            let body = Body::Connection {
                connection,
                re: None,
            };
            apply(&home_key(home), home.into(), body);
        }

        // Connection 5 has no record.
        let unknown =
            json!({ "kind": "password", "connection": "06".repeat(16) });
        let entries = [1, 2, 3, 4, 5].map(|id| VaultEntry::OAuth(oauth(id)));
        let mut old = vault(entries.into());
        old.entries.push(VaultEntry::Unknown(unknown.clone()));
        let pruned = old.prune(&model, &home());
        assert_eq!(pruned, [3, 4, 5].map(oauth));
        let kept = vault(vec![
            VaultEntry::OAuth(oauth(1)),
            VaultEntry::OAuth(oauth(2)),
            VaultEntry::Unknown(unknown),
        ]);
        assert_eq!(old, kept);
        assert!(old.prune(&model, &home()).is_empty());
    }

    /// Pins a connector's entry and a registered client's, which keep a
    /// field this version doesn't know.
    #[test]
    fn connector_entries_json_snapshot() {
        let kept = ConnectorEntry {
            refresh_token: None,
            access_token: Some(KeptToken {
                token: "hey-access".to_owned(),
                expires_at: Some(1_800_000_000_000),
            }),
            ..connector(7)
        };
        let vault = vault(vec![
            VaultEntry::Connector(connector(7)),
            VaultEntry::Connector(kept),
            VaultEntry::DcrClient(dcr_client()),
        ]);
        let json = json!({
            "format": 1,
            "entries": [
                {
                    "kind": "connector",
                    "connector": "07".repeat(16),
                    "issuer": "https://app.hey.com",
                    "resource": "https://mcp.hey.com/mcp",
                    "client_id": "https://app.lexe.bot/v1/connect/client",
                    "refresh_token": "hey-refresh",
                    "access_token": null,
                    "scopes": ["read", "write"],
                },
                {
                    "kind": "connector",
                    "connector": "07".repeat(16),
                    "issuer": "https://app.hey.com",
                    "resource": "https://mcp.hey.com/mcp",
                    "client_id": "https://app.lexe.bot/v1/connect/client",
                    "refresh_token": null,
                    "access_token": {
                        "token": "hey-access",
                        "expires_at": 1_800_000_000_000u64,
                    },
                    "scopes": ["read", "write"],
                },
                {
                    "kind": "dcr_client",
                    "issuer": "https://auth.atlassian.com",
                    "redirect_uri": "https://app.lexe.bot/v1/connect/return",
                    "client_id": "dcr-client-1",
                    "client_secret": "dcr-secret",
                    "client_secret_expires_at": 0,
                },
            ],
        });
        assert_eq!(json_of(&vault), json);
        assert_eq!(from(json).unwrap(), vault);
        assert_eq!(vault.connectors().count(), 2);
        let issuer = "https://auth.atlassian.com";
        let redirect = "https://app.lexe.bot/v1/connect/return";
        assert_eq!(vault.dcr_client(issuer, redirect), Some(&dcr_client()));
        assert_eq!(vault.dcr_client(issuer, "https://lexe.bot/"), None);

        let mut newer = json_of(&vault);
        newer["entries"][0]["dpop"] = json!(true);
        newer["entries"][2]["software_id"] = json!("lexe.bot");
        let read = from(newer.clone()).unwrap();
        assert_eq!(read.connectors().count(), 2);
        assert_eq!(json_of(&read), newer);
    }

    /// An old vault's entries for connectors that the log shows removed, or
    /// doesn't show as its home's, are taken out; the rest stay.
    #[test]
    fn the_log_decides_which_connectors_exist() {
        let account = ed25519::KeyPair::from_seed(&[3; 32]);
        let other_home = HomeId::from_array([2; 16]);
        let home_key = |home: HomeId| {
            ed25519::KeyPair::from_seed(&[home.as_array()[0] + 3; 32])
        };
        let mut model = Model::new(*account.public_key(), 0);
        let mut apply = |key: &ed25519::KeyPair, writer: WriterId, body| {
            let n = model.next_n(&writer);
            let record = Record {
                v: Record::VERSION,
                epoch: 0,
                writer,
                n,
                at: 0,
                body,
                device: None,
            };
            let seq = model.seq() + 1;
            model.apply(seq, SignedRecord::sign(key, record)).unwrap();
        };

        // A device adds both homes, and each writes its connectors.
        let device = WriterId::from_array([0xd0; 16]);
        for home in [home(), other_home] {
            let record = Home {
                home,
                home_kind: HomeKind::Cloud.into(),
                name: "Cloud".to_owned(),
                pk: *home_key(home).public_key(),
                retired: false,
                rest: Map::new(),
            };
            apply(&account, device, Body::Home(record));
        }
        let connected = ConnectorState::Connected;
        let sign_in = ConnectorState::SignIn {
            why: "Refused".to_owned(),
        };
        let gone = ConnectorState::Removed { revoked: true };
        let records = [
            (home(), 1, connected.clone()),
            (home(), 2, sign_in),
            (home(), 3, connected.clone()),
            (home(), 3, gone),
            (other_home, 4, connected),
        ];
        for (home, id, state) in records {
            let connector = Connector {
                id: ConnectorId::from_array([id; 16]),
                home,
                server: "https://mcp.hey.com/mcp".to_owned(),
                name: "HEY".to_owned(),
                listed: Some("hey".to_owned()),
                tools: vec![],
                state,
                rest: Map::new(),
            };
            let body = Body::Connector {
                connector,
                re: None,
            };
            apply(&home_key(home), home.into(), body);
        }

        // Connector 5 has no record.
        let entries =
            [1, 2, 3, 4, 5].map(|id| VaultEntry::Connector(connector(id)));
        let mut old = vault(entries.into());
        old.entries.push(VaultEntry::DcrClient(dcr_client()));
        old.entries.push(VaultEntry::OAuth(oauth(9)));
        let pruned = old.prune_connectors(&model, &home());
        assert_eq!(pruned, [3, 4, 5].map(connector));
        let kept = vault(vec![
            VaultEntry::Connector(connector(1)),
            VaultEntry::Connector(connector(2)),
            VaultEntry::DcrClient(dcr_client()),
            VaultEntry::OAuth(oauth(9)),
        ]);
        assert_eq!(old, kept);
        assert!(old.prune_connectors(&model, &home()).is_empty());
    }

    /// Pins a secret's entry, which keeps what this version doesn't know of
    /// it: a field, and a use.
    #[test]
    fn secret_entry_json_snapshot() {
        let uses = [SecretUse::Request, SecretUse::Program, SecretUse::Page];
        let entry = secret("stripe-key", &uses, &["api.stripe.com"]);
        let json = json!({
            "format": 1,
            "entries": [{
                "kind": "secret",
                "name": "stripe-key",
                "value": "sk_live_0123456789",
                "uses": ["request", "program", "page"],
                "sites": ["api.stripe.com"],
            }],
        });
        let vault = vault(vec![VaultEntry::Secret(entry)]);
        assert_eq!(json_of(&vault), json);
        assert_eq!(from(json).unwrap(), vault);

        let mut newer = json_of(&vault);
        newer["entries"][0]["uses"] = json!(["request", "fill_form"]);
        newer["entries"][0]["forms"] = json!(["example.com"]);
        let read = from(newer.clone()).unwrap();
        let VaultEntry::Secret(entry) = &read.entries[0] else {
            panic!("Not a secret: {read:?}");
        };
        assert!(entry.is_for(SecretUse::Request));
        assert!(!entry.is_for(SecretUse::Program));
        assert_eq!(json_of(&read), newer);
    }

    /// The log decides which secrets the vault keeps, and their uses and
    /// sites; the value is the vault's.
    #[test]
    fn the_log_decides_which_secrets_exist() {
        let account = ed25519::KeyPair::from_seed(&[3; 32]);
        let home_key = ed25519::KeyPair::from_seed(&[4; 32]);
        let mut model = Model::new(*account.public_key(), 0);
        let mut apply = |key: &ed25519::KeyPair, writer: WriterId, body| {
            let n = model.next_n(&writer);
            let record = Record {
                v: Record::VERSION,
                epoch: 0,
                writer,
                n,
                at: 0,
                body,
                device: None,
            };
            let seq = model.seq() + 1;
            model.apply(seq, SignedRecord::sign(key, record)).unwrap();
        };
        let record = Home {
            home: home(),
            home_kind: HomeKind::Cloud.into(),
            name: "Cloud".to_owned(),
            pk: *home_key.public_key(),
            retired: false,
            rest: Map::new(),
        };
        apply(
            &account,
            WriterId::from_array([0xd0; 16]),
            Body::Home(record),
        );
        let (request, program) = (SecretUse::Request, SecretUse::Program);
        let records = [
            ("kept", vec![request], vec!["a.com"]),
            ("narrowed", vec![program], vec![]),
            ("deleted", vec![], vec![]),
        ];
        for (name, uses, sites) in records {
            let secret = UserSecret {
                home: home(),
                name: name.to_owned(),
                uses,
                sites: sites.into_iter().map(str::to_owned).collect(),
            };
            apply(&home_key, home().into(), Body::Secret(secret));
        }

        let entries = [
            secret("kept", &[request], &["a.com"]),
            secret("narrowed", &[request, program], &["a.com"]),
            secret("deleted", &[program], &[]),
            secret("unrecorded", &[program], &[]),
        ];
        let mut old = vault(entries.map(VaultEntry::Secret).into());
        old.entries.push(VaultEntry::OAuth(oauth(1)));
        assert!(old.square_secrets(&model, &home()));
        let squared = vault(vec![
            VaultEntry::Secret(secret("kept", &[request], &["a.com"])),
            VaultEntry::Secret(secret("narrowed", &[program], &[])),
            VaultEntry::OAuth(oauth(1)),
        ]);
        assert_eq!(old, squared);
        assert!(!old.square_secrets(&model, &home()));
    }

    #[test]
    fn debug_redacts_secrets() {
        let mut entry = oauth(7);
        entry
            .rest
            .insert("dpop_key".to_owned(), json!("dpop-secret"));
        let unknown = json!({ "kind": "password", "password": "app-secret" });
        let mut kept = secret("stripe-key", &[SecretUse::Program], &[]);
        kept.rest.insert("pin".to_owned(), json!("kept-secret"));
        let access = ConnectorEntry {
            access_token: Some(KeptToken {
                token: "hey-access".to_owned(),
                expires_at: None,
            }),
            ..connector(8)
        };
        let mut vault = vault(vec![
            VaultEntry::OAuth(entry),
            VaultEntry::Unknown(unknown),
            VaultEntry::Secret(kept),
            VaultEntry::Connector(access),
            VaultEntry::DcrClient(dcr_client()),
        ]);
        vault.rest.insert("pin".to_owned(), json!("rest-secret"));
        let shown = format!("{vault:?}");
        let secrets = [
            "1//0refresh",
            "dpop-secret",
            "app-secret",
            "rest-secret",
            "sk_live",
            "kept-secret",
            "hey-refresh",
            "hey-access",
            "dcr-secret",
        ];
        for secret in secrets {
            assert!(!shown.contains(secret), "{shown}");
        }
        assert!(shown.contains("stripe-key"), "{shown}");
        assert!(shown.contains(&"07".repeat(16)), "{shown}");
        assert!(shown.contains(&"08".repeat(16)), "{shown}");
        assert!(shown.contains("dcr-client-1"), "{shown}");
    }
}
