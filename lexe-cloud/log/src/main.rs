//! `lexe-cloud-log`: publish lexe.cloud's release log, a tlog-tiles
//! directory that a CDN serves.

use std::{
    fs,
    io::{self, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, ensure};
use clap::{Parser, Subcommand};
use lexe_cloud_core::{measure::Sha256Digest, release::ImageRelease};
use lexe_cloud_log::{
    dir::LogDir,
    unix_now,
    witness::{self, FakeWitness},
};
use lexe_crypto::{ed25519, rng::SysRng};
use lexe_hex::hex;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;

#[derive(Parser)]
#[command(version, about = "Publish lexe.cloud's release log")]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Write a new Ed25519 secret key to a file and print its public key.
    Keygen {
        /// Where to write the key: 64 hex characters. Must not exist.
        file: PathBuf,
    },
    /// Create an empty log.
    Init {
        dir: PathBuf,
        /// The log key's secret key file.
        #[arg(long)]
        log_key: PathBuf,
        /// The log's name, e.g. `lexe.cloud/releases`.
        #[arg(long)]
        origin: String,
    },
    /// Append a release: the flake's `manifest` output.
    Append {
        dir: PathBuf,
        manifest: PathBuf,
        #[command(flatten)]
        keys: Keys,
    },
    /// Append a revocation of a logged image.
    Revoke {
        dir: PathBuf,
        image_id: Sha256Digest,
        /// Why the image is no longer trusted, for monitors and users.
        #[arg(long)]
        reason: String,
        #[command(flatten)]
        keys: Keys,
    },
    /// Print a release's proof (JSON), which clients verify offline.
    Bundle {
        dir: PathBuf,
        version: semver::Version,
    },
    /// Print every revocation's proof (a JSON list).
    Revocations { dir: PathBuf },
    /// Ask witnesses to cosign the checkpoint (c2sp.org/tlog-witness).
    CosignWith {
        dir: PathBuf,
        /// Each witness's submission URL prefix.
        #[arg(required = true)]
        witnesses: Vec<String>,
    },
    /// Run a fake witness that cosigns any consistent checkpoint of one log.
    /// For tests only: it keeps its state in memory.
    Witness {
        #[arg(long)]
        listen: SocketAddr,
        /// The witness's secret key file.
        #[arg(long)]
        key: PathBuf,
        /// The witness's cosigner name, e.g. `witness.example/w1`.
        #[arg(long)]
        name: String,
        /// The log's origin.
        #[arg(long)]
        origin: String,
        /// The log's public key, hex.
        #[arg(long)]
        log_public_key: ed25519::PublicKey,
    },
}

/// The keys that extend the log.
#[derive(clap::Args)]
struct Keys {
    /// The log key's secret key file.
    #[arg(long)]
    log_key: PathBuf,
    /// The release key's secret key file.
    #[arg(long)]
    release_key: PathBuf,
}

/// The flake's `manifest` output: an [`ImageRelease`] and the version its
/// image claims.
#[derive(Deserialize)]
struct Manifest {
    version: semver::Version,
    #[serde(flatten)]
    image: ImageRelease,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    match Args::parse().command {
        Command::Keygen { file } => keygen(&file),
        Command::Init {
            dir,
            log_key,
            origin,
        } => {
            let log_key = read_key(&log_key)?;
            LogDir::init(&dir, &origin, &log_key).map(|_| ())
        }
        Command::Append {
            dir,
            manifest,
            keys,
        } => {
            let json = fs::read_to_string(&manifest).with_context(|| {
                format!("Failed to read {}", manifest.display())
            })?;
            let Manifest { version, image } = serde_json::from_str(&json)
                .with_context(|| format!("Malformed {}", manifest.display()))?;
            let (log_key, release_key) = keys.read()?;
            let mut log = LogDir::open(&dir)?;
            let now = unix_now();
            let index = log.append_release(
                version,
                image,
                now,
                &release_key,
                &log_key,
            )?;
            eprintln!("Appended entry {index}; ask witnesses to cosign it");
            Ok(())
        }
        Command::Revoke {
            dir,
            image_id,
            reason,
            keys,
        } => {
            let (log_key, release_key) = keys.read()?;
            let mut log = LogDir::open(&dir)?;
            let now = unix_now();
            let index =
                log.revoke(image_id, reason, now, &release_key, &log_key)?;
            eprintln!("Appended entry {index}; ask witnesses to cosign it");
            Ok(())
        }
        Command::Bundle { dir, version } => {
            let log = LogDir::open(&dir)?;
            let (index, ..) = log
                .releases()
                .find(|(_, logged, _)| **logged == version)
                .with_context(|| format!("Release {version} is not logged"))?;
            print_json(&log.prove(index))
        }
        Command::Revocations { dir } => {
            let log = LogDir::open(&dir)?;
            let revocations = log.revocations().map(|(index, _)| index);
            let proofs = revocations.map(|i| log.prove(i)).collect::<Vec<_>>();
            print_json(&proofs)
        }
        Command::CosignWith { dir, witnesses } =>
            cosign_with(&dir, &witnesses).await,
        Command::Witness {
            listen,
            key,
            name,
            origin,
            log_public_key,
        } => {
            let key = read_key(&key)?;
            let listener = TcpListener::bind(listen)
                .await
                .with_context(|| format!("Failed to listen on {listen}"))?;
            let addr = listener.local_addr()?;
            let public_key = key.public_key();
            println!("witness {name} {public_key} listening on http://{addr}");
            io::stdout().flush()?;
            let witness = FakeWitness::new(name, key, origin, log_public_key);
            Arc::new(witness)
                .serve(listener)
                .await
                .context("Witness failed")
        }
    }
}

fn keygen(file: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    use std::os::unix::fs::OpenOptionsExt;

    let key = ed25519::KeyPair::from_rng(&mut SysRng::new());
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut out = options
        .open(file)
        .with_context(|| format!("Failed to create {}", file.display()))?;
    writeln!(out, "{}", hex::encode(key.secret_key()))
        .with_context(|| format!("Failed to write {}", file.display()))?;
    println!("{}", key.public_key());
    Ok(())
}

/// Asks each witness in turn, keeping the cosignatures of those that answer.
async fn cosign_with(dir: &Path, witnesses: &[String]) -> anyhow::Result<()> {
    let mut log = LogDir::open(dir)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let mut failed = 0;
    for url in witnesses {
        let result = witness::request_cosignatures(&client, url, &log)
            .await
            .and_then(|lines| log.add_cosignatures(&lines));
        if let Err(e) = result {
            eprintln!("Witness {url} did not cosign: {e:#}");
            failed += 1;
        }
    }
    let asked = witnesses.len();
    ensure!(failed == 0, "{failed} of {asked} witnesses did not cosign");
    Ok(())
}

impl Keys {
    /// The log key and the release key.
    fn read(&self) -> anyhow::Result<(ed25519::KeyPair, ed25519::KeyPair)> {
        Ok((read_key(&self.log_key)?, read_key(&self.release_key)?))
    }
}

fn read_key(path: &Path) -> anyhow::Result<ed25519::KeyPair> {
    let key = fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    ed25519::KeyPair::from_str(key.trim())
        .with_context(|| format!("Malformed key in {}", path.display()))
}

fn print_json<T: Serialize>(value: &T) -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

#[cfg(test)]
mod test {
    use clap::CommandFactory;

    use super::Args;

    /// Verify the clap command tree (arg ids, defaults, subcommand names).
    #[test]
    fn verify_cli() {
        Args::command().debug_assert();
    }
}
