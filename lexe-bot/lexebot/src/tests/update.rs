//! `lexebot update`, in a layout in a temporary directory, from a server on
//! loopback that serves releases signed with a test key.

use std::{
    collections::HashMap,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use flate2::{Compression, write::GzEncoder};
use lexe_bot_core::{
    deploy::Deployment,
    ids::HomeId,
    release::{Commit, Manifest, Release, ReleaseFile, SignedManifest, System},
};
use lexe_byte_array::ByteArray;
use lexe_crypto::ed25519;
use lexe_sha256::sha256;
use reqwest::Url;
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use crate::{
    start::MachineFiles,
    test_utils::Account,
    update::{self, Layout, Outcome, Restart, Update},
};

/// A server on loopback of what [`Self::serve`] gives it.
struct Server {
    origin: Url,
    /// By path: a body, and how many of its bytes are sent before the
    /// connection closes.
    served: Arc<Mutex<HashMap<String, (Vec<u8>, usize)>>>,
}

/// An installed release, and an update of it from a [`Server`].
struct Fixture {
    dir: TempDir,
    server: Server,
    key: ed25519::KeyPair,
    update: Update,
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
        let files = served.clone();
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                tokio::spawn(Self::answer(stream, files.clone()));
            }
        });
        Self { origin, served }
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
    /// What a release's binary holds here.
    const BINARY: &[u8] = b"#!/bin/sh\necho new\n";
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
        let update = Update {
            origin: server.origin.clone(),
            deployment: Deployment::Staging,
            keys: vec![*key.public_key()],
            this,
            system: System::LinuxX86_64,
            layout,
        };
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
        let system = self.update.system;
        let url = format!("{}/lexebot-{system}.tar.gz", release.name());
        let file = ReleaseFile {
            system: system.to_string(),
            url: url.clone(),
            sha256: sha256::digest(&tarball),
            size: tarball.len() as u64,
        };
        self.server
            .serve(&format!("/releases/{url}"), tarball, sent);
        file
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
        let tarball = tarball(&good_entries());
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

/// A release's tarball's entries, as its build packs them.
fn good_entries() -> Vec<Entry<'static>> {
    vec![
        Entry::Dir("lexebot/"),
        Entry::Dir("lexebot/bin/"),
        Entry::File("lexebot/bin/lexebot", Fixture::BINARY),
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
    let binary = layout.binary(&newer.name());
    let restart = || {
        assert_eq!(fixture.linked(), binary);
        Ok(Restart::Restarted)
    };
    let outcome = fixture.update.run(restart).await.unwrap();
    assert_eq!(outcome, Outcome::Updated(newer, Restart::Restarted));

    assert_eq!(fs::read(&layout.link).unwrap(), Fixture::BINARY);
    let mode = fs::metadata(&binary).unwrap().permissions().mode();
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
    let good = tarball(&good_entries());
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
    for entry in escaping {
        let mut entries = good_entries();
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
    assert_eq!(fs::read(&layout.link).unwrap(), Fixture::BINARY);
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
    let partial = layout.releases.join(newer.name());
    fs::create_dir_all(&partial).unwrap();
    fs::write(partial.join("half"), b"half").unwrap();

    let outcome = fixture.update.run(|| Ok(Restart::NoService)).await;
    let updated = Outcome::Updated(newer.clone(), Restart::NoService);
    assert_eq!(outcome.unwrap(), updated);
    assert_eq!(fixture.linked(), layout.binary(&newer.name()));
    assert!(!partial.join("half").exists());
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
