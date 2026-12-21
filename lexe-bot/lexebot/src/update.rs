//! How `lexebot`, in the layout lexe.bot's installer makes, updates to its
//! deployment's latest release. A stage downloads a newer release and checks
//! that it runs here, leaving the link on this one; a switch moves the link
//! to a staged release.
//!
//! A machine home's daemon stages a newer release each day, and its status
//! names it; once a client asks, it switches, then replaces itself with the
//! link's `lexebot` in the same process, so the service manager sees it run
//! on and no unit is rewritten. One that the backend refuses as too old, or
//! whose log a later release reset, switches and restarts by itself.
//! `lexebot update`, which a person runs, stages, switches and restarts the
//! service.
//!
//! The deployment is the home's, or on a machine that is no home, the one
//! whose origin was last recorded: by the installer, or by an update from a
//! home.

use std::{
    env, fs, io,
    os::unix::fs::symlink,
    path::{Component, Path, PathBuf},
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, anyhow, bail, ensure};
use lexe_bot_agent::json;
use lexe_bot_core::{
    deploy::Deployment,
    release::{
        LATEST_PATH, Manifest, ManifestError, RELEASES_PATH, Release,
        ReleaseFile, SignedManifest, System,
    },
};
use lexe_crypto::ed25519;
use lexe_sha256::sha256;
use reqwest::Url;
use tokio::io::AsyncWriteExt;

use crate::{
    backend::Backend,
    release,
    service::{Service, Unit},
    start::{self, MachineFiles, NoHome},
};

/// Where lexe.bot's installer puts `lexebot`.
pub struct Layout {
    /// `~/.local/share/lexebot`, with each release unpacked in a directory
    /// of its name.
    pub releases: PathBuf,
    /// `~/.local/bin/lexebot`, a link to the binary of the release in use.
    pub link: PathBuf,
}

/// An update of `lexebot`, as the installer laid it out, to its
/// deployment's latest release.
pub struct Update {
    /// The deployment's backend, which serves its releases.
    pub origin: Url,
    pub deployment: Deployment,
    /// The keys that sign its releases.
    pub keys: Vec<ed25519::PublicKey>,
    /// The release that runs.
    pub this: Release,
    pub system: System,
    pub layout: Layout,
}

/// What a stage found.
#[derive(Debug, Eq, PartialEq)]
pub enum Found {
    /// This release is the deployment's latest.
    Latest,
    /// The deployment's latest release, which is older than this one.
    Older(Release),
    /// The deployment's latest release, newer than this one, now staged: in
    /// its directory, and found to run here, but not linked.
    Staged(Release),
}

/// What an update did.
#[derive(Debug, Eq, PartialEq)]
pub enum Outcome {
    /// This release is the deployment's latest.
    Latest,
    /// The deployment's latest release, which is older than this one.
    Older(Release),
    /// The release it installed, and what became of the service.
    Updated(Release, Restart),
}

/// What an update did to the service.
#[derive(Debug, Eq, PartialEq)]
pub enum Restart {
    /// No home is there to run one.
    NoHome,
    /// None runs the home: `lexebot install` installed none, or no manager
    /// runs one here.
    NoService,
    Restarted,
}

/// A switch's release isn't in its directory, as when another update
/// removed it.
#[derive(Debug, thiserror::Error)]
#[error("Release {0} isn't downloaded")]
pub struct NotDownloaded(String);

impl Layout {
    /// A release's binary, in its directory, as its tarball has it.
    const BINARY: &str = "lexebot/bin/lexebot";
    /// Where a download goes, in [`Self::releases`], until it is unpacked.
    const DOWNLOAD: &str = ".download";
    /// Where a release is unpacked, in [`Self::releases`], until it is
    /// complete.
    const UNPACK: &str = ".unpack";
    /// The new link, beside [`Self::link`] until it replaces it.
    const NEW_LINK: &str = ".lexebot.update";
    /// What one update at a time locks, in [`Self::releases`].
    const LOCK: &str = ".update.lock";
    /// How long [`Self::lock`] waits for the lock. A child that `lexebot`
    /// forked while it held the lock, as a tool's command, keeps the lock
    /// held until the child execs, a moment after `lexebot` releases it.
    const LOCK_GRACE: Duration = Duration::from_millis(200);
    /// The origin last installed from, by the installer or by an update from
    /// a home, in [`Self::releases`].
    const ORIGIN: &str = "origin";

    /// The user's, in `$HOME`.
    pub fn of_user() -> anyhow::Result<Self> {
        let home = env::var_os("HOME").context("HOME is not set")?;
        let home = Path::new(&home);
        Ok(Self {
            releases: home.join(".local/share/lexebot"),
            link: home.join(".local/bin/lexebot"),
        })
    }

    /// Release `name`'s binary.
    pub fn binary(&self, name: &str) -> PathBuf {
        self.releases.join(name).join(Self::BINARY)
    }

    /// Whether `exe` is release `name`'s binary in it, which the link
    /// points to.
    pub fn runs(&self, exe: &Path, name: &str) -> bool {
        let canonical = |path: &Path| path.canonicalize().ok();
        let binary = canonical(&self.binary(name));
        let linked = fs::symlink_metadata(&self.link)
            .is_ok_and(|meta| meta.file_type().is_symlink());
        linked
            && binary.is_some()
            && binary == canonical(exe)
            && binary == canonical(&self.link)
    }

    /// The deployment to update from: the one of the home at `state_dir`, or
    /// with no home there, the one whose origin was last recorded.
    pub fn deployment(&self, state_dir: &Path) -> anyhow::Result<Deployment> {
        let backend_url = match start::read_machine_config(state_dir) {
            Ok(home) => home.config.backend_url,
            Err(e) if e.is::<NoHome>() =>
                return self.installed_from(state_dir),
            Err(e) => return Err(e),
        };
        helpers::deployment(&backend_url).with_context(|| {
            format!(
                "This home's backend, {backend_url}, publishes no release of \
                 lexebot"
            )
        })
    }

    /// The backend that `lexebot login` logs in to unless given one: that of
    /// the deployment whose origin was last recorded. A record of another
    /// origin is refused, as the login would trust its host.
    pub fn installed_backend(&self) -> anyhow::Result<&'static str> {
        let remedy = "so name lexe.bot's backend with --backend";
        let Some(origin) = self.installed_origin()? else {
            bail!("No record says where lexebot was installed from, {remedy}");
        };
        let deployment = helpers::deployment(&origin).with_context(|| {
            format!(
                "lexebot was installed from {origin}, which is no deployment \
                 of lexe.bot, {remedy}"
            )
        })?;
        Ok(deployment.origins().backend)
    }

    /// The origin last installed from, if one was recorded.
    fn installed_origin(&self) -> anyhow::Result<Option<String>> {
        let path = self.releases.join(Self::ORIGIN);
        match fs::read_to_string(&path) {
            Ok(origin) => Ok(Some(origin.trim().to_owned())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e)
                .with_context(|| format!("Failed to read {}", path.display())),
        }
    }

    /// The deployment whose origin was recorded, for a machine with no home
    /// at `state_dir`.
    fn installed_from(&self, state_dir: &Path) -> anyhow::Result<Deployment> {
        let Some(origin) = self.installed_origin()? else {
            bail!(
                "No home at {}, nor a record of where lexebot was installed \
                 from: install it again, or `lexebot login` first",
                state_dir.display(),
            );
        };
        helpers::deployment(&origin).with_context(|| {
            format!(
                "lexebot was installed from {origin}, which publishes no \
                 release of it: install it again, or `lexebot login` first"
            )
        })
    }

    /// Records `deployment`'s origin, unless the record names it already,
    /// so that an update finds the deployment once no home is there. A
    /// failure only warns.
    fn record_origin(&self, deployment: Deployment) {
        let recorded = self.installed_origin().ok().flatten();
        if recorded.and_then(|o| helpers::deployment(&o)) == Some(deployment) {
            return;
        }
        let path = self.releases.join(Self::ORIGIN);
        let origin = format!("{}\n", deployment.origins().backend);
        if let Err(e) = start::write_whole(&path, origin.as_bytes()) {
            eprintln!(
                "Failed to record lexebot's origin in {}: {e}",
                path.display()
            );
        }
    }

    /// Takes the lock that one update at a time holds, until it is dropped,
    /// unless another holds it.
    fn try_lock(&self) -> anyhow::Result<Option<fs::File>> {
        let path = self.releases.join(Self::LOCK);
        let shown = path.display();
        let file = fs::File::create(&path)
            .with_context(|| format!("Failed to open {shown}"))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(e)) =>
                Err(e).with_context(|| format!("Failed to lock {shown}")),
        }
    }

    /// [`Self::try_lock`], failing if another update holds the lock still
    /// after [`Self::LOCK_GRACE`].
    fn lock(&self) -> anyhow::Result<fs::File> {
        let deadline = Instant::now() + Self::LOCK_GRACE;
        loop {
            if let Some(lock) = self.try_lock()? {
                return Ok(lock);
            }
            ensure!(
                Instant::now() < deadline,
                "Another update of lexebot runs"
            );
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// Removes what an update leaves until it is done, as one that stopped
    /// half way does.
    fn clean(&self) -> anyhow::Result<()> {
        start::remove_file(&self.releases.join(Self::DOWNLOAD))?;
        start::remove_file(&self.new_link())?;
        let unpack = self.releases.join(Self::UNPACK);
        match fs::remove_dir_all(&unpack) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e)
                .with_context(|| {
                    format!("Failed to remove {}", unpack.display())
                }),
            _ => Ok(()),
        }
    }

    /// Moves the release unpacked in [`Self::UNPACK`] to its directory,
    /// `name`, which isn't there. The rename is atomic, so a release's
    /// directory that is there is whole.
    fn place(&self, name: &str) -> anyhow::Result<()> {
        let unpacked = self.releases.join(Self::UNPACK);
        ensure!(
            unpacked.join(Self::BINARY).is_file(),
            "The release's tarball has no {}",
            Self::BINARY,
        );
        let dir = self.releases.join(name);
        fs::rename(&unpacked, &dir)
            .with_context(|| format!("Failed to move it to {}", dir.display()))
    }

    /// Moves the link to release `name`'s binary, which must be in its
    /// directory.
    fn switch(&self, name: &str) -> anyhow::Result<()> {
        let binary = self.binary(name);
        ensure!(binary.is_file(), NotDownloaded(name.to_owned()));

        // A new link, renamed over the old, so that one is always there.
        let new_link = self.new_link();
        start::remove_file(&new_link)?;
        symlink(&binary, &new_link).with_context(|| {
            format!("Failed to link {}", new_link.display())
        })?;
        fs::rename(&new_link, &self.link)
            .with_context(|| format!("Failed to move {}", self.link.display()))
    }

    /// Removes each release's directory but `keep`'s and the one the link
    /// points to, reporting a failure without failing.
    fn remove_all_but(&self, keep: &[&str]) {
        let Ok(entries) = fs::read_dir(&self.releases) else {
            return;
        };
        let linked = self.linked();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if keep.contains(&name)
                || linked.as_deref() == Some(name)
                || !helpers::is_release_name(name)
            {
                continue;
            }
            let dir = entry.path();
            if let Err(e) = fs::remove_dir_all(&dir) {
                eprintln!("Failed to remove {}: {e}", dir.display());
            }
        }
    }

    /// The name of the release whose directory the link points into, if
    /// any.
    fn linked(&self) -> Option<String> {
        let target = fs::read_link(&self.link).ok()?;
        let inside = target.strip_prefix(&self.releases).ok()?;
        let name = inside.components().next()?.as_os_str().to_str()?;
        Some(name.to_owned())
    }

    fn new_link(&self) -> PathBuf {
        self.link.with_file_name(Self::NEW_LINK)
    }
}

impl Update {
    /// The longest `latest.json` it reads, far more than a manifest needs.
    const MAX_MANIFEST: usize = 1 << 20;
    /// How long fetching `latest.json` may take.
    const MANIFEST_TIMEOUT: Duration = Duration::from_secs(30);
    /// How long connecting, or waiting for the next bytes, may take.
    const TIMEOUT: Duration = Duration::from_secs(30);
    /// How long a staged release's `lexebot --version` may take.
    const VERSION_TIMEOUT: Duration = Duration::from_secs(30);
    /// How long `lexebot update` waits for another update to end, as the
    /// daemon's stage of a release, which a slow download makes long.
    const LOCK_WAIT: Duration = Duration::from_secs(5 * 60);
    /// How often it tries the lock meanwhile.
    const LOCK_RETRY: Duration = Duration::from_secs(1);

    /// The update of this `lexebot` from the deployment
    /// [`Layout::deployment`] finds for `state_dir`. Refuses a `lexebot` that
    /// is no release, or that runs from anywhere but the installer's layout.
    pub fn of_user(state_dir: &Path) -> anyhow::Result<Self> {
        let this = release::this().context(
            "This lexebot is no release but a build from source, as Nix's \
             is: update it as you built it",
        )?;
        let exe =
            env::current_exe().context("Failed to find lexebot's binary")?;
        let layout = Layout::of_user()?;
        ensure!(
            layout.runs(&exe, &this.name()),
            "This lexebot, {}, isn't where lexe.bot's installer puts it, \
             linked from {}, so update it as you installed it",
            exe.display(),
            layout.link.display(),
        );

        let deployment = layout.deployment(state_dir)?;
        let keys = deployment.release_keys().to_vec();
        ensure!(
            !keys.is_empty(),
            "lexe.bot's {deployment} publishes no release of lexebot yet",
        );
        let system = System::this()
            .context("lexe.bot publishes no lexebot for this system")?;
        let origin = Url::parse(deployment.origins().backend)
            .expect("A deployment's origin parses");
        Ok(Self {
            origin,
            deployment,
            keys,
            this,
            system,
            layout,
        })
    }

    /// Stages the deployment's latest release if it is newer than this one,
    /// keeping only this release's directory, the staged one's and the
    /// link's. A staged release's directory that is there already is used
    /// as it is. Fails if another update runs.
    pub async fn stage(&self) -> anyhow::Result<Found> {
        let _lock = self.layout.lock()?;
        self.stage_locked().await
    }

    /// Moves the link to `release`, which must be staged. Fails if another
    /// update runs.
    pub fn switch(&self, release: &Release) -> anyhow::Result<()> {
        let _lock = self.layout.lock()?;
        self.layout.switch(&release.name())
    }

    /// Stages the deployment's latest release if it is newer than this one,
    /// and moves the link to it, returning it. Fails if another update runs.
    pub async fn switch_to_latest(&self) -> anyhow::Result<Option<Release>> {
        let _lock = self.layout.lock()?;
        let Found::Staged(release) = self.stage_locked().await? else {
            return Ok(None);
        };
        self.layout.switch(&release.name())?;
        Ok(Some(release))
    }

    /// Stages the deployment's latest release if it is newer than this one,
    /// moves the link to it, then `restart`s the service on it. Waits up to
    /// [`Self::LOCK_WAIT`] for another update to end.
    ///
    /// If `restart` fails, the link stays on the new release, and the error
    /// says how to start it.
    pub async fn run(
        &self,
        restart: impl FnOnce() -> anyhow::Result<Restart>,
    ) -> anyhow::Result<Outcome> {
        let _lock = self.lock_waiting().await?;
        let release = match self.stage_locked().await? {
            Found::Latest => return Ok(Outcome::Latest),
            Found::Older(latest) => return Ok(Outcome::Older(latest)),
            Found::Staged(release) => release,
        };
        let name = release.name();
        self.layout.switch(&name)?;
        let restart = restart().with_context(|| {
            format!(
                "lexebot is updated to {name}, but its service failed to \
                 restart: start it with `lexebot install`"
            )
        })?;
        Ok(Outcome::Updated(release, restart))
    }

    /// [`Self::stage`], with the lock held. First records the deployment's
    /// origin.
    async fn stage_locked(&self) -> anyhow::Result<Found> {
        self.layout.clean()?;
        self.layout.record_origin(self.deployment);
        let client = reqwest::Client::builder()
            .connect_timeout(Self::TIMEOUT)
            .read_timeout(Self::TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("A client with timeouts builds");

        let latest = self.latest(&client).await?;
        let release = latest.release.clone();
        let name = release.name();
        // A release of this one's name unpacks to the running binary's
        // directory, so take it as this one, whatever its `built`.
        if name == self.this.name() {
            return Ok(Found::Latest);
        }
        if !release.is_newer_than(&self.this) {
            return Ok(match self.this.is_newer_than(&release) {
                true => Found::Older(release),
                false => Found::Latest,
            });
        }

        // A release's directory there already, as a stage left it, is used
        // if it runs, and replaced otherwise.
        let dir = self.layout.releases.join(&name);
        let binary = self.layout.binary(&name);
        let runs = || helpers::check_version(&binary, &name);
        let there = fs::symlink_metadata(&dir).is_ok();
        if !(there && runs().await.is_ok()) {
            if there {
                fs::remove_dir_all(&dir).with_context(|| {
                    format!("Failed to remove {}", dir.display())
                })?;
            }
            // What it downloaded and unpacked goes, whether it staged or not.
            let downloaded = self.download(&client, &latest).await;
            let _ = self.layout.clean();
            downloaded?;
            // A binary that can't run here must never be linked.
            if let Err(e) = runs().await {
                let _ = fs::remove_dir_all(&dir);
                let context = format!("Release {name} doesn't run here");
                return Err(e.context(context));
            }
        }
        self.layout.remove_all_but(&[&name, &self.this.name()]);
        Ok(Found::Staged(release))
    }

    /// Takes the lock, waiting up to [`Self::LOCK_WAIT`] while another
    /// update holds it.
    async fn lock_waiting(&self) -> anyhow::Result<fs::File> {
        let deadline = tokio::time::Instant::now() + Self::LOCK_WAIT;
        let mut said = false;
        loop {
            if let Some(lock) = self.layout.try_lock()? {
                return Ok(lock);
            }
            ensure!(
                tokio::time::Instant::now() < deadline,
                "Another update of lexebot still runs: try again later",
            );
            if !said {
                eprintln!(
                    "Another update of lexebot runs, as the daemon's \
                     download of a release; waiting for it to end"
                );
                said = true;
            }
            tokio::time::sleep(Self::LOCK_RETRY).await;
        }
    }

    /// The deployment's latest release, once its signature verifies.
    async fn latest(
        &self,
        client: &reqwest::Client,
    ) -> anyhow::Result<Manifest> {
        let url = self.origin.join(LATEST_PATH)?;
        let fetched = async {
            let response = client
                .get(url.clone())
                .timeout(Self::MANIFEST_TIMEOUT)
                .send()
                .await
                .map_err(reqwest::Error::without_url)?;
            let status = response.status();
            ensure!(status.is_success(), "It answered {status}");
            anyhow::Ok(Backend::body(response, Self::MAX_MANIFEST).await?)
        };
        let json = fetched
            .await
            .with_context(|| format!("Failed to fetch {url}"))?;
        // Nothing has signed what doesn't parse, so its error quotes none.
        SignedManifest::verify(&json, self.deployment, &self.keys)
            .map_err(|e| match e {
                ManifestError::Malformed(e) => {
                    let why = json::error(&e);
                    anyhow!("It isn't a signed manifest: {why}")
                }
                e => e.into(),
            })
            .with_context(|| format!("lexebot refuses {url}"))
    }

    /// Downloads, checks and unpacks `manifest`'s file for this system into
    /// its release's directory.
    async fn download(
        &self,
        client: &reqwest::Client,
        manifest: &Manifest,
    ) -> anyhow::Result<()> {
        let name = manifest.release.name();
        let system = self.system;
        let file = manifest
            .file(system)
            .with_context(|| format!("Release {name} has none for {system}"))?;
        let url = self.file_url(&file.url)?;

        let tarball = self.layout.releases.join(Layout::DOWNLOAD);
        helpers::download(client, &url, file, &tarball)
            .await
            .with_context(|| format!("Failed to download {url}"))?;

        let dir = self.layout.releases.join(Layout::UNPACK);
        tokio::task::spawn_blocking(move || helpers::unpack(&tarball, &dir))
            .await
            .context("Unpacking panicked")?
            .with_context(|| format!("Failed to unpack {url}"))?;
        self.layout.place(&name)
    }

    /// A file's `url`: absolute, and `https:`, or relative to the
    /// deployment's releases.
    fn file_url(&self, url: &str) -> anyhow::Result<Url> {
        match Url::parse(url) {
            Ok(url) => {
                ensure!(url.scheme() == "https", "{url} isn't https:");
                Ok(url)
            }
            Err(_) => Ok(self.origin.join(RELEASES_PATH)?.join(url)?),
        }
    }
}

/// Restarts the service of the home at `state_dir`, named `name` or as
/// recorded, on `link`, if there is a home, `lexebot install` installed one
/// for it, and a manager runs it. It reinstalls it, so that one installed to
/// run anything else runs the link now.
pub fn restart(
    state_dir: &Path,
    name: Option<String>,
    link: &Path,
) -> anyhow::Result<Restart> {
    if !state_dir.join(MachineFiles::CONFIG).exists() {
        return Ok(Restart::NoHome);
    }
    let service = Service::of(state_dir, name)?;
    if service.program()?.is_none() {
        return Ok(Restart::NoService);
    }
    match service.install(&Unit::running(link, state_dir)?)? {
        Ok(()) => Ok(Restart::Restarted),
        Err(_) => Ok(Restart::NoService),
    }
}

pub(crate) mod helpers {
    use super::*;

    /// The deployment whose backend is at `url`'s origin, if any.
    pub(crate) fn deployment(url: &str) -> Option<Deployment> {
        let origin = |url: &str| Url::parse(url).ok().map(|url| url.origin());
        let ours = origin(url)?;
        Deployment::ALL.into_iter().find(|deployment| {
            origin(deployment.origins().backend).as_ref() == Some(&ours)
        })
    }

    /// Downloads `file` from `url` to `path`, refusing it unless it has the
    /// size and SHA-256 its manifest says.
    pub(super) async fn download(
        client: &reqwest::Client,
        url: &Url,
        file: &ReleaseFile,
        path: &Path,
    ) -> anyhow::Result<()> {
        let send = client.get(url.clone()).send();
        let mut response = send.await.map_err(reqwest::Error::without_url)?;
        let status = response.status();
        ensure!(status.is_success(), "It answered {status}");

        let size = file.size;
        let mut out = tokio::fs::File::create(path)
            .await
            .with_context(|| format!("Failed to create {}", path.display()))?;
        let mut hash = sha256::Context::new();
        let mut len = 0;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(reqwest::Error::without_url)?
        {
            len += chunk.len() as u64;
            ensure!(
                len <= size,
                "It is longer than its manifest's {size} bytes"
            );
            hash.update(&chunk);
            out.write_all(&chunk).await?;
        }
        out.flush().await?;
        ensure!(
            len == size,
            "It ended at {len} of its manifest's {size} bytes"
        );
        let (sha256, expected) = (hash.finish(), file.sha256);
        ensure!(
            sha256 == expected,
            "Its SHA-256 is {sha256}, not its manifest's {expected}",
        );
        Ok(())
    }

    /// Unpacks gzipped tarball `tarball` into a new directory, `dir`. Refuses
    /// any entry but a file or a directory, and any that would land outside
    /// `dir`.
    pub(super) fn unpack(tarball: &Path, dir: &Path) -> anyhow::Result<()> {
        fs::create_dir(dir)
            .with_context(|| format!("Failed to create {}", dir.display()))?;
        let file = fs::File::open(tarball)?;
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
        archive.set_mask(0o022);
        for entry in archive.entries()? {
            let mut entry = entry?;
            // A pax global header holds no file.
            let kind = entry.header().entry_type();
            if kind.is_pax_global_extensions() {
                continue;
            }
            let path = entry.path()?.into_owned();
            let shown = path.display();
            ensure!(
                kind.is_file() || kind.is_dir(),
                "Its {shown} is neither a file nor a directory",
            );
            let inside = path
                .components()
                .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
            ensure!(inside, "Its {shown} would land outside its directory");
            let unpacked = entry
                .unpack_in(dir)
                .with_context(|| format!("Failed to unpack its {shown}"))?;
            ensure!(unpacked, "Its {shown} would land outside its directory");
        }
        Ok(())
    }

    /// Fails unless `binary` runs here and says it is release `name`, as
    /// `lexebot --version` does.
    pub(super) async fn check_version(
        binary: &Path,
        name: &str,
    ) -> anyhow::Result<()> {
        let output = tokio::process::Command::new(binary)
            .arg("--version")
            .env_clear()
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .output();
        let output = tokio::time::timeout(Update::VERSION_TIMEOUT, output)
            .await
            .context("`lexebot --version` didn't end in time")?
            .context("`lexebot --version` doesn't run")?;
        let status = output.status;
        ensure!(status.success(), "`lexebot --version` failed ({status})");
        let said = String::from_utf8_lossy(&output.stdout);
        let said = said.trim();
        ensure!(
            said.split_whitespace().any(|word| word == name),
            "`lexebot --version` says {said:?}, not {name}",
        );
        Ok(())
    }

    /// Whether `name` is a release's directory's, as [`Release::name`]
    /// names it.
    pub(super) fn is_release_name(name: &str) -> bool {
        name.rsplit_once('-').is_some_and(|(version, commit)| {
            commit.len() == 12
                && commit.bytes().all(|b| b.is_ascii_hexdigit())
                && version.parse::<semver::Version>().is_ok()
        })
    }
}
