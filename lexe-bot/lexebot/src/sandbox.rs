//! The walls between a machine home's agent and what `lexebot` keeps, and
//! what the user doesn't share: the places its file calls refuse, and the
//! sandbox its commands run in, both built from one list of protected
//! places and the whitelist of shared folders.
//!
//! On macOS a command runs under Seatbelt (`sandbox-exec`), with a profile
//! that allows everything but what it denies. On Linux it runs under
//! bubblewrap, in a mount namespace where each folder the user governs is
//! empty but for what the whitelist gives, the rest is read-only but what a
//! place there opens to change, the protected places are hidden or
//! read-only, and in a user namespace of its own. At start a probe runs
//! a command inside, and the sandbox is in force only if that command
//! can't see the state directory, directly or through another process's
//! `/proc` entry. Otherwise it is off, for the reason the probe found, and
//! every call that runs a program asks for approval.

use std::{
    collections::BTreeSet,
    env, fs, io,
    os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};

use lexe_bot_agent::computer::local::{
    Access, Bounds, Fence, Protected, Wrapper,
    reach::{Place, PlaceKind, Reach, Whitelist},
};
use lexe_bot_core::session::SandboxState;

use crate::{folders::Folders, service::Service, start};

/// What walls a machine home's agent off from what `lexebot` keeps.
#[derive(Clone, Debug)]
pub struct Walls {
    /// The user's home directory, where the agent works and its relative
    /// paths resolve, unless the fence's bounds give a `workdir`.
    pub home: PathBuf,
    /// The places its file calls refuse, which its sandbox protects too.
    pub protected: Vec<Protected>,
    pub sandbox: Sandbox,
    /// Variables each command in the sandbox runs with.
    pub env: Vec<(String, String)>,
    /// The folders the user shares, which bound the agent's reach in the
    /// folders the user governs; `None` for all but the protected places.
    pub folders: Option<Arc<Folders>>,
}

/// Whether a machine home's commands run in the sandbox.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Sandbox {
    /// They do, each run by this program with these arguments.
    InForce(Vec<String>),
    /// They don't, for this reason, so each call that runs a program asks
    /// for approval.
    Off(String),
}

/// The paths of this machine that the walls are built around.
#[derive(Clone, Debug)]
pub struct Machine {
    /// The user's home directory.
    pub home: PathBuf,
    /// The roots besides the home directory, where other drives mount.
    pub drives: Vec<PathBuf>,
    pub state_dir: PathBuf,
    /// `lexebot`'s binaries: this one, the one its service runs, as the
    /// service names it, which may be a link, and the `tinfoil-proxy` it
    /// runs, if any.
    pub programs: Vec<PathBuf>,
    /// Where the user's tmux servers listen: `/tmp/tmux-<uid>`, and the
    /// same under `$TMUX_TMPDIR`.
    pub tmux: Vec<PathBuf>,
    /// The `TMUX_TMPDIR` of commands, where their own tmux servers listen.
    pub own_tmux: PathBuf,
    /// The temporary folders, by their real paths, which the agent changes
    /// outside the folders shared.
    pub temp: Vec<PathBuf>,
    /// `$SSH_AUTH_SOCK`, where the user's ssh agent listens.
    pub ssh_agent: Option<PathBuf>,
    /// Bubblewrap's real path, or why there is none the user can't
    /// replace.
    #[cfg(target_os = "linux")]
    pub bwrap: Result<PathBuf, String>,
    /// `$XDG_CONFIG_HOME`, where the user's services, their environment and
    /// autostart entries are.
    #[cfg(target_os = "linux")]
    pub config: PathBuf,
    /// Where the user's Emacs servers listen without a runtime directory:
    /// `/tmp/emacs<uid>`, and the same under `$TMPDIR`.
    #[cfg(target_os = "linux")]
    pub emacs: Vec<PathBuf>,
    /// The user's runtime directories, where the services of their session
    /// listen: `$XDG_RUNTIME_DIR`, and `/run/user/<uid>`.
    #[cfg(target_os = "linux")]
    pub runtime: Vec<PathBuf>,
    /// Those of `runtime` that no command could have made, moved or
    /// written, by real paths.
    #[cfg(target_os = "linux")]
    pub sealed: Vec<PathBuf>,
    /// Where commands' own runtime directory is kept, which replaces the
    /// user's, and their own X11 and ICE directories.
    #[cfg(target_os = "linux")]
    pub own_run: PathBuf,
    /// `/tmp/.X11-unix`, where X servers listen.
    #[cfg(target_os = "linux")]
    pub x11: PathBuf,
    /// `/tmp/.ICE-unix`, where the X session manager listens.
    #[cfg(target_os = "linux")]
    pub ice: PathBuf,
    /// `$DBUS_SESSION_BUS_ADDRESS`.
    #[cfg(target_os = "linux")]
    pub bus: Option<String>,
}

impl Walls {
    /// The walls of the home with `machine`'s paths, around the folders its
    /// user shares: its commands in the sandbox, if `sandbox` and the probe
    /// finds it holds. Fails if the list of folders can't be read.
    pub async fn build(
        machine: &Machine,
        sandbox: bool,
    ) -> anyhow::Result<Self> {
        let protected = protected(machine);
        let shared = Folders::read(machine)?;
        let whitelist = Folders::whitelist_for(machine, &shared);
        let sandbox = match sandbox {
            true => Sandbox::start(machine, &protected, &whitelist).await,
            false => Sandbox::Off("lexebot runs with --no-sandbox".to_owned()),
        };
        let env = match &sandbox {
            Sandbox::InForce(_) => {
                tracing::info!("Commands run in the sandbox");
                helpers::tmux_env(&machine.own_tmux)
            }
            Sandbox::Off(why) => {
                tracing::warn!(
                    "The sandbox is off, so every call that runs a program \
                     asks for approval: {why}"
                );
                Vec::new()
            }
        };
        let in_force = matches!(sandbox, Sandbox::InForce(_));
        let folders =
            Folders::new(machine, protected.clone(), shared, in_force)?;
        Ok(Self {
            home: machine.home.clone(),
            protected,
            sandbox,
            env,
            folders: Some(Arc::new(folders)),
        })
    }

    /// The fence of the home's computer.
    pub fn fence(&self) -> Fence {
        let bounds = match &self.folders {
            Some(folders) => folders.bounds(),
            None => {
                let bounds = Bounds {
                    sandbox: match &self.sandbox {
                        Sandbox::InForce(wrapper) =>
                            Some(Arc::new(wrapper.clone())),
                        Sandbox::Off(_) => None,
                    },
                    ..Bounds::default()
                };
                bounds.fixed()
            }
        };
        Fence {
            protected: self.protected.clone(),
            bounds,
            env: self.env.clone(),
            loopback_closed: true,
        }
    }

    /// Why the sandbox is off, if it is.
    pub fn off(&self) -> Option<&str> {
        match &self.sandbox {
            Sandbox::InForce(_) => None,
            Sandbox::Off(why) => Some(why),
        }
    }

    /// The sandbox, as clients are told of it.
    pub fn state(&self) -> SandboxState {
        match self.off() {
            None => SandboxState::InForce,
            Some(why) => SandboxState::Off {
                why: why.to_owned(),
            },
        }
    }
}

impl Machine {
    /// Where other drives mount.
    const DRIVES: [&str; 4] = ["/Volumes", "/media", "/mnt", "/run/media"];

    /// This machine's, for the home at `state_dir`, its user's home
    /// directory `home`.
    pub fn of(home: &Path, state_dir: &Path) -> Self {
        let home = home.to_owned();
        let service = Service::of(state_dir, None)
            .and_then(|service| service.program())
            .ok()
            .flatten();
        let programs = env::current_exe().into_iter().chain(service).collect();
        let uid = helpers::uid();
        let tmux_tmpdir =
            env::var_os("TMUX_TMPDIR").filter(|dir| !dir.is_empty());
        let tmux =
            [Some(PathBuf::from("/tmp")), tmux_tmpdir.map(PathBuf::from)]
                .into_iter()
                .flatten()
                .map(|dir| dir.join(format!("tmux-{uid}")))
                .collect();
        #[cfg(target_os = "linux")]
        let mut emacs = [PathBuf::from("/tmp"), env::temp_dir()]
            .map(|dir| dir.join(format!("emacs{uid}")))
            .to_vec();
        #[cfg(target_os = "linux")]
        emacs.dedup();
        #[cfg(target_os = "linux")]
        let runtime = Self::runtime(env::var_os("XDG_RUNTIME_DIR"), uid);
        let drives = Self::DRIVES.map(PathBuf::from).to_vec();
        Self {
            tmux,
            own_tmux: env::temp_dir().join(format!("lexe-bot-tmux-{uid}")),
            temp: Self::temp(&home, &drives),
            ssh_agent: env::var_os("SSH_AUTH_SOCK")
                .filter(|path| !path.is_empty())
                .map(PathBuf::from),
            #[cfg(target_os = "linux")]
            bwrap: Self::trusted_bwrap(
                &env::var_os("PATH").unwrap_or_default(),
            ),
            #[cfg(target_os = "linux")]
            config: Service::config_home(&home),
            #[cfg(target_os = "linux")]
            emacs,
            #[cfg(target_os = "linux")]
            sealed: Self::sealed(&runtime),
            #[cfg(target_os = "linux")]
            runtime,
            #[cfg(target_os = "linux")]
            own_run: env::temp_dir().join(format!("lexe-bot-run-{uid}")),
            #[cfg(target_os = "linux")]
            x11: PathBuf::from("/tmp/.X11-unix"),
            #[cfg(target_os = "linux")]
            ice: PathBuf::from("/tmp/.ICE-unix"),
            #[cfg(target_os = "linux")]
            bus: env::var("DBUS_SESSION_BUS_ADDRESS").ok(),
            home,
            drives,
            state_dir: state_dir.to_owned(),
            programs,
        }
    }

    /// The temporary folders of the user whose home directory is `home`,
    /// the other roots at `drives`: the system's, the user's own, and
    /// `$TMPDIR`, which commands inherit, as [`helpers::temp`] keeps them.
    fn temp(home: &Path, drives: &[PathBuf]) -> Vec<PathBuf> {
        // On macOS, `/tmp`, and the user's temporary and cache folders,
        // where compilers keep their module caches.
        #[cfg(target_os = "macos")]
        let system = [
            Some(PathBuf::from("/private/tmp")),
            helpers::darwin_dir(libc::_CS_DARWIN_USER_TEMP_DIR),
            helpers::darwin_dir(libc::_CS_DARWIN_USER_CACHE_DIR),
        ];
        #[cfg(not(target_os = "macos"))]
        let system = ["/tmp", "/var/tmp"].map(|dir| Some(PathBuf::from(dir)));
        let dirs = system.into_iter().flatten().chain([env::temp_dir()]);
        let roots = [home]
            .into_iter()
            .chain(drives.iter().map(PathBuf::as_path));
        let roots =
            roots.map(|dir| dir.canonicalize().unwrap_or_else(|_| dir.into()));
        helpers::temp(dirs, &roots.collect::<Vec<_>>())
    }

    /// The real path of the first bubblewrap on `path` that the user can't
    /// replace, which would run commands outside the sandbox while `lexebot`
    /// reports it in force. Each it passes over is logged.
    #[cfg(target_os = "linux")]
    pub fn trusted_bwrap(path: &std::ffi::OsStr) -> Result<PathBuf, String> {
        let candidates = env::split_paths(path)
            .map(|dir| dir.join("bwrap"))
            .filter(|bwrap| bwrap.is_file());
        let mut passed = Vec::new();
        for bwrap in candidates {
            match helpers::unreplaceable(&bwrap) {
                Ok(real) => return Ok(real),
                Err(why) => {
                    tracing::warn!("Passing over {}: {why}", bwrap.display());
                    passed.push(why);
                }
            }
        }
        match passed.is_empty() {
            true => Err("bubblewrap (bwrap) isn't installed".to_owned()),
            false => Err(format!(
                "no bubblewrap that the user can't replace: {}",
                passed.join("; ")
            )),
        }
    }

    /// The runtime directories of the user `uid`: `xdg`, the value of
    /// `$XDG_RUNTIME_DIR`, and `/run/user/<uid>`, which `systemd` makes
    /// whatever the variable says.
    #[cfg(target_os = "linux")]
    fn runtime(xdg: Option<std::ffi::OsString>, uid: u32) -> Vec<PathBuf> {
        let xdg = xdg.filter(|dir| !dir.is_empty()).map(PathBuf::from);
        let by_uid = PathBuf::from(format!("/run/user/{uid}"));
        let mut dirs = xdg.into_iter().chain([by_uid]).collect::<Vec<_>>();
        dirs.dedup();
        dirs
    }

    /// Those of `runtime` that no command could have made, moved or
    /// written, as no directory above them is the user's or writable by
    /// them: true of `/run/user/<uid>`, untrue of one in `/tmp` or the
    /// home folder.
    #[cfg(target_os = "linux")]
    fn sealed(runtime: &[PathBuf]) -> Vec<PathBuf> {
        let in_sealed = |dir: &PathBuf| {
            let above = dir.parent();
            above.is_some_and(|above| helpers::unreplaceable(above).is_ok())
        };
        let real = runtime.iter().map(|dir| start::resolved(dir));
        real.filter(in_sealed).collect()
    }
}

/// The places on `machine` that the agent's file calls refuse and its
/// sandbox protects, each with the attack it stops. Each is named by its
/// real path, and a link by its own path too, as replacing a link writes
/// there. A place that isn't there is left out.
pub fn protected(machine: &Machine) -> Vec<Protected> {
    // A directory that should be there, made, so that it is protected
    // before a command makes it.
    let made = |path: PathBuf| {
        let _ = fs::create_dir_all(&path);
        path
    };
    let mut places = vec![
        // `lexebot`'s keys, and its socket, which answers approvals.
        (machine.state_dir.clone(), Access::None),
    ];
    // `lexebot` itself, replaced, would run with the keys at its next start,
    // and its `tinfoil-proxy` would see every turn unchecked.
    let programs = machine.programs.iter().cloned();
    places.extend(programs.map(|program| (program, Access::Read)));
    // The sockets of the user's tmux servers, whose shells would run what a
    // command types outside the sandbox. Made, private as tmux wants them,
    // so that they are protected before a server makes them. tmux won't use
    // one that is a link or another user's, which is left out, as
    // protecting it would protect whatever a link there leads to.
    for dir in &machine.tmux {
        match helpers::users_dir(dir) {
            Ok(_) => places.push((dir.clone(), Access::None)),
            Err(why) => tracing::warn!("Not protecting tmux's sockets: {why}"),
        }
    }
    // The sockets of the user's Emacs servers, where `emacsclient --eval`
    // has Emacs run Lisp outside the sandbox, made and left out as tmux's
    // are.
    #[cfg(target_os = "linux")]
    for dir in &machine.emacs {
        match helpers::users_dir(dir) {
            Ok(_) => places.push((dir.clone(), Access::None)),
            Err(why) =>
                tracing::debug!("Not protecting Emacs's sockets: {why}"),
        }
    }
    #[cfg(target_os = "macos")]
    places.extend([
        // What launchd runs at login, outside the sandbox. `lexebot`'s own
        // service is there too.
        (
            made(machine.home.join("Library/LaunchAgents")),
            Access::Read,
        ),
        // cron's and at's spools: what they run, outside the sandbox. Only
        // root writes them now.
        (PathBuf::from("/usr/lib/cron"), Access::Read),
    ]);
    #[cfg(target_os = "linux")]
    {
        let config = &machine.config;
        places.extend([
            // The user's service manager's config: the user's services,
            // `lexebot`'s among them, which it runs outside the sandbox, and
            // in `user.conf` the environment it runs them with,
            // where `LD_PRELOAD` would load a library into each.
            // Then the services' directory, which may be a link.
            (config.join("systemd"), Access::Read),
            (made(config.join("systemd/user")), Access::Read),
            // More of that environment.
            (made(config.join("environment.d")), Access::Read),
            // What the desktop starts at login, outside the sandbox.
            (made(config.join("autostart")), Access::Read),
        ]);
        for runtime in &machine.runtime {
            places.extend([
                // The user's service manager's own socket: `systemd-run`
                // starts what it is told outside the sandbox.
                (runtime.join("systemd"), Access::None),
                // The session bus: D-Bus activation, and the service
                // manager, start what they are told outside the sandbox.
                (runtime.join("bus"), Access::None),
            ]);
        }
        let buses = helpers::bus_paths(machine.bus.as_deref());
        places.extend(buses.into_iter().map(|bus| (bus, Access::None)));
    }

    let mut protected = Vec::new();
    for (path, access) in places {
        let Ok(real) = path.canonicalize() else {
            continue;
        };
        let link = path.is_symlink().then_some(path);
        for path in link.into_iter().chain([real]) {
            let place = Protected { path, access };
            if !protected.contains(&place) {
                protected.push(place);
            }
        }
    }
    protected
}

impl Sandbox {
    /// Starts the sandbox around `protected` and within `whitelist` on
    /// `machine`, and probes that a command in it can't see the state
    /// directory's files.
    async fn start(
        machine: &Machine,
        protected: &[Protected],
        whitelist: &Whitelist,
    ) -> Self {
        let wrapper = match Self::wrapper(machine, protected, whitelist) {
            Ok(wrapper) => wrapper,
            Err(why) => return Self::Off(why),
        };
        Self::probe(wrapper, &machine.state_dir).await
    }

    /// The program, and its arguments, that run a command in the sandbox
    /// around `protected` on `machine`, within `whitelist`.
    pub fn wrapper(
        machine: &Machine,
        protected: &[Protected],
        whitelist: &Whitelist,
    ) -> Result<Vec<String>, String> {
        helpers::wrapper(machine, protected, whitelist)
    }

    /// `wrapper`'s sandbox, if a command in it sees nothing of `state_dir`,
    /// which must hold something, directly or through any process's root.
    pub async fn probe(wrapper: Vec<String>, state_dir: &Path) -> Self {
        /// How long the probe may take.
        const PATIENCE: Duration = Duration::from_secs(10);
        /// What the probe exits with if it sees the state directory's files.
        const SEEN: i32 = 3;

        let Some((program, args)) = wrapper.split_first() else {
            return Self::Off("There is no sandbox".to_owned());
        };
        let shown = state_dir.display();
        match fs::read_dir(state_dir).map(|mut dir| dir.next().is_some()) {
            Ok(true) => (),
            _ =>
                return Self::Off(format!(
                    "{shown} is empty, so lexebot can't test the sandbox"
                )),
        }
        // `/proc/<pid>/root` leads around a mount namespace, for a process
        // the kernel lets the command trace.
        let check = format!(
            "for dir in \"$1\" /proc/[0-9]*/root\"$1\"; do \
             [ -n \"$(ls -A \"$dir\" 2>/dev/null)\" ] && exit {SEEN}; \
             done; exit 0"
        );
        let output = tokio::process::Command::new(program)
            .args(args)
            .args(["/bin/sh", "-c", &check, "sh"])
            .arg(state_dir)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output();
        let output = match tokio::time::timeout(PATIENCE, output).await {
            Ok(Ok(output)) => output,
            Ok(Err(e)) =>
                return Self::Off(format!("{program} can't run: {e}")),
            Err(_) => return Self::Off(format!("{program} didn't finish")),
        };
        match output.status.code() {
            Some(0) => Self::InForce(wrapper),
            Some(SEEN) => Self::Off(format!(
                "a command in the sandbox can still reach {shown}"
            )),
            _ => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let why = stderr.lines().next().unwrap_or("no error said");
                Self::Off(format!("{program} fails: {why}"))
            }
        }
    }
}

/// The sandbox commands run in within a whitelist, built again for a
/// command that starts while other roots of it, or other paths of the
/// session it replaces, are there than at the last build, as bubblewrap
/// can mount only on a path that is there.
#[derive(Debug)]
pub struct LiveWrapper {
    machine: Machine,
    protected: Vec<Protected>,
    whitelist: Arc<Whitelist>,
    /// Which paths were there at the last build, and what it built.
    built: Mutex<(Vec<bool>, Vec<String>)>,
    /// What the sandbox's process does to itself before it runs.
    confine: Option<fn() -> io::Result<()>>,
}

impl LiveWrapper {
    /// The sandbox around `protected` on `machine`, within `whitelist`.
    pub fn new(
        machine: &Machine,
        protected: &[Protected],
        whitelist: Arc<Whitelist>,
    ) -> Result<Self, String> {
        let there = helpers::there(machine, &whitelist);
        let wrapper = helpers::wrapper(machine, protected, &whitelist)?;
        Ok(Self {
            machine: machine.clone(),
            protected: protected.to_vec(),
            whitelist,
            built: Mutex::new((there, wrapper)),
            #[cfg(target_os = "linux")]
            confine: machine.bwrap.as_deref().ok().and_then(landlock::scope),
            #[cfg(not(target_os = "linux"))]
            confine: None,
        })
    }
}

impl Wrapper for LiveWrapper {
    fn argv(&self) -> Result<Vec<String>, String> {
        let there = helpers::there(&self.machine, &self.whitelist);
        let mut built = self.built.lock().unwrap();
        if built.0 != there {
            let (machine, protected) = (&self.machine, &self.protected);
            let wrapper =
                helpers::wrapper(machine, protected, &self.whitelist)?;
            *built = (there, wrapper);
        }
        Ok(built.1.clone())
    }

    /// Built for each command, as few are private.
    #[cfg(target_os = "linux")]
    fn private_argv(&self) -> Result<Vec<String>, String> {
        let (machine, protected) = (&self.machine, &self.protected);
        helpers::private_wrapper(machine, protected, &self.whitelist)
    }

    fn confine(&self) -> Option<fn() -> io::Result<()>> {
        self.confine
    }
}

#[cfg(target_os = "macos")]
mod seatbelt {
    use super::*;

    /// The profile that allows a command everything but what it denies:
    /// in the roots of `whitelist` only what its places give, and outside
    /// them reading, and changing only what a place there opens.
    pub(super) fn profile(
        protected: &[Protected],
        pinned: &[PathBuf],
        whitelist: &Whitelist,
    ) -> Result<String, String> {
        let mut rules = [
            "(version 1)",
            "(allow default)",
            // Changes anywhere, which the places then allow where they
            // open to change, such as the temporary folders. Outside the
            // folders the user shares, a command would otherwise leave a
            // program where the user later runs it, as in `/opt/homebrew`.
            "(deny file-write* (subpath \"/\"))",
            // The devices that commands write: `/dev/null`, which shells
            // redirect to and git and ssh open to read and write;
            // `/dev/zero`, alike; `/dev/tty`, which bash and zsh open at
            // start; `/dev/dtracehelper`, which dyld opens in each process;
            // `/dev/ptmx` and a terminal it gives, `/dev/ttysN`, for a
            // pseudo-terminal, as `script` opens, which needs both; and
            // `/dev/fd/N`, as `> /dev/stdout` opens. `/dev/ttysN` names the
            // user's own terminals too, which Seatbelt can't tell apart.
            "(allow file-write* \
             (literal \"/dev/null\") (literal \"/dev/zero\") \
             (literal \"/dev/tty\") (literal \"/dev/dtracehelper\") \
             (literal \"/dev/ptmx\") \
             (regex #\"^/dev/fd/[0-9]+$\") (regex #\"^/dev/ttys[0-9]+$\"))",
        ]
        .map(str::to_owned)
        .to_vec();
        rules.extend(whitelisted(whitelist)?);
        for place in protected {
            // A socket holds nothing, so its rules name it alone.
            let meta = fs::symlink_metadata(&place.path);
            let socket = meta.is_ok_and(|meta| meta.file_type().is_socket());
            let kind = if socket { "literal" } else { "subpath" };
            let filter = format!("({kind} {})", helpers::quoted(&place.path)?);
            match place.access {
                // Reading `lexebot`'s keys, and answering approvals through its
                // socket.
                Access::None => rules.extend([
                    format!("(deny file-read* file-write* {filter})"),
                    format!(
                        "(deny network-outbound (remote unix-socket {filter}))"
                    ),
                ]),
                // Leaving what runs outside the sandbox.
                Access::Read =>
                    rules.push(format!("(deny file-write* {filter})")),
            }
        }
        // Renaming, replacing or removing a directory above a place, to take
        // the place out from under its rule. Each removes the directory's
        // own path, which nothing done inside it does, so what it holds can
        // still change.
        for path in pinned {
            let path = helpers::quoted(path)?;
            rules.push(format!("(deny file-write-unlink (literal {path}))"));
        }
        rules.extend(
            [
                // Clones of a folder: `clonefile` copies all a folder holds,
                // but Seatbelt judges only the folder, so a copy of one above
                // a closed place would open it. A file's clone is judged on
                // the file.
                "(deny file-clone (vnode-type DIRECTORY))",
                // Mounts on a folder the command names. What a volume holds
                // is judged by where it is mounted, so a command could mount
                // a drive from a closed place at an open one, or its own
                // volume on a folder it can't change, which programs outside
                // the sandbox then read. A mount point allowed where
                // commands write would let the first through, so none is
                // allowed anywhere.
                "(deny file-mount)",
                // Attaching a disk image, by hdiutil's driver or by the
                // service behind `diskutil image`. macOS mounts the image's
                // volume itself, at `/Volumes/<name>`, without asking the
                // sandbox, so a command could put its own volume at a
                // shared drive's path once that drive is unmounted.
                "(deny iokit-open \
                 (iokit-user-client-class \"IOHDIXControllerUserClient\"))",
                "(deny mach-lookup \
                 (xpc-service-name \"com.apple.diskimagescontroller\"))",
                // Reading and writing disks' nodes, which the user may do
                // for the images they attached, wherever those are mounted.
                // A node's metadata stays readable, for listings such as
                // `ls -l /dev`.
                "(deny file-read-data file-write* \
                 (regex #\"^/dev/r?disk[0-9]\"))",
                // diskarbitrationd mounts, unmounts and renames volumes, and
                // storagekitd erases and partitions disks, for any caller
                // and without asking about it.
                "(deny mach-lookup \
                 (global-name \"com.apple.DiskArbitration.diskarbitrationd\") \
                 (global-name \"com.apple.storagekitd\") \
                 (global-name \"com.apple.storagekitd.dm\"))",
                // Unmounting a volume the user owns, such as a shared
                // drive's, which would take it from its path.
                "(deny file-unmount)",
                // `searchfs`, which finds files by name across a volume, in
                // the closed places too.
                "(deny file-search)",
                // Jobs that launchd runs outside the sandbox: `launchctl
                // submit`, `bootstrap`.
                "(deny job-creation)",
                // Apps that LaunchServices starts outside the sandbox: `open`.
                "(deny lsopen)",
                // Apple events, which script apps outside the sandbox, such
                // as a terminal: `osascript`. Its sends are refused, and the
                // service that delivers them can't be reached.
                "(deny appleevent-send)",
                "(deny mach-lookup \
                 (global-name \"com.apple.coreservices.appleevents\"))",
                // Services, which apps perform outside the sandbox on what a
                // command hands them. Their list can't be read, nor the port
                // of an app that performs them reached, nor AppKit's services
                // that run those made as workflows and those for sandboxed
                // apps.
                "(deny mach-lookup \
                 (global-name \"com.apple.pbs.fetch_services\") \
                 (global-name-regex #\"\\.ServiceProvider$\") \
                 (xpc-service-name \
                 \"com.apple.automator.xpc.workflowServiceRunner\") \
                 (xpc-service-name \
                 \"com.apple.appkit.xpc.sandboxedServiceRunner\"))",
                // The pasteboard service, through which a command would read
                // what the user copied and change what they paste next:
                // `pbcopy`, `pbpaste`. Nor can it reach Universal Clipboard's
                // services, which pass the clipboard between devices.
                "(deny mach-lookup \
                 (global-name \"com.apple.pasteboard.1\") \
                 (global-name-regex \
                 #\"\\.ua(useractivity|shared)pasteboard\"))",
                // Shortcuts, which runs the user's shortcuts outside the
                // sandbox: `shortcuts run`.
                "(deny mach-lookup \
                 (global-name \"com.apple.siri.VoiceShortcuts.xpc\"))",
                // The service that shows an alert as the system's, which
                // could ask for the user's password in a dialog that
                // `lexebot` itself never shows.
                "(deny mach-lookup \
                 (global-name \"com.apple.UNCUserNotification\"))",
                // Changes to apps' preferences, where a preference can name a
                // program its app runs later, outside the sandbox. The
                // preferences service makes a change for a caller that holds
                // either this right or the right to write the file that
                // holds the preferences, so with this refused, a command
                // changes them exactly where it could write that file.
                "(deny user-preference-write)",
                // Keystrokes and clicks posted as the user's, which would
                // drive the apps outside the sandbox. Apple's profile for
                // its `writeconfig` helper refuses them too, with Apple
                // events.
                "(deny hid-control)",
                // Other processes' control and read ports, which a debugger
                // reads `lexebot`'s memory through.
                "(deny mach-priv-task-port mach-task-read (target others))",
                // `ps`, which is set-user-ID and so refused in the sandbox,
                // runs outside it, where it only reports processes.
                "(allow process-exec (with no-sandbox) (literal \"/bin/ps\"))",
            ]
            .map(str::to_owned),
        );
        // The keychain's services stay open, as git's, gh's and docker's
        // credential helpers keep their tokens there. So a command gets, with
        // no dialog, each item that trusts a program it runs.
        Ok(rules.join("\n"))
    }

    /// The rules that give commands `whitelist`'s reach, as the last rule
    /// that matches decides: each place's reach outside the roots, shallow
    /// to deep, then each root closed, then each place's reach in them,
    /// shallow to deep, so that a place outside that holds a root reaches
    /// nothing in it. A reach covers the sockets there, such as
    /// gpg-agent's, which signs as the user. Then each folder above a place
    /// in a root that gives some reach shows its metadata, so that a path
    /// to the place can be walked.
    fn whitelisted(whitelist: &Whitelist) -> Result<Vec<String>, String> {
        let places = helpers::ordered(whitelist).into_iter();
        let places = places.map(|place| (&place.path, place.kind.reach()));
        let (inside, outside) =
            places.partition::<Vec<_>, _>(|(path, _)| whitelist.governs(path));
        let roots = whitelist.roots.iter().map(|root| (root, Reach::None));
        let mut rules = Vec::new();
        for (path, reach) in outside.into_iter().chain(roots).chain(inside) {
            let path = helpers::quoted(path)?;
            let files = format!("(subpath {path})");
            let sockets = format!(
                "network-outbound (remote unix-socket (subpath {path}))"
            );
            rules.extend(match reach {
                Reach::Change => vec![
                    format!("(allow file-read* file-write* {files})"),
                    format!("(allow {sockets})"),
                ],
                Reach::Read => vec![
                    format!("(allow file-read* {files})"),
                    format!("(deny file-write* {files})"),
                    format!("(allow {sockets})"),
                ],
                Reach::None => vec![
                    format!("(deny file-read* file-write* {files})"),
                    format!("(deny {sockets})"),
                ],
            });
        }
        for dir in walked(whitelist) {
            let dir = helpers::quoted(&dir)?;
            rules.push(format!("(allow file-read-metadata (literal {dir}))"));
        }
        Ok(rules)
    }

    /// The folders above each place of `whitelist` that gives some reach,
    /// up to the root that holds it.
    fn walked(whitelist: &Whitelist) -> Vec<PathBuf> {
        let mut walked = whitelist
            .places
            .iter()
            .filter(|place| place.kind.reach() > Reach::None)
            .filter_map(|place| {
                let roots = whitelist.roots.iter();
                let root =
                    roots.into_iter().find(|r| place.path.starts_with(r))?;
                let above = place.path.ancestors().skip(1);
                Some(above.take_while(move |dir| dir.starts_with(root)))
            })
            .flatten()
            .map(Path::to_owned)
            .collect::<Vec<_>>();
        walked.sort();
        walked.dedup();
        walked
    }
}

/// bubblewrap's arguments.
///
/// bubblewrap follows the links in a mount's path from its own new root,
/// where an absolute link leads nowhere, so such a mount fails. Thus no path
/// is mounted on that has a link above it which the sandbox keeps, as
/// commands reach it. A command's path through that link resolves to the
/// place's real path, which the list names too and which is mounted, so the
/// mount isn't needed; through a relative link it would be the same mount.
/// A pinned directory is named with the links above it resolved, so it has
/// none.
// On every system, so that its tests run on each.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod bubblewrap {
    use super::*;

    /// The mounts each sandbox starts from, which those of the whitelist
    /// then cover: all read-only, but the devices and `/proc`.
    pub(super) const BASE: [[&str; 3]; 3] = [
        // Everything read-only, each mount under `/` too, such as a `/nix`
        // of its own, so that outside the roots a command changes only what
        // a place opens, bound writable later. It makes the device nodes
        // unusable.
        ["--ro-bind", "/", "/"],
        // The devices back, with `/dev/pts` writable, which a
        // pseudo-terminal needs.
        ["--dev-bind", "/dev", "/dev"],
        // `/proc` as it is, to write: a process that makes a user namespace
        // of its own, as a browser's sandbox does, writes its
        // `/proc/<pid>/uid_map`. It leads nowhere new: the command's user
        // namespace keeps other processes' entries from it, and its own
        // processes' `/proc/<pid>/root` is the sandbox's root.
        ["--bind", "/proc", "/proc"],
    ];

    /// What a private command's sandbox starts from instead: all read-only,
    /// without the devices that hold anything, such as `/dev/mqueue`, and
    /// with the command's own processes alone, which end with it.
    const PRIVATE_BASE: [&str; 9] = [
        "--unshare-pid",
        "--die-with-parent",
        "--ro-bind",
        "/",
        "/",
        "--dev",
        "/dev",
        "--proc",
        "/proc",
    ];

    /// `bwrap` at `program` and its arguments, which run a command in a
    /// mount namespace where each root of `whitelist` that is there is empty
    /// but for what its places give, the rest is read-only but what a place
    /// there opens to change, `session` is replaced, and each protected
    /// place is hidden or read-only. Unprivileged, it sets
    /// no-new-privileges, so set-user-ID programs, `sudo` among them, don't
    /// gain their owner's rights.
    pub(super) fn args(
        program: &Path,
        protected: &[Protected],
        pinned: &[PathBuf],
        whitelist: &Whitelist,
        session: &Session,
    ) -> Result<Vec<String>, String> {
        let reach = |path: &Path| whitelist.reach(path);
        // The reach at `path` before a mount there: its folder's.
        let outer = |path: &Path| path.parent().map_or(Reach::Change, reach);
        // Whether a link that commands reach, and so the sandbox keeps, is
        // above `path`. One they don't reach is in a folder emptied away.
        let kept_link_above = |path: &Path| {
            path.ancestors()
                .skip(1)
                .any(|dir| reach(dir) > Reach::None && dir.is_symlink())
        };
        let mut args = vec![
            helpers::utf8(program)?,
            // A user namespace of its own, even where bwrap is set-user-ID:
            // the kernel then refuses commands other processes' `/proc`
            // entries and ptrace, which lead around the mount namespace.
            "--unshare-user".to_owned(),
            // An IPC namespace of its own, without the System V shared
            // memory, semaphores and message queues of the user's programs.
            "--unshare-ipc".to_owned(),
        ];
        // Each mount over a private command's base, in order, and whether it
        // shows what the computer has there: the last one over a socket says
        // whether the command finds it.
        let mut covers = vec![(Path::new("/dev"), false)];
        match &session.scratch {
            Some(scratch) => {
                args.extend(PRIVATE_BASE.map(str::to_owned));
                for dir in &scratch.folders {
                    args.extend(["--tmpfs".to_owned(), helpers::utf8(dir)?]);
                    covers.push((dir, false));
                }
            }
            None => args
                .extend(BASE.as_flattened().iter().copied().map(str::to_owned)),
        }
        // Each root and place whose reach differs from its folder's, so
        // that a root is emptied unless shared whole, and each directory
        // pinned that commands reach, made a mount point, which can't be
        // renamed or removed to take the place below out from under its
        // mount. A later mount on a directory covers those under it, so they
        // go shallow to deep. The roots go among them, as a directory above
        // a root is pinned where the user can write its folder, as in `/tmp`.
        // A place in a scratch folder, which hides it, is mounted again.
        let roots = whitelist.roots.iter();
        let places = helpers::ordered(whitelist).into_iter();
        let places = roots.chain(places.map(|place| &place.path));
        let hidden = |path: &Path| {
            let scratch = session.scratch.as_ref();
            scratch.is_some_and(|scratch| scratch.holds(path))
        };
        let places =
            places.filter(|path| reach(path) != outer(path) || hidden(path));
        let pinned = pinned.iter().filter(|dir| reach(dir) > Reach::None);
        let mounts = places.chain(pinned);
        let mounts = mounts.filter(|path| !kept_link_above(path));
        let mut mounts = mounts.collect::<Vec<_>>();
        mounts.sort_by_key(|path| (path.components().count(), *path));
        mounts.dedup();
        // Each folder emptied is made read-only last, once what is mounted
        // in it has its mount point, so that a command can't write there and
        // find nothing next time. A root shared whole isn't emptied, as its
        // remount would then make the share mounted over it read-only.
        let mut emptied = Vec::new();
        for path in mounts {
            let shown = helpers::utf8(path)?;
            // A link's own path can't be mounted on, so in an emptied folder
            // it is made again. Its target is a place of its own.
            if path.is_symlink() {
                let target = fs::read_link(path);
                if let Ok(target) = target
                    && outer(path) == Reach::None
                    && reach(path) > Reach::None
                {
                    let target = helpers::utf8(&target)?;
                    args.extend(["--symlink".to_owned(), target, shown]);
                }
                continue;
            }
            // A missing path can't be mounted on, so a drive mounted at a
            // missing root while the command runs is in its reach.
            if !path.exists() {
                continue;
            }
            let mount = match (reach(path), path.is_dir()) {
                (Reach::Change, _) => vec!["--bind", &shown, &shown],
                (Reach::Read, _) => vec!["--ro-bind", &shown, &shown],
                (Reach::None, true) => vec!["--tmpfs", &shown],
                (Reach::None, false) => vec!["--ro-bind", "/dev/null", &shown],
            };
            if mount[0] == "--tmpfs" {
                emptied.push(shown.clone());
            }
            args.extend(mount.into_iter().map(str::to_owned));
            covers.push((path, reach(path) > Reach::None));
        }
        // Each of the user's runtime directories that commands reach,
        // replaced with their own, which outlives a command, and in it what
        // is bound through from the user's.
        let own = helpers::utf8(&session.own_runtime)?;
        let mut replaced = Vec::new();
        for dir in session
            .runtime
            .iter()
            .filter(|dir| reach(dir) > Reach::None)
        {
            let shown = helpers::utf8(dir)?;
            args.extend(["--bind".to_owned(), own.clone(), shown]);
            let bridges = session.bridges(dir);
            for bridge in &bridges {
                let bridge = helpers::utf8(bridge)?;
                args.extend(["--bind".to_owned(), bridge.clone(), bridge]);
            }
            replaced.push((dir, bridges));
        }
        // POSIX shared memory, emptied for each command.
        if let Some(shm) = &session.shm
            && reach(shm) > Reach::None
        {
            args.extend(["--tmpfs".to_owned(), helpers::utf8(shm)?]);
        }
        // X servers' sockets, and the session manager's, which runs the
        // command that a client gives to restart it outside the sandbox,
        // each directory replaced with commands' own, which outlive a
        // command.
        let x_session = [
            (&session.x11, &session.own_x11),
            (&session.ice, &session.own_ice),
        ];
        for (dir, own) in x_session {
            if let Some(dir) = dir
                && reach(dir) > Reach::None
            {
                let own = helpers::utf8(own)?;
                args.extend(["--bind".to_owned(), own, helpers::utf8(dir)?]);
            }
        }
        // Whether `path` is gone with a runtime directory replaced.
        let gone = |path: &Path| {
            replaced.iter().any(|(dir, bridges)| {
                path.starts_with(dir)
                    && !bridges.iter().any(|bridge| path.starts_with(bridge))
            })
        };
        // Each protected place that commands reach, as the rest are gone.
        for place in protected {
            // A link's own path can't be mounted on; its target is.
            if place.path.is_symlink()
                || kept_link_above(&place.path)
                || reach(&place.path) == Reach::None
                || gone(&place.path)
            {
                continue;
            }
            let path = helpers::utf8(&place.path)?;
            let mount = match (place.access, place.path.is_dir()) {
                (Access::None, true) => vec!["--tmpfs", &path],
                (Access::None, false) => vec!["--ro-bind", "/dev/null", &path],
                (Access::Read, _) => vec!["--ro-bind", &path, &path],
            };
            args.extend(mount.into_iter().map(str::to_owned));
            covers.push((&place.path, matches!(place.access, Access::Read)));
        }
        let shown = |socket: &Path| {
            let mut covers = covers.iter().rev();
            let last = covers.find(|(path, _)| socket.starts_with(path));
            last.is_none_or(|(_, shows)| *shows)
        };
        let scratch = session.scratch.iter();
        for socket in scratch.flat_map(|scratch| &scratch.sockets) {
            if shown(socket) {
                let socket = helpers::utf8(socket)?;
                let hide = ["--ro-bind", "/dev/null", &socket];
                args.extend(hide.map(str::to_owned));
            }
        }
        for dir in emptied {
            args.extend(["--remount-ro".to_owned(), dir]);
        }
        // Clients then fail at once, rather than at a hidden socket.
        let agent = (!session.ssh_agent.shared).then_some("SSH_AUTH_SOCK");
        for var in Session::UNSET.into_iter().chain(agent) {
            args.extend(["--unsetenv".to_owned(), var.to_owned()]);
        }
        args.push("--".to_owned());
        Ok(args)
    }

    /// The user's session as the sandbox replaces it, by real paths, as it
    /// was when the sandbox was built.
    #[derive(Debug, Default)]
    pub(super) struct Session {
        /// The user's runtime directories that are there.
        pub runtime: Vec<PathBuf>,
        /// Those of `runtime` that no command could have made or written,
        /// the only ones anything is bound through from.
        pub sealed: Vec<PathBuf>,
        /// Commands' own runtime directory, which replaces each of
        /// `runtime`.
        pub own_runtime: PathBuf,
        /// `/dev/shm`, if there.
        pub shm: Option<PathBuf>,
        /// `/tmp/.X11-unix`, if there.
        pub x11: Option<PathBuf>,
        /// Commands' own X11 directory, which replaces `x11`.
        pub own_x11: PathBuf,
        /// `/tmp/.ICE-unix`, if there.
        pub ice: Option<PathBuf>,
        /// Commands' own ICE directory, which replaces `ice`.
        pub own_ice: PathBuf,
        /// Whether commands reach `~/.gnupg`, and with it the user's
        /// gpg-agent.
        pub gnupg: bool,
        pub ssh_agent: helpers::SshAgent,
        /// A private command's; `None` for any other.
        pub scratch: Option<Scratch>,
    }

    /// What a private command's sandbox replaces.
    #[derive(Debug, Default)]
    pub(super) struct Scratch {
        /// The folders it gets in memory, and changes: the temporary ones,
        /// and the user's runtime directories. None is in another.
        pub folders: Vec<PathBuf>,
        /// The sockets where services listen, which are hidden: one could
        /// do a command's work outside the sandbox, as Docker and the Nix
        /// daemon do, or log it.
        pub sockets: Vec<PathBuf>,
    }

    impl Scratch {
        #[cfg(target_os = "linux")]
        fn of(machine: &Machine) -> Result<Self, String> {
            let always = ["/tmp", "/var/tmp"].map(PathBuf::from);
            let folders = always
                .iter()
                .chain(&machine.temp)
                .chain(&machine.runtime)
                .filter_map(|dir| dir.canonicalize().ok())
                .filter(|dir| dir.is_dir())
                .collect::<BTreeSet<_>>();
            let outermost = |dir: &&PathBuf| {
                !dir.ancestors().skip(1).any(|dir| folders.contains(dir))
            };
            let folders = folders.iter().filter(outermost).cloned().collect();

            let listed = fs::read_to_string("/proc/net/unix")
                .map_err(|_| "its sockets can't be listed".to_owned())?;
            Ok(Self {
                folders,
                sockets: Self::sockets(&listed),
            })
        }

        /// The sockets in `listed`, as `/proc/net/unix` lists them, that are
        /// where a command could find them.
        #[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
        pub(super) fn sockets(listed: &str) -> Vec<PathBuf> {
            let paths = listed.lines().filter_map(|line| {
                let (_, path) = line.split_once(" /")?;
                let path = Path::new("/").join(path).canonicalize().ok()?;
                let kind = path.metadata().ok()?.file_type();
                kind.is_socket().then_some(path)
            });
            let paths = paths.collect::<BTreeSet<_>>();
            paths.into_iter().collect()
        }

        /// Whether `path` is in one of the folders.
        fn holds(&self, path: &Path) -> bool {
            self.folders
                .iter()
                .any(|dir| path != dir && path.starts_with(dir))
        }
    }

    impl Session {
        /// What is bound through from a runtime directory, each if there
        /// and of its kind: Docker's socket and Podman's folder.
        const DOCKER: [(&str, fn(&fs::FileType) -> bool); 2] = [
            ("docker.sock", FileTypeExt::is_socket),
            ("podman", fs::FileType::is_dir),
        ];
        /// gpg-agent's folder, bound through where commands reach
        /// `~/.gnupg`.
        const GNUPG: (&str, fn(&fs::FileType) -> bool) =
            ("gnupg", fs::FileType::is_dir);
        /// The variables that name what is gone: the session bus,
        /// Wayland's, PulseAudio's and PipeWire's sockets, and the X server
        /// and the session manager with their keys.
        const UNSET: [&str; 8] = [
            "DBUS_SESSION_BUS_ADDRESS",
            "WAYLAND_DISPLAY",
            "PULSE_SERVER",
            "PIPEWIRE_REMOTE",
            "DISPLAY",
            "XAUTHORITY",
            "SESSION_MANAGER",
            "ICEAUTHORITY",
        ];

        /// `machine`'s session within `whitelist`, with `ssh_agent`,
        /// commands' own directories made. Fails if they can't be made the
        /// user's alone.
        #[cfg(target_os = "linux")]
        pub(super) fn of(
            machine: &Machine,
            whitelist: &Whitelist,
            ssh_agent: helpers::SshAgent,
        ) -> Result<Self, String> {
            // Private, as what is in it is then: an X server makes its
            // directory open to all.
            helpers::private(&machine.own_run)?;
            let own_runtime = machine.own_run.join("runtime");
            let own_x11 = machine.own_run.join("X11-unix");
            let own_ice = machine.own_run.join("ICE-unix");
            for dir in [&own_runtime, &own_x11, &own_ice] {
                helpers::users_dir(dir)?;
            }
            let mut runtime = machine
                .runtime
                .iter()
                .filter_map(|dir| dir.canonicalize().ok())
                .collect::<Vec<_>>();
            runtime.dedup();
            // A command that could write a runtime directory could put a
            // link there, even after any check, which bubblewrap would
            // follow: so nothing is bound through from one.
            let sealed = runtime
                .iter()
                .filter(|&dir| {
                    machine.sealed.contains(dir)
                        && helpers::users_own(dir, fs::FileType::is_dir)
                })
                .cloned()
                .collect::<Vec<_>>();
            if sealed.len() < runtime.len() {
                tracing::debug!(
                    "Nothing is bound through from a runtime directory that \
                     commands could have made or written"
                );
            }
            Ok(Self {
                runtime,
                sealed,
                own_runtime: start::resolved(&own_runtime),
                shm: Path::new("/dev/shm").canonicalize().ok(),
                x11: machine.x11.canonicalize().ok(),
                own_x11: start::resolved(&own_x11),
                ice: machine.ice.canonicalize().ok(),
                own_ice: start::resolved(&own_ice),
                gnupg: helpers::reached(machine, whitelist, ".gnupg"),
                ssh_agent,
                scratch: None,
            })
        }

        /// `machine`'s session for a private command, which reaches none of
        /// it.
        #[cfg(target_os = "linux")]
        pub(super) fn private(
            machine: &Machine,
            ssh_agent: helpers::SshAgent,
        ) -> Result<Self, String> {
            Ok(Self {
                ssh_agent,
                scratch: Some(Scratch::of(machine)?),
                ..Self::default()
            })
        }

        /// The paths on `machine` whose presence decides what the sandbox
        /// replaces.
        #[cfg(target_os = "linux")]
        pub(super) fn watched(machine: &Machine) -> Vec<PathBuf> {
            let names = Self::DOCKER.into_iter().chain([Self::GNUPG]);
            let names = names.map(|(name, _)| name).chain([""]);
            let runtime = machine.runtime.iter();
            runtime
                .flat_map(|dir| names.clone().map(|name| dir.join(name)))
                .chain([machine.x11.clone(), machine.ice.clone()])
                .collect()
        }

        /// Commands' own directories, which are bound in from where
        /// commands reach them too.
        pub(super) fn own(&self) -> Vec<PathBuf> {
            vec![
                self.own_runtime.clone(),
                self.own_x11.clone(),
                self.own_ice.clone(),
            ]
        }

        /// What is bound through from the user's runtime directory `dir`, if
        /// no command could have made or written it: Docker's socket and
        /// Podman's folder, gpg-agent's folder if commands reach `~/.gnupg`,
        /// and the ssh agent's socket if they reach `~/.ssh`, each as it is
        /// there, if the user's own and of its kind. Not what a command
        /// could have made its path in its own runtime directory a link to,
        /// which bubblewrap would follow.
        pub(super) fn bridges(&self, dir: &Path) -> Vec<PathBuf> {
            if !self.sealed.iter().any(|sealed| sealed == dir) {
                return Vec::new();
            }
            let gnupg = self.gnupg.then_some(Self::GNUPG);
            let names = Self::DOCKER.into_iter().chain(gnupg);
            let mut bridges = names
                .map(|(name, kind)| (dir.join(name), kind))
                .filter(|(path, kind)| helpers::users_own(path, *kind))
                .map(|(path, _)| path)
                .collect::<Vec<_>>();
            // The ssh agent's socket alone, unless in one of those.
            let agent = self.ssh_agent.socket.as_ref().filter(|socket| {
                self.ssh_agent.shared
                    && socket.starts_with(dir)
                    && !bridges.iter().any(|bridge| socket.starts_with(bridge))
                    && helpers::users_own(socket, FileTypeExt::is_socket)
            });
            bridges.extend(agent.cloned());
            bridges.retain(|path| !self.linked(dir, path));
            bridges
        }

        /// Whether a link is at `path`'s place in commands' own runtime
        /// directory, which replaces `dir`, or above it there.
        fn linked(&self, dir: &Path, path: &Path) -> bool {
            let Ok(rel) = path.strip_prefix(dir) else {
                return false;
            };
            let own = self.own_runtime.join(rel);
            let mut below =
                own.ancestors().take_while(|p| *p != self.own_runtime);
            below.any(Path::is_symlink)
        }
    }

    /// Makes each guarded place of `whitelist` that is missing in a folder
    /// commands reach, private to the user, as `args` can close only a
    /// place that is there. A link there stays as it is.
    pub(super) fn make_guarded(whitelist: &Whitelist) {
        let reached = |dir: &Path| whitelist.reach(dir) > Reach::None;
        let missing = whitelist
            .places
            .iter()
            .filter(|place| place.kind == PlaceKind::Guarded)
            .filter(|place| place.path.symlink_metadata().is_err())
            // A path through a link is left to the place's resolved path,
            // which the list names too, so that the place is judged, made
            // and mounted on where the link leads.
            .filter(|place| start::resolved(&place.path) == place.path)
            .filter(|place| place.path.parent().is_some_and(reached));
        // One that can't be made stays missing, and so open.
        for place in missing {
            let _ = helpers::users_dir(&place.path);
        }
    }
}

/// Landlock's scope of abstract unix sockets, in which a process can't
/// connect to such a socket that a process outside its domain listens on,
/// as the user's X server and some session buses do. Each command's
/// sandbox is a domain of its own, which handles no file or network access.
#[cfg(target_os = "linux")]
mod landlock {
    use std::{mem, os::unix::process::CommandExt, process::Command, ptr};

    use super::*;

    /// `struct landlock_ruleset_attr`.
    #[repr(C)]
    struct RulesetAttr {
        handled_access_fs: u64,
        handled_access_net: u64,
        scoped: u64,
    }

    /// `LANDLOCK_CREATE_RULESET_VERSION`.
    const VERSION: libc::c_uint = 1;
    /// `LANDLOCK_SCOPE_ABSTRACT_UNIX_SOCKET`.
    const ABSTRACT_UNIX_SOCKET: u64 = 1;
    /// The first version of Landlock's ABI with scopes, Linux 6.12's.
    const SCOPES: libc::c_long = 6;

    /// What puts a sandbox's process in the scope, unless the kernel lacks
    /// it, a filter refuses it, or `bwrap` is set-user-ID, which the
    /// no-new-privileges the scope needs would stop.
    pub(super) fn scope(bwrap: &Path) -> Option<fn() -> io::Result<()>> {
        // SAFETY: Given no attributes and this flag, the call only returns
        // the ABI's version.
        let version = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                ptr::null::<RulesetAttr>(),
                0_usize,
                VERSION,
            )
        };
        if version < SCOPES {
            tracing::debug!(
                "Abstract sockets stay open to commands, as the kernel has \
                 no Landlock scope for them"
            );
            return None;
        }
        let mode = fs::metadata(bwrap).map(|metadata| metadata.mode());
        if mode.is_ok_and(|mode| mode & libc::S_ISUID != 0) {
            tracing::debug!(
                "Abstract sockets stay open to commands, as bubblewrap is \
                 set-user-ID"
            );
            return None;
        }
        // A seccomp filter, such as a container's, can refuse the scope
        // that the kernel has, which would fail every command: so a child
        // enters it first.
        let mut child = Command::new(bwrap);
        child.arg("--version").stdout(Stdio::null());
        // SAFETY: `enter` is async-signal-safe.
        unsafe { child.pre_exec(enter) };
        if let Err(e) = child.status() {
            tracing::debug!(
                "Abstract sockets stay open to commands, as Landlock's \
                 scope is refused: {e}"
            );
            return None;
        }
        Some(enter)
    }

    /// Puts this process in a domain of the scope. Async-signal-safe.
    fn enter() -> io::Result<()> {
        let attr = RulesetAttr {
            handled_access_fs: 0,
            handled_access_net: 0,
            scoped: ABSTRACT_UNIX_SOCKET,
        };
        let size = mem::size_of::<RulesetAttr>();
        let (on, unused): (libc::c_ulong, libc::c_ulong) = (1, 0);
        // SAFETY: `attr` is a ruleset's attributes, of `size` bytes, and the
        // ruleset's descriptor closes on exec. Landlock needs
        // no-new-privileges first, whose call takes no pointer.
        let failed = unsafe {
            let ruleset = libc::syscall(
                libc::SYS_landlock_create_ruleset,
                &raw const attr,
                size,
                0_u32,
            );
            ruleset < 0
                || libc::prctl(
                    libc::PR_SET_NO_NEW_PRIVS,
                    on,
                    unused,
                    unused,
                    unused,
                ) < 0
                || libc::syscall(
                    libc::SYS_landlock_restrict_self,
                    ruleset,
                    0_u32,
                ) < 0
        };
        match failed {
            true => Err(io::Error::last_os_error()),
            false => Ok(()),
        }
    }
}

mod helpers {
    use super::*;

    /// The user's ssh agent, which goes with `~/.ssh`: commands reach it
    /// only where they reach that folder.
    #[derive(Debug, Default)]
    pub(super) struct SshAgent {
        /// Whether commands reach `~/.ssh`.
        pub shared: bool,
        /// Its socket by its real path, if `SSH_AUTH_SOCK` names one.
        pub socket: Option<PathBuf>,
    }

    impl SshAgent {
        pub(super) fn of(machine: &Machine, whitelist: &Whitelist) -> Self {
            let socket = machine.ssh_agent.as_ref();
            Self {
                shared: reached(machine, whitelist, ".ssh"),
                // A directory it names would be hidden whole, so a socket
                // alone.
                socket: socket
                    .and_then(|path| path.canonicalize().ok())
                    .filter(|real| {
                        let meta = fs::symlink_metadata(real);
                        meta.is_ok_and(|meta| meta.file_type().is_socket())
                    }),
            }
        }

        /// Its socket, as a place commands can't reach, unless shared.
        pub(super) fn closed(&self) -> Option<Protected> {
            let path = self.socket.clone().filter(|_| !self.shared)?;
            Some(Protected {
                path,
                access: Access::None,
            })
        }
    }

    /// Whether commands reach `rel` in `machine`'s home folder, within
    /// `whitelist`.
    pub(super) fn reached(
        machine: &Machine,
        whitelist: &Whitelist,
        rel: &str,
    ) -> bool {
        let home = start::resolved(&machine.home);
        let real = start::resolved(&home.join(rel));
        whitelist.reach(&real) > Reach::None
    }

    /// Which of `whitelist`'s roots, and of the paths on `machine` whose
    /// presence decides what the sandbox replaces or refuses, are there.
    pub(super) fn there(machine: &Machine, whitelist: &Whitelist) -> Vec<bool> {
        let roots = whitelist.roots.iter();
        let mut there = roots.map(|root| root.exists()).collect::<Vec<_>>();
        there.extend(machine.ssh_agent.iter().map(|path| path.exists()));
        #[cfg(target_os = "linux")]
        {
            let watched = bubblewrap::Session::watched(machine);
            there.extend(watched.iter().map(|path| path.exists()));
        }
        there
    }

    /// The same for a private command, which changes nothing that
    /// `whitelist` gives. So no directory above a protected place needs to
    /// be pinned.
    #[cfg(target_os = "linux")]
    pub(super) fn private_wrapper(
        machine: &Machine,
        protected: &[Protected],
        whitelist: &Whitelist,
    ) -> Result<Vec<String>, String> {
        if let Some(why) = unhidden_bus(machine.bus.as_deref()) {
            return Err(why);
        }
        let bwrap = machine.bwrap.as_ref().map_err(Clone::clone)?;
        let ssh_agent = SshAgent {
            shared: false,
            ..SshAgent::of(machine, whitelist)
        };
        let protected = protected.iter().cloned().chain(ssh_agent.closed());
        let protected = protected.collect::<Vec<_>>();
        let whitelist = whitelist.read_only();
        let session = bubblewrap::Session::private(machine, ssh_agent)?;
        bubblewrap::args(bwrap, &protected, &[], &whitelist, &session)
    }

    /// The program, and its arguments, that run a command in the sandbox
    /// around `protected`, within `whitelist`.
    pub(super) fn wrapper(
        machine: &Machine,
        protected: &[Protected],
        whitelist: &Whitelist,
    ) -> Result<Vec<String>, String> {
        let ssh_agent = SshAgent::of(machine, whitelist);
        let protected = protected.iter().cloned().chain(ssh_agent.closed());
        let protected = &protected.collect::<Vec<_>>();
        #[cfg(target_os = "macos")]
        {
            let pinned = pinned(protected, whitelist, &[]);
            let profile = seatbelt::profile(protected, &pinned, whitelist)?;
            let program = "/usr/bin/sandbox-exec";
            let mut argv = vec![program, "-p", &profile, "--"];
            // Clients then fail at once, rather than at a refused socket.
            if !ssh_agent.shared {
                argv.extend(["/usr/bin/env", "-u", "SSH_AUTH_SOCK"]);
            }
            Ok(argv.into_iter().map(str::to_owned).collect())
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(why) = unhidden_bus(machine.bus.as_deref()) {
                return Err(why);
            }
            let bwrap = machine.bwrap.as_ref().map_err(Clone::clone)?;
            // The guarded places first, so that the directories made above
            // them are pinned too.
            bubblewrap::make_guarded(whitelist);
            let session =
                bubblewrap::Session::of(machine, whitelist, ssh_agent)?;
            let pinned = pinned(protected, whitelist, &session.own());
            bubblewrap::args(bwrap, protected, &pinned, whitelist, &session)
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            let _ = (protected, ssh_agent);
            Err("lexebot has no sandbox for this system".to_owned())
        }
    }

    /// The directories above each protected place, and each path of each
    /// guarded place of `whitelist`, and each of `sources` and those above
    /// it, that the user could rename, as they can write the directory
    /// each is in: outermost first. Each is named by its own path with the
    /// links above it resolved, where Seatbelt judges a rename and
    /// bubblewrap can mount, so a link among them is pinned itself, as
    /// replacing it would move what is below it. A source is a directory
    /// bubblewrap binds elsewhere, which a command could otherwise replace
    /// with a link for the next command's sandbox to follow.
    pub(super) fn pinned(
        protected: &[Protected],
        whitelist: &Whitelist,
        sources: &[PathBuf],
    ) -> Vec<PathBuf> {
        let guarded = whitelist
            .places
            .iter()
            .filter(|place| place.kind == PlaceKind::Guarded);
        let paths = protected.iter().map(|place| &place.path);
        let above = paths
            .chain(guarded.map(|place| &place.path))
            .flat_map(|path| path.ancestors().skip(1));
        let sources = sources.iter().flat_map(|path| path.ancestors());
        let mut pinned = above
            .chain(sources)
            .filter_map(|dir| {
                let (parent, name) = dir.parent().zip(dir.file_name())?;
                let parent = start::resolved(parent);
                rustix::fs::access(&parent, rustix::fs::Access::WRITE_OK)
                    .ok()?;
                Some(parent.join(name))
            })
            .collect::<Vec<_>>();
        pinned.sort();
        pinned.dedup();
        pinned.sort_by_key(|dir| dir.components().count());
        pinned
    }

    /// The places of `whitelist`, shallow to deep, and of those equally
    /// deep, the kind that decides last.
    pub(super) fn ordered(whitelist: &Whitelist) -> Vec<&Place> {
        let mut places = whitelist.places.iter().collect::<Vec<_>>();
        places
            .sort_by_key(|place| (place.path.components().count(), place.kind));
        places
    }

    /// `path` as a profile's string.
    #[cfg(target_os = "macos")]
    pub(super) fn quoted(path: &Path) -> Result<String, String> {
        let path = utf8(path)?.replace('\\', "\\\\").replace('"', "\\\"");
        Ok(format!("\"{path}\""))
    }

    pub(super) fn utf8(path: &Path) -> Result<String, String> {
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("{} isn't UTF-8", path.display()))
    }

    /// Makes `dir`, and what is missing above it, private to the user, and
    /// returns its mode if it is a directory of theirs. Where every user
    /// can write, as in `/tmp`, another can make it first: a link, or a
    /// directory of their own.
    pub(super) fn users_dir(dir: &Path) -> Result<u32, String> {
        let shown = dir.display();
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|e| format!("{shown} can't be made: {e}"))?;
        let metadata = fs::symlink_metadata(dir)
            .map_err(|e| format!("{shown} can't be read: {e}"))?;
        if !metadata.is_dir() {
            return Err(format!("{shown} is a link, not a directory"));
        }
        if metadata.uid() != uid() {
            return Err(format!("{shown} belongs to another user"));
        }
        Ok(metadata.mode())
    }

    /// Makes `dir` as [`users_dir`] does, if it is the user's alone.
    pub(super) fn private(dir: &Path) -> Result<(), String> {
        match users_dir(dir)? & 0o077 {
            0 => Ok(()),
            _ => Err(format!("{} is open to other users", dir.display())),
        }
    }

    /// The variable that has commands' tmux servers listen in `dir`, made,
    /// if it is the user's alone. Without it, their servers meet the
    /// protected default.
    pub(super) fn tmux_env(dir: &Path) -> Vec<(String, String)> {
        match private(dir).and_then(|()| utf8(dir)) {
            Ok(dir) => vec![("TMUX_TMPDIR".to_owned(), dir)],
            Err(why) => {
                tracing::warn!("Commands get no tmux of their own: {why}");
                Vec::new()
            }
        }
    }

    /// The temporary folders among `dirs`, by their real paths, each once:
    /// those that are folders, but none that holds one of `roots`, which
    /// would open all beside it, as a `$TMPDIR` of `/` would the disk.
    pub(super) fn temp(
        dirs: impl IntoIterator<Item = PathBuf>,
        roots: &[PathBuf],
    ) -> Vec<PathBuf> {
        let mut temp = Vec::new();
        for dir in dirs {
            let Ok(real) = dir.canonicalize() else {
                continue;
            };
            if !real.is_dir() || temp.contains(&real) {
                continue;
            }
            if let Some(root) =
                roots.iter().find(|root| root.starts_with(&real))
            {
                let (real, root) = (real.display(), root.display());
                tracing::warn!(
                    "Commands don't change {real} as a temporary folder, as \
                     it holds {root}"
                );
                continue;
            }
            temp.push(real);
        }
        temp
    }

    /// The per-user folder of macOS that `confstr` names `name`, if any.
    #[cfg(target_os = "macos")]
    pub(super) fn darwin_dir(name: libc::c_int) -> Option<PathBuf> {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt, ptr};

        // SAFETY: Given no buffer, the call only returns the size of the
        // value, its NUL included.
        let len = unsafe { libc::confstr(name, ptr::null_mut(), 0) };
        if len == 0 {
            return None;
        }
        let mut value = vec![0_u8; len];
        // SAFETY: The buffer is `len` bytes long.
        let size =
            unsafe { libc::confstr(name, value.as_mut_ptr().cast(), len) };
        if size == 0 || size > len {
            return None;
        }
        value.truncate(size - 1);
        Some(PathBuf::from(OsString::from_vec(value)))
    }

    /// This process's user id.
    pub(super) fn uid() -> u32 {
        // SAFETY: Only reads this process's user id.
        unsafe { libc::getuid() }
    }

    /// Whether `path` itself, not a link, is the user's own and of the kind
    /// that `is` tests.
    pub(super) fn users_own(
        path: &Path,
        is: fn(&fs::FileType) -> bool,
    ) -> bool {
        let meta = fs::symlink_metadata(path);
        meta.is_ok_and(|meta| is(&meta.file_type()) && meta.uid() == uid())
    }

    /// `program`'s real path, if the user can't replace it: neither it nor
    /// any directory above it is theirs, which they could make writable, or
    /// writable by them.
    #[cfg(target_os = "linux")]
    pub(super) fn unreplaceable(program: &Path) -> Result<PathBuf, String> {
        let shown = program.display();
        let real = program
            .canonicalize()
            .map_err(|e| format!("{shown} can't be resolved: {e}"))?;
        for path in real.ancestors() {
            let shown = path.display();
            let owner = fs::metadata(path)
                .map_err(|e| format!("{shown} can't be read: {e}"))?
                .uid();
            if owner == uid() {
                return Err(format!("the user owns {shown}"));
            }
            let access = rustix::fs::Access::WRITE_OK;
            if rustix::fs::access(path, access).is_ok() {
                return Err(format!("the user can write {shown}"));
            }
        }
        Ok(real)
    }

    /// The sockets the session bus at `address` listens on, if any.
    #[cfg(target_os = "linux")]
    pub(super) fn bus_paths(address: Option<&str>) -> Vec<PathBuf> {
        address
            .into_iter()
            .flat_map(|address| address.split(';'))
            .filter_map(|address| address.strip_prefix("unix:"))
            .flat_map(|keys| keys.split(','))
            .filter_map(|key| key.strip_prefix("path="))
            .map(|path| PathBuf::from(unescaped(path)))
            .collect()
    }

    /// Why the session bus at `address` can't be hidden, if it can't: only
    /// a socket with a path can be.
    #[cfg(target_os = "linux")]
    fn unhidden_bus(address: Option<&str>) -> Option<String> {
        let address = address?;
        let pathless = address
            .split(';')
            .filter(|address| !address.is_empty())
            .any(|address| {
                !address.strip_prefix("unix:").is_some_and(|keys| {
                    keys.split(',').any(|key| key.starts_with("path="))
                })
            });
        pathless.then(|| {
            format!(
                "the session bus at {address} has no socket with a path, so \
                 lexebot can't hide the session bus from commands"
            )
        })
    }

    /// A D-Bus address's value, its `%xx` escapes undone.
    #[cfg(target_os = "linux")]
    fn unescaped(value: &str) -> String {
        let mut bytes = Vec::new();
        let mut rest = value.as_bytes();
        while let Some((&byte, after)) = rest.split_first() {
            let escaped = (byte == b'%')
                .then(|| after.get(..2))
                .flatten()
                .and_then(|hex| {
                    u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()
                });
            match escaped {
                Some(byte) => {
                    bytes.push(byte);
                    rest = &after[2..];
                }
                None => {
                    bytes.push(byte);
                    rest = after;
                }
            }
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

#[cfg(test)]
mod test {
    use std::os::unix::{fs::symlink, net::UnixListener};

    use super::{
        bubblewrap::{Scratch, Session},
        helpers::SshAgent,
        *,
    };

    /// Bubblewrap masks a root only while it is there, as it can't mount on
    /// a missing one: the arguments built once it appears mask it.
    #[test]
    fn bubblewrap_masks_a_drive_root_once_it_appears() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        // A stand-in for `/run/media`, which the first drive makes.
        let (home, root) = (temp.join("home"), temp.join("media"));
        fs::create_dir(&home).unwrap();
        let whitelist = Whitelist {
            roots: vec![home, root.clone()],
            places: Vec::new(),
        };
        let program = Path::new("/usr/bin/bwrap");
        let args = || {
            bubblewrap::args(program, &[], &[], &whitelist, &Session::default())
                .unwrap()
        };
        let shown = root.display().to_string();
        let masked = |args: Vec<String>| {
            let has = |flag: &str| {
                args.windows(2).any(|w| w == [flag, shown.as_str()])
            };
            (has("--tmpfs"), has("--remount-ro"))
        };

        assert_eq!(masked(args()), (false, false));
        fs::create_dir(&root).unwrap();
        assert_eq!(masked(args()), (true, true));
    }

    /// Bubblewrap mounts a directory pinned above a root, as where the user
    /// can write the folder of one above the home folder, read-only as
    /// outside the roots, before it empties the root, which the directory's
    /// mount would otherwise cover.
    #[test]
    fn bubblewrap_pins_above_a_root_before_emptying_it() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let machine = temp.join("machine");
        let (home, state_dir) = (machine.join("home"), machine.join("state"));
        for dir in [&home, &state_dir] {
            fs::create_dir_all(dir).unwrap();
        }
        let whitelist = Whitelist {
            roots: vec![home.clone()],
            places: Vec::new(),
        };
        let protected = [Protected {
            path: state_dir.clone(),
            access: Access::None,
        }];
        let pinned = [temp.clone(), machine.clone()];

        let program = Path::new("/usr/bin/bwrap");
        let args = bubblewrap::args(
            program,
            &protected,
            &pinned,
            &whitelist,
            &Session::default(),
        );
        let [temp, machine, home, state_dir] =
            [temp, machine, home, state_dir].map(|p| p.display().to_string());
        let expected = format!(
            "--ro-bind {temp} {temp} --ro-bind {machine} {machine} \
             --tmpfs {home} --tmpfs {state_dir} --remount-ro {home}"
        );
        assert_eq!(mounts(&args.unwrap()).join(" "), expected);
    }

    /// A private command changes only folders in memory. What the user
    /// shares in one of those is still there to read, and nothing else the
    /// user keeps there.
    #[test]
    fn a_private_command_changes_only_memory() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let tmp = temp.join("tmp");
        let [home, docs, state] =
            ["home", "home/docs", "home/docs/state"].map(|dir| temp.join(dir));
        let (shared, kept) = (tmp.join("shared"), tmp.join("kept"));
        for dir in [&docs, &state, &shared, &kept] {
            fs::create_dir_all(dir).unwrap();
        }
        // Commands find those in folders they read, and the one that is
        // itself shared, but not those that an empty folder covers.
        let sockets =
            [&home, &docs, &shared, &state, &kept].map(|dir| dir.join("s"));
        let listens = sockets.each_ref().map(|path| {
            UnixListener::bind(path).unwrap();
            format!("0: 2 0 10000 1 1 9 {}\n", path.display())
        });
        let listed = format!(
            "Num RefCount Path\n0: 2 0 0 1 3 8\n\
                              0: 2 0 0 1 3 8 @/abstract\n{}",
            listens.concat()
        );
        let found = Scratch::sockets(&listed);
        assert_eq!(found.len(), sockets.len());
        let place = |path: &PathBuf, kind| Place {
            path: path.clone(),
            kind,
        };
        let whitelist = Whitelist {
            roots: vec![home.clone()],
            places: vec![
                place(&tmp, PlaceKind::Tool(Reach::Change)),
                place(&shared, PlaceKind::Shared(Reach::Change)),
                place(&docs, PlaceKind::Shared(Reach::Change)),
                place(&sockets[0], PlaceKind::Shared(Reach::Change)),
            ],
        };
        let protected = [Protected {
            path: state,
            access: Access::None,
        }];
        let session = Session {
            scratch: Some(Scratch {
                folders: vec![tmp.clone()],
                sockets: found,
            }),
            ..Session::default()
        };

        let program = Path::new("/usr/bin/bwrap");
        let args = bubblewrap::args(
            program,
            &protected,
            &[],
            &whitelist.read_only(),
            &session,
        )
        .unwrap();
        for flag in ["--unshare-pid", "--die-with-parent"] {
            assert!(args.iter().any(|arg| arg == flag), "{args:?}");
        }
        // Nothing is bound to change, `/dev` and `/proc` included.
        let opens = |arg: &String| arg == "--bind" || arg == "--dev-bind";
        assert!(!args.iter().any(opens), "{args:?}");
        let [home, docs, state, tmp, shared] =
            [&home, &docs, &protected[0].path, &tmp, &shared]
                .map(|path| path.display());
        let expected = format!(
            "--tmpfs {home} --ro-bind {docs} {docs} \
             --ro-bind {home}/s {home}/s --ro-bind {shared} {shared} \
             --tmpfs {state} --ro-bind /dev/null {docs}/s \
             --ro-bind /dev/null {home}/s --ro-bind /dev/null {shared}/s \
             --remount-ro {home}"
        );
        let args = args.join(" ");
        assert!(args.contains(&format!("--tmpfs {tmp} ")), "{args}");
        assert!(args.contains(&expected), "{args}");
        assert!(!args.contains(&kept.display().to_string()), "{args}");
    }

    /// Bubblewrap leaves a root shared whole to change open, bound as it
    /// is: emptied, its remount would make the share read-only.
    #[test]
    fn bubblewrap_leaves_a_root_shared_whole_open() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        for dir in [".ssh", "docs"] {
            fs::create_dir(home.join(dir)).unwrap();
        }
        let place = |path, kind| Place { path, kind };
        let whitelist = Whitelist {
            roots: vec![home.clone()],
            places: vec![
                place(home.clone(), PlaceKind::Shared(Reach::Change)),
                place(home.join("docs"), PlaceKind::Shared(Reach::Read)),
                place(home.join(".ssh"), PlaceKind::Guarded),
            ],
        };

        let program = Path::new("/usr/bin/bwrap");
        let args = bubblewrap::args(
            program,
            &[],
            &[],
            &whitelist,
            &Session::default(),
        );
        let [ssh, docs] =
            [".ssh", "docs"].map(|rel| home.join(rel).display().to_string());
        let home = home.display();
        let expected = format!(
            "--bind {home} {home} --tmpfs {ssh} --ro-bind {docs} {docs} \
             --remount-ro {ssh}"
        );
        assert_eq!(mounts(&args.unwrap()).join(" "), expected);
    }

    /// Bubblewrap closes a guarded place missing in a folder commands reach
    /// once it is made, private to the user; in a folder they don't reach,
    /// nothing is made.
    #[test]
    fn bubblewrap_makes_a_missing_guarded_place_to_close_it() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let (ssh, dev) = (home.join(".ssh"), home.join("dev"));
        fs::create_dir(&dev).unwrap();
        // The mounts built with `shared` shared to change.
        let built = |shared: &Path| {
            let place = |path: &Path, kind| Place {
                path: path.to_owned(),
                kind,
            };
            made_mounts(&Whitelist {
                roots: vec![home.clone()],
                places: vec![
                    place(shared, PlaceKind::Shared(Reach::Change)),
                    place(&ssh, PlaceKind::Guarded),
                ],
            })
        };
        let [shown_home, shown_ssh, shown_dev] =
            [&home, &ssh, &dev].map(|path| path.display().to_string());

        let expected = format!(
            "--tmpfs {shown_home} --bind {shown_dev} {shown_dev} \
             --remount-ro {shown_home}"
        );
        assert_eq!(built(&dev), expected);
        assert!(!ssh.exists());

        let expected = format!(
            "--bind {shown_home} {shown_home} --tmpfs {shown_ssh} \
             --remount-ro {shown_ssh}"
        );
        assert_eq!(built(&home), expected);
        let mode = fs::metadata(&ssh).unwrap().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    /// A missing guarded place behind an absolute link, named by its plain
    /// and its resolved path, is made where the link leads, and only if
    /// commands reach the folder there: not in a root not shared, but in a
    /// folder shared to change, where it is then mounted on by its resolved
    /// path alone.
    #[test]
    fn bubblewrap_makes_a_guarded_place_where_its_link_leads() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let (home, media) = (temp.join("home"), temp.join("media"));
        let local = media.join("local");
        fs::create_dir(&home).unwrap();
        fs::create_dir_all(&local).unwrap();
        symlink(&local, home.join(".local")).unwrap();
        let keyrings = local.join("share/keyrings");
        let names = [home.join(".local/share/keyrings"), keyrings.clone()];
        // The mounts built with the home folder, and `shared`, shared to
        // change.
        let built = |shared: &[&Path]| {
            let shared = [home.as_path()].into_iter().chain(shared.to_vec());
            let shared = shared.map(|path| Place {
                path: path.to_owned(),
                kind: PlaceKind::Shared(Reach::Change),
            });
            let guarded = names.iter().map(|path| Place {
                path: path.clone(),
                kind: PlaceKind::Guarded,
            });
            made_mounts(&Whitelist {
                roots: vec![home.clone(), media.clone()],
                places: shared.chain(guarded).collect(),
            })
        };
        let [shown_home, shown_media, shown_local, shown_keyrings] =
            [&home, &media, &local, &keyrings]
                .map(|path| path.display().to_string());
        let shared = format!("--bind {shown_home} {shown_home}");

        let expected = format!(
            "{shared} --tmpfs {shown_media} --remount-ro {shown_media}"
        );
        assert_eq!(built(&[]), expected);
        assert!(!local.join("share").exists());

        let expected = format!(
            "{shared} --tmpfs {shown_media} \
             --bind {shown_local} {shown_local} --tmpfs {shown_keyrings} \
             --remount-ro {shown_media} --remount-ro {shown_keyrings}"
        );
        assert_eq!(built(&[&local]), expected);
        let mode = fs::metadata(&keyrings).unwrap().mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    /// Bubblewrap mounts on no path through a link that the sandbox keeps,
    /// absolute or relative, at any depth: not a place, which it mounts on
    /// by its real path instead, nor a directory pinned above a protected
    /// link.
    /// Where the sandbox empties a link away, as in a home folder not
    /// shared, it mounts on the plain path too, unless a share there keeps
    /// the link.
    #[test]
    fn bubblewrap_mounts_through_no_link_it_keeps() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let (home, media) = (temp.join("home"), temp.join("media"));
        let h = |rel: &str| home.join(rel);
        let m = |rel: &str| media.join(rel);
        let dirs = ["dev", "dotcargo/bin"].map(h).into_iter();
        let dirs = dirs.chain(["local/bin", "share/mise", "build/out"].map(m));
        for dir in dirs {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(m("lexebot"), "").unwrap();
        let links = [
            // An absolute link, and a relative one under it.
            (m("local"), h(".local")),
            (PathBuf::from("../share"), m("local/share")),
            (PathBuf::from("dotcargo"), h(".cargo")),
            // In `~/dev`, which stays shared.
            (m("build"), h("dev/build")),
            // A program that the service names by a link there.
            (m("lexebot"), m("local/bin/lexebot")),
        ];
        for (target, link) in links {
            symlink(target, link).unwrap();
        }
        // Each tool's plain path and real path.
        let tools = [
            (h(".local/share/mise"), m("share/mise")),
            (h(".cargo/bin"), h("dotcargo/bin")),
            (h("dev/build/out"), m("build/out")),
        ];
        // The program, by its link's own path and its real path, and the
        // directories above the link that `pinned` gives.
        let protected =
            [h(".local/bin/lexebot"), m("lexebot")].map(|path| Protected {
                path,
                access: Access::Read,
            });
        let pinned = [h(".local"), h(".local/bin")];
        // The paths in the mounts built with `~/dev`, and the home folder if
        // `whole`, shared to change.
        let mounted = |whole: bool| {
            let shared =
                [h("dev")].into_iter().chain(whole.then(|| home.clone()));
            let shared = shared.map(|path| Place {
                path,
                kind: PlaceKind::Shared(Reach::Change),
            });
            let tools = tools.iter().flat_map(|(plain, real)| [plain, real]);
            let tools = tools.map(|path| Place {
                path: path.clone(),
                kind: PlaceKind::Tool(Reach::Read),
            });
            let whitelist = Whitelist {
                roots: vec![home.clone(), media.clone()],
                places: shared.chain(tools).collect(),
            };
            let program = Path::new("/usr/bin/bwrap");
            let args = bubblewrap::args(
                program,
                &protected,
                &pinned,
                &whitelist,
                &Session::default(),
            );
            let args = args.unwrap();
            mounts(&args).iter().map(PathBuf::from).collect::<Vec<_>>()
        };

        let (kept, emptied) = (mounted(true), mounted(false));
        assert!(kept.iter().all(|path| !path.starts_with(h(".local"))));
        for (plain, real) in &tools {
            assert!(!kept.contains(plain), "{plain:?}");
            assert!(kept.contains(real) && emptied.contains(real), "{real:?}");
        }
        let [local, cargo, dev] = tools.map(|(plain, _)| plain);
        assert!(emptied.contains(&local) && emptied.contains(&cargo));
        assert!(!emptied.contains(&dev));
    }

    /// The directories pinned are those above each protected place and each
    /// path of each guarded place that the user could rename, by their
    /// paths with the links above them resolved, so that a link is pinned
    /// itself. Bubblewrap mounts on each that commands reach once, by its
    /// own reach, shallow to deep among the places.
    #[test]
    fn bubblewrap_pins_above_guarded_places() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let (home, media) = (temp.join("home"), temp.join("media"));
        let h = |rel: &str| home.join(rel);
        let m = |rel: &str| media.join(rel);
        let dirs = [
            ".config/chrome",
            ".config/systemd/user",
            ".local/share/keyrings",
        ];
        for dir in dirs.map(h).into_iter().chain([m("x/keys")]) {
            fs::create_dir_all(dir).unwrap();
        }
        symlink(m("x"), h("linked")).unwrap();
        let place = |path: PathBuf, kind| Place { path, kind };
        let whitelist = Whitelist {
            roots: vec![home.clone(), media.clone()],
            places: vec![
                place(home.clone(), PlaceKind::Shared(Reach::Change)),
                place(m("x"), PlaceKind::Shared(Reach::Change)),
                place(h(".local"), PlaceKind::Shared(Reach::Read)),
                place(h(".config/chrome"), PlaceKind::Guarded),
                place(h(".local/share/keyrings"), PlaceKind::Guarded),
                // Behind a link, by its plain and its real path.
                place(h("linked/keys"), PlaceKind::Guarded),
                place(m("x/keys"), PlaceKind::Guarded),
            ],
        };
        let protected = [Protected {
            path: h(".config/systemd/user"),
            access: Access::Read,
        }];
        // Those above the temporary folder vary with the system.
        let pinned = helpers::pinned(&protected, &whitelist, &[]);
        let pinned = pinned.into_iter().filter(|dir| dir.starts_with(&temp));
        let pinned = pinned.collect::<Vec<_>>();

        let expected = [
            temp.clone(),
            home.clone(),
            media.clone(),
            h(".config"),
            h(".local"),
            h("linked"),
            m("x"),
            h(".config/systemd"),
            h(".local/share"),
        ];
        assert_eq!(pinned, expected);

        let program = Path::new("/usr/bin/bwrap");
        let args = bubblewrap::args(
            program,
            &protected,
            &pinned,
            &whitelist,
            &Session::default(),
        );
        let shown = |path: &Path| path.display().to_string();
        let [temp, home, media] = [&temp, &home, &media].map(|dir| shown(dir));
        let [config, chrome, systemd, user, local, share, keyrings] = [
            ".config",
            ".config/chrome",
            ".config/systemd",
            ".config/systemd/user",
            ".local",
            ".local/share",
            ".local/share/keyrings",
        ]
        .map(|rel| shown(&h(rel)));
        let [x, keys] = ["x", "x/keys"].map(|rel| shown(&m(rel)));
        let expected = format!(
            "--ro-bind {temp} {temp} --bind {home} {home} --tmpfs {media} \
             --bind {config} {config} --ro-bind {local} {local} \
             --bind {x} {x} --tmpfs {chrome} --bind {systemd} {systemd} \
             --ro-bind {share} {share} --tmpfs {keys} --tmpfs {keyrings} \
             --ro-bind {user} {user} --remount-ro {media} \
             --remount-ro {chrome} --remount-ro {keys} \
             --remount-ro {keyrings}"
        );
        assert_eq!(mounts(&args.unwrap()).join(" "), expected);
    }

    /// Seatbelt refuses only to remove each directory pinned, which renaming
    /// or removing it needs: a link above a guarded place too, and the real
    /// directories where it leads, but no path through it.
    #[cfg(target_os = "macos")]
    #[test]
    fn seatbelt_pins_above_guarded_places() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let (home, media) = (temp.join("home"), temp.join("media"));
        fs::create_dir_all(home.join("Library")).unwrap();
        fs::create_dir_all(media.join("support/Google")).unwrap();
        let support = home.join("Library/Application Support");
        symlink(media.join("support"), &support).unwrap();
        let chrome = "Google/Chrome";
        let guarded =
            [support.join(chrome), media.join("support").join(chrome)];
        let whitelist = Whitelist {
            roots: vec![home.clone(), media.clone()],
            places: guarded
                .into_iter()
                .map(|path| Place {
                    path,
                    kind: PlaceKind::Guarded,
                })
                .collect(),
        };
        let pinned = helpers::pinned(&[], &whitelist, &[]);
        let profile = seatbelt::profile(&[], &pinned, &whitelist).unwrap();
        let pins = |dir: &Path| {
            let dir = helpers::quoted(dir).unwrap();
            let rule = format!("(deny file-write-unlink (literal {dir}))");
            profile.lines().any(|line| line == rule)
        };

        for dir in [
            &home.join("Library"),
            &support,
            &media.join("support/Google"),
        ] {
            assert!(pins(dir), "{dir:?}");
        }
        assert!(!pins(&support.join("Google")));
        assert!(!profile.contains("(deny file-write* (literal"));
    }

    /// Seatbelt refuses, wherever they are, to clone a folder, to mount or
    /// unmount a volume, to attach a disk image, to read or write a disk's
    /// node, to reach the disk services and to search a volume by name.
    #[cfg(target_os = "macos")]
    #[test]
    fn seatbelt_refuses_clones_disks_and_searches() {
        let profile =
            seatbelt::profile(&[], &[], &Whitelist::default()).unwrap();
        for rule in [
            "(deny file-clone (vnode-type DIRECTORY))",
            "(deny file-mount)",
            "(deny iokit-open \
             (iokit-user-client-class \"IOHDIXControllerUserClient\"))",
            "(deny mach-lookup \
             (xpc-service-name \"com.apple.diskimagescontroller\"))",
            "(deny file-read-data file-write* \
             (regex #\"^/dev/r?disk[0-9]\"))",
            "(deny mach-lookup \
             (global-name \"com.apple.DiskArbitration.diskarbitrationd\") \
             (global-name \"com.apple.storagekitd\") \
             (global-name \"com.apple.storagekitd.dm\"))",
            "(deny file-unmount)",
            "(deny file-search)",
        ] {
            assert!(profile.lines().any(|line| line == rule), "{rule}");
        }
    }

    /// Seatbelt refuses the services by which apps act for a command
    /// outside the sandbox: Services, the clipboard, Shortcuts, system
    /// alerts and preference writes, and input posted as the user's.
    #[cfg(target_os = "macos")]
    #[test]
    fn seatbelt_refuses_services_and_input() {
        let profile =
            seatbelt::profile(&[], &[], &Whitelist::default()).unwrap();
        for rule in [
            "(deny mach-lookup \
             (global-name \"com.apple.pbs.fetch_services\") \
             (global-name-regex #\"\\.ServiceProvider$\") \
             (xpc-service-name \
             \"com.apple.automator.xpc.workflowServiceRunner\") \
             (xpc-service-name \
             \"com.apple.appkit.xpc.sandboxedServiceRunner\"))",
            "(deny mach-lookup \
             (global-name \"com.apple.pasteboard.1\") \
             (global-name-regex \
             #\"\\.ua(useractivity|shared)pasteboard\"))",
            "(deny mach-lookup \
             (global-name \"com.apple.siri.VoiceShortcuts.xpc\"))",
            "(deny mach-lookup \
             (global-name \"com.apple.UNCUserNotification\"))",
            "(deny user-preference-write)",
            "(deny hid-control)",
        ] {
            assert!(profile.lines().any(|line| line == rule), "{rule}");
        }
    }

    /// Seatbelt refuses every change but to the devices commands write and
    /// where a place opens it: first those outside the roots, as a share to
    /// change or a temporary folder, then the roots closed, though a place
    /// outside holds one, then the places in them.
    #[cfg(target_os = "macos")]
    #[test]
    fn seatbelt_refuses_changes_but_where_a_place_opens_them() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let [home, tmp, site] = ["home", "tmp", "site"].map(|p| temp.join(p));
        let place = |path: &Path, kind| Place {
            path: path.to_owned(),
            kind,
        };
        let whitelist = Whitelist {
            roots: vec![home.clone()],
            places: vec![
                place(&home.join("docs"), PlaceKind::Shared(Reach::Change)),
                place(&site, PlaceKind::Shared(Reach::Change)),
                place(&tmp, PlaceKind::Tool(Reach::Change)),
                // A temporary folder that holds the root.
                place(&temp, PlaceKind::Tool(Reach::Change)),
            ],
        };
        let profile = seatbelt::profile(&[], &[], &whitelist).unwrap();
        let lines = profile.lines().collect::<Vec<_>>();

        let head = [
            "(version 1)",
            "(allow default)",
            "(deny file-write* (subpath \"/\"))",
            "(allow file-write* (literal \"/dev/null\") \
             (literal \"/dev/zero\") (literal \"/dev/tty\") \
             (literal \"/dev/dtracehelper\") (literal \"/dev/ptmx\") \
             (regex #\"^/dev/fd/[0-9]+$\") (regex #\"^/dev/ttys[0-9]+$\"))",
        ];
        assert_eq!(lines[..4], head);
        let at = |rule: String| {
            let found = lines.iter().position(|line| *line == rule);
            found.unwrap_or_else(|| panic!("{rule}: {profile}"))
        };
        let rule = |verb: &str, path: &Path| {
            let path = helpers::quoted(path).unwrap();
            format!("({verb} file-read* file-write* (subpath {path}))")
        };
        let closed = at(rule("deny", &home));
        for outside in [&temp, &tmp, &site] {
            assert!(at(rule("allow", outside)) < closed, "{outside:?}");
        }
        assert!(at(rule("allow", &home.join("docs"))) > closed);
    }

    /// Outside the roots, bubblewrap binds a temporary folder and a folder
    /// shared to change writable over the read-only base, and leaves one
    /// shared to read as the base has it.
    #[test]
    fn bubblewrap_binds_temp_and_shares_to_change_writable() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let [tmp, site, docs] = ["tmp", "site", "docs"].map(|p| temp.join(p));
        for dir in [&tmp, &site, &docs] {
            fs::create_dir(dir).unwrap();
        }
        let place = |path: &Path, kind| Place {
            path: path.to_owned(),
            kind,
        };
        let whitelist = Whitelist {
            roots: Vec::new(),
            places: vec![
                place(&tmp, PlaceKind::Tool(Reach::Change)),
                place(&site, PlaceKind::Shared(Reach::Change)),
                place(&docs, PlaceKind::Shared(Reach::Read)),
            ],
        };

        let program = Path::new("/usr/bin/bwrap");
        let args = bubblewrap::args(
            program,
            &[],
            &[],
            &whitelist,
            &Session::default(),
        );
        let [tmp, site] = [tmp, site].map(|dir| dir.display().to_string());
        let expected = format!("--bind {site} {site} --bind {tmp} {tmp}");
        assert_eq!(mounts(&args.unwrap()).join(" "), expected);
    }

    /// The temporary folders are those that are folders, by their real
    /// paths, each once, but none that holds a root, as `/tmp` holds a home
    /// folder in it.
    #[test]
    fn temporary_folders_hold_no_root() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let [home, tmp, link, file] =
            ["home", "tmp", "link", "file"].map(|p| temp.join(p));
        for dir in [&home, &tmp] {
            fs::create_dir(dir).unwrap();
        }
        fs::write(&file, "").unwrap();
        symlink(&tmp, &link).unwrap();
        let dirs = [&tmp, &link, &file, &temp.join("gone"), &temp, &home];
        let dirs = dirs.map(|dir| dir.to_owned());
        assert_eq!(helpers::temp(dirs, &[home]), [tmp]);

        // The system's, for a home folder in `/tmp`.
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let home = temp.path().canonicalize().unwrap();
        let machine = Machine::of(&home, &home.join("state"));
        let tmp = Path::new("/tmp").canonicalize().unwrap();
        assert!(!machine.temp.contains(&tmp), "{:?}", machine.temp);
        #[cfg(target_os = "macos")]
        for name in [
            libc::_CS_DARWIN_USER_TEMP_DIR,
            libc::_CS_DARWIN_USER_CACHE_DIR,
        ] {
            let dir = helpers::darwin_dir(name).unwrap();
            let dir = dir.canonicalize().unwrap();
            assert!(machine.temp.contains(&dir), "{dir:?}: {:?}", machine.temp);
        }
    }

    /// Bubblewrap mounts, shallow to deep, each root, emptied, and each
    /// place whose reach differs from its folder's, remakes a tool's link,
    /// and masks only the protected places that commands reach.
    #[test]
    fn bubblewrap_mounts_only_what_the_whitelist_gives() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        for dir in ["dev/site", "docs/.ssh", ".ssh", ".cache", "dotfiles"] {
            fs::create_dir_all(home.join(dir)).unwrap();
        }
        for file in ["dotfiles/gitconfig", "docs/prog"] {
            fs::write(home.join(file), "").unwrap();
        }
        symlink("dotfiles/gitconfig", home.join(".gitconfig")).unwrap();
        let place = |rel: &str, kind| Place {
            path: home.join(rel),
            kind,
        };
        let whitelist = Whitelist {
            roots: vec![home.clone()],
            places: vec![
                place("dev/site", PlaceKind::Shared(Reach::Change)),
                place("docs", PlaceKind::Shared(Reach::Read)),
                place("gone", PlaceKind::Shared(Reach::Read)),
                place("docs/.ssh", PlaceKind::Guarded),
                place(".ssh", PlaceKind::Guarded),
                place(".cache", PlaceKind::Tool(Reach::Change)),
                place(".gitconfig", PlaceKind::Tool(Reach::Read)),
                place("dotfiles/gitconfig", PlaceKind::Tool(Reach::Read)),
            ],
        };
        let protected =
            [(".lexe-bot", Access::None), ("docs/prog", Access::Read)];
        let protected = protected.map(|(rel, access)| Protected {
            path: home.join(rel),
            access,
        });
        let pinned = [home.clone(), home.join("docs")];

        let program = Path::new("/usr/bin/bwrap");
        let args = bubblewrap::args(
            program,
            &protected,
            &pinned,
            &whitelist,
            &Session::default(),
        );
        let at = |rel: &str| home.join(rel).display().to_string();
        let head = [
            "/usr/bin/bwrap",
            "--unshare-user",
            "--unshare-ipc",
            "--ro-bind",
            "/",
            "/",
            "--dev-bind",
            "/dev",
            "/dev",
            "--bind",
            "/proc",
            "/proc",
            "--tmpfs",
        ];
        let mut expected =
            head.into_iter().map(str::to_owned).collect::<Vec<_>>();
        expected.push(home.display().to_string());
        let mounts = [
            ["--bind", ".cache", ".cache"],
            ["--symlink", "", ".gitconfig"],
            ["--ro-bind", "docs", "docs"],
            ["--bind", "dev/site", "dev/site"],
            ["--tmpfs", "docs/.ssh", ""],
            ["--ro-bind", "dotfiles/gitconfig", "dotfiles/gitconfig"],
            ["--ro-bind", "docs/prog", "docs/prog"],
        ];
        for [mount, from, to] in mounts {
            let from = match mount {
                "--symlink" => "dotfiles/gitconfig".to_owned(),
                _ => at(from),
            };
            expected.extend([mount.to_owned(), from]);
            expected.extend((!to.is_empty()).then(|| at(to)));
        }
        for dir in [home.display().to_string(), at("docs/.ssh")] {
            expected.extend(["--remount-ro".to_owned(), dir]);
        }
        for var in [
            "DBUS_SESSION_BUS_ADDRESS",
            "WAYLAND_DISPLAY",
            "PULSE_SERVER",
            "PIPEWIRE_REMOTE",
            "DISPLAY",
            "XAUTHORITY",
            "SESSION_MANAGER",
            "ICEAUTHORITY",
            "SSH_AUTH_SOCK",
        ] {
            expected.extend(["--unsetenv".to_owned(), var.to_owned()]);
        }
        expected.push("--".to_owned());
        assert_eq!(args.unwrap(), expected);
    }

    /// Bubblewrap replaces each of the user's runtime directories that
    /// commands reach with their own, and binds through Docker's and
    /// Podman's sockets as they are there, and gpg-agent's only while
    /// commands reach `~/.gnupg`, but not through a link that a command left
    /// in its own. The protected places in a runtime directory are gone with
    /// it; those elsewhere stay.
    #[test]
    fn bubblewrap_replaces_the_runtime_directories() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let [home, xdg, by_uid, own, state] =
            ["home", "xdg", "user", "own", "state"].map(|dir| temp.join(dir));
        // One in the home folder, which isn't shared.
        let closed = home.join("run");
        for dir in [&closed, &xdg, &own, &state] {
            fs::create_dir_all(dir).unwrap();
        }
        for dir in ["gnupg", "podman", "systemd"] {
            fs::create_dir_all(by_uid.join(dir)).unwrap();
        }
        UnixListener::bind(xdg.join("docker.sock")).unwrap();
        let whitelist = Whitelist {
            roots: vec![home.clone()],
            places: Vec::new(),
        };
        let protected =
            [by_uid.join("systemd"), state.clone()].map(|path| Protected {
                path,
                access: Access::None,
            });
        let built = |gnupg| {
            let session = Session {
                runtime: vec![closed.clone(), xdg.clone(), by_uid.clone()],
                sealed: vec![xdg.clone(), by_uid.clone()],
                own_runtime: own.clone(),
                gnupg,
                ..Session::default()
            };
            let program = Path::new("/usr/bin/bwrap");
            let args = bubblewrap::args(
                program,
                &protected,
                &[],
                &whitelist,
                &session,
            );
            mounts(&args.unwrap()).join(" ")
        };
        let shown = |path: &Path| path.display().to_string();
        let [home, xdg, by_uid, own, state] =
            [&home, &xdg, &by_uid, &own, &state].map(|dir| shown(dir));

        let expected = format!(
            "--tmpfs {home} --bind {own} {xdg} \
             --bind {xdg}/docker.sock {xdg}/docker.sock --bind {own} {by_uid} \
             --bind {by_uid}/podman {by_uid}/podman --tmpfs {state} \
             --remount-ro {home}"
        );
        assert_eq!(built(false), expected);
        let expected = format!(
            "--tmpfs {home} --bind {own} {xdg} \
             --bind {xdg}/docker.sock {xdg}/docker.sock --bind {own} {by_uid} \
             --bind {by_uid}/podman {by_uid}/podman \
             --bind {by_uid}/gnupg {by_uid}/gnupg --tmpfs {state} \
             --remount-ro {home}"
        );
        assert_eq!(built(true), expected);

        fs::remove_file(format!("{xdg}/docker.sock")).unwrap();
        symlink("/", format!("{own}/podman")).unwrap();
        let expected = format!(
            "--tmpfs {home} --bind {own} {xdg} --bind {own} {by_uid} \
             --tmpfs {state} --remount-ro {home}"
        );
        assert_eq!(built(false), expected);
    }

    /// Nothing is bound through from a runtime directory a command could
    /// have made or written, and from one it couldn't, only what is the
    /// user's own and of its kind: not a link planted for bubblewrap to
    /// follow, a folder in place of Docker's socket, or a file in place of
    /// gpg-agent's folder.
    #[test]
    fn bubblewrap_bridges_only_what_no_command_could_have_planted() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let [run, own, state] =
            ["run", "own", "state"].map(|dir| temp.join(dir));
        for dir in [&run.join("gnupg"), &own, &state] {
            fs::create_dir_all(dir).unwrap();
        }
        UnixListener::bind(run.join("docker.sock")).unwrap();
        symlink(&state, run.join("podman")).unwrap();
        let bridges = |sealed| {
            let session = Session {
                sealed,
                own_runtime: own.clone(),
                gnupg: true,
                ..Session::default()
            };
            session.bridges(&run)
        };

        assert!(bridges(Vec::new()).is_empty());
        let expected = [run.join("docker.sock"), run.join("gnupg")];
        assert_eq!(bridges(vec![run.clone()]), expected);

        fs::remove_file(run.join("docker.sock")).unwrap();
        fs::create_dir(run.join("docker.sock")).unwrap();
        fs::remove_dir(run.join("gnupg")).unwrap();
        fs::write(run.join("gnupg"), "").unwrap();
        assert!(bridges(vec![run.clone()]).is_empty());
    }

    /// Bubblewrap gives commands an IPC namespace of their own, and empties
    /// `/dev/shm` for each, once the base has given the devices back.
    #[test]
    fn bubblewrap_gives_commands_their_own_shared_memory() {
        let temp = tempfile::tempdir().unwrap();
        let shm = temp.path().canonicalize().unwrap();
        let session = Session {
            shm: Some(shm.clone()),
            ..Session::default()
        };
        let program = Path::new("/usr/bin/bwrap");
        let whitelist = Whitelist::default();
        let args = bubblewrap::args(program, &[], &[], &whitelist, &session);
        let args = args.unwrap();
        let head = [
            "--unshare-user",
            "--unshare-ipc",
            "--ro-bind",
            "/",
            "/",
            "--dev-bind",
            "/dev",
            "/dev",
            "--bind",
            "/proc",
            "/proc",
        ];
        assert_eq!(args[1..12], head);
        assert_eq!(
            mounts(&args).join(" "),
            format!("--tmpfs {}", shm.display())
        );
    }

    /// Bubblewrap replaces the X servers' and the session manager's
    /// directories with commands' own, each if it is there and commands
    /// reach it, and bubblewrap pins commands' own directories, in a
    /// temporary folder as they are, from where commands reach them too.
    #[test]
    fn bubblewrap_replaces_the_x_session_directories() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let [x11, ice, own] = ["x11", "ice", "own"].map(|dir| temp.join(dir));
        let [own_runtime, own_x11, own_ice] =
            ["runtime", "X11-unix", "ICE-unix"].map(|dir| own.join(dir));
        for dir in [&x11, &ice, &own_runtime, &own_x11, &own_ice] {
            fs::create_dir_all(dir).unwrap();
        }
        let session = Session {
            x11: Some(x11.clone()),
            ice: Some(ice.clone()),
            own_runtime,
            own_x11,
            own_ice,
            ..Session::default()
        };
        let whitelist = Whitelist {
            roots: Vec::new(),
            places: vec![Place {
                path: temp.clone(),
                kind: PlaceKind::Tool(Reach::Change),
            }],
        };
        let pinned = helpers::pinned(&[], &whitelist, &session.own());
        let pinned = pinned.into_iter().filter(|dir| dir.starts_with(&own));
        let pinned = pinned.collect::<Vec<_>>();
        let program = Path::new("/usr/bin/bwrap");
        let args =
            bubblewrap::args(program, &[], &pinned, &whitelist, &session);
        let [temp, x11, ice, own] =
            [&temp, &x11, &ice, &own].map(|dir| dir.display().to_string());

        let expected = format!(
            "--bind {temp} {temp} --bind {own} {own} \
             --bind {own}/ICE-unix {own}/ICE-unix \
             --bind {own}/X11-unix {own}/X11-unix \
             --bind {own}/runtime {own}/runtime \
             --bind {own}/X11-unix {x11} --bind {own}/ICE-unix {ice}"
        );
        assert_eq!(mounts(&args.unwrap()).join(" "), expected);
    }

    /// The ssh agent goes with `~/.ssh` and gpg-agent with `~/.gnupg`.
    /// Where commands don't reach `~/.ssh`, the ssh agent's socket is
    /// hidden wherever it is, and `SSH_AUTH_SOCK` is unset. Where they do,
    /// its socket in a runtime directory replaced is bound through alone,
    /// never through a link in commands' own.
    #[test]
    fn bubblewrap_gives_the_agents_with_their_folders() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let [run, own] = ["run", "own"].map(|dir| temp.join(dir));
        for dir in ["run/gnupg", "own", "ssh-x"] {
            fs::create_dir_all(temp.join(dir)).unwrap();
        }
        let [outside, in_run, in_gnupg] = [
            "ssh-x/agent.1",
            "run/agent.sock",
            "run/gnupg/S.gpg-agent.ssh",
        ]
        .map(|rel| temp.join(rel));
        for socket in [&outside, &in_run, &in_gnupg] {
            UnixListener::bind(socket).unwrap();
        }
        let built = |socket: &Path, shared: bool, gnupg: bool| {
            let ssh_agent = SshAgent {
                shared,
                socket: Some(socket.to_owned()),
            };
            let protected = Vec::from_iter(ssh_agent.closed());
            let session = Session {
                runtime: vec![run.clone()],
                sealed: vec![run.clone()],
                own_runtime: own.clone(),
                gnupg,
                ssh_agent,
                ..Session::default()
            };
            let program = Path::new("/usr/bin/bwrap");
            let whitelist = Whitelist::default();
            let args = bubblewrap::args(
                program,
                &protected,
                &[],
                &whitelist,
                &session,
            );
            let args = args.unwrap();
            let unset = ["--unsetenv", "SSH_AUTH_SOCK"];
            let unset = args.windows(2).any(|pair| pair == unset);
            (mounts(&args).join(" "), unset)
        };
        let hidden = |socket: &Path| {
            format!(" --ro-bind /dev/null {}", socket.display())
        };
        let through = |socket: &Path| {
            let socket = socket.display();
            format!(" --bind {socket} {socket}")
        };
        let replaced = format!("--bind {} {}", own.display(), run.display());

        for gnupg in [false, true] {
            let gnupg_bridge = match gnupg {
                true => through(&run.join("gnupg")),
                false => String::new(),
            };
            // Where the socket is, whether commands reach `~/.ssh`, and
            // what is mounted for the socket.
            let cases = [
                (&outside, false, hidden(&outside)),
                (&outside, true, String::new()),
                (&in_run, false, String::new()),
                (&in_run, true, through(&in_run)),
                (
                    &in_gnupg,
                    false,
                    match gnupg {
                        true => hidden(&in_gnupg),
                        false => String::new(),
                    },
                ),
                (
                    &in_gnupg,
                    true,
                    match gnupg {
                        true => String::new(),
                        false => through(&in_gnupg),
                    },
                ),
            ];
            for (socket, shared, mounted) in cases {
                let expected = format!("{replaced}{gnupg_bridge}{mounted}");
                let built = built(socket, shared, gnupg);
                let case = format!("{} {shared} {gnupg}", socket.display());
                assert_eq!(built, (expected, !shared), "{case}");
            }
        }

        symlink("/", own.join("gnupg")).unwrap();
        assert_eq!(built(&in_gnupg, true, false).0, replaced);
    }

    /// The ssh agent is shared where commands reach `~/.ssh`, to read or to
    /// change, and its socket is found by its real path.
    #[test]
    fn the_ssh_agent_is_shared_with_its_folder() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let home = temp.join("home");
        fs::create_dir_all(home.join(".ssh")).unwrap();
        let socket = temp.join("agent.sock");
        UnixListener::bind(&socket).unwrap();
        let link = temp.join("link");
        symlink(&socket, &link).unwrap();
        let machine = Machine {
            ssh_agent: Some(link),
            ..Machine::of(&home, &temp.join("state"))
        };
        let ssh = |reach| Place {
            path: home.join(".ssh"),
            kind: PlaceKind::Shared(reach),
        };

        for (places, shared) in [
            (vec![], false),
            (vec![ssh(Reach::Read)], true),
            (vec![ssh(Reach::Change)], true),
        ] {
            let roots = vec![home.clone()];
            let ssh_agent =
                SshAgent::of(&machine, &Whitelist { roots, places });
            assert_eq!(ssh_agent.shared, shared);
            assert_eq!(ssh_agent.socket.as_ref(), Some(&socket));
            let closed = ssh_agent.closed().map(|place| place.path);
            assert_eq!(closed, (!shared).then(|| socket.clone()));
        }
    }

    /// `SSH_AUTH_SOCK` names the ssh agent only where its real path is a
    /// socket: not a directory, a file or nothing.
    #[test]
    fn the_ssh_agent_is_a_socket() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let [socket, file, link, missing] =
            ["agent.sock", "file", "link", "missing"].map(|rel| temp.join(rel));
        UnixListener::bind(&socket).unwrap();
        fs::write(&file, "").unwrap();
        symlink(&socket, &link).unwrap();
        let home = temp.join("home");
        let roots = vec![home.clone()];
        let whitelist = Whitelist {
            roots,
            places: Vec::new(),
        };

        for (named, found) in [
            (&link, Some(&socket)),
            (&temp, None),
            (&file, None),
            (&missing, None),
        ] {
            let machine = Machine {
                ssh_agent: Some(named.clone()),
                ..Machine::of(&home, &temp.join("state"))
            };
            let ssh_agent = SshAgent::of(&machine, &whitelist);
            let shown = named.display();
            assert_eq!(ssh_agent.socket.as_ref(), found, "{shown}");
            let closed = ssh_agent.closed().map(|place| place.path);
            assert_eq!(closed.as_ref(), found, "{shown}");
        }
    }

    /// On macOS, where commands don't reach `~/.ssh`, the profile refuses
    /// the ssh agent's socket, and `SSH_AUTH_SOCK` is unset.
    #[cfg(target_os = "macos")]
    #[test]
    fn seatbelt_refuses_the_ssh_agent_without_its_folder() {
        let temp = tempfile::tempdir().unwrap();
        let temp = temp.path().canonicalize().unwrap();
        let home = temp.join("home");
        fs::create_dir_all(home.join(".ssh")).unwrap();
        let socket = temp.join("agent.sock");
        UnixListener::bind(&socket).unwrap();
        let machine = Machine {
            ssh_agent: Some(socket.clone()),
            ..Machine::of(&home, &temp.join("state"))
        };
        let ssh = Place {
            path: home.join(".ssh"),
            kind: PlaceKind::Shared(Reach::Read),
        };
        let refused = format!(
            "(deny network-outbound (remote unix-socket (literal {})))",
            helpers::quoted(&socket).unwrap()
        );
        let unset = ["/usr/bin/env", "-u", "SSH_AUTH_SOCK"].map(str::to_owned);

        for (places, shared) in [(vec![], false), (vec![ssh], true)] {
            let roots = vec![home.clone()];
            let whitelist = Whitelist { roots, places };
            let argv = helpers::wrapper(&machine, &[], &whitelist).unwrap();
            assert_eq!(argv[2].contains(&refused), !shared, "{}", argv[2]);
            assert_eq!(argv.ends_with(&unset), !shared, "{argv:?}");
        }
    }

    /// Commands don't run in Landlock's scope of abstract sockets where
    /// bubblewrap is set-user-ID, which no-new-privileges would stop.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_set_user_id_bubblewrap_runs_unscoped() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().unwrap();
        let bwrap = temp.path().join("bwrap");
        fs::write(&bwrap, "").unwrap();
        let mode = fs::Permissions::from_mode(0o4755);
        fs::set_permissions(&bwrap, mode).unwrap();
        assert!(landlock::scope(&bwrap).is_none());
    }

    /// The user's runtime directories are the one `$XDG_RUNTIME_DIR` names,
    /// and `/run/user/<uid>` whether or not it is set.
    #[cfg(target_os = "linux")]
    #[test]
    fn runtime_directories_are_found_by_the_variable_and_the_uid() {
        let runtime =
            |xdg: Option<&str>| Machine::runtime(xdg.map(Into::into), 7);
        let by_uid = PathBuf::from("/run/user/7");
        let only_by_uid = [by_uid.clone()];
        assert_eq!(runtime(None), only_by_uid);
        assert_eq!(runtime(Some("")), only_by_uid);
        assert_eq!(runtime(Some("/run/user/7")), only_by_uid);
        let xdg = PathBuf::from("/tmp/run");
        assert_eq!(runtime(Some("/tmp/run")), [xdg, by_uid]);
    }

    /// A runtime directory is sealed only where no directory above it is
    /// the user's or writable by them, as in `/run`, not in a temporary
    /// folder.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_runtime_directory_is_sealed_only_out_of_the_users_reach() {
        let temp = tempfile::tempdir().unwrap();
        let sealed = PathBuf::from("/run/lexe-bot-test");
        let runtime = [sealed.clone(), temp.path().join("run")];
        assert_eq!(Machine::sealed(&runtime), [sealed]);
    }

    /// The arguments that mount, between the base and the unsets.
    fn mounts(args: &[String]) -> &[String] {
        let base = bubblewrap::BASE.as_flattened();
        let at = args.windows(base.len()).position(|w| w == base).unwrap();
        let end = args.iter().position(|arg| arg == "--unsetenv").unwrap();
        &args[at + base.len()..end]
    }

    /// The mounts built for `whitelist` once the guarded places it misses
    /// are made.
    fn made_mounts(whitelist: &Whitelist) -> String {
        bubblewrap::make_guarded(whitelist);
        let program = Path::new("/usr/bin/bwrap");
        let args =
            bubblewrap::args(program, &[], &[], whitelist, &Session::default());
        mounts(&args.unwrap()).join(" ")
    }
}
