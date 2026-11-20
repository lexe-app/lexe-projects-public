//! A home's vault: the secrets of its connections, as one JSON document,
//! which the backend keeps sealed under the home's [`VaultKey`].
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
    ids::{ConnectionId, HomeId},
    keys::AgentSecret,
    log::{ConnectionProvider, model::Model},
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

/// A connection's secrets, or an entry this version can't read, kept whole.
#[derive(Clone, PartialEq)]
pub enum VaultEntry {
    /// `"kind": "oauth"`.
    OAuth(OAuthEntry),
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
}

impl Serialize for VaultEntry {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Tagged<'a> {
            kind: &'static str,
            #[serde(flatten)]
            entry: &'a OAuthEntry,
        }
        match self {
            Self::OAuth(entry) => Tagged {
                kind: Self::OAUTH,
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
        let oauth = value
            .as_object()
            .filter(|fields| {
                fields.get("kind").and_then(Value::as_str) == Some(Self::OAUTH)
            })
            .and_then(|fields| {
                let mut fields = fields.clone();
                fields.remove("kind");
                serde_json::from_value::<OAuthEntry>(Value::Object(fields)).ok()
            })
            .filter(|entry| entry.provider != ConnectionProvider::Unknown);
        Ok(match oauth {
            Some(entry) => Self::OAuth(entry),
            None => Self::Unknown(value),
        })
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
            Self::Unknown(_) => f.write_str("Unknown(..)"),
        }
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
            Body, Connection, ConnectionState, Grant, Home, HomeKind, Record,
            SignedRecord,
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

    #[test]
    fn debug_redacts_secrets() {
        let mut entry = oauth(7);
        entry
            .rest
            .insert("dpop_key".to_owned(), json!("dpop-secret"));
        let unknown = json!({ "kind": "password", "password": "app-secret" });
        let mut vault =
            vault(vec![VaultEntry::OAuth(entry), VaultEntry::Unknown(unknown)]);
        vault.rest.insert("pin".to_owned(), json!("rest-secret"));
        let shown = format!("{vault:?}");
        for secret in
            ["1//0refresh", "dpop-secret", "app-secret", "rest-secret"]
        {
            assert!(!shown.contains(secret), "{shown}");
        }
        assert!(shown.contains(&"07".repeat(16)), "{shown}");
    }
}
