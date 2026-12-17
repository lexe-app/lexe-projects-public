//! The `lexe-cloud` binary's commands that need no host.

use std::{
    fs,
    io::Write,
    net,
    path::Path,
    process::{Command, Stdio},
    thread,
};

use axum::{Router, routing::post};

const BIN: &str = env!("CARGO_BIN_EXE_lexe-cloud");
/// The account of the root secret `01` 32 times.
const USER_PK_01: &str =
    "df27f7b5667ca2ef3278a928c03807bb5e2827d3aa509d0a596e4378b65933a4\n";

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
    assert_eq!(run(&["pubkey", file]), USER_PK_01);
}

/// The binary, with its home, config and cache under `config`, and none of
/// the variables that name a step's site, root secret or policy.
fn lexe_cloud(config: &Path) -> Command {
    let mut command = Command::new(BIN);
    command.env("HOME", config);
    command.env("XDG_CONFIG_HOME", config);
    command.env("XDG_CACHE_HOME", config.join("cache"));
    for var in [
        "LEXE_CLOUD_URL",
        "LEXE_CLOUD_ROOT_SECRET_FILE",
        "LEXE_CLOUD_LOG_POLICY",
    ] {
        command.env_remove(var);
    }
    command
}

/// Runs `command`, given `stdin`: whether it succeeded, its stdout and its
/// stderr.
fn output(mut command: Command, stdin: &str) -> (bool, String, String) {
    let piped = Stdio::piped;
    let mut child = command
        .stdin(piped())
        .stdout(piped())
        .stderr(piped())
        .spawn()
        .unwrap();
    // A command that fails early may not read it.
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    let output = child.wait_with_output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (
        output.status.success(),
        text(output.stdout),
        text(output.stderr),
    )
}

/// A fake lexe.cloud at a loopback address, which signs any account in:
/// its address, as `host:port`.
fn fake_site() -> String {
    let listener = net::TcpListener::bind("127.0.0.1:0").unwrap();
    let site = listener.local_addr().unwrap().to_string();
    listener.set_nonblocking(true).unwrap();
    let token = || async { r#"{"token":"t","expires_at":4000000000}"# };
    let router = Router::new().route("/api/v1/auth", post(token));
    thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            axum::serve(listener, router).await.unwrap();
        });
    });
    site
}

/// `login` signs in to its site, keeps a root secret given on stdin for it,
/// says whether it had it already, refuses another unless told to replace
/// it, and never prints one; `logout` removes it, and says whether there was
/// one.
#[test]
fn login_keeps_a_sites_root_secret_and_logout_removes_it() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path();
    let site = fake_site();
    let url = format!("http://{site}");
    let path = config.join(format!("lexe-cloud/{site}/root-secret"));
    let kept = || fs::read_to_string(&path).unwrap();
    let (one, two) = ("01".repeat(32), "02".repeat(32));
    let call = |name: &str, args: &[&str], stdin: &str| {
        let mut command = lexe_cloud(config);
        command.arg(name).args(["--url", &url]).args(args);
        let (ok, stdout, stderr) = output(command, stdin);
        for secret in [&one, &two] {
            let printed = stdout.contains(secret) || stderr.contains(secret);
            assert!(!printed, "{name} {args:?} printed a root secret");
        }
        (ok, stdout, stderr)
    };

    let (ok, stdout, stderr) = call("login", &[], &format!("  {one}\n"));
    assert!(ok, "{stderr}");
    assert!(stderr.starts_with(&format!("Signed in to {site}\n")));
    assert_eq!(stdout, USER_PK_01);
    assert_eq!(kept(), format!("{one}\n"));
    let ping = format!("`lexe-cloud browser ping --url {url}`");
    assert!(stderr.contains(&ping), "{stderr}");

    let (ok, stdout, stderr) = call("login", &[], &one);
    assert!(ok && stderr.contains("holds this root secret already"));
    assert_eq!(stdout, USER_PK_01);

    let (ok, _, stderr) = call("login", &[], &two);
    let replace = format!("`lexe-cloud login --replace --url {url}`");
    assert!(!ok && stderr.contains(&replace), "{stderr}");
    assert_eq!(kept(), format!("{one}\n"));
    let (ok, _, stderr) = call("login", &["--replace"], &two);
    assert!(ok && stderr.contains("Replaced"), "{stderr}");
    assert_eq!(kept(), format!("{two}\n"));

    let (ok, _, stderr) = call("login", &[], &format!("{}xy", &one[..62]));
    assert!(!ok && stderr.contains("other than 0-9 and a-f"), "{stderr}");
    assert!(!stderr.contains("xy"), "{stderr}");
    assert_eq!(kept(), format!("{two}\n"));

    let (ok, stdout, _) = call("logout", &[], "");
    assert!(ok && stdout.starts_with("Removed"), "{stdout}");
    assert!(!path.exists());
    let (ok, stdout, _) = call("logout", &[], "");
    assert!(
        ok && stdout.starts_with("There was no root secret"),
        "{stdout}"
    );
}

/// A step without a root secret names the file `login` keeps it in, and how
/// to run `login` for its site; one at a URL that isn't one of lexe.cloud's
/// own needs a policy. Neither reaches the network.
#[test]
fn a_step_says_what_it_lacks() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path();
    let ping = |args: &[&str]| {
        let mut command = lexe_cloud(config);
        command.args(["browser", "ping"]).args(args);
        let (ok, _, stderr) = output(command, "");
        assert!(!ok, "{args:?}");
        stderr
    };

    let stderr = ping(&[]);
    let path = config.join("lexe-cloud/app.lexe.cloud/root-secret");
    let path = path.display().to_string();
    assert!(stderr.contains(&path), "{stderr}");
    assert!(stderr.contains("run `lexe-cloud login` "), "{stderr}");
    let stderr = ping(&["--url", "https://staging.lexe.cloud"]);
    let login = "run `lexe-cloud login --url https://staging.lexe.cloud` ";
    assert!(stderr.contains(login), "{stderr}");

    // The apex is the landing page's, not lexe.cloud's API.
    let file = config.join("r.hex");
    fs::write(&file, "01".repeat(32)).unwrap();
    let file = file.to_str().unwrap();
    let stderr =
        ping(&["--url", "https://lexe.cloud", "--root-secret-file", file]);
    let none = "https://lexe.cloud has no built-in policy";
    assert!(stderr.contains(none), "{stderr}");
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
