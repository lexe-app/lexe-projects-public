//! The `lexe-cloud` binary's commands that need no host.

use std::{fs, process::Command};

const BIN: &str = env!("CARGO_BIN_EXE_lexe-cloud");

/// Runs the binary and returns its stdout.
fn run(args: &[&str]) -> String {
    let output = Command::new(BIN).args(args).output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{args:?} failed: {stderr}");
    String::from_utf8(output.stdout).unwrap()
}

/// `keygen` prints the new root secret's account public key, which `pubkey`
/// prints again from the file. Neither prints the secret.
#[test]
fn keygen_and_pubkey_print_the_account() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("r.hex");
    let file = file.to_str().unwrap();

    let user_pk = run(&["keygen", "-o", file]);
    assert_eq!(run(&["pubkey", file]), user_pk);
    let secret = fs::read_to_string(file).unwrap();
    assert!(!user_pk.contains(secret.trim()), "{user_pk}");

    // `keygen` never overwrites a secret.
    let again = Command::new(BIN).args(["keygen", "-o", file]).output();
    assert!(!again.unwrap().status.success());

    // A known root secret, `01` 32 times, names this account.
    fs::write(file, "01".repeat(32)).unwrap();
    assert_eq!(
        run(&["pubkey", file]),
        "df27f7b5667ca2ef3278a928c03807bb5e2827d3aa509d0a596e4378b65933a4\n",
    );
}

/// `skill print` prints the skill as this binary's source has it, and `skill
/// install` writes it to `<dir>/lexe-browser/SKILL.md`.
#[test]
fn the_skill_is_the_sources() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let source = format!("{dir}/../../skills/lexe-browser/SKILL.md");
    let skill = fs::read_to_string(source).unwrap();
    assert_eq!(run(&["skill", "print"]), skill);

    let tmp = tempfile::tempdir().unwrap();
    run(&["skill", "install", "--dir", tmp.path().to_str().unwrap()]);
    let installed = tmp.path().join("lexe-browser/SKILL.md");
    assert_eq!(fs::read_to_string(installed).unwrap(), skill);
}
