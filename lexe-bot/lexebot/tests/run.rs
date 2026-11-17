//! `lexebot run` as a service starts it: the binary's own exit status.

use std::{fs, path::Path, process::Output};

/// With no home in its state directory, as after the account's deletion,
/// `lexebot run` exits 0, saying why, so that its service doesn't start it
/// again. A home it can't read exits non-zero, for the service to try
/// again.
#[test]
fn run_with_no_home_exits_cleanly() {
    // Under /tmp, as a machine home's socket path must be short.
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let state_dir = temp.path().join("state");

    let ran = run(temp.path(), &state_dir);
    let stderr = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "{stderr}");
    let none = format!("No home at {}", state_dir.display());
    assert!(stderr.contains(&none), "{stderr}");

    fs::create_dir(&state_dir).unwrap();
    fs::write(state_dir.join("config.json"), "{").unwrap();
    let ran = run(temp.path(), &state_dir);
    let stderr = String::from_utf8_lossy(&ran.stderr);
    assert_eq!(ran.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("Malformed config"), "{stderr}");
}

/// `lexebot run` on `state_dir`, as a user whose home directory is `home`.
fn run(home: &Path, state_dir: &Path) -> Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_lexebot"))
        .arg("--state-dir")
        .arg(state_dir)
        .arg("run")
        .env("HOME", home)
        .env_remove("CREDENTIALS_DIRECTORY")
        .output()
        .unwrap()
}
