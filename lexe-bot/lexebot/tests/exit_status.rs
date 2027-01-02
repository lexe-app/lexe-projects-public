//! The `lexebot` binary's own exit status, as its service or a script sees
//! it.

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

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

/// A tenant service without `LEXE_BOT_PROVIDER_URL`, which its host's image
/// sets, doesn't start, though its config names a provider. So it is too
/// without `LEXE_CLOUD_TENANT_ADDR`, or with it empty, as when its host
/// gives it no container.
#[test]
fn a_tenant_service_needs_its_provider() {
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let credentials = temp.path().join("credentials");
    fs::create_dir(&credentials).unwrap();
    fs::write(credentials.join("secret"), "ab".repeat(32)).unwrap();
    let config = config(Some("http://127.0.0.1:8080/v1"));
    fs::write(credentials.join("config"), config).unwrap();

    for addr in [Some("127.0.0.1"), Some(""), None] {
        let mut run = command(temp.path(), &temp.path().join("state"), "run");
        run.env("CREDENTIALS_DIRECTORY", &credentials);
        if let Some(addr) = addr {
            run.env("LEXE_CLOUD_TENANT_ADDR", addr);
        }
        let ran = run.output().unwrap();
        let stderr = String::from_utf8_lossy(&ran.stderr);
        assert_eq!(ran.status.code(), Some(1), "{addr:?}: {stderr}");
        let said = "A tenant service needs LEXE_BOT_PROVIDER_URL";
        assert!(stderr.contains(said), "{addr:?}: {stderr}");
    }
}

/// A tenant service whose `LEXE_BOT_OUTSIDE_ROUTE` is neither `open` nor unset
/// doesn't start.
#[test]
fn a_tenant_service_refuses_an_unknown_outside_route() {
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let ran = command(temp.path(), &temp.path().join("state"), "run")
        .env("CREDENTIALS_DIRECTORY", temp.path())
        .env("LEXE_BOT_PROVIDER_URL", "http://127.0.0.1:7445/v1")
        .env("LEXE_BOT_OUTSIDE_ROUTE", "true")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&ran.stderr);
    assert_eq!(ran.status.code(), Some(1), "{stderr}");
    let said = "LEXE_BOT_OUTSIDE_ROUTE is neither `open` nor unset";
    assert!(stderr.contains(said), "{stderr}");
}

/// A machine home doesn't read `LEXE_BOT_OUTSIDE_ROUTE`, so that a wrong
/// value doesn't stop it.
#[test]
fn a_machine_home_ignores_the_outside_route() {
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let state_dir = temp.path().join("state");
    let ran = command(temp.path(), &state_dir, "run")
        .env("LEXE_BOT_OUTSIDE_ROUTE", "true")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "{stderr}");
    let none = format!("No home at {}", state_dir.display());
    assert!(stderr.contains(&none), "{stderr}");
}

/// A machine home doesn't read `LEXE_BOT_PROVIDER_URL`: without a provider in
/// its config, it doesn't start, though the variable names one.
#[test]
fn a_machine_home_ignores_the_provider_variable() {
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let state_dir = temp.path().join("state");
    fs::create_dir(&state_dir).unwrap();
    fs::write(state_dir.join(MachineFiles::CONFIG), config(None)).unwrap();

    let ran = command(temp.path(), &state_dir, "run")
        .env("LEXE_BOT_PROVIDER_URL", "http://127.0.0.1:7445/v1")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&ran.stderr);
    assert_eq!(ran.status.code(), Some(1), "{stderr}");
    let said = "config names no provider_url, which a machine home needs";
    assert!(stderr.contains(said), "{stderr}");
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

/// A home's config, which names `provider_url`, if given.
fn config(provider_url: Option<&str>) -> String {
    let mut config = serde_json::json!({
        "backend_url": "https://app.lexe.bot",
        "home": "01".repeat(16),
        "account": 1_234_567_894,
        "account_pk": "02".repeat(32),
    });
    if let Some(url) = provider_url {
        config["provider_url"] = url.into();
    }
    config.to_string()
}

/// [`command`], run to its end.
fn lexebot(home: &Path, state_dir: &Path, command: &str) -> Output {
    self::command(home, state_dir, command).output().unwrap()
}

/// `lexebot <command>` on `state_dir`, as a user whose home directory is
/// `home`, where it finds no service installed, and not as a tenant service.
fn command(home: &Path, state_dir: &Path, command: &str) -> Command {
    let mut lexebot = Command::new(env!("CARGO_BIN_EXE_lexebot"));
    lexebot
        .arg("--state-dir")
        .arg(state_dir)
        .arg(command)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("CREDENTIALS_DIRECTORY")
        .env_remove("LEXE_CLOUD_TENANT_ADDR")
        .env_remove("LEXE_BOT_OUTSIDE_ROUTE")
        .env_remove("LEXE_BOT_PROVIDER_URL");
    lexebot
}
