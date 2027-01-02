//! The browser of an incognito chat's run ([`PrivateBrowser`]): it starts
//! signed out in a folder of its own in the computer's memory ([`Scratch`]),
//! out of the desktop's sight, and ends with the run, its files with it.

use std::{path::PathBuf, sync::Mutex};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lexe_bot_agent::computer::{
    self, Computer, ExecEvent, ExecStream, ExitStatus,
};
use lexe_cloud_browser::driver::Words;
use lexe_crypto::rng::{RngExt, SysRng};
use tokio::{sync::OnceCell, time};

use super::*;
use crate::user_secrets::Kept;

/// One run's browser. Nothing of it starts until a tool needs it.
pub(crate) struct PrivateBrowser {
    driver: Arc<Driver>,
    controls: Controls,
    /// The run's chat's.
    session: Option<Session>,
    command: String,
    /// What the folder's path starts with.
    prefix: String,
    scratch: OnceCell<Arc<Scratch>>,
    /// The command whose end removes `scratch`; `None` before it runs, and
    /// once the run has ended.
    keeper: Mutex<Option<ExecStream>>,
}

/// The folder in the computer's memory that holds all a private browser
/// writes: its profile, log, caches, temporary files and downloads.
pub(super) struct Scratch {
    pub folder: PathBuf,
    /// The computer's home directory, where commands start.
    home: PathBuf,
    /// The browser's.
    command: String,
}

/// The names of the folders that the private browsers of one process of a
/// home get.
pub(crate) struct Folders {
    /// What the path of each folder of the home's starts with.
    home: String,
    /// What those of this process's start with.
    process: String,
}

/// A browser tool of an incognito chat. Asking the user anything ends the
/// run, and the browser with it, so a call that would ask is refused.
struct Unasked(Arc<dyn Tool>);

/// The user's secrets, none of which an incognito chat types.
struct NoSecrets;

/// [`GUIDELINES`], for an incognito chat.
const GUIDELINES: &[&str] = &[
    untrusted::GUIDELINE,
    READING,
    "Your browser in this chat is a private one. It starts signed out, and \
     closes with all it holds when your turn ends, which a question to the \
     user ends too. So ask what you need to know before you open a page, and \
     finish with the browser in the same turn.",
    "Nobody can approve or take over a step in this browser. At a payment, a \
     sign-in, a code, or a test that asks whether you are human and is still \
     there after one press, stop, and say that an ordinary chat can do it.",
    BLOCKED,
    "A site keeps what you submit to it. So submit a form, or send or post \
     from a page, only when the user's message asks for it.",
    WATCHED,
];

impl PrivateBrowser {
    pub(crate) const UNMADE: &str = "The private browser couldn't start, as \
                                     this computer gave it no memory to run \
                                     in. An ordinary chat can use the \
                                     browser.";

    /// The browser of a run of the chat whose root is `chat`, which
    /// [`Browser::from_env`]'s command starts, in one of `folders`.
    pub(crate) fn from_env(chat: NodeId, folders: &Folders) -> Self {
        let (command, display) = helpers::from_env();
        let config = Config {
            idle: Duration::MAX,
            ..helpers::config(command.clone(), display)
        };
        let words = Words {
            read_pdf: "An ordinary chat can download it and read it.",
            ..Words::LEXEBOT
        };
        Self {
            driver: Arc::new(Driver::with_words(config, words)),
            controls: Controls::default(),
            session: Session::new(chat.as_slice()).ok(),
            command,
            prefix: folders.process.clone(),
            scratch: OnceCell::new(),
            keeper: Mutex::default(),
        }
    }

    /// The browser tools of the run.
    pub(crate) fn tools(self: &Arc<Self>) -> Vec<Arc<dyn Tool>> {
        let driven = Driven::Private(self.clone());
        let secrets = Arc::new(NoSecrets) as Arc<dyn SecretSource>;
        helpers::tools(&driven, &secrets, &Reach::Public)
            .into_iter()
            .filter(|tool| tool.name() != HandOver::TOOL)
            .map(|tool| Arc::new(Unasked(tool)) as Arc<dyn Tool>)
            .collect()
    }

    /// Ends the browser, and removes all it wrote, which the computer goes
    /// on to do by itself.
    pub(crate) fn close(&self) {
        self.keeper.lock().unwrap().take();
    }

    /// The browser as a device watches it on `computer`.
    pub(super) fn watched(&self, computer: Arc<dyn Computer>) -> Watched {
        let scratch = self.scratch.get().cloned();
        Watched {
            driver: self.driver.clone(),
            controls: self.controls.clone(),
            // No tab is open before the folder is made.
            session: self.session.filter(|_| scratch.is_some()),
            computer: Arc::new(AsMachine { computer, scratch }),
            private: true,
        }
    }

    pub(super) fn driver(&self) -> &Driver {
        &self.driver
    }

    /// Its folder on `computer`, made at the first call.
    pub(super) async fn scratch(
        &self,
        computer: &dyn Computer,
    ) -> Result<Arc<Scratch>, ToolError> {
        let make = async || {
            let (folder, home, keeper) =
                Scratch::make(computer, &self.prefix).await?;
            *self.keeper.lock().unwrap() = Some(keeper);
            Ok(Arc::new(Scratch {
                folder,
                home,
                command: self.command.clone(),
            }))
        };
        self.scratch.get_or_try_init(make).await.cloned()
    }

    /// `path`, as a call gives it, for a command that starts in the folder.
    pub(super) fn resolve(&self, path: String) -> String {
        let Some(scratch) = self.scratch.get() else {
            return path;
        };
        let in_home = path.strip_prefix("~/").unwrap_or(&path);
        scratch.home.join(in_home).to_string_lossy().into_owned()
    }
}

impl Scratch {
    /// Runs `$1`, the watcher [`Self::WATCH`], with `$2`, until this command
    /// is killed or nobody reads its output any more, as once the home has
    /// died: each empty line it prints tells.
    const KEEPER: &str = r#"
        exec 3>&1
        while echo >&3; do sleep 1; done | setsid sh -c "$1" sh "$2"
    "#;
    /// Makes a folder in memory whose path starts with `$1`, prints that
    /// path and the home directory's, and removes the folder once its input
    /// ends. In a session of its own, it outlives [`Self::KEEPER`].
    const WATCH: &str = r#"
        umask 077
        [ "$(stat -f -c %T /dev/shm)" = tmpfs ] &&
            dir=$(mktemp -d "$1XXXXXXXXXX") || dir=
        printf '%s\n%s\n' "${dir:-none}" "$(pwd)" >&3
        exec 3>&- >/dev/null 2>&1
        [ -n "$dir" ] || exit
        read -r end
        remove "$dir"
    "#;
    /// How long the folder may take to make, as on a busy computer.
    const PATIENCE: Duration = Duration::from_secs(30);
    /// Where a program puts its files unless told otherwise.
    const PLACES: [&str; 7] = [
        "HOME",
        "TMPDIR",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_RUNTIME_DIR",
        "XDG_STATE_HOME",
    ];
    /// The browser's flags, beside the driver's.
    const FLAGS: [&str; 4] = [
        // The desktop's window would show the chat to whoever looks at the
        // desktop, and to the agent in other chats.
        "--headless=new",
        "--window-size=1280,800",
        "--disable-breakpad",
        "--mute-audio",
    ];

    /// Makes the folder on `computer`, its path starting with `prefix`.
    /// Returns that path, the home directory's, and the command that keeps
    /// the folder until dropped.
    async fn make(
        computer: &dyn Computer,
        prefix: &str,
    ) -> Result<(PathBuf, PathBuf, ExecStream), ToolError> {
        let watch = format!("{}{}", Folders::REMOVE, Self::WATCH);
        let exec = computer::Exec {
            argv: ["sh", "-c", Self::KEEPER, "sh", &watch, prefix]
                .map(str::to_owned)
                .to_vec(),
            ..computer::Exec::default()
        };
        let mut keeper = computer.exec(exec).await?;
        let paths = time::timeout(Self::PATIENCE, Self::paths(&mut keeper));
        let paths = paths.await.ok().flatten();
        let (folder, home) = paths.ok_or_else(|| {
            ToolError::Failed(PrivateBrowser::UNMADE.to_owned())
        })?;
        Ok((folder, home, keeper))
    }

    /// The folder's path and the home directory's, as `keeper` prints them.
    async fn paths(keeper: &mut ExecStream) -> Option<(PathBuf, PathBuf)> {
        let mut printed = Vec::new();
        while let Some(event) = keeper.next().await {
            if let ExecEvent::Stdout(data) = event {
                printed.extend(data);
            }
            let text = String::from_utf8_lossy(&printed);
            let whole = text.rsplit_once('\n').map_or("", |(whole, _)| whole);
            let mut paths = whole
                .lines()
                .filter(|line| !line.is_empty())
                .map(PathBuf::from);
            if let (Some(folder), Some(home)) = (paths.next(), paths.next()) {
                return folder.is_absolute().then_some((folder, home));
            }
        }
        None
    }

    /// Has `exec`, a command of the driver's, keep its files in the folder.
    pub(super) fn confine(&self, exec: &mut computer::Exec) {
        let folder = self.folder.to_string_lossy();
        exec.cwd = Some(self.folder.clone());
        exec.env.extend(
            Self::PLACES.map(|name| (name.to_owned(), folder.to_string())),
        );
        // The start script ends with the browser's command and its flags.
        if exec.argv.contains(&self.command) {
            exec.argv.extend(Self::FLAGS.map(str::to_owned));
        }
    }
}

impl Folders {
    /// Defines `remove`, which kills what runs in the folder `$1` or names
    /// it, and removes it, until a look finds neither.
    const REMOVE: &str = r#"
        remove() {
            tries=0
            while [ "$tries" -lt 600 ]; do
                found=$(
                    printf %s "$1" | grep -lsF -f - /proc/[0-9]*/cmdline
                    find /proc/[0-9]*/cwd -maxdepth 0 -lname "$1*"
                )
                [ -n "$found" ] || [ -e "$1" ] || return 0
                for process in $found; do
                    process=${process#/proc/}
                    kill -9 "${process%%/*}"
                done
                rm -rf "$1"
                tries=$((tries + 1))
                sleep 0.1
            done
            return 1
        }
    "#;
    /// Removes each folder whose path starts with `$1` and not with `$2`,
    /// unless its process still runs: then so does a [`Scratch::KEEPER`] or
    /// [`Scratch::WATCH`], with what the process's paths start with as a
    /// whole argument, and the folder goes by itself.
    const REMOVE_LEFT: &str = r#"
        for dir in "$1"*; do
            case $dir in "$2"*) continue ;; esac
            [ -d "$dir" ] || continue
            printf %s "${dir%-*}-" |
                grep -qszxF -f - /proc/[0-9]*/cmdline && continue
            remove "$dir" 2>/dev/null || exit
        done
    "#;

    /// The folders of `home`'s process that starts now. Their paths are
    /// short, with the whole id in base64, as Chromium keeps a socket two
    /// levels down and doesn't start if that path is over 107 bytes.
    pub(crate) fn of(home: HomeId) -> Self {
        let home = URL_SAFE_NO_PAD.encode(home.as_slice());
        let home = format!("/dev/shm/lexebot-{home}-");
        let process = SysRng::new().gen_bytes::<6>();
        let process = format!("{home}{}-", URL_SAFE_NO_PAD.encode(process));
        Self { home, process }
    }

    /// Removes the folders that earlier processes of the home's left on
    /// `computer`, once it is ready. A process's own folders go by
    /// themselves ([`Scratch::WATCH`]) unless that was killed too.
    pub(crate) async fn remove_left(&self, computer: &dyn Computer) {
        let mut backoff = Backoff::new();
        loop {
            match self.try_remove_left(computer).await {
                Ok(()) => return,
                Err(why) =>
                    tracing::warn!("Failed to remove browser folders: {why}"),
            }
            backoff.wait().await;
        }
    }

    async fn try_remove_left(
        &self,
        computer: &dyn Computer,
    ) -> Result<(), String> {
        computer.ready().await.map_err(|error| error.to_string())?;
        let script = Self::script();
        let argv = ["sh", "-c", &script, "sh", &self.home, &self.process];
        let exec = computer::Exec {
            argv: argv.map(str::to_owned).to_vec(),
            ..computer::Exec::default()
        };
        let running = computer.exec(exec).await;
        let running = running.map_err(|error| error.to_string())?;
        match running.output().await {
            (_, _, Some(ExitStatus::Code(0))) => Ok(()),
            (_, _, status) => Err(format!("the command ended with {status:?}")),
        }
    }

    /// The command that removes what was left, as a shell takes it.
    fn script() -> String {
        format!("{}{}", Self::REMOVE, Self::REMOVE_LEFT)
    }

    /// What the path of each folder of this process's starts with.
    #[cfg(test)]
    pub(crate) fn prefix(&self) -> &str {
        &self.process
    }

    /// Makes a folder on `computer`, as a browser's first call does, which
    /// goes once the command is dropped.
    #[cfg(test)]
    pub(crate) async fn make(
        &self,
        computer: &dyn Computer,
    ) -> (PathBuf, ExecStream) {
        let made = Scratch::make(computer, &self.process).await;
        let (folder, _, keeper) = made.unwrap();
        (folder, keeper)
    }

    /// Whether `exec` is that command.
    #[cfg(test)]
    pub(crate) fn removes_left(exec: &computer::Exec) -> bool {
        exec.argv.get(2) == Some(&Self::script())
    }
}

impl Unasked {
    const REFUSED: &str = "An incognito chat can't ask the user to approve a \
                           step in the browser, which closes when it asks. \
                           Say that an ordinary chat can do this step, and \
                           do the rest.";
    const OPEN: &str = "Open a web page in your browser, by its http or https \
                        address, and wait for it to load, running its \
                        JavaScript: answers its address after any redirects, \
                        its title, and the top of its text as browser_read \
                        reads it. Use it for a page that needs JavaScript, or \
                        that read_page reads badly; read_page is quicker for \
                        a plain page. The browser starts signed out, and \
                        closes when your turn ends.";
}

#[async_trait]
impl Tool for Unasked {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn description(&self) -> &str {
        match self.name() {
            "browser_open" => Self::OPEN,
            _ => self.0.description(),
        }
    }

    fn schema(&self) -> Value {
        self.0.schema()
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn snippet(&self) -> Option<&str> {
        self.0.snippet()
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn runs_programs(&self) -> bool {
        self.0.runs_programs()
    }

    fn pages_read(&self, input: &Value) -> usize {
        self.0.pages_read(input)
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        if self.0.gate(cx.mode(), &input).is_some() {
            return Err(ToolError::Failed(Self::REFUSED.to_owned()));
        }
        self.0.run(input, cx).await
    }
}

#[async_trait]
impl SecretSource for NoSecrets {
    async fn secret(&self, _: &str) -> Result<Kept, String> {
        Err("An incognito chat can't use the user's saved secrets. An \
             ordinary chat can."
            .to_owned())
    }
}
