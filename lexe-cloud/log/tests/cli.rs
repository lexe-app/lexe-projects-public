//! A round trip through the `lexe-cloud-log` binary: keys, a log and a fake
//! witness, the fixture manifest appended and cosigned, and its bundle, which
//! the verifier accepts until the image is revoked. And a key piped out, and
//! a log checked and signed against a client's policy. And the KMS log's
//! audit, by its exit status.

use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
};

use lexe_byte_array::ByteArray;
use lexe_cloud_attest::log::{LogError, verify_release};
use lexe_cloud_core::{
    kms::{CertKey, KmsHostId},
    kms_log::{KmsLogEntry, KmsLogEvent, KmsLogPolicy},
    log::{LogPolicy, ReleaseProof, WitnessKey},
    measure::Sha256Digest,
};
use lexe_cloud_log::dir::KmsLogDir;
use lexe_crypto::ed25519;

const BIN: &str = env!("CARGO_BIN_EXE_lexe-cloud-log");
const ORIGIN: &str = "example.com/releases";
const WITNESS: &str = "witness.example/w1";

/// Runs the binary and returns its stdout.
fn run(args: &[&str]) -> String {
    let output = Command::new(BIN).args(args).output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{args:?} failed: {stderr}");
    String::from_utf8(output.stdout).unwrap()
}

/// Runs the binary, which must fail, and returns its stderr.
fn fails(args: &[&str]) -> String {
    let output = Command::new(BIN).args(args).output().unwrap();
    assert!(!output.status.success(), "{args:?} succeeded");
    String::from_utf8(output.stderr).unwrap()
}

/// Kills the witness when the test ends, however it ends.
struct KillOnDrop(Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

#[test]
fn publish_and_verify_a_release() {
    let tmp = tempfile::tempdir().unwrap();
    let path = |name: &str| tmp.path().join(name).to_str().unwrap().to_owned();
    let (log_key, release_key) = (path("log.key"), path("release.key"));
    let log_public_key = run(&["keygen", &log_key]).trim().to_owned();
    let release_public_key = run(&["keygen", &release_key]).trim().to_owned();
    let witness_public_key = run(&["keygen", &path("witness.key")]);
    // Keys are never overwritten.
    let status = Command::new(BIN).args(["keygen", &log_key]).output();
    assert!(!status.unwrap().status.success());

    // The witness prints its name, key and URL once it listens.
    let witness = Command::new(BIN)
        .args(["witness", "--listen", "127.0.0.1:0"])
        .args(["--key", &path("witness.key"), "--name", WITNESS])
        .args(["--origin", ORIGIN, "--log-public-key", &log_public_key])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut witness = KillOnDrop(witness);
    let mut line = String::new();
    let stdout = witness.0.stdout.take().unwrap();
    BufReader::new(stdout).read_line(&mut line).unwrap();
    let url = line.split_whitespace().last().unwrap();
    assert!(line.contains(witness_public_key.trim()), "{line}");

    let dir = path("log");
    let keys = ["--log-key", &log_key, "--release-key", &release_key];
    run(&["init", &dir, "--log-key", &log_key, "--origin", ORIGIN]);
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../attest/tests/fixtures/azure-3-manifest.json");
    let manifest = manifest.to_str().unwrap();
    let append = [
        &["append", &dir, manifest][..],
        &keys,
        &["--expected-image-id"],
    ]
    .concat();
    let wrong = "00".repeat(32);
    let expected =
        "3bf11f63ca4daa99cda13c1614b3c49b20668ef936080ababc9b8a9868aa26a2";
    let error = fails(&[&append[..], &[&wrong]].concat());
    assert!(
        error.contains(&format!("Expected image {wrong}, got {expected}")),
        "{error}"
    );
    run(&[&append[..], &[expected]].concat());
    run(&["cosign-with", &dir, url]);
    let proof = run(&["bundle", &dir, "0.1.0"]);
    let proof = serde_json::from_str::<ReleaseProof>(&proof).unwrap();

    let policy = LogPolicy {
        allow_debug: false,
        floor: None,
        log_key: log_public_key.parse().unwrap(),
        log_name: ORIGIN.to_owned(),
        release_key: release_public_key.parse().unwrap(),
        witness_keys: vec![WitnessKey {
            name: WITNESS.to_owned(),
            key: witness_public_key.trim().parse().unwrap(),
        }],
        witness_threshold: 1,
    };
    let logged = verify_release(&proof, &policy, &[]).unwrap();
    assert_eq!(logged.version, semver::Version::new(0, 1, 0));
    assert_eq!(logged.floor.tree_size, 1);

    // Revoke it; the witness cosigns the larger tree from its own.
    let image_id = logged.image.image_id.to_string();
    run(
        &[&["revoke", &dir, &image_id, "--reason", "test"][..], &keys].concat(),
    );
    run(&["cosign-with", &dir, url]);
    let revocations = run(&["revocations", &dir]);
    let revocations =
        serde_json::from_str::<Vec<ReleaseProof>>(&revocations).unwrap();
    assert_eq!(
        verify_release(&proof, &policy, &revocations),
        Err(LogError::Revoked("test".to_owned())),
    );
}

#[test]
fn sign_by_a_policy_with_a_piped_key() {
    let tmp = tempfile::tempdir().unwrap();
    let path = |name: &str| tmp.path().join(name).to_str().unwrap().to_owned();

    // `keygen -` writes the secret alone to stdout, for a pipe, and the
    // public key to stderr.
    let output = Command::new(BIN).args(["keygen", "-"]).output().unwrap();
    assert!(output.status.success());
    let secret = String::from_utf8(output.stdout).unwrap();
    let secret = secret.strip_suffix('\n').unwrap();
    assert_eq!(secret.len(), 64);
    assert!(secret.bytes().all(|b| b.is_ascii_hexdigit()));
    let log_public_key = String::from_utf8(output.stderr).unwrap();
    let log_key = path("log.key");
    fs::write(&log_key, secret).unwrap();
    let release_key = path("release.key");
    let release_public_key = run(&["keygen", &release_key]);
    let other_public_key = run(&["keygen", &path("other.key")]);

    let dir = path("log");
    run(&["init", &dir, "--log-key", &log_key, "--origin", ORIGIN]);
    let policy = path("policy.json");
    let set_policy = |log_name: &str, log_key: &str, release_key: &str| {
        let policy_json = LogPolicy {
            allow_debug: false,
            floor: None,
            log_key: log_key.trim().parse().unwrap(),
            log_name: log_name.to_owned(),
            release_key: release_key.trim().parse().unwrap(),
            witness_keys: Vec::new(),
            witness_threshold: 0,
        };
        let policy_json = serde_json::to_string(&policy_json).unwrap();
        fs::write(&policy, policy_json).unwrap();
    };

    // The log is the policy's by its name and its log key, which is the
    // piped secret's.
    set_policy(ORIGIN, &log_public_key, &release_public_key);
    run(&["check", &dir, "--policy", &policy]);
    set_policy(
        "other.example/releases",
        &log_public_key,
        &release_public_key,
    );
    let stderr = fails(&["check", &dir, "--policy", &policy]);
    assert!(stderr.contains("not the policy's"), "{stderr}");
    set_policy(ORIGIN, &other_public_key, &release_public_key);
    let stderr = fails(&["check", &dir, "--policy", &policy]);
    assert!(stderr.contains("not signed by this log key"), "{stderr}");

    // It signs only with both of the policy's keys, and appends nothing
    // otherwise.
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../attest/tests/fixtures/azure-3-manifest.json");
    let manifest = manifest.to_str().unwrap();
    let append = |log_key: &str, release_key: &str| {
        let output = Command::new(BIN)
            .args(["append", &dir, manifest, "--policy", &policy])
            .args(["--log-key", log_key, "--release-key", release_key])
            .output()
            .unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        output.status.success().then_some(()).ok_or(stderr)
    };
    set_policy(ORIGIN, &log_public_key, &other_public_key);
    let stderr = append(&log_key, &release_key).unwrap_err();
    assert!(
        stderr.contains("release key is not the policy's"),
        "{stderr}"
    );
    set_policy(ORIGIN, &log_public_key, &release_public_key);
    let stderr = append(&release_key, &log_key).unwrap_err();
    assert!(stderr.contains("log key is not the policy's"), "{stderr}");
    let stderr = fails(&["bundle", &dir, "0.1.0"]);
    assert!(stderr.contains("not logged"), "{stderr}");
    append(&log_key, &release_key).unwrap();
    run(&["bundle", &dir, "0.1.0"]);
}

/// `audit` exits 0 for a KMS log that passes, 1 for one that fails, and 2
/// for a log it cannot read.
#[test]
fn audit_exits_by_what_it_found() {
    let tmp = tempfile::tempdir().unwrap();
    let path = |name: &str| tmp.path().join(name).to_str().unwrap().to_owned();

    // An empty release log and its policy, which needs no witness.
    let log_public_key = run(&["keygen", &path("log.key")]);
    let release_public_key = run(&["keygen", &path("release.key")]);
    let (releases, log_key) = (path("releases"), path("log.key"));
    run(&["init", &releases, "--log-key", &log_key, "--origin", ORIGIN]);
    let policy = serde_json::json!({
        "log_name": ORIGIN,
        "log_key": log_public_key.trim(),
        "release_key": release_public_key.trim(),
        "witness_keys": [],
        "witness_threshold": 0,
        "floor": null,
    });
    fs::write(path("policy.json"), policy.to_string()).unwrap();

    // An empty KMS log and its policy.
    let kms_key = ed25519::KeyPair::for_test(1);
    let kms_origin = "example.com/kms-log";
    let mut kms_log =
        KmsLogDir::init(&tmp.path().join("kms-log"), kms_origin, &kms_key)
            .unwrap();
    let kms_policy = KmsLogPolicy {
        log_key: *kms_key.public_key(),
        log_name: kms_origin.to_owned(),
    };
    let kms_policy = serde_json::to_string(&kms_policy).unwrap();
    fs::write(path("kms-policy.json"), kms_policy).unwrap();

    let audit = |kms_log: &str| {
        let output = Command::new(BIN)
            .args(["audit", kms_log, "--kms-policy", &path("kms-policy.json")])
            .args(["--release-log", &path("releases")])
            .args(["--release-policy", &path("policy.json")])
            .output()
            .unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        (output.status.code().unwrap(), stdout)
    };
    let summary =
        "Audited example.com/kms-log at 0 entries: 0 failed, 0 notes\n";
    assert_eq!(audit(&path("kms-log")), (0, summary.to_owned()));

    // A KMS host whose report is missing.
    let event = KmsLogEvent::KmsHost {
        host: KmsHostId {
            cert_key: CertKey::from_array([4; 65]),
            vm: Sha256Digest::new([5; 32]),
        },
        release: semver::Version::new(0, 1, 0),
        report: Sha256Digest::new([6; 32]),
    };
    let entry = KmsLogEntry {
        recorded_at: 1,
        event,
    };
    kms_log.record(entry, &kms_key).unwrap();
    let (status, stdout) = audit(&path("kms-log"));
    assert_eq!(status, 1, "{stdout}");
    assert!(
        stdout.starts_with("FAILED entry 0: Failed to read"),
        "{stdout}"
    );
    assert!(
        stdout.ends_with("at 1 entries: 1 failed, 0 notes\n"),
        "{stdout}"
    );

    assert_eq!(audit(&path("none")).0, 2);
}
