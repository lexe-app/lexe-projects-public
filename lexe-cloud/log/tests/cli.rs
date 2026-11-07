//! A round trip through the `lexe-cloud-log` binary: keys, a log and a fake
//! witness, the fixture manifest appended and cosigned, and its bundle, which
//! the verifier accepts until the image is revoked.

use std::{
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
