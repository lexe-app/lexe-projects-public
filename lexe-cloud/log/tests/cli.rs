//! A round trip through the `lexe-cloud-log` binary: keys, a log and a fake
//! witness, the fixture manifest appended and cosigned, and its bundle, which
//! the verifier accepts until the image is revoked. And a key piped out, and
//! a log checked and signed against a client's policy.

use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
};

use lexe_cloud_attest::log::{LogError, verify_release};
use lexe_cloud_core::log::{LogPolicy, ReleaseProof, WitnessKey};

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
    run(&[&["append", &dir, manifest][..], &keys].concat());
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
