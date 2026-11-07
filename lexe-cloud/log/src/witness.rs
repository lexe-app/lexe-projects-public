//! The tlog-witness protocol ([tlog-witness]): asking witnesses to cosign the
//! log's checkpoint, and a fake witness for tests that cosigns any checkpoint
//! consistent with the last one it cosigned.
//!
//! [tlog-witness]: https://c2sp.org/tlog-witness

use std::{
    fmt::Write,
    io,
    sync::{Arc, Mutex},
};

use anyhow::{Context, bail, ensure};
use axum::{
    Router,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use base64::{Engine, prelude::BASE64_STANDARD};
use lexe_byte_array::ByteArray;
use lexe_cloud_attest::log::verify_note_signature;
use lexe_cloud_core::{
    log::{Checkpoint, SignedNote, empty_root},
    measure::Sha256Digest,
};
use lexe_crypto::ed25519;
use tokio::net::TcpListener;

use crate::{dir::LogDir, merkle, sign, unix_now};

/// The most consistency proof lines a request may carry.
const MAX_PROOF_LINES: usize = 63;

// --- Client --- //

/// Asks the witness at `url` to cosign `log`'s checkpoint, and returns its
/// cosignature lines. A witness that has cosigned the log before answers
/// with the size it cosigned, and is asked again with a consistency proof
/// from there.
pub async fn request_cosignatures(
    client: &reqwest::Client,
    url: &str,
    log: &LogDir,
) -> anyhow::Result<String> {
    let url = format!("{}/add-checkpoint", url.trim_end_matches('/'));
    let tree_size = log.checkpoint().tree_size;
    let mut old_size = 0;
    loop {
        let body = add_checkpoint_body(log, old_size);
        let response = client
            .post(&url)
            .body(body)
            .send()
            .await
            .with_context(|| format!("Failed to reach {url}"))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .context("Failed to read the witness's response")?;
        match status {
            StatusCode::OK => return Ok(text),
            StatusCode::CONFLICT if old_size == 0 => {
                old_size = text
                    .trim_end()
                    .parse()
                    .context("Malformed tree size in a 409")?;
                ensure!(
                    0 < old_size && old_size <= tree_size,
                    "Witness cosigned tree size {old_size}; the log has \
                     {tree_size}"
                );
            }
            _ => bail!("Witness answered {status}: {}", text.trim_end()),
        }
    }
}

/// An `add-checkpoint` request: the old size, a consistency proof from it,
/// a blank line, and the checkpoint.
fn add_checkpoint_body(log: &LogDir, old_size: u64) -> String {
    let mut body = format!("old {old_size}\n");
    for hash in merkle::consistency_proof(log.leaves(), old_size as usize) {
        let hash = BASE64_STANDARD.encode(hash);
        writeln!(body, "{hash}").expect("String write");
    }
    body.push('\n');
    body.push_str(log.note().as_str());
    body
}

// --- Fake witness --- //

/// A witness for tests: cosigns any checkpoint of one log that is consistent
/// with the last one it cosigned, which it keeps in memory.
pub struct FakeWitness {
    name: String,
    key: ed25519::KeyPair,
    origin: String,
    log_key: ed25519::PublicKey,
    /// The size and root of the last checkpoint it cosigned.
    latest: Mutex<(u64, Sha256Digest)>,
}

/// Why a witness refused a checkpoint: the status the protocol prescribes.
#[derive(Debug, Eq, PartialEq)]
pub struct Rejection {
    pub status: StatusCode,
    /// For a 409, the cosigned tree size and a newline.
    pub body: String,
}

impl FakeWitness {
    pub fn new(
        name: String,
        key: ed25519::KeyPair,
        origin: String,
        log_key: ed25519::PublicKey,
    ) -> Self {
        Self {
            name,
            key,
            origin,
            log_key,
            latest: Mutex::new((0, empty_root())),
        }
    }

    /// Serves `POST /add-checkpoint` on `listener` until the task is dropped.
    pub async fn serve(
        self: Arc<Self>,
        listener: TcpListener,
    ) -> io::Result<()> {
        let router = Router::new()
            .route("/add-checkpoint", post(add_checkpoint))
            .with_state(self);
        axum::serve(listener, router).await
    }

    /// Answers an `add-checkpoint` request body with a cosignature line made
    /// at `timestamp`, in the order of checks the protocol gives.
    pub fn add_checkpoint(
        &self,
        body: &str,
        timestamp: u64,
    ) -> Result<String, Rejection> {
        let bad_request =
            |body: &str| Rejection::new(StatusCode::BAD_REQUEST, body);
        let (old_size, proof, note) = parse_request(body)
            .ok_or_else(|| bad_request("Malformed request"))?;
        let note = note.parse();
        let checkpoint = Checkpoint::parse(note.text)
            .map_err(|_| bad_request("Malformed checkpoint"))?;

        if checkpoint.origin != self.origin {
            return Err(Rejection::new(StatusCode::NOT_FOUND, "Unknown log"));
        }
        let signed = verify_note_signature(&note, &self.origin, &self.log_key);
        if signed != Some(true) {
            return Err(Rejection::new(
                StatusCode::FORBIDDEN,
                "Not signed by the log",
            ));
        }
        if old_size > checkpoint.tree_size {
            return Err(bad_request("Old size is past the checkpoint"));
        }

        // Check against the latest checkpoint and update it in one step.
        let mut latest = self.latest.lock().unwrap();
        let (latest_size, latest_root) = *latest;
        if old_size != latest_size {
            let body = format!("{latest_size}\n");
            return Err(Rejection::new(StatusCode::CONFLICT, &body));
        }
        let consistent = if checkpoint.tree_size == 0 {
            checkpoint.root_hash == empty_root()
        } else {
            merkle::verify_consistency(
                old_size,
                &latest_root,
                checkpoint.tree_size,
                &checkpoint.root_hash,
                &proof,
            )
        };
        if !consistent {
            let status = StatusCode::UNPROCESSABLE_ENTITY;
            return Err(Rejection::new(status, "Inconsistent checkpoint"));
        }
        *latest = (checkpoint.tree_size, checkpoint.root_hash);
        drop(latest);

        let cosignature =
            sign::cosign(note.text, &self.name, &self.key, timestamp);
        Ok(format!("{cosignature}\n"))
    }
}

impl Rejection {
    fn new(status: StatusCode, body: &str) -> Self {
        Self {
            status,
            body: body.to_owned(),
        }
    }
}

impl IntoResponse for Rejection {
    fn into_response(self) -> Response {
        let content_type = match self.status {
            StatusCode::CONFLICT => "text/x.tlog.size",
            _ => "text/plain; charset=utf-8",
        };
        let headers = [(header::CONTENT_TYPE, content_type)];
        (self.status, headers, self.body).into_response()
    }
}

async fn add_checkpoint(
    State(witness): State<Arc<FakeWitness>>,
    body: String,
) -> Result<String, Rejection> {
    witness.add_checkpoint(&body, unix_now())
}

/// Splits a request into the old size, the consistency proof and the note.
fn parse_request(body: &str) -> Option<(u64, Vec<Sha256Digest>, SignedNote)> {
    let (old_size, mut rest) = body.split_once('\n')?;
    let old_size = old_size.strip_prefix("old ")?.parse().ok()?;
    let mut proof = Vec::new();
    loop {
        let (line, tail) = rest.split_once('\n')?;
        rest = tail;
        if line.is_empty() {
            break;
        }
        if proof.len() == MAX_PROOF_LINES {
            return None;
        }
        let hash = BASE64_STANDARD.decode(line).ok()?;
        proof.push(Sha256Digest::try_from_vec(hash).ok()?);
    }
    let note = SignedNote::try_from(rest.to_owned()).ok()?;
    Some((old_size, proof, note))
}

#[cfg(test)]
mod test {
    use lexe_cloud_core::release::ImageRelease;

    use super::*;

    struct Fixture {
        _dir: tempfile::TempDir,
        log: LogDir,
        log_key: ed25519::KeyPair,
        release_key: ed25519::KeyPair,
    }

    fn fixture(origin: &str) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let log_key = ed25519::KeyPair::for_test(1);
        let log = LogDir::init(dir.path(), origin, &log_key).unwrap();
        Fixture {
            _dir: dir,
            log,
            log_key,
            release_key: ed25519::KeyPair::for_test(2),
        }
    }

    impl Fixture {
        fn append(&mut self, patch: u64) {
            let version = semver::Version::new(0, 1, patch);
            let image = test_image(patch as u8);
            self.log
                .append_release(
                    version,
                    image,
                    0,
                    &self.release_key,
                    &self.log_key,
                )
                .unwrap();
        }
    }

    fn test_image(id: u8) -> ImageRelease {
        ImageRelease {
            image_id: Sha256Digest::new([id; 32]),
            revision: String::new(),
            release_date: String::new(),
            release_url: String::new(),
            debug: false,
            azure_cvm: None,
            tdx: None,
        }
    }

    fn witness(fixture: &Fixture) -> FakeWitness {
        FakeWitness::new(
            "witness.example/w1".to_owned(),
            ed25519::KeyPair::for_test(3),
            fixture.log.checkpoint().origin.clone(),
            *fixture.log_key.public_key(),
        )
    }

    fn status(result: Result<String, Rejection>) -> StatusCode {
        result.unwrap_err().status
    }

    /// The witness follows the log, and refuses a fork of it.
    #[test]
    fn witness_cosigns_only_consistent_checkpoints() {
        let mut log = fixture("example.com/log");
        let witness = witness(&log);
        let request = |log: &Fixture, old_size| {
            witness.add_checkpoint(&add_checkpoint_body(&log.log, old_size), 1)
        };

        log.append(0);
        let line = request(&log, 0).unwrap();
        log.log.add_cosignatures(&line).unwrap();
        assert_eq!(log.log.note().parse().signatures.len(), 2);

        // Asking again from 0 is a conflict that names the witness's size.
        log.append(1);
        log.append(2);
        let conflict = request(&log, 0).unwrap_err();
        assert_eq!(conflict.status, StatusCode::CONFLICT);
        assert_eq!(conflict.body, "1\n");
        request(&log, 1).unwrap();

        // A fork at the witness's size, or one that skips its tree.
        let mut fork = fixture("example.com/log");
        fork.append(10);
        fork.append(11);
        fork.append(12);
        assert_eq!(status(request(&fork, 3)), StatusCode::UNPROCESSABLE_ENTITY);
        fork.append(13);
        assert_eq!(status(request(&fork, 3)), StatusCode::UNPROCESSABLE_ENTITY);

        // Another log, an old size past the checkpoint, a bad request.
        let other = fixture("example.com/other");
        assert_eq!(status(request(&other, 0)), StatusCode::NOT_FOUND);
        let past = format!("old 4\n\n{}", log.log.note().as_str());
        let past = witness.add_checkpoint(&past, 1);
        assert_eq!(status(past), StatusCode::BAD_REQUEST);
        let garbage = witness.add_checkpoint("old 3\n", 1);
        assert_eq!(status(garbage), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn witness_needs_the_log_signature() {
        let mut log = fixture("example.com/log");
        log.append(0);
        let impostor = FakeWitness::new(
            "witness.example/w1".to_owned(),
            ed25519::KeyPair::for_test(3),
            "example.com/log".to_owned(),
            *ed25519::KeyPair::for_test(4).public_key(),
        );
        let body = add_checkpoint_body(&log.log, 0);
        assert_eq!(
            status(impostor.add_checkpoint(&body, 1)),
            StatusCode::FORBIDDEN
        );
    }
}
