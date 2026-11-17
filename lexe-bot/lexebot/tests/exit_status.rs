//! The `lexebot` binary's own exit status, as its service or a script sees
//! it.

use std::{fs, path::Path, process::Output};

use lexebot::start::MachineFiles;

/// With no home in its state directory, as after the account's deletion,
/// `lexebot run` exits 0, saying why, so that its service doesn't start it
/// again. A home it can't read exits non-zero, for the service to try
/// again.
#[test]
fn run_with_no_home_exits_cleanly() {
    // Under /tmp, as a machine home's socket path must be short.
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let state_dir = temp.path().join("state");

    let ran = lexebot(temp.path(), &state_dir, "run");
    let stderr = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "{stderr}");
    let none = format!("No home at {}", state_dir.display());
    assert!(stderr.contains(&none), "{stderr}");

    fs::create_dir(&state_dir).unwrap();
    fs::write(state_dir.join(MachineFiles::CONFIG), "{").unwrap();
    let ran = lexebot(temp.path(), &state_dir, "run");
    let stderr = String::from_utf8_lossy(&ran.stderr);
    assert_eq!(ran.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("Malformed config"), "{stderr}");
}

/// `lexebot logout` where a home was forgotten as its account was deleted,
/// which leaves its service, says so and names the command that removes the
/// service, which it leaves. It exits 1, as it logged nothing out and the
/// service is still to remove. Once `lexebot uninstall` has removed it,
/// logout says only that there is no home.
#[test]
fn logout_after_deletion_names_uninstall() {
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let state_dir = temp.path().join("state");
    let shown = state_dir.display();
    // What a home forgotten as its account was deleted leaves.
    let service_files = [
        (MachineFiles::SERVICE, "lexebot\n"),
        (MachineFiles::LOG, ""),
        (MachineFiles::RUN_LOCK, ""),
    ];
    fs::create_dir(&state_dir).unwrap();
    for (name, text) in service_files {
        fs::write(state_dir.join(name), text).unwrap();
    }

    let ran = lexebot(temp.path(), &state_dir, "logout");
    let stderr = String::from_utf8_lossy(&ran.stderr);
    assert_eq!(ran.status.code(), Some(1), "{stderr}");
    let said = format!(
        "No home at {shown}: its account was deleted, or its files were \
         removed; `lexebot uninstall` removes its service"
    );
    assert!(stderr.contains(&said), "{stderr}");
    for (name, _) in service_files {
        assert!(state_dir.join(name).exists(), "{name}");
    }

    let ran = lexebot(temp.path(), &state_dir, "uninstall");
    let stderr = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "{stderr}");
    assert!(!state_dir.join(MachineFiles::SERVICE).exists());
    let ran = lexebot(temp.path(), &state_dir, "logout");
    let stderr = String::from_utf8_lossy(&ran.stderr);
    assert_eq!(ran.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains(&format!("No home at {shown}")), "{stderr}");
    assert!(!stderr.contains("uninstall"), "{stderr}");
}

/// `lexebot <command>` on `state_dir`, as a user whose home directory is
/// `home`, where it finds no service installed.
fn lexebot(home: &Path, state_dir: &Path, command: &str) -> Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_lexebot"))
        .arg("--state-dir")
        .arg(state_dir)
        .arg(command)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("CREDENTIALS_DIRECTORY")
        .output()
        .unwrap()
}
