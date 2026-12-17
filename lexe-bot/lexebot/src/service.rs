//! `lexebot install` and `uninstall`: the user service that starts `lexebot
//! run` when the user logs in and starts it again whenever it fails. A launchd
//! agent on macOS, a systemd user unit on Linux; none elsewhere yet, nor on a
//! Linux whose systemd the user doesn't reach, where they run `lexebot run`
//! themselves.

use std::{
    env,
    ffi::OsStr,
    fmt, fs, io,
    path::{self, Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::OnceLock,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, bail, ensure};

use crate::{
    release,
    start::{self, MachineFiles},
    update::Layout,
};

/// A machine home's user service, by its name.
pub struct Service {
    /// launchd's label, or the systemd unit's name without `.service`.
    pub name: String,
    manager: Manager,
}

/// What runs user services.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum Manager {
    Launchd,
    Systemd,
}

/// Why no manager runs a user service here: Linux, whose systemd
/// `systemctl --user` doesn't reach.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum NoManager {
    /// No `systemctl` on the `PATH`, or systemd isn't the init, as in a
    /// container, WSL without systemd, or a system with another init.
    NoSystemd,
    /// systemd is the init, but this login reaches no manager of the
    /// user's, as under `su`, or over ssh with no user session.
    Unreached,
}

/// `systemctl --user is-system-running` didn't answer in time, so whether
/// systemd runs the user's services here is unknown.
#[derive(Debug, thiserror::Error)]
#[error("systemctl --user is-system-running didn't answer within {0:?}")]
pub struct NoAnswer(Duration);

/// What the service runs: `lexebot run` for the home at `state_dir`.
pub struct Unit {
    /// `lexebot`'s binary.
    program: String,
    state_dir: String,
    /// The installer's `PATH`, which the agent's commands see. Service
    /// managers otherwise give only the system's directories.
    path: String,
}

/// What the service manager says of a service.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ServiceState {
    NotInstalled,
    /// Installed, with no process now, as while it waits to start again.
    Stopped,
    Running {
        pid: u32,
    },
}

impl Manager {
    /// This platform's, if `lexebot` has one for it.
    fn platform() -> Option<Self> {
        match env::consts::OS {
            "macos" => Some(Self::Launchd),
            "linux" => Some(Self::Systemd),
            _ => None,
        }
    }

    /// What a service is named unless the user names it.
    fn default_name(self) -> &'static str {
        match self {
            Self::Launchd => "bot.lexe.lexebot",
            Self::Systemd => "lexebot",
        }
    }
}

impl Service {
    /// The longest name a service may have.
    const MAX_NAME: usize = 128;

    /// The service named `name`, or the platform's default name. A name is
    /// one label, so that its file stays in its manager's directory and no
    /// manager reads it as an option: letters, digits, `.`, `-` and `_`,
    /// from a letter or a digit.
    pub fn new(name: Option<String>) -> anyhow::Result<Self> {
        let manager = Manager::platform()
            .context("lexebot has no service for this platform yet")?;
        let name = name.unwrap_or_else(|| manager.default_name().to_owned());
        let label = |c: char| c.is_ascii_alphanumeric() || ".-_".contains(c);
        let valid = name.len() <= Self::MAX_NAME
            && name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name.chars().all(label);
        ensure!(
            valid,
            "A service's name is up to {} letters, digits, `.`, `-` and `_`, \
             from a letter or a digit",
            Self::MAX_NAME,
        );
        Ok(Self { name, manager })
    }

    /// The service of the home at `state_dir`: named `name`, else as
    /// [`Self::record`] recorded it, else by the platform's default name.
    pub fn of(state_dir: &Path, name: Option<String>) -> anyhow::Result<Self> {
        let recorded = || {
            let path = state_dir.join(MachineFiles::SERVICE);
            Some(fs::read_to_string(path).ok()?.trim().to_owned())
        };
        Self::new(name.or_else(recorded))
    }

    /// Records it as the service of the home at `state_dir`.
    pub fn record(&self, state_dir: &Path) -> anyhow::Result<()> {
        let path = state_dir.join(MachineFiles::SERVICE);
        fs::write(&path, format!("{}\n", self.name))
            .with_context(|| format!("Failed to write {}", path.display()))
    }

    /// Installs the service that runs `unit`, replacing any of its name
    /// that runs the same home, and starts it. Where no manager runs one,
    /// it installs none, and says why.
    pub fn install(
        &self,
        unit: &Unit,
    ) -> anyhow::Result<Result<(), NoManager>> {
        let file = self.file()?;
        let text = match self.manager {
            Manager::Launchd => helpers::plist(&self.name, unit),
            Manager::Systemd => helpers::systemd_unit(unit),
        };
        // A loaded service keeps its old definition until it is unloaded.
        let state_dir = Path::new(&unit.state_dir);
        self.uninstall(state_dir)?;
        if let Err(none) = self.managed()? {
            return Ok(Err(none));
        }
        let installed = self.load(&file, &text);
        if installed.is_err() {
            let _ = self.uninstall(state_dir);
        }
        installed.map(Ok)
    }

    /// Writes the service's definition, `text`, to `file`, and starts it.
    fn load(&self, file: &Path, text: &str) -> anyhow::Result<()> {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir).with_context(|| {
                format!("Failed to create {}", dir.display())
            })?;
        }
        fs::write(file, text)
            .with_context(|| format!("Failed to write {}", file.display()))?;
        match self.manager {
            Manager::Launchd => helpers::bootstrap(file)?,
            Manager::Systemd => {
                let unit = self.systemd_unit();
                helpers::systemctl(&["daemon-reload"])?;
                helpers::systemctl(&["enable", "--now", &unit])?;
            }
        }
        Ok(())
    }

    /// Stops the service of the home at `state_dir` and removes it,
    /// returning whether its manager ran it. Refuses a service of its name
    /// that runs anything else, such as another home, which it leaves alone.
    /// Where no manager runs one, it removes the home's file, as an older
    /// `lexebot` left on such a machine, and leaves another's.
    pub fn uninstall(&self, state_dir: &Path) -> anyhow::Result<bool> {
        let file = self.file()?;
        let Some(argv) = self.installed()? else {
            return Ok(false);
        };
        let this_home = helpers::runs(&argv, state_dir);
        match self.managed() {
            Ok(Err(_)) => {
                if this_home {
                    start::remove_file(&file)?;
                }
                return Ok(false);
            }
            // Another home's is refused where a manager may run it, as where
            // systemd didn't answer.
            _ if !this_home => {
                let name = &self.name;
                bail!(
                    "{name} runs something other than this home's lexebot, so \
                     lexebot leaves it; name this home's with --service"
                );
            }
            Ok(Ok(())) => (),
            Err(e) => return Err(e),
        }
        let unit = self.systemd_unit();
        match self.manager {
            Manager::Launchd => {
                helpers::bootout(&self.target());
            }
            Manager::Systemd => {
                helpers::systemctl(&["disable", "--now", &unit])?;
            }
        }
        start::remove_file(&file)?;
        if self.manager == Manager::Systemd {
            helpers::systemctl(&["daemon-reload"])?;
            let _ = helpers::systemctl(&["reset-failed", &unit]);
        }
        Ok(true)
    }

    /// The commands that stop it and remove its file, for the user to run.
    pub fn removal(&self) -> anyhow::Result<[String; 2]> {
        let file = self.file()?;
        let file = helpers::shell_word(&file.to_string_lossy());
        let stop = match self.manager {
            Manager::Launchd => format!("launchctl bootout {}", self.target()),
            Manager::Systemd => {
                let unit = self.systemd_unit();
                format!("systemctl --user disable --now {unit}")
            }
        };
        Ok([stop, format!("rm {file}")])
    }

    /// The program its installed file runs, if it is installed.
    pub fn program(&self) -> anyhow::Result<Option<PathBuf>> {
        let argv = self.installed()?;
        Ok(argv
            .and_then(|argv| argv.into_iter().next())
            .map(PathBuf::from))
    }

    /// The arguments its installed file runs, as `lexebot install` writes
    /// them, if it is installed: none if it has none that `lexebot` wrote.
    fn installed(&self) -> anyhow::Result<Option<Vec<String>>> {
        let file = self.file()?;
        let text = match fs::read_to_string(&file) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) =>
                return Err(e).with_context(|| {
                    format!("Failed to read {}", file.display())
                }),
        };
        let argv = match self.manager {
            Manager::Launchd => helpers::plist_argv(&text),
            Manager::Systemd => helpers::systemd_argv(&text),
        };
        Ok(Some(argv.unwrap_or_default()))
    }

    /// What its manager says of it.
    pub fn state(&self) -> anyhow::Result<ServiceState> {
        let installed = self.file()?.exists();
        match self.manager {
            Manager::Launchd => {
                let print = helpers::launchctl(&["print", &self.target()]);
                Ok(match (print, installed) {
                    (Ok(out), _) => helpers::launchd_state(&out),
                    (Err(_), true) => ServiceState::Stopped,
                    (Err(_), false) => ServiceState::NotInstalled,
                })
            }
            Manager::Systemd if !installed => Ok(ServiceState::NotInstalled),
            Manager::Systemd => {
                // With no manager, the file is one that nothing runs.
                if self.managed()?.is_err() {
                    return Ok(ServiceState::NotInstalled);
                }
                let unit = self.systemd_unit();
                let args =
                    ["show", &unit, "-p", "ActiveState", "-p", "MainPID"];
                Ok(helpers::systemd_state(&helpers::systemctl(&args)?))
            }
        }
    }

    /// Whether a manager runs user services here: launchd does, and systemd
    /// if `systemctl --user` reaches the user's. Asking runs `systemctl`, so
    /// a process asks once, and so does each command.
    fn managed(&self) -> anyhow::Result<Result<(), NoManager>> {
        static SYSTEMD: OnceLock<Result<(), NoManager>> = OnceLock::new();
        if self.manager == Manager::Launchd {
            return Ok(Ok(()));
        }
        if let Some(managed) = SYSTEMD.get() {
            return Ok(*managed);
        }
        let managed = helpers::ask_systemd(helpers::ANSWER_PATIENCE)?;
        Ok(*SYSTEMD.get_or_init(|| managed))
    }

    /// Where its manager reads it: `~/Library/LaunchAgents/<name>.plist`,
    /// or `<name>.service` in `$XDG_CONFIG_HOME/systemd/user`.
    fn file(&self) -> anyhow::Result<PathBuf> {
        let home = env::var_os("HOME").context("HOME is not set")?;
        let config = env::var_os("XDG_CONFIG_HOME");
        let file = helpers::file(
            self.manager,
            &self.name,
            Path::new(&home),
            config.as_deref().map(Path::new),
        );
        Ok(file)
    }

    /// The user's configuration directory, of the user whose home directory
    /// is `home`: `$XDG_CONFIG_HOME`, else `~/.config`.
    pub fn config_home(home: &Path) -> PathBuf {
        let config = env::var_os("XDG_CONFIG_HOME");
        helpers::config_home(home, config.as_deref().map(Path::new))
    }

    /// launchd's name for it, in the user's GUI session.
    fn target(&self) -> String {
        let domain = helpers::gui_domain();
        format!("{domain}/{}", self.name)
    }

    fn systemd_unit(&self) -> String {
        format!("{}.service", self.name)
    }
}

impl Unit {
    /// `lexebot run` of this binary, for the home at `state_dir`.
    ///
    /// A release that runs from lexe.bot's installer's layout is named by
    /// the installer's link, which `lexebot update` moves to each release
    /// it installs. Any other binary is named as the user invoked it, made
    /// absolute with its links kept, so that the service follows a package
    /// manager's link to whatever version it points to after an upgrade.
    pub fn this(state_dir: &Path) -> anyhow::Result<Self> {
        let exe =
            env::current_exe().context("Failed to find lexebot's binary")?;
        let installed = release::this().and_then(|this| {
            let layout = Layout::of_user().ok()?;
            layout.runs(&exe, &this.name()).then_some(layout.link)
        });
        let path = env::var_os("PATH");
        let invoked = || {
            let arg0 = env::args_os().next()?;
            helpers::invoked(Path::new(&arg0), path.as_deref(), &exe)
        };
        let program = installed.or_else(invoked).unwrap_or(exe);
        Self::running(&program, state_dir)
    }

    /// `lexebot run` of `program`, for the home at `state_dir`, with this
    /// process's `PATH`.
    pub(crate) fn running(
        program: &Path,
        state_dir: &Path,
    ) -> anyhow::Result<Self> {
        let state_dir = state_dir.canonicalize().with_context(|| {
            format!("No state directory {}", state_dir.display())
        })?;
        let utf8 = |path: &Path| {
            path.to_str()
                .map(str::to_owned)
                .with_context(|| format!("{path:?} isn't UTF-8"))
        };
        Self::new(
            utf8(program)?,
            utf8(&state_dir)?,
            env::var("PATH").unwrap_or_default(),
        )
    }

    /// Refuses a value with a control character, such as a newline, which
    /// would add a line of its own to a unit file.
    fn new(
        program: String,
        state_dir: String,
        path: String,
    ) -> anyhow::Result<Self> {
        for value in [&program, &state_dir, &path] {
            ensure!(
                !value.contains(char::is_control),
                "{value:?} has a control character, which a service can't take",
            );
        }
        Ok(Self {
            program,
            state_dir,
            path,
        })
    }

    /// `program` and the arguments it runs with.
    fn argv(&self) -> [&str; 4] {
        [&self.program, "--state-dir", &self.state_dir, "run"]
    }

    /// What the user types to run it: `lexebot run`, unless `PATH` finds
    /// another `lexebot` or the state directory isn't the default.
    pub fn command(&self) -> String {
        let path = env::var_os("PATH");
        let default = start::default_state_dir().ok();
        helpers::command(self, path.as_deref(), default.as_deref())
    }
}

impl NoManager {
    /// Why, as a sentence begins.
    pub fn why(self) -> &'static str {
        match self {
            Self::NoSystemd => "This computer has no systemd for your user",
            Self::Unreached => "This login has no systemd for your user",
        }
    }
}

impl fmt::Display for ServiceState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInstalled => write!(f, "not installed"),
            Self::Stopped => write!(f, "installed, not running"),
            Self::Running { pid } => write!(f, "running, pid {pid}"),
        }
    }
}

mod helpers {
    use super::*;

    /// How many tenths of a second launchd has to let go of a service it
    /// booted out.
    const BOOTOUT_POLLS: u32 = 100;

    pub(super) fn file(
        manager: Manager,
        name: &str,
        home: &Path,
        xdg_config: Option<&Path>,
    ) -> PathBuf {
        match manager {
            Manager::Launchd => home
                .join("Library/LaunchAgents")
                .join(format!("{name}.plist")),
            Manager::Systemd => config_home(home, xdg_config)
                .join("systemd/user")
                .join(format!("{name}.service")),
        }
    }

    /// The user's configuration directory: `xdg_config` if it is absolute,
    /// as `$XDG_CONFIG_HOME`, else `~/.config` in `home`.
    pub(super) fn config_home(
        home: &Path,
        xdg_config: Option<&Path>,
    ) -> PathBuf {
        xdg_config
            .filter(|dir| dir.is_absolute())
            .map_or_else(|| home.join(".config"), Path::to_owned)
    }

    /// How long a service manager waits before it starts `lexebot` again.
    const RESTART_SECS: u32 = 30;

    /// The launchd agent that runs `unit`, labelled `label`: started at
    /// login, and again whenever it fails, with its output in the state
    /// directory's log. `lexebot` exits cleanly when starting again would not
    /// help, as when the keychain refuses it, which would ask the user
    /// again.
    pub(super) fn plist(label: &str, unit: &Unit) -> String {
        let string = |s: &str| format!("<string>{}</string>", xml_escape(s));
        let args = unit
            .argv()
            .map(|arg| format!("\t\t{}\n", string(arg)))
            .concat();
        let log = Path::new(&unit.state_dir).join(MachineFiles::LOG);
        let log = string(&log.display().to_string());
        let label = string(label);
        let path = string(&unit.path);
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">
<plist version=\"1.0\">
<dict>
\t<key>Label</key>
\t{label}
\t<key>ProgramArguments</key>
\t<array>
{args}\t</array>
\t<key>EnvironmentVariables</key>
\t<dict>
\t\t<key>PATH</key>
\t\t{path}
\t</dict>
\t<key>RunAtLoad</key>
\t<true/>
\t<key>KeepAlive</key>
\t<dict>
\t\t<key>SuccessfulExit</key>
\t\t<false/>
\t</dict>
\t<key>ThrottleInterval</key>
\t<integer>{RESTART_SECS}</integer>
\t<key>StandardOutPath</key>
\t{log}
\t<key>StandardErrorPath</key>
\t{log}
</dict>
</plist>
"
        )
    }

    /// The systemd user unit that runs `unit`: started with the user's
    /// manager, and again whenever it fails. Its output goes to the
    /// journal.
    pub(super) fn systemd_unit(unit: &Unit) -> String {
        let exec = unit.argv().map(|arg| systemd_quote(arg, true)).join(" ");
        let path = systemd_quote(&format!("PATH={}", unit.path), false);
        format!(
            "[Unit]
Description=lexe.bot's agent, lexebot

[Service]
ExecStart={exec}
Environment={path}
Restart=on-failure
RestartSec={RESTART_SECS}

[Install]
WantedBy=default.target
"
        )
    }

    /// Whether `argv` is `lexebot run` for the home at `state_dir`, as
    /// [`Unit::argv`] has it.
    pub(super) fn runs(argv: &[String], state_dir: &Path) -> bool {
        let state_dir = state_dir.canonicalize().ok();
        let state_dir = state_dir.as_deref().and_then(Path::to_str);
        match argv {
            [_, flag, dir, run] =>
                flag == "--state-dir"
                    && Some(dir.as_str()) == state_dir
                    && run == "run",
            _ => false,
        }
    }

    /// The program the user invoked as `arg0`, absolute and with its links
    /// kept: `arg0` itself if it has a `/`, else the first in `path` of that
    /// name. `None` unless it is the binary `exe` that runs.
    pub(super) fn invoked(
        arg0: &Path,
        path: Option<&OsStr>,
        exe: &Path,
    ) -> Option<PathBuf> {
        let found = match arg0.components().count() > 1 {
            true => path::absolute(arg0).ok(),
            false => env::split_paths(path?)
                .filter(|dir| dir.is_absolute())
                .map(|dir| dir.join(arg0))
                .find(|candidate| candidate.is_file()),
        }?;
        let id = |path: &Path| {
            use std::os::unix::fs::MetadataExt;
            fs::metadata(path).ok().map(|meta| (meta.dev(), meta.ino()))
        };
        (id(&found).is_some() && id(&found) == id(exe)).then_some(found)
    }

    /// The program's arguments in launchd agent `plist`, as [`plist`] writes
    /// them.
    pub(super) fn plist_argv(plist: &str) -> Option<Vec<String>> {
        let (_, rest) = plist.split_once("<key>ProgramArguments</key>")?;
        let (array, _) = rest.split_once("</array>")?;
        let argv = array
            .split("<string>")
            .skip(1)
            .map(|item| {
                item.split_once("</string>").map(|(s, _)| xml_unescape(s))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(argv)
    }

    /// The words of systemd `unit`'s `ExecStart`, as [`systemd_unit`] quotes
    /// them.
    pub(super) fn systemd_argv(unit: &str) -> Option<Vec<String>> {
        let exec = unit
            .lines()
            .find_map(|line| line.strip_prefix("ExecStart="))?;
        let mut argv = Vec::new();
        let mut chars = exec.chars();
        loop {
            match chars.next() {
                None => return Some(argv),
                Some(' ') => continue,
                Some('"') => (),
                Some(_) => return None,
            }
            let mut word = String::new();
            loop {
                match chars.next()? {
                    '"' => break,
                    '\\' => word.push(chars.next()?),
                    c @ ('%' | '$') if chars.next()? == c => word.push(c),
                    '%' | '$' => return None,
                    c => word.push(c),
                }
            }
            argv.push(word);
        }
    }

    fn xml_unescape(s: &str) -> String {
        s.replace("&quot;", "\"")
            .replace("&gt;", ">")
            .replace("&lt;", "<")
            .replace("&amp;", "&")
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    /// `arg` as one word of a unit file's setting, in double quotes, where
    /// systemd takes `\` and `"` escaped, `%%` as `%`, and, if `expands`,
    /// as `ExecStart` does, `$$` as `$`.
    fn systemd_quote(arg: &str, expands: bool) -> String {
        let mut quoted = String::from("\"");
        for c in arg.chars() {
            match c {
                '\\' | '"' => quoted.extend(['\\', c]),
                '%' => quoted.push_str("%%"),
                '$' if expands => quoted.push_str("$$"),
                c => quoted.push(c),
            }
        }
        quoted.push('"');
        quoted
    }

    /// What `launchctl print` says of a service.
    pub(super) fn launchd_state(print: &str) -> ServiceState {
        // The service's own fields are indented once; its parts', more.
        let pid = print.lines().find_map(|line| {
            let line = line.strip_prefix('\t')?;
            line.strip_prefix("pid = ")?.trim().parse().ok()
        });
        match pid {
            Some(pid) => ServiceState::Running { pid },
            None => ServiceState::Stopped,
        }
    }

    /// What `systemctl show -p ActiveState -p MainPID` says of a service.
    pub(super) fn systemd_state(show: &str) -> ServiceState {
        let field = |name: &str| {
            show.lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
        };
        let active = field("ActiveState") == Some("active");
        let pid = field("MainPID").and_then(|pid| pid.parse().ok());
        match (active, pid) {
            (true, Some(pid)) if pid > 0 => ServiceState::Running { pid },
            _ => ServiceState::Stopped,
        }
    }

    /// The user's GUI session, where launchd runs their agents.
    pub(super) fn gui_domain() -> String {
        // SAFETY: getuid can't fail.
        let uid = unsafe { libc::getuid() };
        format!("gui/{uid}")
    }

    /// Loads the launchd agent at `file`.
    pub(super) fn bootstrap(file: &Path) -> anyhow::Result<()> {
        let file = file.to_str().context("A path that isn't UTF-8")?;
        launchctl(&["bootstrap", &gui_domain(), file])?;
        Ok(())
    }

    /// Unloads the launchd agent `target`, and returns whether it was loaded.
    /// launchd lets go of an agent only after `bootout` returns, so this
    /// waits until it has.
    pub(super) fn bootout(target: &str) -> bool {
        if launchctl(&["bootout", target]).is_err() {
            return false;
        }
        for _ in 0..BOOTOUT_POLLS {
            if launchctl(&["print", target]).is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        true
    }

    /// Runs `launchctl args`, returning its output.
    pub(super) fn launchctl(args: &[&str]) -> anyhow::Result<String> {
        run(Command::new("launchctl").args(args))
    }

    /// Runs `systemctl --user args`, returning its output.
    pub(super) fn systemctl(args: &[&str]) -> anyhow::Result<String> {
        run(Command::new("systemctl").arg("--user").args(args))
    }

    /// How long `systemctl --user is-system-running` has to answer.
    pub(super) const ANSWER_PATIENCE: Duration = Duration::from_secs(10);

    /// Whether `systemctl --user` reaches the user's systemd, which the
    /// absence of `systemctl` answers too. One that hasn't answered within
    /// `patience`, as on a stuck bus, is killed, and [`NoAnswer`] is the
    /// error.
    pub(super) fn ask_systemd(
        patience: Duration,
    ) -> anyhow::Result<Result<(), NoManager>> {
        let mut command = Command::new("systemctl");
        command.args(["--user", "is-system-running"]);
        let output = match output_within(&mut command, patience) {
            Err(e) if e.kind() == io::ErrorKind::NotFound =>
                return Ok(Err(NoManager::NoSystemd)),
            asked => asked
                .context("Failed to run systemctl --user is-system-running")?
                .ok_or(NoAnswer(patience))?,
        };
        systemd_said(&output)
    }

    /// What `systemctl --user is-system-running`, which printed `output`,
    /// says of the user's systemd. It prints the manager's state, `offline`
    /// where systemd isn't the init, and `unknown` where a bus answers but
    /// no manager on it. Where it reaches neither, it prints nothing and
    /// exits 1, as for any failure to connect.
    pub(super) fn systemd_said(
        output: &Output,
    ) -> anyhow::Result<Result<(), NoManager>> {
        let state = String::from_utf8_lossy(&output.stdout);
        match (state.trim(), output.status.code()) {
            ("offline", _) => Ok(Err(NoManager::NoSystemd)),
            ("unknown", _) | ("", Some(1)) => Ok(Err(NoManager::Unreached)),
            ("", _) => {
                let status = output.status;
                let said = String::from_utf8_lossy(&output.stderr);
                let said = said.trim();
                bail!(
                    "systemctl --user is-system-running failed ({status}): \
                     {said}"
                );
            }
            _ => Ok(Ok(())),
        }
    }

    /// What the user types to run `unit` in a shell whose `PATH` is `path`:
    /// `lexebot` for its program if that finds it, and no `--state-dir` for
    /// `default_state_dir`. Other words are quoted for the shell.
    pub(super) fn command(
        unit: &Unit,
        path: Option<&OsStr>,
        default_state_dir: Option<&Path>,
    ) -> String {
        let program = Path::new(&unit.program);
        let program = match invoked(Path::new("lexebot"), path, program) {
            Some(_) => "lexebot".to_owned(),
            None => shell_word(&unit.program),
        };
        let default = default_state_dir.and_then(|dir| dir.canonicalize().ok());
        if default.as_deref() == Some(Path::new(&unit.state_dir)) {
            return format!("{program} run");
        }
        let state_dir = shell_word(&unit.state_dir);
        format!("{program} --state-dir {state_dir} run")
    }

    /// `word` as a shell reads it: as it is if nothing in it is special to
    /// the shell, else in single quotes.
    pub(super) fn shell_word(word: &str) -> String {
        let plain =
            |c: char| c.is_ascii_alphanumeric() || "/._+,:@-".contains(c);
        match !word.is_empty() && word.chars().all(plain) {
            true => word.to_owned(),
            false => format!("'{}'", word.replace('\'', r"'\''")),
        }
    }

    /// `command`'s [`Command::output`], or `None` if it hasn't exited
    /// within `patience`, when it is killed and waited for. It reads the
    /// output only once the command exits, so it suits a command that prints
    /// less than a pipe holds.
    fn output_within(
        command: &mut Command,
        patience: Duration,
    ) -> io::Result<Option<Output>> {
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let deadline = Instant::now() + patience;
        while child.try_wait()?.is_none() {
            if Instant::now() >= deadline {
                child.kill()?;
                child.wait()?;
                return Ok(None);
            }
            thread::sleep(Duration::from_millis(10));
        }
        child.wait_with_output().map(Some)
    }

    /// Runs `command`, returning its output, or what it said if it failed.
    fn run(command: &mut Command) -> anyhow::Result<String> {
        let program = command.get_program().to_string_lossy();
        let args = command.get_args().map(|arg| arg.to_string_lossy());
        let shown = format!("{program} {}", args.collect::<Vec<_>>().join(" "));
        let Output {
            status,
            stdout,
            stderr,
        } = command
            .output()
            .with_context(|| format!("Failed to run {shown}"))?;
        if !status.success() {
            let said = String::from_utf8_lossy(&stderr);
            let said = said.trim();
            bail!("{shown} failed ({status}): {said}");
        }
        Ok(String::from_utf8_lossy(&stdout).into_owned())
    }
}

#[cfg(test)]
mod test {
    use std::{
        os::unix::{fs::PermissionsExt, process::ExitStatusExt},
        process::ExitStatus,
        ptr,
    };

    use super::{helpers::*, *};

    fn unit() -> Unit {
        Unit {
            program: "/opt/lexe bot/lexebot".to_owned(),
            state_dir: "/home/u/.lexe-bot".to_owned(),
            path: "/usr/bin:/home/u/100%/$bin".to_owned(),
        }
    }

    /// The launchd agent runs `lexebot run` for its state directory, at login
    /// and whenever it exits, with the installer's `PATH`.
    #[test]
    fn launchd_agent() {
        let mut unit = unit();
        unit.path.push_str(":/a&b");
        let plist = plist("bot.lexe.lexebot", &unit);
        let expected = [
            "<key>Label</key>\n\t<string>bot.lexe.lexebot</string>",
            "<array>\n\t\t<string>/opt/lexe bot/lexebot</string>\n\
             \t\t<string>--state-dir</string>\n\
             \t\t<string>/home/u/.lexe-bot</string>\n\
             \t\t<string>run</string>\n\t</array>",
            "<string>/usr/bin:/home/u/100%/$bin:/a&amp;b</string>",
            "<key>RunAtLoad</key>\n\t<true/>",
            "<key>KeepAlive</key>\n\t<dict>\n\
             \t\t<key>SuccessfulExit</key>\n\t\t<false/>\n\t</dict>",
            "<key>ThrottleInterval</key>\n\t<integer>30</integer>",
            "<key>StandardErrorPath</key>\n\
             \t<string>/home/u/.lexe-bot/lexebot.log</string>",
        ];
        for part in expected {
            assert!(plist.contains(part), "{part}\n{plist}");
        }
    }

    /// The systemd unit's text, its words quoted as systemd reads them.
    #[test]
    fn systemd_unit_text() {
        let expected = "[Unit]
Description=lexe.bot's agent, lexebot

[Service]
ExecStart=\"/opt/lexe bot/lexebot\" \"--state-dir\" \"/home/u/.lexe-bot\" \"run\"
Environment=\"PATH=/usr/bin:/home/u/100%%/$bin\"
Restart=on-failure
RestartSec=30

[Install]
WantedBy=default.target
";
        assert_eq!(systemd_unit(&unit()), expected);
        let mut odd = unit();
        odd.state_dir = "/a \"b\"\\c/$d%e".to_owned();
        let text = systemd_unit(&odd);
        assert!(text.contains(r#" "/a \"b\"\\c/$$d%%e" "#), "{text}");
    }

    /// A service gives `lexebot` no argument or variable but its state
    /// directory and the `PATH`, so no secret: `ps`, which runs outside the
    /// sandbox, shows a process's arguments, and its environment to the
    /// user.
    #[test]
    fn a_service_passes_no_secret() {
        let unit = unit();
        let argv =
            ["/opt/lexe bot/lexebot", "--state-dir", "/home/u/.lexe-bot"];
        let argv = argv.into_iter().chain(["run"]).map(str::to_owned);
        let argv = argv.collect::<Vec<_>>();

        let plist = plist("x", &unit);
        assert_eq!(plist_argv(&plist).unwrap(), argv);
        let (_, env) =
            plist.split_once("<key>EnvironmentVariables</key>").unwrap();
        let (env, _) = env.split_once("</dict>").unwrap();
        assert_eq!(env.matches("<key>").collect::<Vec<_>>().len(), 1);
        assert!(env.contains("<key>PATH</key>"), "{env}");

        let systemd = systemd_unit(&unit);
        assert_eq!(systemd_argv(&systemd).unwrap(), argv);
        let env = systemd
            .lines()
            .filter(|line| line.starts_with("Environment"));
        assert_eq!(
            env.collect::<Vec<_>>(),
            [r#"Environment="PATH=/usr/bin:/home/u/100%%/$bin""#]
        );
    }

    /// The installed files read back as the arguments they were written
    /// with.
    #[test]
    fn installed_argv() {
        let mut unit = unit();
        unit.state_dir = "/a \"b\" <&> \\c/$d%e".to_owned();
        let argv = unit.argv().map(str::to_owned).to_vec();
        assert_eq!(plist_argv(&plist("x", &unit)).unwrap(), argv);
        assert_eq!(systemd_argv(&systemd_unit(&unit)).unwrap(), argv);
        assert_eq!(plist_argv("<plist/>"), None);
        assert_eq!(systemd_argv("ExecStart=/bin/sh -c x"), None);
    }

    /// A home's service is the one named, else the one recorded, else the
    /// default; uninstalling takes only one that runs the home.
    #[test]
    fn a_homes_service() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let default = Service::new(None).unwrap().name;
        assert_eq!(Service::of(dir, None).unwrap().name, default);
        Service::new(Some("work".to_owned()))
            .unwrap()
            .record(dir)
            .unwrap();
        assert_eq!(Service::of(dir, None).unwrap().name, "work");
        let named = Service::of(dir, Some("other".to_owned())).unwrap();
        assert_eq!(named.name, "other");
        fs::write(dir.join(MachineFiles::SERVICE), "../x\n").unwrap();
        assert!(Service::of(dir, None).is_err());

        let real = dir.canonicalize().unwrap();
        let real = real.to_str().unwrap();
        let argv = |dir: &str| {
            ["/bin/lexebot", "--state-dir", dir, "run"].map(str::to_owned)
        };
        assert!(runs(&argv(real), dir));
        assert!(!runs(&argv("/elsewhere"), dir));
        assert!(!runs(&["/bin/sh".to_owned()], dir));
    }

    /// The program is found as invoked, its links kept, and only if it is
    /// the binary that runs.
    #[test]
    fn invoked_program() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        let (store, bin) = (dir.join("store"), dir.join("bin"));
        fs::create_dir_all(&store).unwrap();
        fs::create_dir_all(&bin).unwrap();
        let exe = store.join("lexebot");
        fs::write(&exe, "").unwrap();
        symlink(&exe, bin.join("lexebot")).unwrap();
        fs::write(bin.join("other"), "").unwrap();

        let path = env::join_paths(["relative".as_ref(), bin.as_path()]).ok();
        let path = path.as_deref();
        let found = invoked(Path::new("lexebot"), path, &exe);
        assert_eq!(found, Some(bin.join("lexebot")));
        let by_path = invoked(&bin.join("lexebot"), None, &exe);
        assert_eq!(by_path, Some(bin.join("lexebot")));
        assert_eq!(invoked(Path::new("other"), path, &exe), None);
        assert_eq!(invoked(Path::new("missing"), path, &exe), None);
    }

    /// A name is one label, and a value one line.
    #[test]
    fn odd_names_and_values_are_refused() {
        let named = |name: &str| Service::new(Some(name.to_owned()));
        for name in ["bot.lexe.lexebot", "lexebot", "work_2", "9.a"] {
            named(name).unwrap();
        }
        let long = "a".repeat(Service::MAX_NAME + 1);
        let refused = [
            "",
            ".",
            "..",
            "../Preferences/x",
            "a/b",
            "-x",
            ".x",
            "a b",
            "a@b",
            "a\nb",
            &long,
        ];
        for name in refused {
            assert!(named(name).is_err(), "{name:?}");
        }

        let line = |s: &str| s.to_owned();
        Unit::new(line("/a/lexebot"), line("/s"), line("/bin")).unwrap();
        assert!(Unit::new(line("/a\nb"), line("/s"), line("/bin")).is_err());
        assert!(Unit::new(line("/a"), line("/s\r"), line("/bin")).is_err());
        let path = line("/bin\n[Service]");
        assert!(Unit::new(line("/a"), line("/s"), path).is_err());
    }

    #[test]
    fn unit_files() {
        let home = Path::new("/home/u");
        let launchd = file(Manager::Launchd, "bot.lexe.lexebot", home, None);
        let expected = "/home/u/Library/LaunchAgents/bot.lexe.lexebot.plist";
        assert_eq!(launchd, Path::new(expected));
        let systemd = file(Manager::Systemd, "lexebot", home, None);
        let expected = "/home/u/.config/systemd/user/lexebot.service";
        assert_eq!(systemd, Path::new(expected));
        let config = Some(Path::new("/xdg"));
        let systemd = file(Manager::Systemd, "lexebot", home, config);
        assert_eq!(systemd, Path::new("/xdg/systemd/user/lexebot.service"));
        // A relative `XDG_CONFIG_HOME` is ignored, as the spec says.
        let config = Some(Path::new("xdg"));
        let systemd = file(Manager::Systemd, "lexebot", home, config);
        let expected = "/home/u/.config/systemd/user/lexebot.service";
        assert_eq!(systemd, Path::new(expected));
    }

    /// What `systemctl --user is-system-running` says of the user's
    /// systemd: a manager's state, whatever it is, reaches it; `offline`, no
    /// init; `unknown`, or no state at all with exit 1, no manager or bus
    /// this login reaches. A failure of another kind is an error.
    #[test]
    fn what_systemctl_says() {
        let output = |stdout: &str, status: i32| Output {
            status: ExitStatus::from_raw(status),
            stdout: stdout.as_bytes().to_vec(),
            stderr: b"Failed to connect to bus: No medium found\n".to_vec(),
        };
        let exit = |code: i32| code << 8;
        let said = |stdout: &str, status| systemd_said(&output(stdout, status));

        for (state, code) in [("running\n", 0), ("degraded\n", 1)] {
            assert_eq!(said(state, exit(code)).unwrap(), Ok(()), "{state}");
        }
        let offline = said("offline\n", exit(1)).unwrap();
        assert_eq!(offline, Err(NoManager::NoSystemd));
        for state in ["unknown\n", ""] {
            let none = said(state, exit(1)).unwrap();
            assert_eq!(none, Err(NoManager::Unreached), "{state:?}");
        }
        let killed = 9;
        for status in [exit(2), killed] {
            let error = said("", status).unwrap_err().to_string();
            assert!(error.contains("is-system-running failed"), "{error}");
        }
    }

    /// The command the user types in place of a service: `lexebot run`
    /// where that runs the same, else in full, quoted for a shell.
    #[test]
    fn the_command_to_run_it() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        let (bin, odd) = (dir.join("bin"), dir.join("my bin"));
        let state_dir = dir.join(".lexe-bot");
        for made in [&bin, &odd, &state_dir] {
            fs::create_dir(made).unwrap();
        }
        fs::write(bin.join("lexebot"), "").unwrap();
        fs::write(odd.join("lexebot"), "").unwrap();
        let unit = |program: &Path| {
            let program = program.join("lexebot");
            Unit::running(&program, &state_dir).unwrap()
        };
        let path = Some(bin.as_os_str());
        let default = Some(state_dir.as_path());

        assert_eq!(command(&unit(&bin), path, default), "lexebot run");
        let other = dir.join("other");
        let elsewhere = command(&unit(&bin), path, Some(&other));
        let shown = state_dir.display();
        assert_eq!(elsewhere, format!("lexebot --state-dir {shown} run"));
        let unfound = command(&unit(&odd), path, default);
        let odd = odd.display();
        assert_eq!(unfound, format!("'{odd}/lexebot' run"));
        assert_eq!(shell_word("it's"), r"'it'\''s'");
    }

    /// With no `systemctl`, login installs no service, removing a unit file
    /// of the home's that an older `lexebot` left; so does logout, which
    /// then goes on. Another home's is left alone.
    #[test]
    fn no_systemctl() {
        let fake = Fake::new(None);
        assert_eq!(fake.run("install"), ["install: Ok(Err(NoSystemd))"]);
        assert!(!fake.unit_file().exists());

        fake.left_by_0_0_3();
        assert_eq!(fake.run("install"), ["install: Ok(Err(NoSystemd))"]);
        assert!(!fake.unit_file().exists());
        fake.left_by_0_0_3();
        assert_eq!(fake.run("uninstall"), ["uninstall: Ok(false)"]);
        assert!(!fake.unit_file().exists());

        fake.another_homes();
        let said = fake.run("install,uninstall");
        assert_eq!(
            said,
            ["install: Ok(Err(NoSystemd))", "uninstall: Ok(false)"]
        );
        assert!(fake.unit_file().exists());
    }

    /// A `systemctl` that reaches no manager or bus of the user's, as over
    /// ssh with no user session: the same, having asked it once.
    #[test]
    fn systemd_unreached() {
        let no_bus =
            "echo 'Failed to connect to bus: No medium found' >&2; exit 1";
        let fake = Fake::new(Some(no_bus));
        fake.left_by_0_0_3();
        let said = fake.run("install,state");
        let expected =
            ["install: Ok(Err(Unreached))", "state: Ok(NotInstalled)"];
        assert_eq!(said, expected);
        assert!(!fake.unit_file().exists());
        fake.left_by_0_0_3();
        let said = fake.run("state,uninstall");
        assert_eq!(said, ["state: Ok(NotInstalled)", "uninstall: Ok(false)"]);
        assert!(!fake.unit_file().exists());
        let asked = ["--user is-system-running"; 2];
        assert_eq!(fake.ran(), asked);
    }

    /// A `systemctl` that fails another way is an error, as before, and
    /// changes nothing. Another home's unit is refused, as where systemd
    /// answers.
    #[test]
    fn systemctl_failing_otherwise() {
        let fake = Fake::new(Some("echo 'Out of memory' >&2; exit 2"));
        fake.left_by_0_0_3();
        for op in ["install", "uninstall", "state"] {
            let said = fake.run(op);
            let failed = format!(
                "{op}: Err(\"systemctl --user is-system-running failed (exit \
                 status: 2): Out of memory\")"
            );
            assert_eq!(said, [failed]);
        }
        assert!(fake.unit_file().exists());

        fake.another_homes();
        let refused = "uninstall: Err(\"lexebot runs something other than \
                       this home's lexebot, so lexebot leaves it; name this \
                       home's with --service\")";
        assert_eq!(fake.run("uninstall"), [refused]);
        assert!(fake.unit_file().exists());
    }

    /// A `systemctl` that doesn't answer, as on a stuck bus, is killed and
    /// waited for once its patience runs out, and is an error, not a
    /// systemd that isn't there.
    #[test]
    fn systemd_not_answering() {
        let sleep = env::split_paths(&env::var_os("PATH").unwrap())
            .map(|dir| dir.join("sleep"))
            .find(|sleep| sleep.is_file())
            .expect("sleep is on PATH");
        let sleep = sleep.display();
        let fake = Fake::new(Some(format!("exec '{sleep}' 30").as_str()));
        let expected = "ask: Err(\"systemctl --user is-system-running didn't \
                        answer within 300ms\"), no child left";
        // On a busy machine the call may kill the fake before its shell
        // logs its arguments, so ask again until the fake has logged them.
        for _ in 0..10 {
            let started = Instant::now();
            assert_eq!(fake.run("ask"), [expected]);
            // Far less than the 30 s it sleeps.
            assert!(started.elapsed() < Duration::from_secs(20));
            if !fake.ran().is_empty() {
                break;
            }
        }
        assert_eq!(fake.ran(), ["--user is-system-running"]);
    }

    /// Where systemd answers, each command runs what it ran before the
    /// question, in the same order, having asked it once.
    #[test]
    fn systemd_reached() {
        let fake = Fake::new(Some("echo running"));
        let said = fake.run("install,install,state,uninstall");
        let expected = [
            "install: Ok(Ok(()))",
            "install: Ok(Ok(()))",
            "state: Ok(Stopped)",
            "uninstall: Ok(true)",
        ];
        assert_eq!(said, expected);
        let ran = [
            "--user is-system-running",
            "--user daemon-reload",
            "--user enable --now lexebot.service",
            // The second install replaces the first.
            "--user disable --now lexebot.service",
            "--user daemon-reload",
            "--user reset-failed lexebot.service",
            "--user daemon-reload",
            "--user enable --now lexebot.service",
            "--user show lexebot.service -p ActiveState -p MainPID",
            "--user disable --now lexebot.service",
            "--user daemon-reload",
            "--user reset-failed lexebot.service",
        ];
        assert_eq!(fake.ran(), ran);
        assert!(!fake.unit_file().exists());
    }

    /// Where [`service_in_a_process_of_its_own`] runs, by [`Fake::run`].
    const FAKE: &str = "LEXEBOT_TEST_SERVICE_FAKE";
    /// What it does, by [`Fake::run`]: `install`, `uninstall`, `state` and
    /// `ask`, separated by commas.
    const CALLS: &str = "LEXEBOT_TEST_SERVICE_CALLS";

    /// A user's home folder, a home's state directory and a `PATH` with
    /// nothing in it but a fake `systemctl`, if any, which logs its
    /// arguments. A test runs the service's calls in a process of their
    /// own, which finds them by its `HOME` and `PATH`, and so touches no
    /// systemd of the machine's.
    struct Fake(tempfile::TempDir);

    impl Fake {
        /// With a `systemctl` that runs `is_system_running`'s shell lines
        /// for `is-system-running`, and does nothing else.
        fn new(is_system_running: Option<&str>) -> Self {
            let fake = Self(tempfile::tempdir().unwrap());
            for dir in [fake.home(), fake.state_dir(), fake.bin()] {
                fs::create_dir_all(dir).unwrap();
            }
            let Some(lines) = is_system_running else {
                return fake;
            };
            let log = fake.0.path().join("ran");
            let log = log.display();
            let script = format!(
                "#!/bin/sh\n\
                 printf '%s\\n' \"$*\" >> '{log}'\n\
                 if [ \"$2\" = is-system-running ]; then {lines}; fi\n"
            );
            let systemctl = fake.bin().join("systemctl");
            fs::write(&systemctl, script).unwrap();
            let mode = fs::Permissions::from_mode(0o700);
            fs::set_permissions(&systemctl, mode).unwrap();
            fake
        }

        fn home(&self) -> PathBuf {
            self.0.path().join("home")
        }

        fn state_dir(&self) -> PathBuf {
            self.0.path().join("state")
        }

        fn bin(&self) -> PathBuf {
            self.0.path().join("bin")
        }

        fn unit_file(&self) -> PathBuf {
            self.home().join(".config/systemd/user/lexebot.service")
        }

        /// The unit file of this home that 0.0.3's login left, having
        /// failed to reach systemd once it wrote it.
        fn left_by_0_0_3(&self) {
            self.write_unit(&Fake::unit(&self.state_dir()));
        }

        /// A unit file of the same name that runs another home.
        fn another_homes(&self) {
            self.write_unit(&Fake::unit(&self.home()));
        }

        fn write_unit(&self, unit: &Unit) {
            let file = self.unit_file();
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, systemd_unit(unit)).unwrap();
        }

        /// What the service runs for the home at `state_dir`.
        fn unit(state_dir: &Path) -> Unit {
            Unit::running(Path::new("/opt/lexebot"), state_dir).unwrap()
        }

        /// The service's `calls`, one process's, and what each returned.
        fn run(&self, calls: &str) -> Vec<String> {
            let (_, path) = module_path!().split_once("::").unwrap();
            let test = format!("{path}::service_in_a_process_of_its_own");
            let output = Command::new(env::current_exe().unwrap())
                .args([test.as_str(), "--exact", "--ignored", "--nocapture"])
                .env(FAKE, self.0.path())
                .env(CALLS, calls)
                .env("HOME", self.home())
                .env("PATH", self.bin())
                .env_remove("XDG_CONFIG_HOME")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{stdout}{stderr}");
            stdout
                .lines()
                .filter_map(|line| Some(line.split_once("returned ")?.1))
                .map(str::to_owned)
                .collect()
        }

        /// What the fake `systemctl` ran, a line for each.
        fn ran(&self) -> Vec<String> {
            let log = self.0.path().join("ran");
            let ran = fs::read_to_string(log).unwrap_or_default();
            ran.lines().map(str::to_owned).collect()
        }
    }

    /// The calls that [`Fake::run`] names, on the systemd service `lexebot`
    /// of its home, in its home folder and with its `PATH`.
    #[test]
    #[ignore = "Fake::run runs it in a process of its own"]
    fn service_in_a_process_of_its_own() {
        let (Some(dir), Ok(calls)) = (env::var_os(FAKE), env::var(CALLS))
        else {
            return;
        };
        let state_dir = Path::new(&dir).join("state");
        let unit = Fake::unit(&state_dir);
        let service = Service {
            name: "lexebot".to_owned(),
            manager: Manager::Systemd,
        };
        let shown = |e: anyhow::Error| format!("{e:#}");
        for call in calls.split(',') {
            let returned = match call {
                "install" =>
                    format!("{:?}", service.install(&unit).map_err(shown)),
                "uninstall" => format!(
                    "{:?}",
                    service.uninstall(&state_dir).map_err(shown)
                ),
                "state" => format!("{:?}", service.state().map_err(shown)),
                "ask" => {
                    let patience = Duration::from_millis(300);
                    let asked = ask_systemd(patience).map_err(shown);
                    // waitpid fails with ECHILD only where no child is left,
                    // running or unreaped.
                    // SAFETY: Only reaps a child that has exited.
                    let reaped = unsafe {
                        libc::waitpid(-1, ptr::null_mut(), libc::WNOHANG)
                    };
                    let errno = io::Error::last_os_error().raw_os_error();
                    let none = reaped == -1 && errno == Some(libc::ECHILD);
                    let left = if none { "no child" } else { "a child" };
                    format!("{asked:?}, {left} left")
                }
                _ => panic!("No call {call}"),
            };
            println!("returned {call}: {returned}");
        }
    }

    /// The service managers' own words for a service's state, as
    /// `launchctl print` and `systemctl show` put them.
    #[test]
    fn service_states() {
        let running = "gui/501/bot.lexe.lexebot = {\n\
            \tactive count = 1\n\
            \tstate = running\n\
            \tprogram = /opt/lexebot\n\
            \tpid = 4242\n\
            \tendpoints = {\n\
            \t\t\"x\" = {\n\t\t\tpid = 1\n\t\t}\n\
            \t}\n}\n";
        let running_state = ServiceState::Running { pid: 4242 };
        assert_eq!(launchd_state(running), running_state);
        let waiting = "gui/501/bot.lexe.lexebot = {\n\
            \tstate = not running\n\
            \tlast exit code = 1\n}\n";
        assert_eq!(launchd_state(waiting), ServiceState::Stopped);

        let active = "ActiveState=active\nMainPID=4242\n";
        assert_eq!(systemd_state(active), running_state);
        let restarting = "ActiveState=activating\nMainPID=0\n";
        assert_eq!(systemd_state(restarting), ServiceState::Stopped);
        let failed = "ActiveState=failed\nMainPID=0\n";
        assert_eq!(systemd_state(failed), ServiceState::Stopped);
    }
}
