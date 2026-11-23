//! `lexebot install` and `uninstall`: the user service that starts `lexebot
//! run` when the user logs in and starts it again whenever it fails. A launchd
//! agent on macOS, a systemd user unit on Linux; none elsewhere yet.

use std::{
    env,
    ffi::OsStr,
    fmt, fs, io,
    path::{self, Path, PathBuf},
    process::{Command, Output},
    thread,
    time::Duration,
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
    /// that runs the same home, and starts it.
    pub fn install(&self, unit: &Unit) -> anyhow::Result<()> {
        let file = self.file()?;
        let text = match self.manager {
            Manager::Launchd => helpers::plist(&self.name, unit),
            Manager::Systemd => helpers::systemd_unit(unit),
        };
        // A loaded service keeps its old definition until it is unloaded.
        let state_dir = Path::new(&unit.state_dir);
        self.uninstall(state_dir)?;
        let installed = self.load(&file, &text);
        if installed.is_err() {
            let _ = self.uninstall(state_dir);
        }
        installed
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
    /// returning whether it was there. Refuses a service of its name that
    /// runs anything else, such as another home, which it leaves alone.
    pub fn uninstall(&self, state_dir: &Path) -> anyhow::Result<bool> {
        let file = self.file()?;
        let Some(argv) = self.installed()? else {
            return Ok(false);
        };
        let name = &self.name;
        ensure!(
            helpers::runs(&argv, state_dir),
            "{name} runs something other than this home's lexebot, so lexebot \
             leaves it; name this home's with --service",
        );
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
                let unit = self.systemd_unit();
                let args =
                    ["show", &unit, "-p", "ActiveState", "-p", "MainPID"];
                Ok(helpers::systemd_state(&helpers::systemctl(&args)?))
            }
        }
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
