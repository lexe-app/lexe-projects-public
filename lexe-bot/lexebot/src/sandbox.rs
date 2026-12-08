//! The walls between a machine home's agent and what `lexebot` keeps: the
//! places its file calls refuse, and the sandbox its commands run in, both
//! built from one list of protected places.
//!
//! On macOS a command runs under Seatbelt (`sandbox-exec`), with a profile
//! that allows everything but what it denies. On Linux it runs under
//! bubblewrap, in a mount namespace where the protected places are hidden
//! or read-only, and in a user namespace of its own. At start a probe runs
//! a command inside, and the sandbox is in force only if that command
//! can't see the state directory, directly or through another process's
//! `/proc` entry. Otherwise it is off, for the reason the probe found, and
//! every call that runs a program asks for approval.

use std::{
    env, fs,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use lexe_bot_agent::computer::local::{Access, Bounds, Fence, Protected};
use lexe_bot_core::session::SandboxState;

use crate::{folders::Folders, service::Service};

/// What walls a machine home's agent off from what `lexebot` keeps.
#[derive(Clone, Debug)]
pub struct Walls {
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
    /// Bubblewrap's real path, or why there is none the user can't
    /// replace.
    #[cfg(target_os = "linux")]
    pub bwrap: Result<PathBuf, String>,
    /// `$XDG_CONFIG_HOME`, where the user's services, their environment and
    /// autostart entries are.
    #[cfg(target_os = "linux")]
    pub config: PathBuf,
    /// `$XDG_RUNTIME_DIR`, where the user's service manager and session bus
    /// listen.
    #[cfg(target_os = "linux")]
    pub runtime: Option<PathBuf>,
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
        let sandbox = match sandbox {
            true => Sandbox::start(machine, &protected).await,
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
        Self {
            tmux,
            own_tmux: env::temp_dir().join(format!("lexe-bot-tmux-{uid}")),
            #[cfg(target_os = "linux")]
            bwrap: Self::trusted_bwrap(
                &env::var_os("PATH").unwrap_or_default(),
            ),
            #[cfg(target_os = "linux")]
            config: Service::config_home(&home),
            #[cfg(target_os = "linux")]
            runtime: env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from),
            #[cfg(target_os = "linux")]
            bus: env::var("DBUS_SESSION_BUS_ADDRESS").ok(),
            home,
            drives: Self::DRIVES.map(PathBuf::from).into(),
            state_dir: state_dir.to_owned(),
            programs,
        }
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
        if let Some(runtime) = &machine.runtime {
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
    /// Starts the sandbox around `protected` on `machine`, and probes that a
    /// command in it can't see the state directory's files.
    async fn start(machine: &Machine, protected: &[Protected]) -> Self {
        let wrapper = match Self::wrapper(machine, protected) {
            Ok(wrapper) => wrapper,
            Err(why) => return Self::Off(why),
        };
        Self::probe(wrapper, &machine.state_dir).await
    }

    /// The program, and its arguments, that run a command in the sandbox
    /// around `protected` on `machine`.
    pub fn wrapper(
        machine: &Machine,
        protected: &[Protected],
    ) -> Result<Vec<String>, String> {
        helpers::wrapper(machine, protected)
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
                    "{shown} is empty, so its probe can't tell"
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
            Some(SEEN) =>
                Self::Off(format!("a command in it still sees {shown}")),
            _ => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let why = stderr.lines().next().unwrap_or("no error said");
                Self::Off(format!("{program} fails: {why}"))
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod seatbelt {
    use super::*;

    /// Whether commands may use the keychain. They may, as git's, gh's and
    /// docker's credential helpers keep their tokens there. So a command can
    /// make macOS ask for the login password, to give it `lexebot`'s item or
    /// another, in a dialog that `lexebot` itself never shows. Without it, a
    /// command's keychain call fails at once.
    const KEYCHAIN: bool = true;

    /// The profile that allows a command everything but what it denies.
    pub(super) fn profile(
        protected: &[Protected],
        pinned: &[PathBuf],
    ) -> Result<String, String> {
        let mut rules =
            vec!["(version 1)".to_owned(), "(allow default)".to_owned()];
        for place in protected {
            let path = helpers::quoted(&place.path)?;
            match place.access {
                // Reading `lexebot`'s keys, and answering approvals through its
                // socket.
                Access::None => rules.extend([
                    format!("(deny file-read* file-write* (subpath {path}))"),
                    format!(
                        "(deny network-outbound \
                         (remote unix-socket (subpath {path})))"
                    ),
                ]),
                // Leaving what runs outside the sandbox.
                Access::Read =>
                    rules.push(format!("(deny file-write* (subpath {path}))")),
            }
        }
        // Renaming a place's directory, to take it out from under its rule.
        for path in pinned {
            let path = helpers::quoted(path)?;
            rules.push(format!("(deny file-write* (literal {path}))"));
        }
        rules.extend(
            [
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
                // Other processes' control and read ports, which a debugger
                // reads `lexebot`'s memory through.
                "(deny mach-priv-task-port mach-task-read (target others))",
                // `ps`, which is set-user-ID and so refused in the sandbox,
                // runs outside it, where it only reports processes.
                "(allow process-exec (with no-sandbox) (literal \"/bin/ps\"))",
            ]
            .map(str::to_owned),
        );
        if !KEYCHAIN {
            rules.push(
                "(deny mach-lookup (global-name \"com.apple.SecurityServer\") \
                 (global-name \"com.apple.securityd.xpc\"))"
                    .to_owned(),
            );
        }
        Ok(rules.join("\n"))
    }
}

#[cfg(target_os = "linux")]
mod bubblewrap {
    use super::*;

    /// `bwrap` at `program` and its arguments, which run a command in a
    /// mount namespace where each protected place is hidden or read-only.
    /// Unprivileged, it sets no-new-privileges, so set-user-ID programs,
    /// `sudo` among them, don't gain their owner's rights.
    pub(super) fn args(
        program: &Path,
        protected: &[Protected],
        pinned: &[PathBuf],
    ) -> Result<Vec<String>, String> {
        let mut args = vec![
            helpers::utf8(program)?,
            // A user namespace of its own, even where bwrap is set-user-ID:
            // the kernel then refuses commands other processes' `/proc`
            // entries and ptrace, which lead around the mount namespace.
            "--unshare-user".to_owned(),
            "--dev-bind".to_owned(),
            "/".to_owned(),
            "/".to_owned(),
        ];
        // Each directory above a place, made a mount point, which can't be
        // renamed to take the place out from under its mount. First, as a
        // later mount on a directory covers those under it.
        for path in pinned {
            let path = helpers::utf8(path)?;
            args.extend(["--bind".to_owned(), path.clone(), path]);
        }
        for place in protected {
            // A link's own path can't be mounted on; its target is.
            if place.path.is_symlink() {
                continue;
            }
            let path = helpers::utf8(&place.path)?;
            let mount = match (place.access, place.path.is_dir()) {
                (Access::None, true) => vec!["--tmpfs", &path],
                (Access::None, false) => vec!["--ro-bind", "/dev/null", &path],
                (Access::Read, _) => vec!["--ro-bind", &path, &path],
            };
            args.extend(mount.into_iter().map(str::to_owned));
        }
        // Clients then fail at once, rather than at the hidden socket.
        args.extend(
            ["--unsetenv", "DBUS_SESSION_BUS_ADDRESS", "--"].map(str::to_owned),
        );
        Ok(args)
    }
}

mod helpers {
    use super::*;

    /// The program, and its arguments, that run a command in the sandbox
    /// around `protected`.
    pub(super) fn wrapper(
        machine: &Machine,
        protected: &[Protected],
    ) -> Result<Vec<String>, String> {
        let pinned = pinned(protected);
        #[cfg(target_os = "macos")]
        {
            let _ = machine;
            let profile = seatbelt::profile(protected, &pinned)?;
            let program = "/usr/bin/sandbox-exec";
            Ok([program, "-p", &profile, "--"].map(str::to_owned).to_vec())
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(why) = unhidden_bus(machine.bus.as_deref()) {
                return Err(why);
            }
            let bwrap = machine.bwrap.as_ref().map_err(Clone::clone)?;
            bubblewrap::args(bwrap, protected, &pinned)
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            let _ = (machine, pinned);
            Err("lexebot has no sandbox for this system".to_owned())
        }
    }

    /// The directories above each protected place that the user could
    /// rename, as they can write the directory each is in: outermost
    /// first.
    fn pinned(protected: &[Protected]) -> Vec<PathBuf> {
        let mut pinned = protected
            .iter()
            .flat_map(|place| place.path.ancestors().skip(1))
            .filter(|dir| {
                dir.parent().is_some_and(|parent| {
                    rustix::fs::access(parent, rustix::fs::Access::WRITE_OK)
                        .is_ok()
                })
            })
            .map(Path::to_owned)
            .collect::<Vec<_>>();
        pinned.sort();
        pinned.dedup();
        pinned.sort_by_key(|dir| dir.components().count());
        pinned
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
            return Err(format!("{shown} is another user's"));
        }
        Ok(metadata.mode())
    }

    /// The variable that has commands' tmux servers listen in `dir`, made,
    /// if it is the user's alone. Without it, their servers meet the
    /// protected default.
    pub(super) fn tmux_env(dir: &Path) -> Vec<(String, String)> {
        let private = users_dir(dir).and_then(|mode| match mode & 0o077 {
            0 => utf8(dir),
            _ => Err(format!("{} is open to other users", dir.display())),
        });
        match private {
            Ok(dir) => vec![("TMUX_TMPDIR".to_owned(), dir)],
            Err(why) => {
                tracing::warn!("Commands get no tmux of their own: {why}");
                Vec::new()
            }
        }
    }

    /// This process's user id.
    pub(super) fn uid() -> u32 {
        // SAFETY: Only reads this process's user id.
        unsafe { libc::getuid() }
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
                "the session bus at {address} can't be hidden, as only a \
                 socket with a path can be"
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
