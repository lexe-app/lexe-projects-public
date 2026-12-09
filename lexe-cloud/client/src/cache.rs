//! What the CLI keeps between runs, in one file only its user may read: per
//! account, its bearer token until shortly before it expires and the host
//! it last verified, for [`HOST_TTL_SECS`]; and the newest release it
//! accepted from each release log, so that its trust never rolls back. Never
//! a root secret or a session key. A file that fails to parse is ignored,
//! then rewritten.

use std::{
    collections::BTreeMap,
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::Context;
use lexe_cloud_core::{
    attest::Nonce,
    ids::{ContainerId, InstanceId},
    kms::CertKey,
    log::{Floor, LogPolicy},
};
use serde::{Deserialize, Serialize};

/// How long a verified host may open sessions without being verified again.
pub const HOST_TTL_SECS: u64 = 10 * 60;
/// How long before its expiry a token is no longer used, as the web client's.
const TOKEN_MARGIN_SECS: u64 = 60;

/// The cache file's contents.
#[derive(Default, Serialize, Deserialize)]
pub struct Cache {
    /// Each account's, by [`account_key`].
    #[serde(default)]
    accounts: BTreeMap<String, Account>,
    /// The newest release accepted from each log, by [`floor_key`].
    #[serde(default)]
    floors: BTreeMap<String, Floor>,
}

#[derive(Default, Serialize, Deserialize)]
struct Account {
    token: Option<Token>,
    host: Option<VerifiedHost>,
}

/// A bearer token from `POST /api/v1/auth`.
#[derive(Clone, Serialize, Deserialize)]
pub struct Token {
    pub token: String,
    /// Unix seconds.
    pub expires_at: u64,
}

/// A desktop's host, verified for `nonce`, which sessions with it name.
#[derive(Clone, Serialize, Deserialize)]
pub struct VerifiedHost {
    pub instance_id: InstanceId,
    /// The desktop's container on the host.
    #[serde(rename = "tenant_id")]
    pub container_id: ContainerId,
    /// The attested certificate's key, which signs the host's sessions.
    pub cert_key: CertKey,
    pub nonce: Nonce,
    /// What verified it: `fake`, or `log:` and the log policy's SHA-256.
    pub trust: String,
    /// Unix seconds.
    pub verified_at: u64,
}

/// Where the cache file is: under the platform's cache directory, which on
/// macOS is `~/Library/Caches`, and elsewhere `$XDG_CACHE_HOME`, if
/// absolute, else `~/.cache`.
pub fn default_path() -> anyhow::Result<PathBuf> {
    let home = || {
        std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from)
            .context("HOME is not set, so the cache has no place")
    };
    let dir = if cfg!(target_os = "macos") {
        home()?.join("Library/Caches")
    } else {
        match std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from) {
            Some(dir) if dir.is_absolute() => dir,
            _ => home()?.join(".cache"),
        }
    };
    Ok(dir.join("lexe-cloud").join("cache.json"))
}

/// The account of `user_pk`, hex, at lexe.cloud's API `api_url`.
pub fn account_key(api_url: &str, user_pk: &str) -> String {
    format!("{api_url} {user_pk}")
}

/// The floor's key: each log, named by its origin and key, has its own.
fn floor_key(log: &LogPolicy) -> String {
    format!("{}:{}", log.log_name, log.log_key)
}

impl Cache {
    /// The cache at `path`: empty if there is none, or it fails to parse.
    pub fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }

    /// Writes the cache to `path`, readable by its user alone: whole, to a
    /// file beside it, then renamed over it.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let display = path.display();
        let dir = path.parent().context("The cache's path has no directory")?;
        let mut builder = DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
            .create(dir)
            .with_context(|| format!("Failed to create {}", dir.display()))?;

        let json =
            serde_json::to_vec_pretty(self).expect("The cache serializes");
        let pid = std::process::id();
        let temp = dir.join(format!(".cache.json.{pid}.tmp"));
        let written =
            write_private(&temp, &json).and_then(|()| fs::rename(&temp, path));
        if written.is_err() {
            let _ = fs::remove_file(&temp);
        }
        written.with_context(|| format!("Failed to write {display}"))
    }

    /// The account's token, unless it expires within `TOKEN_MARGIN_SECS`.
    pub fn token(&self, account: &str, now: u64) -> Option<&Token> {
        let token = self.accounts.get(account)?.token.as_ref()?;
        (now + TOKEN_MARGIN_SECS < token.expires_at).then_some(token)
    }

    pub fn set_token(&mut self, account: &str, token: Option<Token>) {
        self.account(account).token = token;
    }

    /// The host the account verified by `trust` within [`HOST_TTL_SECS`].
    pub fn host(
        &self,
        account: &str,
        trust: &str,
        now: u64,
    ) -> Option<&VerifiedHost> {
        let host = self.accounts.get(account)?.host.as_ref()?;
        let until = host.verified_at.saturating_add(HOST_TTL_SECS);
        let fresh = (host.verified_at..until).contains(&now);
        (fresh && host.trust == trust).then_some(host)
    }

    pub fn set_host(&mut self, account: &str, host: Option<VerifiedHost>) {
        self.account(account).host = host;
    }

    /// The newest release accepted from `log`, if any.
    pub fn floor(&self, log: &LogPolicy) -> Option<&Floor> {
        self.floors.get(&floor_key(log))
    }

    pub fn set_floor(&mut self, log: &LogPolicy, floor: Floor) {
        self.floors.insert(floor_key(log), floor);
    }

    fn account(&mut self, account: &str) -> &mut Account {
        self.accounts.entry(account.to_owned()).or_default()
    }
}

/// Writes `contents` to a new file at `path`, readable by its user alone.
fn write_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;

    use super::*;

    fn host(verified_at: u64) -> VerifiedHost {
        VerifiedHost {
            instance_id: InstanceId::from_array([1; 16]),
            container_id: ContainerId::from_array([2; 16]),
            cert_key: CertKey::from_array([4; 65]),
            nonce: Nonce::new([3; 32]),
            trust: "fake".to_owned(),
            verified_at,
        }
    }

    /// Pins a cached host's names, which a file an earlier client wrote
    /// holds.
    #[test]
    fn host_json_snapshot() {
        let json = serde_json::json!({
            "instance_id": "01".repeat(16),
            "tenant_id": "02".repeat(16),
            "cert_key": "04".repeat(65),
            "nonce": "03".repeat(32),
            "trust": "fake",
            "verified_at": 5,
        });
        assert_eq!(serde_json::to_value(host(5)).unwrap(), json);
        let parsed = serde_json::from_value::<VerifiedHost>(json).unwrap();
        assert_eq!(parsed.container_id, host(5).container_id);
    }

    /// A token serves until a minute before it expires, and a host for ten
    /// minutes, by the trust that verified it.
    #[test]
    fn entries_serve_while_fresh() {
        let mut cache = Cache::default();
        let token = Token {
            token: "t".to_owned(),
            expires_at: 1_000,
        };
        cache.set_token("a", Some(token));
        assert!(cache.token("a", 939).is_some());
        assert!(cache.token("a", 940).is_none());
        assert!(cache.token("b", 0).is_none());

        cache.set_host("a", Some(host(1_000)));
        assert!(cache.host("a", "fake", 999).is_none());
        assert!(cache.host("a", "fake", 1_000).is_some());
        assert!(cache.host("a", "fake", 1_599).is_some());
        assert!(cache.host("a", "fake", 1_600).is_none());
        assert!(cache.host("a", "log:other", 1_000).is_none());
        cache.set_host("a", None);
        assert!(cache.host("a", "fake", 1_000).is_none());
        assert!(cache.token("a", 0).is_some());
    }

    /// The file is its user's alone, and one that fails to parse is ignored,
    /// then rewritten.
    #[test]
    fn saves_privately_and_ignores_a_bad_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lexe-cloud/cache.json");
        assert!(Cache::load(&path).accounts.is_empty());

        let mut cache = Cache::default();
        cache.set_host("a", Some(host(1_000)));
        cache.save(&path).unwrap();
        assert!(Cache::load(&path).host("a", "fake", 1_000).is_some());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        fs::write(&path, b"{ not json").unwrap();
        let mut cache = Cache::load(&path);
        assert!(cache.accounts.is_empty());
        cache.set_host("a", Some(host(1_000)));
        cache.save(&path).unwrap();
        assert!(Cache::load(&path).host("a", "fake", 1_000).is_some());
        let names = fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(names, 1, "no temporary file is left");
    }
}
