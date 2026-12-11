//! `lexebot update`, and a machine home's update of itself, in a layout in a
//! temporary directory, from a server on loopback that serves releases
//! signed with a test key.

use std::{
    collections::HashMap,
    fs, future,
    io::Read,
    os::unix::{
        fs::{PermissionsExt, symlink},
        io::AsRawFd,
        net::UnixStream,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process, ptr,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use flate2::{Compression, write::GzEncoder};
use lexe_bot_agent::test_utils::ScriptedHarness;
use lexe_bot_core::{
    deploy::Deployment,
    ids::HomeId,
    log::HomeKind,
    release::{Commit, Manifest, Release, ReleaseFile, SignedManifest, System},
    session::{ToClient, ToHome},
};
use lexe_byte_array::ByteArray;
use lexe_crypto::ed25519;
use lexe_sha256::sha256;
use reqwest::Url;
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::{mpsc, oneshot},
};

use super::{PATIENCE, World, before_end, chat_id, say};
use crate::{
    cli::{Connection, Waiting},
    home::Home,
    hub::{Hub, Outbound},
    local::ToCli,
    run::{Exit, Running},
    start::{MachineFiles, Place},
    test_utils::{Account, backend::Epochs},
    update::{self, Found, Layout, Outcome, Restart, Update},
};

/// A server on loopback of what [`Self::serve`] gives it.
struct Server {
    origin: Url,
    /// By path: a body, and how many of its bytes are sent before the
    /// connection closes.
    served: Arc<Mutex<HashMap<String, (Vec<u8>, usize)>>>,
    /// Each request's path, in order.
    asked: Arc<Mutex<Vec<String>>>,
}

/// An installed release, and an update of it from a [`Server`].
struct Fixture {
    dir: TempDir,
    server: Server,
    key: ed25519::KeyPair,
    update: Arc<Update>,
}

/// An entry of a tarball, written as given, so that one may escape.
enum Entry<'a> {
    Dir(&'a str),
    File(&'a str, &'a [u8]),
    Link(&'a str, &'a str),
}

impl Server {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let origin = Url::parse(&format!("http://{address}")).unwrap();
        let served = Arc::new(Mutex::new(HashMap::new()));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (files, log) = (served.clone(), asked.clone());
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                tokio::spawn(Self::answer(stream, files.clone(), log.clone()));
            }
        });
        Self {
            origin,
            served,
            asked,
        }
    }

    /// How many requests asked for `path`.
    fn asked(&self, path: &str) -> usize {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|asked| *asked == path).count()
    }

    /// Serves `body` at `path`, sending only its first `sent` bytes, though
    /// its length is all of it.
    fn serve(&self, path: &str, body: Vec<u8>, sent: usize) {
        self.served
            .lock()
            .unwrap()
            .insert(path.to_owned(), (body, sent));
    }

    /// Answers one request on `stream`, then closes it.
    async fn answer(
        mut stream: tokio::net::TcpStream,
        served: Arc<Mutex<HashMap<String, (Vec<u8>, usize)>>>,
        asked: Arc<Mutex<Vec<String>>>,
    ) {
        let mut request = Vec::new();
        let mut buf = [0; 1024];
        while !request.ends_with(b"\r\n\r\n") {
            match stream.read(&mut buf).await {
                Ok(0) | Err(_) => return,
                Ok(n) => request.extend_from_slice(&buf[..n]),
            }
        }
        let request = String::from_utf8_lossy(&request);
        let path = request.split(' ').nth(1).unwrap_or_default();
        asked.lock().unwrap().push(path.to_owned());
        let found = served.lock().unwrap().get(path).cloned();
        let response = match found {
            Some((body, sent)) => {
                let len = body.len();
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n\
                     Connection: close\r\n\r\n"
                );
                [head.as_bytes(), &body[..sent]].concat()
            }
            None => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\
                      Connection: close\r\n\r\n"
                .to_vec(),
        };
        let _ = stream.write_all(&response).await;
        let _ = stream.shutdown().await;
    }
}

impl Fixture {
    /// What [`this`]'s binary holds.
    const THIS_BINARY: &[u8] = b"#!/bin/sh\necho old\n";

    /// Release [`this`] installed as the installer installs it, beside an
    /// older release's directory and one of the user's.
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout {
            releases: dir.path().join("share/lexebot"),
            link: dir.path().join("bin/lexebot"),
        };
        let this = this();
        let binary = layout.binary(&this.name());
        fs::create_dir_all(binary.parent().unwrap()).unwrap();
        fs::write(&binary, Self::THIS_BINARY).unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o755))
            .unwrap();
        fs::create_dir_all(layout.link.parent().unwrap()).unwrap();
        symlink(&binary, &layout.link).unwrap();
        fs::create_dir_all(layout.releases.join("0.0.9-bbbbbbbbbbbb")).unwrap();
        fs::create_dir_all(layout.releases.join("notes")).unwrap();

        let server = Server::start().await;
        let key = ed25519::KeyPair::from_seed(&[9; 32]);
        let update = Arc::new(Update {
            origin: server.origin.clone(),
            deployment: Deployment::Staging,
            keys: vec![*key.public_key()],
            this,
            system: System::LinuxX86_64,
            layout,
        });
        Self {
            dir,
            server,
            key,
            update,
        }
    }

    /// Serves `tarball` as `release`'s file for this system, sending only
    /// its first `sent` bytes, and returns its entry in a manifest.
    fn serve(
        &self,
        release: &Release,
        tarball: Vec<u8>,
        sent: usize,
    ) -> ReleaseFile {
        let url = self.tarball_url(release);
        let file = ReleaseFile {
            system: self.update.system.to_string(),
            url: url.clone(),
            sha256: sha256::digest(&tarball),
            size: tarball.len() as u64,
        };
        self.server
            .serve(&format!("/releases/{url}"), tarball, sent);
        file
    }

    /// `release`'s tarball's URL for this system, relative to the releases.
    fn tarball_url(&self, release: &Release) -> String {
        let system = self.update.system;
        format!("{}/lexebot-{system}.tar.gz", release.name())
    }

    /// How many times `release`'s tarball was downloaded.
    fn downloads(&self, release: &Release) -> usize {
        let url = self.tarball_url(release);
        self.server.asked(&format!("/releases/{url}"))
    }

    /// Publishes `release` with `file`, signed with `key`.
    fn publish(
        &self,
        release: &Release,
        file: ReleaseFile,
        key: &ed25519::KeyPair,
    ) {
        let manifest = Manifest {
            product: Manifest::PRODUCT.to_owned(),
            deployment: Deployment::Staging,
            release: release.clone(),
            files: vec![file],
        };
        let signed = SignedManifest::sign(&manifest, &[key]);
        let json = serde_json::to_vec(&signed).unwrap();
        let len = json.len();
        self.server.serve("/releases/latest.json", json, len);
    }

    /// Publishes `release` with a good tarball.
    fn publish_good(&self, release: &Release) {
        self.publish_binary(release, &binary(release));
    }

    /// Publishes `release` with a good tarball whose binary is `binary`.
    fn publish_binary(&self, release: &Release, binary: &[u8]) {
        let tarball = tarball(&good_entries(binary));
        let len = tarball.len();
        let file = self.serve(release, tarball, len);
        self.publish(release, file, &self.key);
    }

    /// Runs the update, which mustn't restart the service.
    async fn run_unrestarted(&self) -> anyhow::Result<Outcome> {
        self.update.run(|| panic!("It restarted the service")).await
    }

    /// The link's target.
    fn linked(&self) -> PathBuf {
        fs::read_link(&self.update.layout.link).unwrap()
    }

    /// The release directories' names, and the user's, sorted.
    fn dirs(&self) -> Vec<String> {
        let mut dirs = fs::read_dir(&self.update.layout.releases)
            .unwrap()
            .map(Result::unwrap)
            .filter(|entry| entry.file_type().unwrap().is_dir())
            .map(|entry| entry.file_name().into_string().unwrap())
            .filter(|name| !name.starts_with('.'))
            .collect::<Vec<_>>();
        dirs.sort();
        dirs
    }

    /// Asserts that the update left the install as it was, with nothing of
    /// its own beside it.
    fn assert_untouched(&self) {
        let layout = &self.update.layout;
        let binary = layout.binary(&this().name());
        assert_eq!(self.linked(), binary);
        assert_eq!(fs::read(&binary).unwrap(), Self::THIS_BINARY);
        let dirs = ["0.0.9-bbbbbbbbbbbb", "0.1.0-aaaaaaaaaaaa", "notes"];
        assert_eq!(self.dirs(), dirs);
        self.assert_clean();
    }

    /// Asserts that the update left nothing of its own but its lock.
    fn assert_clean(&self) {
        let layout = &self.update.layout;
        for leftover in [
            layout.releases.join(".download"),
            layout.releases.join(".unpack"),
            layout.link.with_file_name(".lexebot.update"),
        ] {
            assert!(fs::symlink_metadata(&leftover).is_err(), "{leftover:?}");
        }
    }

    /// Holds the lock that one update at a time takes, as another update
    /// would, until it is dropped. A child forked elsewhere in the process
    /// while an update here held the lock keeps it held until the child
    /// execs, so this waits that out, up to [`PATIENCE`].
    async fn another_update(&self) -> fs::File {
        let path = self.update.layout.releases.join(".update.lock");
        let lock = fs::File::create(&path).unwrap();
        let deadline = tokio::time::Instant::now() + PATIENCE;
        loop {
            match lock.try_lock() {
                Ok(()) => return lock,
                Err(fs::TryLockError::WouldBlock)
                    if tokio::time::Instant::now() < deadline =>
                    tokio::time::sleep(Duration::from_millis(1)).await,
                Err(e) => panic!("Failed to lock {path:?}: {e:?}"),
            }
        }
    }
}

/// The release installed.
fn this() -> Release {
    release("0.1.0", 0xaa, 100)
}

fn release(version: &str, commit: u8, built: u64) -> Release {
    Release {
        version: version.parse().unwrap(),
        commit: Commit::from_array([commit; 20]),
        built,
    }
}

/// `release`'s binary, which answers `--version` as `lexebot` does.
fn binary(release: &Release) -> Vec<u8> {
    let name = release.name();
    format!("#!/bin/sh\necho 'lexebot {name}'\n").into_bytes()
}

/// A release's tarball's entries, as its build packs them, with `binary`.
fn good_entries(binary: &[u8]) -> Vec<Entry<'_>> {
    vec![
        Entry::Dir("lexebot/"),
        Entry::Dir("lexebot/bin/"),
        Entry::File("lexebot/bin/lexebot", binary),
        Entry::File("lexebot/LICENSE.md", b"License\n"),
    ]
}

/// `entries`, gzipped, with each path and link written as given.
fn tarball(entries: &[Entry<'_>]) -> Vec<u8> {
    let gz = GzEncoder::new(Vec::new(), Compression::default());
    let mut builder = tar::Builder::new(gz);
    for entry in entries {
        let (path, kind, data, link) = match *entry {
            Entry::Dir(path) => (path, tar::EntryType::Directory, &[][..], ""),
            Entry::File(path, data) =>
                (path, tar::EntryType::Regular, data, ""),
            Entry::Link(path, link) =>
                (path, tar::EntryType::Symlink, &[][..], link),
        };
        // `Header::set_path` refuses a path that escapes, which this needs.
        let mut header = tar::Header::new_gnu();
        let old = header.as_old_mut();
        old.name[..path.len()].copy_from_slice(path.as_bytes());
        old.linkname[..link.len()].copy_from_slice(link.as_bytes());
        header.set_entry_type(kind);
        header.set_mode(0o755);
        header.set_size(data.len() as u64);
        header.set_cksum();
        builder.append(&header, data).unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap()
}

/// A newer release installs, and the link moves to it before the service
/// restarts. The previous release's directory stays, and older ones go.
#[tokio::test]
async fn newer_installs() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    fixture.publish_good(&newer);

    let layout = &fixture.update.layout;
    let installed = layout.binary(&newer.name());
    let restart = || {
        assert_eq!(fixture.linked(), installed);
        Ok(Restart::Restarted)
    };
    let outcome = fixture.update.run(restart).await.unwrap();
    assert_eq!(outcome, Outcome::Updated(newer.clone(), Restart::Restarted));

    assert_eq!(fs::read(&layout.link).unwrap(), binary(&newer));
    let mode = fs::metadata(&installed).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
    let dirs = ["0.1.0-aaaaaaaaaaaa", "0.1.0-cccccccccccc", "notes"];
    assert_eq!(fixture.dirs(), dirs);
    fixture.assert_clean();
}

/// The latest release, or an older one, installs nothing. One of this
/// one's name is this one, whatever its `built`.
#[tokio::test]
async fn same_and_older_refuse() {
    let fixture = Fixture::new().await;
    for built in [99, 100, 200] {
        fixture.publish_good(&Release { built, ..this() });
        let outcome = fixture.run_unrestarted().await.unwrap();
        assert_eq!(outcome, Outcome::Latest, "{built}");
        fixture.assert_untouched();
    }

    for older in [release("0.1.0", 0xbb, 99), release("0.0.9", 0xbb, 900)] {
        fixture.publish_good(&older);
        let outcome = fixture.run_unrestarted().await.unwrap();
        assert_eq!(outcome, Outcome::Older(older));
        fixture.assert_untouched();
    }
}

/// A download other than its manifest says, or a manifest that doesn't
/// verify or has no file for this system, installs nothing.
#[tokio::test]
async fn bad_downloads_refuse() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    let good = tarball(&good_entries(&binary(&newer)));
    let len = good.len();
    let file = fixture.serve(&newer, good.clone(), len);

    let mut wrong_hash = file.clone();
    wrong_hash.sha256 = sha256::digest(b"another tarball");
    let mut shorter = file.clone();
    shorter.size -= 1;
    let mut longer = file.clone();
    longer.size += 1;
    let mut http = file.clone();
    http.url = format!("{}releases/{}", fixture.server.origin, file.url);
    let mut other_system = file.clone();
    other_system.system = System::MacosAarch64.to_string();

    let other_key = ed25519::KeyPair::from_seed(&[10; 32]);
    let cases = [
        (wrong_hash, &fixture.key, "not its manifest's"),
        (shorter, &fixture.key, "longer than its manifest's"),
        (longer, &fixture.key, "ended at"),
        (http, &fixture.key, "isn't https:"),
        (other_system, &fixture.key, "has none for linux-x86_64"),
        (file.clone(), &other_key, "No signature on it verifies"),
    ];
    for (file, key, expected) in cases {
        fixture.publish(&newer, file, key);
        let error = fixture.run_unrestarted().await.unwrap_err();
        let error = format!("{error:#}");
        assert!(error.contains(expected), "{error}");
        fixture.assert_untouched();
    }

    // Truncated: its length says all of it, but half comes.
    let truncated = fixture.serve(&newer, good, len / 2);
    fixture.publish(&newer, truncated, &fixture.key);
    let error = fixture.run_unrestarted().await.unwrap_err();
    assert!(
        format!("{error:#}").contains("Failed to download"),
        "{error:#}"
    );
    fixture.assert_untouched();
}

/// A manifest that doesn't parse installs nothing, and its error quotes
/// none of it, as nothing has signed it.
#[tokio::test]
async fn a_malformed_manifest_isnt_quoted() {
    let fixture = Fixture::new().await;
    let json = br#"{"manifest":"","signatures":"marker-5b1c"}"#.to_vec();
    let len = json.len();
    fixture.server.serve("/releases/latest.json", json, len);
    let error = fixture.run_unrestarted().await.unwrap_err();
    let error = format!("{error:#}");
    assert!(error.contains("isn't a signed manifest"), "{error}");
    assert!(!error.contains("marker-5b1c"), "{error}");
    fixture.assert_untouched();
}

/// A tarball with an entry that would land outside its directory installs
/// nothing, and writes nothing there.
#[tokio::test]
async fn escaping_entries_refuse() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    let absolute = fixture.dir.path().join("absolute");
    let escaping = [
        Entry::File("../escaped", b"out"),
        Entry::File(absolute.to_str().unwrap(), b"out"),
        Entry::Link("lexebot/out", "../../../.."),
        Entry::Link("lexebot/etc", "/etc"),
    ];
    let binary = binary(&newer);
    for entry in escaping {
        let mut entries = good_entries(&binary);
        entries.insert(1, entry);
        let tarball = tarball(&entries);
        let len = tarball.len();
        let file = fixture.serve(&newer, tarball, len);
        fixture.publish(&newer, file, &fixture.key);

        let error = fixture.run_unrestarted().await.unwrap_err();
        let error = format!("{error:#}");
        let refused = error.contains("would land outside its directory")
            || error.contains("neither a file nor a directory");
        assert!(refused, "{error}");
        fixture.assert_untouched();
        let releases = &fixture.update.layout.releases;
        assert!(!releases.join("escaped").exists());
        assert!(!absolute.exists());
    }
}

/// A failed restart leaves the link on the new release, and says how to
/// start it.
#[tokio::test]
async fn failed_restart() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    fixture.publish_good(&newer);

    let restart = || Err(anyhow::anyhow!("launchctl failed"));
    let error = fixture.update.run(restart).await.unwrap_err();
    let error = format!("{error:#}");
    assert!(error.contains("updated to 0.1.0-cccccccccccc"), "{error}");
    assert!(error.contains("start it with `lexebot install`"), "{error}");
    assert!(error.contains("launchctl failed"), "{error}");

    let layout = &fixture.update.layout;
    assert_eq!(fixture.linked(), layout.binary(&newer.name()));
    assert_eq!(fs::read(&layout.link).unwrap(), binary(&newer));
    fixture.assert_clean();
}

/// An update after one that stopped half way removes what that one left,
/// and installs.
#[tokio::test]
async fn half_finished_cleans_up() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    fixture.publish_good(&newer);

    let layout = &fixture.update.layout;
    fs::write(layout.releases.join(".download"), b"half").unwrap();
    fs::create_dir_all(layout.releases.join(".unpack/lexebot")).unwrap();
    let new_link = layout.link.with_file_name(".lexebot.update");
    symlink(Path::new("nowhere"), new_link).unwrap();

    let outcome = fixture.update.run(|| Ok(Restart::NoService)).await;
    let updated = Outcome::Updated(newer.clone(), Restart::NoService);
    assert_eq!(outcome.unwrap(), updated);
    assert_eq!(fixture.linked(), layout.binary(&newer.name()));
    fixture.assert_clean();
}

/// The layout runs a binary only if it is the release's, and the link
/// points to it.
#[tokio::test]
async fn layout_runs() {
    let fixture = Fixture::new().await;
    let layout = &fixture.update.layout;
    let name = this().name();
    let binary = layout.binary(&name);
    assert!(layout.runs(&binary, &name));
    assert!(layout.runs(&layout.link, &name));
    assert!(!layout.runs(&binary, "0.0.9-bbbbbbbbbbbb"));
    assert!(!layout.runs(&fixture.dir.path().join("lexebot"), &name));

    // A copy at the link's place isn't the installer's.
    fs::remove_file(&layout.link).unwrap();
    fs::copy(&binary, &layout.link).unwrap();
    assert!(!layout.runs(&binary, &name));
}

/// An update is from the home's deployment, or with no home, from the one
/// whose origin the installer recorded, as a home of it would be.
#[test]
fn deployment_of_home_or_installer() {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout {
        releases: dir.path().join("share/lexebot"),
        link: dir.path().join("bin/lexebot"),
    };
    fs::create_dir_all(&layout.releases).unwrap();
    let state_dir = dir.path().join("state");
    let deployment = || layout.deployment(&state_dir);
    let refusal = || format!("{:#}", deployment().unwrap_err());
    let record = |origin: &str| {
        let path = layout.releases.join("origin");
        fs::write(path, format!("{origin}\n")).unwrap();
    };
    let home_at = |backend_url: &str| {
        let config =
            Account::new().config(backend_url, HomeId::from_array([1; 16]));
        fs::create_dir_all(&state_dir).unwrap();
        let json = serde_json::to_vec(&config).unwrap();
        fs::write(state_dir.join(MachineFiles::CONFIG), json).unwrap();
    };
    let staging = Deployment::Staging.origins().backend;
    let prod = Deployment::Prod.origins().backend;

    // Neither a home nor a record.
    let state = state_dir.display();
    let expected = format!(
        "No home at {state}, nor a record of where lexebot was installed \
         from: install it again, or `lexebot login` first"
    );
    assert_eq!(refusal(), expected);

    // A record of an origin that publishes no release.
    record("https://example.com");
    let expected = "lexebot was installed from https://example.com, which \
                    publishes no release of it: install it again, or \
                    `lexebot login` first";
    assert_eq!(refusal(), expected);

    // A record of a deployment's origin, as a home of it.
    record(staging);
    assert_eq!(deployment().unwrap(), Deployment::Staging);
    home_at(staging);
    assert_eq!(deployment().unwrap(), Deployment::Staging);

    // A home wins over the record.
    home_at(prod);
    assert_eq!(deployment().unwrap(), Deployment::Prod);
}

/// Unless given a backend, `lexebot login` logs in to the backend of the
/// deployment whose origin was recorded, as the deployment names it, and
/// refuses a record of any other origin.
#[test]
fn login_takes_only_an_installed_deployments_backend() {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout {
        releases: dir.path().to_owned(),
        link: dir.path().join("lexebot"),
    };
    let record = |origin: &str| {
        let path = layout.releases.join("origin");
        fs::write(path, format!("{origin}\n")).unwrap();
    };
    let refusal = || format!("{:#}", layout.installed_backend().unwrap_err());

    // No record.
    let expected = "No record says where lexebot was installed from, so name \
                    lexe.bot's backend with --backend";
    assert_eq!(refusal(), expected);

    // A record of another HTTPS origin.
    record("https://example.com");
    let expected = "lexebot was installed from https://example.com, which is \
                    no deployment of lexe.bot, so name lexe.bot's backend \
                    with --backend";
    assert_eq!(refusal(), expected);

    // A deployment's origin, as the installer records it, or with another
    // case and a slash: the deployment's own backend.
    for deployment in Deployment::ALL {
        let backend = deployment.origins().backend;
        record(backend);
        assert_eq!(layout.installed_backend().unwrap(), backend);
        record(&format!("{}/", backend.to_uppercase()));
        assert_eq!(layout.installed_backend().unwrap(), backend);
    }
}

/// With no home, an update restarts no service.
#[test]
fn no_home_restarts_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("lexebot");
    let restart = update::restart(dir.path(), None, &link).unwrap();
    assert_eq!(restart, Restart::NoHome);
}

/// An update records its deployment's origin unless the record names it
/// already, so that once no home is there, an update finds the deployment.
#[tokio::test]
async fn an_update_records_its_origin() {
    let fixture = Fixture::new().await;
    fixture.publish_good(&this());
    let layout = &fixture.update.layout;
    let path = layout.releases.join("origin");
    let recorded = || fs::read_to_string(&path).unwrap();
    let staging = format!("{}\n", Deployment::Staging.origins().backend);

    // Missing.
    assert_eq!(fixture.run_unrestarted().await.unwrap(), Outcome::Latest);
    assert_eq!(recorded(), staging);

    // Of another deployment.
    let prod = format!("{}\n", Deployment::Prod.origins().backend);
    fs::write(&path, prod).unwrap();
    assert_eq!(fixture.run_unrestarted().await.unwrap(), Outcome::Latest);
    assert_eq!(recorded(), staging);

    // Of the same, written otherwise, which stays.
    let same = "https://staging.lexe.bot:443/\n";
    fs::write(&path, same).unwrap();
    assert_eq!(fixture.run_unrestarted().await.unwrap(), Outcome::Latest);
    assert_eq!(recorded(), same);

    // With no home, an update finds it.
    let state_dir = fixture.dir.path().join("state");
    assert_eq!(layout.deployment(&state_dir).unwrap(), Deployment::Staging);

    // Failing to record it fails no update.
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert_eq!(fixture.run_unrestarted().await.unwrap(), Outcome::Latest);
}

/// A stage of a newer release puts it in its directory, which only it and
/// this release's keep, and leaves the link on this one.
#[tokio::test]
async fn a_stage_leaves_the_link() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    fixture.publish_good(&newer);

    let found = fixture.update.stage().await.unwrap();
    assert_eq!(found, Found::Staged(newer.clone()));
    let layout = &fixture.update.layout;
    assert_eq!(fixture.linked(), layout.binary(&this().name()));
    let staged = fs::read(layout.binary(&newer.name())).unwrap();
    assert_eq!(staged, binary(&newer));
    let dirs = ["0.1.0-aaaaaaaaaaaa", "0.1.0-cccccccccccc", "notes"];
    assert_eq!(fixture.dirs(), dirs);
    fixture.assert_clean();
}

/// A release staged already is staged again without a download, and
/// `lexebot update` then switches to it and restarts without one too.
#[tokio::test]
async fn a_staged_release_downloads_once() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    fixture.publish_good(&newer);

    for _ in 0..2 {
        let found = fixture.update.stage().await.unwrap();
        assert_eq!(found, Found::Staged(newer.clone()));
    }
    assert_eq!(fixture.downloads(&newer), 1);

    let outcome = fixture.update.run(|| Ok(Restart::Restarted)).await;
    let updated = Outcome::Updated(newer.clone(), Restart::Restarted);
    assert_eq!(outcome.unwrap(), updated);
    assert_eq!(fixture.downloads(&newer), 1);
    let layout = &fixture.update.layout;
    assert_eq!(fixture.linked(), layout.binary(&newer.name()));
    fixture.assert_clean();
}

/// A still newer release takes the staged one's place, whose directory
/// goes.
#[tokio::test]
async fn a_newer_stage_replaces_the_staged() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    let newest = release("0.2.0", 0xdd, 150);
    fixture.publish_good(&newer);
    fixture.update.stage().await.unwrap();

    fixture.publish_good(&newest);
    let found = fixture.update.stage().await.unwrap();
    assert_eq!(found, Found::Staged(newest));
    let dirs = ["0.1.0-aaaaaaaaaaaa", "0.2.0-dddddddddddd", "notes"];
    assert_eq!(fixture.dirs(), dirs);
    let layout = &fixture.update.layout;
    assert_eq!(fixture.linked(), layout.binary(&this().name()));
}

/// A release whose binary doesn't say it is that release, or fails, isn't
/// staged, and its directory goes. One found there that fails is replaced
/// by a download.
#[tokio::test]
async fn a_release_that_doesnt_run_isnt_staged() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    let binaries = [
        binary(&release("0.1.0", 0xee, 200)),
        b"#!/bin/sh\necho 'lexebot 0.1.0-cccccccccccc'\nexit 1\n".to_vec(),
        b"\x7fELF for another system".to_vec(),
    ];
    for binary in binaries {
        fixture.publish_binary(&newer, &binary);
        let error = fixture.update.stage().await.unwrap_err();
        let error = format!("{error:#}");
        assert!(error.contains("0.1.0-cccccccccccc doesn't run"), "{error}");
        fixture.assert_untouched();
    }

    // Found in its directory, as an update left it, and replaced in the
    // same stage.
    fixture.publish_good(&newer);
    let layout = &fixture.update.layout;
    let left = layout.binary(&newer.name());
    fs::create_dir_all(left.parent().unwrap()).unwrap();
    fs::write(&left, b"#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&left, fs::Permissions::from_mode(0o755)).unwrap();
    let found = fixture.update.stage().await.unwrap();
    assert_eq!(found, Found::Staged(newer.clone()));
    assert_eq!(fs::read(&left).unwrap(), binary(&newer));
    assert_eq!(fixture.downloads(&newer), 4);
}

/// A switch moves the link to a staged release, and to no other. While
/// another update runs, neither a stage nor a switch does.
#[tokio::test]
async fn a_switch_moves_the_link() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    let layout = &fixture.update.layout;
    let error = fixture.update.switch(&newer).unwrap_err();
    assert_eq!(
        format!("{error:#}"),
        "Release 0.1.0-cccccccccccc isn't downloaded"
    );
    assert_eq!(fixture.linked(), layout.binary(&this().name()));

    fixture.publish_good(&newer);
    fixture.update.stage().await.unwrap();
    let lock = fixture.another_update().await;
    for error in [
        fixture.update.stage().await.unwrap_err(),
        fixture.update.switch(&newer).unwrap_err(),
    ] {
        assert_eq!(error.to_string(), "Another update of lexebot runs");
    }
    assert_eq!(fixture.linked(), layout.binary(&this().name()));

    drop(lock);
    fixture.update.switch(&newer).unwrap();
    assert_eq!(fixture.linked(), layout.binary(&newer.name()));
    assert_eq!(fs::read(&layout.link).unwrap(), binary(&newer));
    fixture.assert_clean();
}

/// A switch just after another update ends goes ahead, though a child
/// forked while that update held the lock holds it a moment longer.
#[tokio::test]
async fn a_switch_waits_out_a_forked_childs_lock() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    fixture.publish_good(&newer);
    fixture.update.stage().await.unwrap();

    let lock = fixture.another_update().await;
    let child = fork_holding();
    drop(lock);
    fixture.update.switch(&newer).unwrap();
    let layout = &fixture.update.layout;
    assert_eq!(fixture.linked(), layout.binary(&newer.name()));
    child.join().unwrap();
}

/// Forks a child that waits 20 ms before it execs, and so holds what this
/// process has open until then, as a tool's command does for a moment.
/// Returns once the child is forked, with the thread that waits for it.
fn fork_holding() -> thread::JoinHandle<()> {
    let (mut forked, tell) = UnixStream::pair().unwrap();
    let spawner = thread::spawn(move || {
        let tell_fd = tell.as_raw_fd();
        let held = libc::timespec {
            tv_sec: 0,
            tv_nsec: 20_000_000,
        };
        let mut command = process::Command::new("true");
        // SAFETY: Between fork and exec, the closure makes only calls that
        // are async-signal-safe, and allocates nothing.
        unsafe {
            command.pre_exec(move || {
                libc::write(tell_fd, [0u8].as_ptr().cast(), 1);
                libc::nanosleep(&held, ptr::null_mut());
                Ok(())
            });
        }
        command.status().unwrap();
        drop(tell);
    });
    forked.read_exact(&mut [0]).unwrap();
    spawner
}

// --- A machine home's update of itself --- //

/// Starts `world`'s home, which updates itself with `update`, to answer a
/// turn.
async fn start_home(world: &World, update: Option<Arc<Update>>) -> Running {
    let mut start = world.start_config().await;
    start.update = update;
    let harness = ScriptedHarness::new(vec![vec![say("Hi")]]);
    let wiring = world.wiring(Arc::new(harness));
    Running::start(start, &wiring).await.unwrap()
}

/// Asks `running`'s home to update, as a client does, and returns why it
/// refused, if it did.
fn ask_update(running: &Running) -> Option<String> {
    let (tx, mut rx) = mpsc::channel(Hub::CLIENT_QUEUE);
    let client = running.home.hub.connect(tx);
    running.home.take(client, ToHome::Update);
    while let Ok((_, told)) = rx.try_recv() {
        if let Outbound::Session(ToClient::UpdateRefused { why }) = told {
            return Some(why);
        }
    }
    None
}

/// A home with no update ready refuses one, telling the client why, and
/// runs on: a machine home that staged none, and a cloud home.
#[tokio::test(flavor = "multi_thread")]
async fn an_update_with_none_ready_is_refused() {
    let fixture = Fixture::new().await;
    for kind in [HomeKind::Machine, HomeKind::Cloud] {
        let mut world = World::new(kind).await;
        let update =
            (kind == HomeKind::Machine).then(|| fixture.update.clone());
        let running = start_home(&world, update).await;

        assert_eq!(ask_update(&running).as_deref(), Some(Home::NO_UPDATE));
        assert!(!*running.home.updating.borrow());
        let new = world.new_chat(chat_id(), "hi");
        world.answered(new).await;
        running.stop().await;
    }
    fixture.assert_untouched();
}

/// A machine home with a release staged switches the link to it as a
/// client asks, and is set to stop for `lexebot` to restart into it.
#[tokio::test(flavor = "multi_thread")]
async fn an_update_switches_to_the_staged() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    fixture.publish_good(&newer);
    let world = World::new(HomeKind::Machine).await;
    let running = start_home(&world, Some(fixture.update.clone())).await;
    fixture.update.stage().await.unwrap();
    running.home.hub.set_update(Some(newer.clone()));

    assert_eq!(ask_update(&running), None);
    assert!(*running.home.updating.borrow());
    let layout = &fixture.update.layout;
    assert_eq!(fixture.linked(), layout.binary(&newer.name()));
    running.stop().await;
}

/// A machine home whose switch fails refuses the update, saying why, and
/// runs on with the link as it was. While another update runs, its status
/// still names the staged release; once that release's directory is gone,
/// as another update may remove it, its status names none.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_switch_is_refused() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    fixture.publish_good(&newer);
    fixture.update.stage().await.unwrap();
    let mut world = World::new(HomeKind::Machine).await;
    let running = start_home(&world, Some(fixture.update.clone())).await;
    let hub = &running.home.hub;
    hub.set_update(Some(newer.clone()));
    // The home's own checks for a release, which run all along, fail from
    // here on, so that they stage nothing: not the release again once its
    // directory is gone, nor its name for the clients.
    fixture.server.serve("/releases/latest.json", Vec::new(), 0);

    let layout = &fixture.update.layout;
    let lock = fixture.another_update().await;
    let why = "Failed to switch to lexebot 0.1.0-cccccccccccc: Another update \
               of lexebot runs";
    assert_eq!(ask_update(&running).as_deref(), Some(why));
    assert_eq!(hub.update(), Some(newer.clone()));
    drop(lock);

    fs::remove_dir_all(layout.releases.join(newer.name())).unwrap();
    let why = "Failed to switch to lexebot 0.1.0-cccccccccccc: Release \
               0.1.0-cccccccccccc isn't downloaded";
    assert_eq!(ask_update(&running).as_deref(), Some(why));
    assert_eq!(hub.update(), None);

    assert!(!*running.home.updating.borrow());
    assert_eq!(fixture.linked(), layout.binary(&this().name()));
    let new = world.new_chat(chat_id(), "hi");
    world.answered(new).await;
    running.stop().await;
}

/// Runs `world`'s machine home, which updates itself with `update`, until
/// `stop`.
async fn run_home(
    world: &World,
    update: Arc<Update>,
    stop: impl Future<Output = anyhow::Result<()>>,
) -> anyhow::Result<Exit> {
    let mut start = world.start_config().await;
    start.update = Some(update);
    let wiring = world.wiring(Arc::new(ScriptedHarness::new(Vec::new())));
    Running::run(start, &wiring, stop).await
}

/// Opens `world`'s machine home's local socket once the home serves it, as
/// a client of its hub.
async fn open_local(world: &World) -> Connection {
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    let mut local = loop {
        match Connection::open(&socket).await {
            Ok(local) => break local,
            Err(_) => tokio::time::sleep(Duration::from_millis(10)).await,
        }
    };
    // The connection takes a client of the hub once it says something.
    local
        .send(ToHome::Typing { chat: chat_id() })
        .await
        .unwrap();
    local
}

/// Waits for a status from `local` that names `release` as staged.
async fn until_staged(local: &mut Connection, release: &Release) {
    loop {
        if let Some(ToCli::Session(ToClient::Status {
            update: Some(staged),
            ..
        })) = local.recv().await.unwrap()
            && staged == *release
        {
            return;
        }
    }
}

/// A machine home stages a newer release once it has served a while, and
/// its status names it. As a client asks, the home switches the link to it
/// and `run` ends, for `lexebot` to restart into the link.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_home_stages_then_restarts_as_asked() {
    let fixture = Fixture::new().await;
    let newer = release("0.1.0", 0xcc, 200);
    fixture.publish_good(&newer);
    let world = World::new(HomeKind::Machine).await;
    let run = run_home(&world, fixture.update.clone(), future::pending());
    tokio::pin!(run);

    let mut local = before_end(&mut run, open_local(&world)).await;
    before_end(&mut run, until_staged(&mut local, &newer)).await;
    local.send(ToHome::Update).await.unwrap();
    let exit = tokio::time::timeout(PATIENCE, run).await.unwrap().unwrap();
    let layout = &fixture.update.layout;
    let link = layout.link.clone();
    assert_eq!(exit, Exit::Restart { link });
    assert_eq!(fixture.linked(), layout.binary(&newer.name()));
    assert_eq!(fixture.downloads(&newer), 1);
}

/// A staged release alone never ends the run: the home checks again, and
/// stages a still newer release in its place, telling the clients, but
/// stops only as stopped, leaving the link. Started again, it finds that
/// release staged without downloading it again.
#[tokio::test(flavor = "multi_thread")]
async fn a_staged_release_alone_never_ends_the_run() {
    let fixture = Fixture::new().await;
    let (newer, newest) =
        (release("0.1.0", 0xcc, 200), release("0.2.0", 0xdd, 150));
    fixture.publish_good(&newer);
    let world = World::new(HomeKind::Machine).await;
    for staging in [&newer, &newest] {
        let (stop, stopped) = oneshot::channel();
        let stopped = async { stopped.await.map_err(anyhow::Error::from) };
        let run = run_home(&world, fixture.update.clone(), stopped);
        tokio::pin!(run);

        let mut local = before_end(&mut run, open_local(&world)).await;
        before_end(&mut run, until_staged(&mut local, staging)).await;
        if *staging == newer {
            fixture.publish_good(&newest);
            before_end(&mut run, until_staged(&mut local, &newest)).await;
        }
        stop.send(()).unwrap();
        let exit = tokio::time::timeout(PATIENCE, run).await.unwrap().unwrap();
        assert_eq!(exit, Exit::Stopped);
        let layout = &fixture.update.layout;
        assert_eq!(fixture.linked(), layout.binary(&this().name()));
    }
    let dirs = ["0.1.0-aaaaaaaaaaaa", "0.2.0-dddddddddddd", "notes"];
    assert_eq!(fixture.dirs(), dirs);
    assert_eq!(fixture.downloads(&newest), 1);
}

/// A cloud home never checks for a release, whatever its start holds.
#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_home_never_checks() {
    let fixture = Fixture::new().await;
    fixture.publish_good(&release("0.1.0", 0xcc, 200));
    let world = World::new(HomeKind::Cloud).await;
    let running = start_home(&world, Some(fixture.update.clone())).await;

    // Past a machine home's first two checks.
    let checks = Running::RELEASE_CHECK_FIRST + Running::RELEASE_CHECK_EVERY;
    tokio::time::sleep(checks * 2).await;
    assert_eq!(fixture.server.asked("/releases/latest.json"), 0);
    assert_eq!(running.home.hub.update(), None);
    running.stop().await;
}

/// Why `world`'s machine home says it waits, once it does.
async fn waiting(world: &World) -> String {
    let socket = world.dir.path().join(MachineFiles::SOCKET);
    loop {
        match Connection::open(&socket).await {
            Err(error) if error.is::<Waiting>() => return error.to_string(),
            _ => tokio::time::sleep(Duration::from_millis(10)).await,
        }
    }
}

/// A machine home that the backend refuses as too old, or that meets a log
/// a later release reset, waits while no newer release is out, asking
/// again and again. Once one is, it switches the link to it, and `run`
/// ends for `lexebot` to restart into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_too_old_machine_home_restarts_into_a_newer() {
    let outdated = format!("Waiting: {}.", Place::MACHINE_UPDATES);
    let reset = "Waiting: This account was reset by a newer lexe.bot than \
                 this lexebot knows: run `lexebot update`."
        .to_owned();
    for (refused, why) in [(true, outdated), (false, reset)] {
        let fixture = Fixture::new().await;
        fixture.publish_good(&this());
        let world = World::new(HomeKind::Machine).await;
        match refused {
            true => world.backend.set_outdated(true),
            false => world.backend.set_epochs(Epochs {
                live: 1,
                ..Epochs::default()
            }),
        }
        let run = run_home(&world, fixture.update.clone(), future::pending());
        tokio::pin!(run);

        assert_eq!(before_end(&mut run, waiting(&world)).await, why);
        let asked_again = async {
            while fixture.server.asked("/releases/latest.json") < 3 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        before_end(&mut run, asked_again).await;
        let layout = &fixture.update.layout;
        assert_eq!(fixture.linked(), layout.binary(&this().name()));

        let newer = release("0.1.0", 0xcc, 200);
        fixture.publish_good(&newer);
        let exit = tokio::time::timeout(PATIENCE, run).await.unwrap().unwrap();
        let link = layout.link.clone();
        assert_eq!(exit, Exit::Restart { link }, "{why}");
        assert_eq!(fixture.linked(), layout.binary(&newer.name()));
    }
}
