//! A machine home's shared folders: those the user shares with its agent,
//! as `folders.json` in the state directory keeps them, and `~/lexebot`,
//! the agent's own, always. With the places that hold keys or logins, which
//! are guarded, those programs need, and the temporary folders, they make
//! the whitelist that bounds the agent in the folders the user governs, the
//! home folder and those other drives mount in, and in what it changes
//! outside them. Only the local socket changes the list, so only the
//! machine's user can.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use anyhow::{Context, bail};
use lexe_bot_agent::computer::local::{
    Bounds, Fence, LocalComputer, Protected, Wrapper,
    reach::{Place, PlaceKind, Reach, Whitelist},
};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::{
    sandbox::{LiveWrapper, Machine},
    start::{self, MachineFiles},
};

pub(crate) mod ask;
pub(crate) mod request;

/// The agent's own folder, in the home folder: always shared to change.
pub const OWN: &str = "lexebot";

/// What the user reads before sharing a guarded place.
pub const GUARDED_WARNING: &str = "This folder holds keys or logins, so \
                                   anyone who reads the folder can act as \
                                   you.";

/// A machine home's shared folders, and its computer's bounds, which each
/// change of them rebuilds.
#[derive(Debug)]
pub struct Folders {
    /// The user's home folder, by its real path.
    home: PathBuf,
    /// The machine's other roots, where drives mount.
    drives: Vec<PathBuf>,
    /// The machine's temporary folders, by their real paths.
    temp: Vec<PathBuf>,
    /// `folders.json`.
    file: PathBuf,
    /// `lexebot`'s own places, which no share opens.
    protected: Vec<Protected>,
    /// The machine whose sandbox commands run in, `None` while it is off.
    sandbox: Option<Machine>,
    /// What the file holds, which a change writes whole before it holds.
    shared: Mutex<Vec<Share>>,
    bounds: watch::Sender<Bounds>,
}

/// A folder the user shares.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Share {
    /// Its absolute real path.
    pub path: PathBuf,
    pub access: Access,
}

/// What a share lets the agent do.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", from = "String")]
pub enum Access {
    /// Read and list it. An access this version doesn't know reads so.
    Read,
    /// Also add to, change, rename and remove what it holds.
    Change,
}

/// `folders.json`.
#[derive(Serialize, Deserialize)]
struct List {
    version: u32,
    shared: Vec<Share>,
}

impl Folders {
    /// The folders `shared` on `machine`, whose commands run in its sandbox
    /// if `sandboxed`, `protected` its walls' protected places.
    pub fn new(
        machine: &Machine,
        protected: Vec<Protected>,
        shared: Vec<Share>,
        sandboxed: bool,
    ) -> anyhow::Result<Self> {
        let home = helpers::real(&machine.home);
        let sandbox = sandboxed.then(|| machine.clone());
        let bounds = helpers::bounds(
            &machine.drives,
            &home,
            &machine.temp,
            &protected,
            sandbox.as_ref(),
            &shared,
        )
        .map_err(anyhow::Error::msg)?;
        Ok(Self {
            home,
            drives: machine.drives.clone(),
            temp: machine.temp.clone(),
            file: machine.state_dir.join(MachineFiles::FOLDERS),
            protected,
            sandbox,
            shared: Mutex::new(shared),
            bounds: watch::channel(bounds).0,
        })
    }

    /// The folders shared on `machine`, and `~/lexebot` made if missing.
    /// A home from before the list, whose `config.json` is there but not its
    /// list, keeps its reach: it gets a list that shares the home folder,
    /// each guarded place, and each other root there is, to change.
    pub fn read(machine: &Machine) -> anyhow::Result<Vec<Share>> {
        let (home, state_dir) = (&machine.home, &machine.state_dir);
        let own = home.join(OWN);
        fs::create_dir_all(&own)
            .with_context(|| format!("Failed to make {}", own.display()))?;
        let file = state_dir.join(MachineFiles::FOLDERS);
        let shown = file.display();
        let data = match fs::read(&file) {
            Ok(data) => data,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if !state_dir.join(MachineFiles::CONFIG).exists() {
                    return Ok(Vec::new());
                }
                let shared =
                    helpers::kept(&machine.drives, &helpers::real(home));
                helpers::write(&file, &shared)
                    .with_context(|| format!("Failed to write {shown}"))?;
                return Ok(shared);
            }
            Err(e) => bail!("Failed to read {shown}: {e}"),
        };
        let list =
            serde_json::from_slice::<List>(&data).with_context(|| {
                format!("{shown} doesn't parse, so no folder can be shared")
            })?;
        if list.version != 1 {
            let version = list.version;
            bail!("{shown} is of version {version}, newer than lexebot reads");
        }
        if let Some(share) = list.shared.iter().find(|s| !s.path.is_absolute())
        {
            let path = share.path.display();
            bail!("{shown} shares {path}, which isn't an absolute path");
        }
        Ok(list.shared)
    }

    /// The whitelist for `shared` on `machine`.
    pub fn whitelist_for(machine: &Machine, shared: &[Share]) -> Whitelist {
        let home = helpers::real(&machine.home);
        helpers::whitelist(&machine.drives, &home, &machine.temp, shared)
    }

    /// Whether the real path `real` is, or is in, a place that holds keys
    /// or logins, in the home folder at `home`.
    pub fn guarded(home: &Path, real: &Path) -> bool {
        let home = helpers::real(home);
        let guarded = GUARDED.iter().chain(&GUARDED_HERE);
        let mut places =
            guarded.flat_map(|rel| helpers::places(&home, rel, true));
        places.any(|place| real.starts_with(place))
    }

    /// Writes the empty list to `state_dir`, as login does on a machine
    /// that has none, unless one is there.
    pub fn create_empty(state_dir: &Path) -> io::Result<()> {
        let file = state_dir.join(MachineFiles::FOLDERS);
        match start::create_whole(&file, &helpers::json(&[])) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            created => created,
        }
    }

    /// The bounds as they are, and as each change makes them.
    pub fn bounds(&self) -> watch::Receiver<Bounds> {
        self.bounds.subscribe()
    }

    /// The user's home folder, by its real path.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// This machine as a device's Files view reaches it, as the list is now:
    /// only what the shares hold, by real paths, and in them what the
    /// agent's file calls reach. So, unlike the agent, it reaches neither
    /// the places programs need nor anything outside the governed roots.
    /// Each share is a root too, so that no call moves or removes a share,
    /// or what holds one.
    pub fn files_computer(&self) -> LocalComputer {
        // The list, and the whitelist made of it, as one change left them.
        let shared = self.shared.lock().unwrap();
        let mut whitelist = Whitelist::clone(&self.whitelist());
        let own = helpers::own(&self.home);
        let shares = shared.iter().map(|share| share.path.clone());
        let roots = [PathBuf::from("/"), own].into_iter().chain(shares);
        whitelist.roots = roots.collect();
        drop(shared);
        whitelist
            .places
            .retain(|place| !matches!(place.kind, PlaceKind::Tool(_)));

        let bounds = Bounds {
            whitelist: Some(Arc::new(whitelist)),
            ..Bounds::default()
        };
        let fence = Fence {
            protected: self.protected.clone(),
            bounds: bounds.fixed(),
            ..Fence::default()
        };
        LocalComputer::fenced(self.home.clone(), fence)
    }

    /// The share that holds the path `path`, the deepest if several do.
    pub fn share_of(&self, path: &Path) -> Option<Share> {
        self.list()
            .into_iter()
            .filter(|share| path.starts_with(&share.path))
            .max_by_key(|share| share.path.components().count())
    }

    /// `path` as a device's Files view shows it: from `~` in the home
    /// folder, and otherwise absolute.
    pub fn shown(&self, path: &Path) -> String {
        helpers::from_home(&self.home, path)
    }

    /// Whether `path` is one of `lexebot`'s own places.
    pub fn is_protected(&self, path: &Path) -> bool {
        self.protected.iter().any(|place| place.path == path)
    }

    /// The shared folders, `~/lexebot` first.
    pub fn list(&self) -> Vec<Share> {
        let own = Share {
            path: helpers::own(&self.home),
            access: Access::Change,
        };
        let shared = self.shared.lock().unwrap().clone();
        [own].into_iter().chain(shared).collect()
    }

    /// The `<folders>` section's text: the folders shared, as the list is
    /// now, how the agent asks for another, that it asks before installing,
    /// and on macOS what the sandbox refuses.
    pub fn section(&self) -> String {
        let shown = |path: &Path| helpers::shown(&self.home, path);
        let own = shown(&helpers::own(&self.home));
        let shared = self.shared.lock().unwrap().clone();
        let mut lines = vec![
            helpers::SHARED.to_owned(),
            format!("- {own}: yours, to read and change. {}", helpers::OWN_USE),
        ];
        lines.extend(shared.iter().map(|share| {
            let path = shown(&share.path);
            format!("- {path}: to {}.", share.access.shown())
        }));

        // The guarded places that a share holds, but doesn't name.
        let whitelist = self.whitelist();
        let closed = GUARDED.iter().chain(&GUARDED_HERE).filter(|rel| {
            let Ok(real) = self.home.join(rel).canonicalize() else {
                return false;
            };
            let held = shared.iter().any(|share| real.starts_with(&share.path));
            held && whitelist.reach(&real) == Reach::None
        });
        let closed = closed.map(|rel| format!("~/{rel}")).collect::<Vec<_>>();
        if !closed.is_empty() {
            let closed = closed.join(", ");
            lines.push(format!(
                "Closed inside them, unless shared by name: {closed}."
            ));
        }

        lines.push(helpers::CLOSED.to_owned());
        lines.push(helpers::LINKS.to_owned());
        lines.push(helpers::INSTALL.to_owned());
        if self.bounds.borrow().workdir.is_some() {
            lines.push(format!("Commands start in {own}."));
        }
        if self.sandbox.is_some() {
            lines.push(helpers::SANDBOX.to_owned());
        }
        lines.join("\n")
    }

    /// The agent's reach at the real path `real`, as the list is now.
    pub fn reach(&self, real: &Path) -> Reach {
        self.whitelist().reach(real)
    }

    /// The whitelist, as the list is now.
    pub fn whitelist(&self) -> Arc<Whitelist> {
        let whitelist = self.bounds.borrow().whitelist.clone();
        whitelist.unwrap_or_default()
    }

    /// Shares the folder at `path` to `access`, or changes the access it is
    /// shared to, and returns the share, by its real path. Refuses, in
    /// words, what [`Self::refusal`] says.
    pub fn share(&self, path: &Path, access: Access) -> Result<Share, String> {
        let real = helpers::real(path);
        if let Some(why) = self.refusal(&real, access) {
            return Err(why);
        }
        let share = Share { path: real, access };
        self.change(|shared| {
            match shared.iter_mut().find(|s| s.path == share.path) {
                Some(shared) => shared.access = access,
                None => shared.push(share.clone()),
            }
            Ok(())
        })?;
        Ok(share)
    }

    /// Stops sharing the folder shared at exactly `path`.
    pub fn unshare(&self, path: &Path) -> Result<(), String> {
        let shown = path.display();
        if path == helpers::own(&self.home) {
            return Err(format!("{shown} is the agent's own, always shared"));
        }
        self.change(|shared| {
            let before = shared.len();
            shared.retain(|share| share.path != path);
            match shared.len() < before {
                true => Ok(()),
                false => Err(format!("{shown} isn't shared")),
            }
        })
    }

    /// Why the folder at the real path `real` can't be shared to `access`,
    /// if it can't: it isn't an existing folder, it is or is inside a place
    /// of `lexebot`'s own, or it is `~/lexebot`. Of those no root holds, one
    /// that holds a root can't be, as it would open what is beside the
    /// root, nor can one to read only, which the agent reads already. A
    /// place of `lexebot`'s own that it holds stays closed.
    pub fn refusal(&self, real: &Path, access: Access) -> Option<String> {
        let shown = helpers::escaped(real);
        if !real.is_absolute() || !real.is_dir() {
            return Some(format!("{shown} isn't an existing folder"));
        }
        if real.to_str().is_none() {
            return Some(format!("{shown} isn't UTF-8, which lexebot needs"));
        }
        if self
            .protected
            .iter()
            .any(|place| real.starts_with(&place.path))
        {
            return Some(format!("{shown} is lexebot's own, never shared"));
        }
        let whitelist = self.whitelist();
        if !whitelist.governs(real) {
            let held = whitelist.roots.iter().find(|r| r.starts_with(real));
            if let Some(root) = held {
                let root = helpers::escaped(root);
                return Some(format!(
                    "{shown} holds {root}, so it is never shared whole"
                ));
            }
            if access == Access::Read {
                return Some(format!(
                    "{shown} is already open to the agent to read"
                ));
            }
        }
        if real == helpers::own(&self.home) {
            return Some(format!("{shown} is the agent's own, always shared"));
        }
        None
    }

    /// Changes the list with `change`, then writes it whole and rebuilds
    /// the bounds, unless either fails, which leaves it as it was.
    fn change(
        &self,
        change: impl FnOnce(&mut Vec<Share>) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut shared = self.shared.lock().unwrap();
        let mut changed = shared.clone();
        change(&mut changed)?;
        let sandbox = self.sandbox.as_ref();
        let bounds = helpers::bounds(
            &self.drives,
            &self.home,
            &self.temp,
            &self.protected,
            sandbox,
            &changed,
        )?;
        helpers::write(&self.file, &changed).map_err(|e| {
            tracing::warn!("Failed to write the list of shared folders: {e}");
            "lexebot couldn't save the list".to_owned()
        })?;
        *shared = changed;
        self.bounds.send_replace(bounds);
        Ok(())
    }
}

impl Share {
    /// Its path as the agent reads it: from `~` in the home folder at
    /// `home`, control characters escaped.
    pub fn shown(&self, home: &Path) -> String {
        helpers::shown(&helpers::real(home), &self.path)
    }
}

impl Access {
    /// What the agent may do, in words.
    pub fn shown(self) -> &'static str {
        match self {
            Self::Read => "read only",
            Self::Change => "read and change",
        }
    }
}

impl From<String> for Access {
    fn from(access: String) -> Self {
        match access.as_str() {
            "change" => Self::Change,
            _ => Self::Read,
        }
    }
}

impl From<Access> for Reach {
    fn from(access: Access) -> Self {
        match access {
            Access::Read => Self::Read,
            Access::Change => Self::Change,
        }
    }
}

/// The places that hold keys or logins, from the home folder, on every
/// system.
const GUARDED: [&str; 3] = [".ssh", ".aws", ".gnupg"];

/// The places that hold keys or logins on this system: its keychains, and
/// the browsers' profiles, whose cookies are the user's logins everywhere.
#[cfg(target_os = "macos")]
const GUARDED_HERE: [&str; 12] = [
    "Library/Keychains",
    "Library/Safari",
    "Library/Cookies",
    "Library/Containers/com.apple.Safari",
    "Library/Application Support/Google/Chrome",
    "Library/Application Support/Chromium",
    "Library/Application Support/BraveSoftware",
    "Library/Application Support/Microsoft Edge",
    "Library/Application Support/Firefox",
    "Library/Application Support/Arc",
    "Library/Application Support/Vivaldi",
    "Library/Application Support/com.operasoftware.Opera",
];
#[cfg(not(target_os = "macos"))]
const GUARDED_HERE: [&str; 8] = [
    ".local/share/keyrings",
    ".mozilla",
    ".config/google-chrome",
    ".config/chromium",
    ".config/BraveSoftware",
    ".config/microsoft-edge",
    ".config/vivaldi",
    ".config/opera",
];

/// What programs need, from the home folder: what holds them or their
/// settings, to read, and their caches, to change. Where a program keeps
/// keys or tokens is left out, and so closed. The `shell` tool's `bash -c`
/// reads no start-up file of the home folder. Cargo locks its caches with
/// the files beside them.
const TOOLS: [(&str, Reach); 42] = [
    (".gitconfig", Reach::Read),
    (".config/git", Reach::Read),
    (".cargo/bin", Reach::Read),
    (".cargo/config.toml", Reach::Read),
    (".cargo/env", Reach::Read),
    (".rustup", Reach::Read),
    (".nvm", Reach::Read),
    (".volta", Reach::Read),
    (".bun", Reach::Read),
    (".deno", Reach::Read),
    (".pyenv", Reach::Read),
    (".rbenv", Reach::Read),
    (".asdf", Reach::Read),
    (".local/bin", Reach::Read),
    (".local/share/mise", Reach::Read),
    (".config/mise", Reach::Read),
    (".tool-versions", Reach::Read),
    ("go/bin", Reach::Read),
    (".nix-profile", Reach::Read),
    (".nix-defexpr", Reach::Read),
    (".nix-channels", Reach::Read),
    (".local/state/nix", Reach::Read),
    (".config/nix", Reach::Read),
    (".sdkman", Reach::Read),
    ("Library/Python", Reach::Read),
    (".local/lib", Reach::Read),
    (".local/pipx", Reach::Read),
    (".config/pip", Reach::Read),
    (".cache", Reach::Change),
    ("Library/Caches", Reach::Change),
    (".cargo/registry", Reach::Change),
    (".cargo/git", Reach::Change),
    (".cargo/.package-cache", Reach::Change),
    (".cargo/.package-cache-mutate", Reach::Change),
    (".cargo/.global-cache", Reach::Change),
    (".npm", Reach::Change),
    (".pnpm-store", Reach::Change),
    ("Library/pnpm", Reach::Change),
    (".yarn", Reach::Change),
    (".gradle", Reach::Change),
    (".m2", Reach::Change),
    ("go/pkg", Reach::Change),
];

mod helpers {
    use super::*;

    /// How the `<folders>` section starts.
    pub(super) const SHARED: &str = "You work on the user's own computer, \
        in the folders the user shares with you:";

    /// What `~/lexebot` is for.
    pub(super) const OWN_USE: &str = "Keep your own files here.";

    /// What the `<folders>` section says of the rest, in the home folder
    /// and other drives, and outside them.
    pub(super) const CLOSED: &str = "The rest of the user's home folder, \
        and other drives, are closed to you: a file tool refuses them and a \
        command finds them missing or forbidden. If the task needs a folder \
        that is not shared, call request_folder: the user decides, on the \
        computer itself. Look for no other way in.\n\
        Outside the home folder and other drives you can read, but change \
        only the temporary folders, such as `/tmp`. To change a folder \
        there, call request_folder for it.";

    /// What the `<folders>` section says of links to files, which open in
    /// the client's Files.
    pub(super) const LINKS: &str = "A link to a file or a folder opens for \
        the user only inside the folders shared with you.";

    /// What the `<folders>` section says of installing.
    pub(super) const INSTALL: &str = "This is the user's own computer: ask \
        before you install anything on it. A command that installs outside \
        the folders shared with you, such as `brew install`, is refused: \
        give the user the command to run themselves.";

    /// What the `<folders>` section says while commands run in the
    /// sandbox.
    #[cfg(target_os = "macos")]
    pub(super) const SANDBOX: &str = "Commands run in macOS's sandbox. In it \
        `open`, Apple events to other apps, Services, `shortcuts`, the \
        clipboard (`pbcopy`, `pbpaste`) and new `launchctl` jobs are refused, \
        and so is `defaults write` unless `~/Library/Preferences` is shared \
        to change. `SSH_AUTH_SOCK` is set only when `~/.ssh` is shared. \
        `diskutil` does not work, and `hdiutil attach` exits 0 without \
        attaching anything. `swift build` needs `--disable-sandbox`. When the \
        task needs one of the refused things, give the user the command to \
        run themselves.";
    /// What the `<folders>` section says while commands run in the
    /// sandbox.
    #[cfg(not(target_os = "macos"))]
    pub(super) const SANDBOX: &str = "Commands run in a sandbox. In it the \
        desktop's display and sound are not given to commands, so a program \
        that needs a window must run headless. An X server for later \
        commands must be started with `-nolisten local`, as in `Xvfb :99 \
        -nolisten local`; `xvfb-run` works within one command. \
        `SSH_AUTH_SOCK` is set only when `~/.ssh` is shared, and the user's \
        gpg agent is reachable only when `~/.gnupg` is. The user's session \
        bus and service manager are closed. When the task needs one of \
        these, ask for the folder or give the user the command to run \
        themselves.";

    /// The bounds of the agent of a home whose user's home folder is at the
    /// real path `home`, its temporary folders at `temp`, for `shared`, its
    /// commands run in `sandbox`'s sandbox if any: they start in
    /// `~/lexebot` if the agent can't read the home folder.
    pub(super) fn bounds(
        drives: &[PathBuf],
        home: &Path,
        temp: &[PathBuf],
        protected: &[Protected],
        sandbox: Option<&Machine>,
        shared: &[Share],
    ) -> Result<Bounds, String> {
        let whitelist = Arc::new(whitelist(drives, home, temp, shared));
        let sandbox = match sandbox {
            Some(machine) => {
                let wrapper =
                    LiveWrapper::new(machine, protected, whitelist.clone())?;
                Some(Arc::new(wrapper) as Arc<dyn Wrapper>)
            }
            None => None,
        };
        let workdir = (whitelist.reach(home) == Reach::None).then(|| own(home));
        Ok(Bounds {
            sandbox,
            whitelist: Some(whitelist),
            workdir,
        })
    }

    /// The whitelist for `shared` and `~/lexebot`, with the guarded and
    /// tool places there are, and the temporary folders at `temp`, open to
    /// change, the user's home folder at the real path `home` and the other
    /// roots at `drives`. A guarded place is guarded though missing, so that
    /// a command that makes it can't then use it.
    pub(super) fn whitelist(
        drives: &[PathBuf],
        home: &Path,
        temp: &[PathBuf],
        shared: &[Share],
    ) -> Whitelist {
        let roots = [home.to_owned()].into_iter().chain(roots(drives));
        let roots = roots.collect();
        let own = Share {
            path: own(home),
            access: Access::Change,
        };
        let shared = shared.iter().chain([&own]).map(|share| Place {
            path: share.path.clone(),
            kind: PlaceKind::Shared(share.access.into()),
        });
        let guarded = GUARDED.iter().chain(&GUARDED_HERE);
        let guarded = guarded.flat_map(|rel| {
            let paths = places(home, rel, true);
            paths.into_iter().map(|path| Place {
                path,
                kind: PlaceKind::Guarded,
            })
        });
        let tools = TOOLS.iter().flat_map(|(rel, reach)| {
            let paths = places(home, rel, false);
            paths.into_iter().map(|path| Place {
                path,
                kind: PlaceKind::Tool(*reach),
            })
        });
        let temp = temp.iter().map(|path| Place {
            path: path.clone(),
            kind: PlaceKind::Tool(Reach::Change),
        });
        Whitelist {
            roots,
            places: shared.chain(guarded).chain(tools).chain(temp).collect(),
        }
    }

    /// The list a home from before the list gets, which keeps its reach:
    /// the home folder at the real path `home`, each guarded place there,
    /// and each other root, to change.
    pub(super) fn kept(drives: &[PathBuf], home: &Path) -> Vec<Share> {
        let guarded = GUARDED.iter().chain(&GUARDED_HERE);
        let guarded = guarded.flat_map(|rel| places(home, rel, false));
        [home.to_owned()]
            .into_iter()
            .chain(guarded.filter(|path| !path.is_symlink()))
            .chain(drives.iter().filter_map(|dir| dir.canonicalize().ok()))
            .map(|path| Share {
                path,
                access: Access::Change,
            })
            .collect()
    }

    /// The paths of the place `rel` in the home folder at the real path
    /// `home`, each once:
    ///
    /// - its real path, where calls and commands reach it;
    /// - its own path with the folders above it resolved, as a missing place
    ///   would be there, and replacing a link at the place writes there;
    /// - its plain path, as a folder put in place of a link above the place
    ///   holds it there, and a sandbox that empties that link away mounts it
    ///   there.
    ///
    /// A place that isn't there has none unless `missing`.
    pub(super) fn places(
        home: &Path,
        rel: &str,
        missing: bool,
    ) -> Vec<PathBuf> {
        let path = home.join(rel);
        let own = match path.parent().zip(path.file_name()) {
            Some((dir, name)) => start::resolved(dir).join(name),
            None => path.clone(),
        };
        let real = path.canonicalize().ok();
        if real.is_none() && !missing && !own.is_symlink() {
            return Vec::new();
        }
        let mut paths = vec![path, own];
        paths.extend(real);
        paths.dedup();
        paths
    }

    /// The roots at `drives`: each by its real path if it is there, and
    /// else by its own, so that a drive mounted there later is governed
    /// too.
    fn roots(drives: &[PathBuf]) -> impl Iterator<Item = PathBuf> {
        let real = |dir: &PathBuf| dir.canonicalize().unwrap_or(dir.clone());
        drives.iter().map(real)
    }

    /// `~/lexebot`, in the home folder at the real path `home`.
    pub(super) fn own(home: &Path) -> PathBuf {
        let own = home.join(OWN);
        own.canonicalize().unwrap_or(own)
    }

    /// `path` as the agent reads it: from `~` in the home folder at `home`,
    /// [`escaped`].
    pub(super) fn shown(home: &Path, path: &Path) -> String {
        match path.strip_prefix(home) {
            Ok(rel) if rel.as_os_str().is_empty() => "~".to_owned(),
            Ok(rel) => format!("~/{}", escaped(rel)),
            Err(_) => escaped(path),
        }
    }

    /// `path` with every control character escaped, newline and tab
    /// included, so that a folder's name can't break its line.
    pub(super) fn escaped(path: &Path) -> String {
        let shown = path.display().to_string();
        if !shown.contains(char::is_control) {
            return shown;
        }
        shown.chars().fold(String::new(), |mut text, c| {
            match c.is_control() {
                true => text.extend(c.escape_default()),
                false => text.push(c),
            }
            text
        })
    }

    /// `path`, from `~` if it is in the home folder at `home`.
    pub(super) fn from_home(home: &Path, path: &Path) -> String {
        match path.strip_prefix(home) {
            Ok(rel) if rel.as_os_str().is_empty() => "~".to_owned(),
            Ok(rel) => format!("~/{}", rel.display()),
            Err(_) => path.display().to_string(),
        }
    }

    /// `path`'s real path, or `path` if it can't be resolved.
    pub(super) fn real(path: &Path) -> PathBuf {
        path.canonicalize().unwrap_or_else(|_| path.to_owned())
    }

    /// Writes `shared` to `file` whole, for its owner alone.
    pub(super) fn write(file: &Path, shared: &[Share]) -> io::Result<()> {
        start::write_whole(file, &json(shared))
    }

    /// The file's bytes for `shared`.
    pub(super) fn json(shared: &[Share]) -> Vec<u8> {
        let list = List {
            version: 1,
            shared: shared.to_vec(),
        };
        serde_json::to_vec_pretty(&list).expect("Serializes")
    }
}

#[cfg(test)]
mod test {
    use std::{
        os::unix::fs::{PermissionsExt, symlink},
        slice,
    };

    use lexe_bot_agent::computer::{
        Computer, ComputerError,
        local::{self, Fence, LocalComputer},
    };
    use serde_json::json;

    use super::*;

    /// A machine whose home folder, with `~/lexebot`, and state directory
    /// are in `temp`.
    pub(super) fn machine(temp: &Path) -> Machine {
        let home = temp.canonicalize().unwrap().join("home");
        let state_dir = home.join(".lexe-bot");
        fs::create_dir_all(&state_dir).unwrap();
        fs::create_dir(home.join(OWN)).unwrap();
        // The user's places that a test makes, in this home instead.
        Machine {
            #[cfg(target_os = "linux")]
            emacs: vec![home.join("emacs")],
            #[cfg(target_os = "linux")]
            own_run: home.join("own-run"),
            ssh_agent: None,
            ..Machine::of(&home, &state_dir)
        }
    }

    /// The folders `shared` on `machine`, its state directory protected.
    pub(super) fn folders(machine: &Machine, shared: Vec<Share>) -> Folders {
        let protected = vec![Protected {
            path: machine.state_dir.clone(),
            access: local::Access::None,
        }];
        Folders::new(machine, protected, shared, false).unwrap()
    }

    pub(super) fn share(path: &Path, access: Access) -> Share {
        Share {
            path: path.to_owned(),
            access,
        }
    }

    /// A share reads from `~` in the home folder, found through a link to
    /// it too, escaped, and in full outside it.
    #[test]
    fn a_share_as_shown() {
        let temp = tempfile::tempdir().unwrap();
        let home = machine(temp.path()).home;
        let link = temp.path().join("link");
        symlink(&home, &link).unwrap();
        let shown = |path: PathBuf| share(&path, Access::Read).shown(&link);

        assert_eq!(shown(home.clone()), "~");
        assert_eq!(shown(home.join("docs")), "~/docs");
        assert_eq!(shown(home.join("a\nb")), r"~/a\nb");
        assert_eq!(shown(PathBuf::from("/opt/docs")), "/opt/docs");
    }

    /// A root where drives mount is governed though missing, so that a drive
    /// mounted there later is closed until the user shares it.
    #[test]
    fn a_missing_drive_root_is_governed() {
        let temp = tempfile::tempdir().unwrap();
        // A stand-in for `/run/media`, which the first drive makes.
        let root = temp.path().canonicalize().unwrap().join("media");
        let machine = Machine {
            drives: vec![root.clone()],
            ..machine(temp.path())
        };
        let whitelist = folders(&machine, Vec::new()).whitelist();

        let drive = root.join("disk");
        fs::create_dir_all(&drive).unwrap();
        assert_eq!(whitelist.reach(&drive), Reach::None);
        assert_eq!(whitelist.reach(&drive.join("notes.txt")), Reach::None);
    }

    /// Outside the roots, the whitelist opens each temporary folder to
    /// change, and leaves the rest to read.
    #[test]
    fn outside_the_roots_only_temporary_folders_change() {
        let temp = tempfile::tempdir().unwrap();
        let outer = temp.path().canonicalize().unwrap();
        let tmp = outer.join("tmp");
        fs::create_dir(&tmp).unwrap();
        let machine = Machine {
            temp: vec![tmp.clone()],
            ..machine(temp.path())
        };
        let whitelist = folders(&machine, Vec::new()).whitelist();

        assert_eq!(whitelist.reach(&tmp.join("a")), Reach::Change);
        assert_eq!(whitelist.reach(&outer.join("a")), Reach::Read);
        assert_eq!(whitelist.reach(&machine.home.join("a")), Reach::None);
    }

    /// A home from before the list gets one that keeps its reach, written
    /// for its owner alone, and a second start changes nothing.
    #[test]
    fn a_home_from_before_the_list_keeps_its_reach() {
        let temp = tempfile::tempdir().unwrap();
        let machine = machine(temp.path());
        let (home, state_dir) = (&machine.home, &machine.state_dir);
        fs::create_dir(home.join(".ssh")).unwrap();
        fs::write(state_dir.join(MachineFiles::CONFIG), "{}").unwrap();

        let shared = Folders::read(&machine).unwrap();
        let ssh = home.join(".ssh");
        let kept = [share(home, Access::Change), share(&ssh, Access::Change)];
        assert_eq!(shared[..2], kept);
        // Then the other roots there are.
        let roots = &shared[2..];
        assert!(roots.iter().all(|root| root.access == Access::Change));
        assert!(roots.iter().all(|root| !root.path.starts_with(home)));
        let file = state_dir.join(MachineFiles::FOLDERS);
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);

        let written = fs::read(&file).unwrap();
        assert_eq!(Folders::read(&machine).unwrap(), shared);
        assert_eq!(fs::read(&file).unwrap(), written);
    }

    /// A machine that logs in shares nothing; a list is never replaced,
    /// and one that doesn't parse fails the start; an access this version
    /// doesn't know reads as read.
    #[test]
    fn a_new_machine_shares_nothing_and_a_list_stays() {
        let temp = tempfile::tempdir().unwrap();
        let machine = machine(temp.path());
        let state_dir = &machine.state_dir;
        let file = state_dir.join(MachineFiles::FOLDERS);
        let read = || Folders::read(&machine);

        assert_eq!(read().unwrap(), []);
        assert!(!file.exists());
        Folders::create_empty(state_dir).unwrap();
        fs::write(state_dir.join(MachineFiles::CONFIG), "{}").unwrap();
        assert_eq!(read().unwrap(), []);

        fs::write(&file, "{").unwrap();
        let error = read().unwrap_err().to_string();
        assert!(error.contains("doesn't parse"), "{error}");
        Folders::create_empty(state_dir).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"{");

        let list = json!({
            "version": 1,
            "shared": [{ "path": "/x", "access": "write" }],
        });
        fs::write(&file, list.to_string()).unwrap();
        assert_eq!(read().unwrap(), [share(Path::new("/x"), Access::Read)]);
    }

    /// Sharing refuses what isn't an existing folder, `lexebot`'s own
    /// places and `~/lexebot`, and outside the roots, a folder that holds
    /// one, and one to read only, which the agent reads already, though
    /// that one shares to change; a link is shared by its real path,
    /// sharing again changes the access, and a share is removed by its
    /// exact path.
    #[test]
    fn sharing_refuses_what_cant_be_shared() {
        let temp = tempfile::tempdir().unwrap();
        let machine = machine(temp.path());
        let (home, state_dir) = (&machine.home, &machine.state_dir);
        let docs = home.join("docs");
        let outside = home.parent().unwrap().join("outside");
        for dir in [&docs, &outside, &state_dir.join("sub")] {
            fs::create_dir(dir).unwrap();
        }
        fs::write(home.join("plain"), "plain").unwrap();
        symlink(&docs, home.join("to-docs")).unwrap();
        let folders = folders(&machine, Vec::new());

        let refused = |path: &Path| folders.share(path, Access::Read).err();
        let refusals = [
            (home.join("gone"), "isn't an existing folder"),
            (home.join("plain"), "isn't an existing folder"),
            (state_dir.clone(), "lexebot's own"),
            (state_dir.join("sub"), "lexebot's own"),
            (outside.clone(), "is already open to the agent to read"),
            (home.join(OWN), "the agent's own"),
        ];
        for (path, why) in refusals {
            let refusal = refused(&path).unwrap();
            assert!(refusal.contains(why), "{path:?}: {refusal}");
        }
        let above = home.parent().unwrap();
        let holds = format!(
            "{} holds {}, so it is never shared whole",
            above.display(),
            home.display()
        );
        for access in [Access::Read, Access::Change] {
            assert_eq!(folders.share(above, access), Err(holds.clone()));
        }

        let shared = folders.share(&home.join("to-docs"), Access::Read);
        assert_eq!(shared.unwrap(), share(&docs, Access::Read));
        folders.share(&docs, Access::Change).unwrap();
        let own = share(&home.join(OWN), Access::Change);
        let listed = [own.clone(), share(&docs, Access::Change)];
        assert_eq!(folders.list(), listed);
        assert_eq!(Folders::read(&machine).unwrap(), listed[1..]);

        let unshared = folders.unshare(&home.join("to-docs")).unwrap_err();
        assert!(unshared.contains("isn't shared"), "{unshared}");
        let unshared = folders.unshare(&home.join(OWN)).unwrap_err();
        assert!(unshared.contains("the agent's own"), "{unshared}");
        folders.unshare(&docs).unwrap();
        assert_eq!(folders.list(), slice::from_ref(&own));

        let shared = folders.share(&outside, Access::Change).unwrap();
        assert_eq!(shared, share(&outside, Access::Change));
        assert_eq!(folders.list(), [own, shared]);
    }

    /// The `<folders>` section lists the shares, `~/lexebot` first, names
    /// the guarded places a share holds but doesn't name, and says where
    /// commands start while the home folder is closed.
    #[test]
    fn the_section_says_what_is_shared() {
        let temp = tempfile::tempdir().unwrap();
        let machine = machine(temp.path());
        let home = &machine.home;
        for dir in ["dev/site", "Documents", ".ssh", "a\nb"] {
            fs::create_dir_all(home.join(dir)).unwrap();
        }
        let shared = vec![
            share(&home.join("dev/site"), Access::Change),
            share(&home.join("Documents"), Access::Read),
            share(&home.join("a\nb"), Access::Read),
        ];
        let folders = folders(&machine, shared);
        let start = helpers::SHARED;
        let rest = "The rest of the user's home folder, and other drives, \
            are closed to you: a file tool refuses them and a command finds \
            them missing or forbidden. If the task needs a folder that is not \
            shared, call request_folder: the user decides, on the computer \
            itself. Look for no other way in.\n\
            Outside the home folder and other drives you can read, but change \
            only the temporary folders, such as `/tmp`. To change a folder \
            there, call request_folder for it.\n\
            A link to a file or a folder opens for the user only inside the \
            folders shared with you.\n\
            This is the user's own computer: ask before you install anything \
            on it. A command that installs outside the folders shared with \
            you, such as `brew install`, is refused: give the user the \
            command to run themselves.";
        let own = "- ~/lexebot: yours, to read and change. Keep your own \
            files here.";
        let shares = "- ~/dev/site: to read and change.\n\
            - ~/Documents: to read only.\n\
            - ~/a\\nb: to read only.";
        let section = format!(
            "{start}\n{own}\n{shares}\n{rest}\nCommands start in ~/lexebot."
        );
        assert_eq!(folders.section(), section);

        folders.share(home, Access::Change).unwrap();
        let closed = "Closed inside them, unless shared by name: ~/.ssh.";
        let section = format!(
            "{start}\n{own}\n{shares}\n- ~: to read and change.\n\
             {closed}\n{rest}"
        );
        assert_eq!(folders.section(), section);
    }

    /// The section says what the sandbox refuses, only while commands run
    /// in it.
    #[test]
    fn the_section_says_what_the_sandbox_refuses() {
        let temp = tempfile::tempdir().unwrap();
        let machine = machine(temp.path());
        let says =
            |folders: &Folders| folders.section().contains(helpers::SANDBOX);
        assert!(!says(&folders(&machine, Vec::new())));

        let sandboxed = Folders::new(&machine, Vec::new(), Vec::new(), true);
        // Linux's sandbox can't be built on every machine, such as one
        // without bubblewrap.
        if cfg!(target_os = "linux") && sandboxed.is_err() {
            return;
        }
        assert!(says(&sandboxed.unwrap()));
    }

    /// A place is named by its plain path, by its own path with the folders
    /// above it resolved, and by its real path, each once.
    #[test]
    fn places_are_named_by_each_path() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let (home, other) = (temp.join("home"), temp.join("other"));
        let h = |rel: &str| home.join(rel);
        let o = |rel: &str| other.join(rel);
        for dir in [h("plain"), h("target"), o("there"), o("target")] {
            fs::create_dir_all(dir).unwrap();
        }
        let links = [
            (h("target"), h("link")),
            (h("nothing"), h("dangling")),
            (other.clone(), h("linked")),
            (o("target"), o("link")),
            (o("nothing"), o("dangling")),
        ];
        for (target, link) in links {
            symlink(target, link).unwrap();
        }

        // Each place, and its paths when a missing place is named.
        let named = [
            ("plain", vec![h("plain")]),
            ("link", vec![h("link"), h("target")]),
            ("dangling", vec![h("dangling")]),
            ("missing", vec![h("missing")]),
            ("linked/there", vec![h("linked/there"), o("there")]),
            (
                "linked/missing/deep",
                vec![h("linked/missing/deep"), o("missing/deep")],
            ),
            (
                "linked/link",
                vec![h("linked/link"), o("link"), o("target")],
            ),
            ("linked/dangling", vec![h("linked/dangling"), o("dangling")]),
        ];
        for (rel, paths) in named {
            assert_eq!(helpers::places(&home, rel, true), paths, "{rel}");
            let paths = match rel.contains("missing") {
                true => Vec::new(),
                false => paths,
            };
            assert_eq!(helpers::places(&home, rel, false), paths, "{rel}");
        }
    }

    /// A guarded place, and what is in it, is guarded, though missing or
    /// reached through a link; what holds it isn't.
    #[test]
    fn guarded_places_are_known() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let keys = home.join("keys");
        fs::create_dir(&keys).unwrap();
        symlink(&keys, home.join(".ssh")).unwrap();
        // A folder above a guarded place is a link elsewhere, and the place
        // is missing.
        let (linked, rest) = GUARDED_HERE[0].split_once('/').unwrap();
        let elsewhere = home.join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        symlink(&elsewhere, home.join(linked)).unwrap();

        let missing = &elsewhere.join(rest);
        for guarded in [&keys, &keys.join("id"), &home.join(".aws"), missing] {
            assert!(Folders::guarded(&home, guarded), "{guarded:?}");
        }
        for open in [&home, &home.join("keys-old"), &home.join(".config")] {
            assert!(!Folders::guarded(&home, open), "{open:?}");
        }
    }

    /// A change to the list holds for the next file call, and commands
    /// start in `~/lexebot` while the home folder is closed.
    #[tokio::test]
    async fn a_change_holds_for_the_next_call() {
        let temp = tempfile::tempdir().unwrap();
        let machine = machine(temp.path());
        let home = &machine.home;
        let docs = home.join("docs");
        fs::create_dir(&docs).unwrap();
        fs::write(docs.join("a"), "doc").unwrap();
        let folders = folders(&machine, Vec::new());
        let fence = Fence {
            bounds: folders.bounds(),
            ..Fence::default()
        };
        let computer = LocalComputer::fenced(home.clone(), fence);
        let file = &docs.join("a");

        let read = computer.read(file, None).await;
        assert!(matches!(read, Err(ComputerError::Unshared(_))), "{read:?}");
        assert_eq!(folders.bounds().borrow().workdir, Some(home.join(OWN)));

        folders.share(&docs, Access::Read).unwrap();
        assert_eq!(computer.read(file, None).await.unwrap().data, b"doc");
        let written = computer.write(file, b"x").await;
        assert!(matches!(written, Err(ComputerError::ReadOnly(_))));

        folders.share(home, Access::Read).unwrap();
        assert_eq!(folders.bounds().borrow().workdir, None);
    }
}
