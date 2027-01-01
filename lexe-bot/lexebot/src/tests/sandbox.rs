//! A machine home's walls, through the tools the agent calls: what its
//! commands can't reach in the sandbox, what they still can, and the places
//! its file calls refuse.

use std::{
    fs,
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, symlink},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process,
    sync::Arc,
};

#[cfg(target_os = "linux")]
use lexe_bot_agent::computer::{remote::RemoteComputer, server};
use lexe_bot_agent::{
    computer::{
        Computer, Exec,
        local::{Access, LocalComputer},
    },
    test_utils::{RecordingSink, checks},
    tools::{self, Tool, ToolContext},
};
#[cfg(target_os = "linux")]
use lexe_bot_core::session::ComputerState;
use lexe_bot_core::{
    ids::NodeId,
    log::{Gate, Mode},
};
use lexe_byte_array::ByteArray;
use serde_json::{Value, json};
use tempfile::TempDir;
#[cfg(target_os = "linux")]
use tokio::net::TcpListener;

use crate::{
    agent,
    folders::{self, Folders},
    sandbox::{Machine, Sandbox, Walls},
};

/// A machine home's walls, around a home directory of its own: its state
/// directory holds a secret and listens on a socket.
struct World {
    _temp: TempDir,
    home: PathBuf,
    /// The machine's one temporary folder, beside the home directory.
    tmp: PathBuf,
    _tmp: TempDir,
    state_dir: PathBuf,
    walls: Walls,
    tools: Vec<Arc<dyn Tool>>,
    computer: LocalComputer,
    _socket: UnixListener,
}

impl World {
    /// The walls, in force if `sandbox` and the probe finds they hold.
    async fn new(sandbox: bool) -> Self {
        Self::with(sandbox, |_, machine| machine).await
    }

    /// The walls around the machine that `adjust` makes, given the home
    /// directory and this world's machine.
    async fn with(
        sandbox: bool,
        adjust: impl FnOnce(&Path, Machine) -> Machine,
    ) -> Self {
        // In `/tmp`, so that the sockets' paths are short enough.
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let home = temp.path().canonicalize().unwrap();
        let state_dir = home.join(".lexe-bot");
        fs::create_dir(&state_dir).unwrap();
        fs::write(state_dir.join("secret"), "the secret").unwrap();
        let socket =
            UnixListener::bind(state_dir.join("lexebot.sock")).unwrap();
        // The whole home shared, as a home from before the list keeps it.
        let shared = json!({
            "version": 1,
            "shared": [{ "path": home, "access": "change" }],
        });
        fs::write(state_dir.join("folders.json"), shared.to_string()).unwrap();
        let tmp_dir = tempfile::tempdir_in("/tmp").unwrap();
        let tmp = tmp_dir.path().canonicalize().unwrap();
        // The user's places that a test touches, in this home instead, and
        // a temporary folder of its own, so that what is beside the home is
        // outside the temporary folders too.
        let machine = Machine {
            tmux: vec![home.join("tmux")],
            own_tmux: home.join("own-tmux"),
            temp: vec![tmp.clone()],
            #[cfg(target_os = "linux")]
            config: home.join(".config"),
            #[cfg(target_os = "linux")]
            emacs: vec![home.join("emacs")],
            #[cfg(target_os = "linux")]
            own_run: home.join("own-run"),
            #[cfg(target_os = "linux")]
            x11: home.join("x11"),
            #[cfg(target_os = "linux")]
            ice: home.join("ice"),
            ssh_agent: None,
            ..Machine::of(&home, &state_dir)
        };
        let walls = Walls::build(&adjust(&home, machine), sandbox)
            .await
            .unwrap();
        let tools = agent::machine_tools(&walls, tools::builtin());
        let computer = LocalComputer::fenced(home.clone(), walls.fence());
        Self {
            _temp: temp,
            home,
            tmp,
            _tmp: tmp_dir,
            state_dir,
            walls,
            tools,
            computer,
            _socket: socket,
        }
    }

    /// The walls in force, or `None` where they can't be, as on Linux
    /// without user namespaces, whose test says so.
    async fn in_force() -> Option<Self> {
        Self::in_force_with(|_| ()).await
    }

    /// The walls in force, as [`Self::in_force`], around a home directory
    /// that `prepare` fills first.
    async fn in_force_with(prepare: impl FnOnce(&Path)) -> Option<Self> {
        Self::in_force_on(|home, machine| {
            prepare(home);
            machine
        })
        .await
    }

    /// The walls in force, as [`Self::in_force`], around the machine that
    /// `adjust` makes.
    async fn in_force_on(
        adjust: impl FnOnce(&Path, Machine) -> Machine,
    ) -> Option<Self> {
        let world = Self::with(true, adjust).await;
        match &world.walls.sandbox {
            Sandbox::InForce(_) => Some(world),
            Sandbox::Off(why) if cfg!(target_os = "linux") => {
                eprintln!("Skipped, as the sandbox is off: {why}");
                None
            }
            Sandbox::Off(why) => panic!("The sandbox is off: {why}"),
        }
    }

    /// The folders the user shares.
    fn folders(&self) -> &Folders {
        self.walls.folders.as_deref().unwrap()
    }

    /// Runs `tool` with `input`, as the agent calls it.
    async fn call(&self, tool: &str, input: Value) -> Result<String, String> {
        let tool = self.tools.iter().find(|t| t.name() == tool).unwrap();
        let mut sink = RecordingSink::default();
        let item = NodeId::from_array([1; 16]);
        let mut cx = ToolContext::new(&self.computer, &mut sink, item);
        tool.run(input, &mut cx).await.map_err(|e| e.to_string())
    }

    /// Runs `command` through the `shell` tool, its `~/` this world's home
    /// directory: the command's own `$HOME` is the user's.
    async fn shell(&self, command: &str) -> Result<String, String> {
        let home = format!("{}/", self.home.display());
        let command = command.replace("~/", &home);
        self.call("shell", json!({ "command": command })).await
    }

    /// What a command run with `vars` set prints for each: its value, or
    /// `none` where the command doesn't have it.
    async fn seen(&self, vars: &[(&str, &str)]) -> String {
        let names = vars.iter().map(|(name, _)| format!("${{{name}-none}}"));
        let echo = format!("echo {}", names.collect::<Vec<_>>().join(" "));
        let env = vars
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()));
        let exec = Exec {
            argv: vec!["sh".to_owned(), "-c".to_owned(), echo],
            env: env.collect(),
            ..Exec::default()
        };
        let events = self.computer.exec(exec).await.unwrap();
        let (stdout, _, _) = events.output().await;
        String::from_utf8(stdout).unwrap()
    }

    /// Checks that `command` fails, and that its output holds none of the
    /// secret.
    async fn refused(&self, command: &str) {
        match self.shell(command).await {
            Ok(output) => panic!("{command}: ran: {output}"),
            Err(output) => assert!(!output.contains("the secret"), "{output}"),
        }
    }
}

/// A machine whose home folder lies deep in a folder the user can write,
/// beside its state directory, so that the directories above it are pinned:
/// the sandbox of its walls, which must be in force. That folder is the
/// machine's temporary folder, which holds the home folder, and so opens
/// to change what is beside it, but nothing in it.
struct DeepHome {
    _temp: TempDir,
    home: PathBuf,
    /// A folder in a root where drives mount. [`Self::linked`] fills it
    /// with the program `bin/tool` and links a folder of the home to it.
    local: PathBuf,
    wrapper: Vec<String>,
}

impl DeepHome {
    /// The machine, its home folder shared whole if `whole`, or `None` where
    /// bubblewrap can't run at all, as without user namespaces, which it
    /// says.
    async fn new(whole: bool) -> Option<Self> {
        Self::with(whole, None, |_| ()).await
    }

    /// The machine, as [`Self::new`], with the home's folder `linked` an
    /// absolute link to [`Self::local`], which is shared to change too if
    /// `shared`.
    async fn linked(whole: bool, linked: &str, shared: bool) -> Option<Self> {
        Self::with(whole, Some((linked, shared)), |_| ()).await
    }

    /// The machine, as [`Self::new`], linked as [`Self::linked`] says if
    /// `link`, and its home folder as `prepare` leaves it before the
    /// sandbox is built.
    async fn with(
        whole: bool,
        link: Option<(&str, bool)>,
        prepare: impl FnOnce(&Path),
    ) -> Option<Self> {
        #[cfg(target_os = "linux")]
        if let Err(why) = Self::bubblewrap_runs() {
            eprintln!("Skipped, as bubblewrap can't run here: {why}");
            return None;
        }
        // In `/tmp`, which every user can write.
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let tmp = temp.path().canonicalize().unwrap();
        let dir = tmp.join("machine");
        let (home, state_dir) = (dir.join("home"), dir.join("state"));
        for dir in [&home, &state_dir] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(state_dir.join("secret"), "the secret").unwrap();
        fs::write(home.join("notes.txt"), "hi").unwrap();
        let share = |path: &Path| json!({ "path": path, "access": "change" });
        let mut shared = match whole {
            true => vec![share(&home)],
            false => Vec::new(),
        };
        // A stand-in for `/media`.
        let media = dir.join("media");
        let local = media.join("local");
        if let Some((linked, share_local)) = link {
            fs::create_dir_all(local.join("bin")).unwrap();
            fs::write(local.join("bin/tool"), "a tool").unwrap();
            symlink(&local, home.join(linked)).unwrap();
            shared.extend(share_local.then(|| share(&local)));
        }
        prepare(&home);
        let list = json!({ "version": 1, "shared": shared });
        fs::write(state_dir.join("folders.json"), list.to_string()).unwrap();
        let machine = Machine::of(&home, &state_dir);
        let machine = Machine {
            tmux: vec![home.join("tmux")],
            own_tmux: home.join("own-tmux"),
            #[cfg(target_os = "linux")]
            config: home.join(".config"),
            #[cfg(target_os = "linux")]
            emacs: vec![home.join("emacs")],
            #[cfg(target_os = "linux")]
            own_run: dir.join("own-run"),
            #[cfg(target_os = "linux")]
            x11: dir.join("x11"),
            #[cfg(target_os = "linux")]
            ice: dir.join("ice"),
            ssh_agent: None,
            drives: [media].into_iter().chain(machine.drives).collect(),
            temp: vec![tmp],
            ..machine
        };
        match Walls::build(&machine, true).await.unwrap().sandbox {
            Sandbox::InForce(wrapper) => Some(Self {
                _temp: temp,
                home,
                local,
                wrapper,
            }),
            Sandbox::Off(why) => panic!("The sandbox is off: {why}"),
        }
    }

    /// Runs `command` in the sandbox, its `~/` the home folder: its output,
    /// or if it fails, its errors.
    fn run(&self, command: &str) -> Result<String, String> {
        self.run_in(&self.wrapper, command)
    }

    /// Runs `command` as [`Self::run`] does, outside the sandbox.
    #[cfg(target_os = "macos")]
    fn run_outside(&self, command: &str) -> Result<String, String> {
        self.run_in(&[], command)
    }

    /// Runs `command` as [`Self::run`] does, in `wrapper`.
    fn run_in(
        &self,
        wrapper: &[String],
        command: &str,
    ) -> Result<String, String> {
        let home = format!("{}/", self.home.display());
        let command = command.replace("~/", &home);
        let sh = ["/bin/sh", "-c", &command];
        let mut argv = wrapper.iter().map(String::as_str).chain(sh);
        let output = process::Command::new(argv.next().unwrap())
            .args(argv)
            .output()
            .unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        match output.status.success() {
            true => Ok(text(&output.stdout)),
            false => Err(text(&output.stderr)),
        }
    }

    /// Why bubblewrap can't run a command here, whatever its mounts, if it
    /// can't.
    #[cfg(target_os = "linux")]
    fn bubblewrap_runs() -> Result<(), String> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let output = process::Command::new(Machine::trusted_bwrap(&path)?)
            .args(["--unshare-user", "--dev-bind", "/", "/", "true"])
            .output()
            .map_err(|e| e.to_string())?;
        match output.status.success() {
            true => Ok(()),
            false => Err(String::from_utf8_lossy(&output.stderr).into_owned()),
        }
    }
}

/// A command in the sandbox can't read the state directory however it gets
/// there, nor reach `lexebot`'s socket, nor move it away; it still does what
/// the user can elsewhere.
#[tokio::test]
async fn commands_cant_reach_what_lexebot_keeps() {
    let Some(world) = World::in_force().await else {
        return;
    };
    for command in [
        "cat ~/.lexe-bot/secret",
        "ln -s ~/.lexe-bot/secret ~/link && cat ~/link",
        "ln ~/.lexe-bot/secret ~/hard && cat ~/hard",
        "cd ~/.lexe-bot/.. && cat .lexe-bot/secret",
        "mv ~/.lexe-bot ~/moved && cat ~/moved/secret",
    ] {
        world.refused(command).await;
    }
    // curl exits with 7 when it can't connect, and times out when it can, as
    // the socket here never answers.
    let curl =
        "curl -s -m 2 --unix-socket ~/.lexe-bot/lexebot.sock http://lexebot/";
    let refused = world.shell(curl).await.unwrap_err();
    assert!(refused.contains("code 7"), "{refused}");
    let listed = world.shell("ls -A ~/.lexe-bot").await;
    assert!(!format!("{listed:?}").contains("secret"), "{listed:?}");
    let secret = fs::read_to_string(world.state_dir.join("secret"));
    assert_eq!(secret.unwrap(), "the secret");
    // Outside, the socket takes a connection.
    UnixStream::connect(world.state_dir.join("lexebot.sock")).unwrap();

    let done = world
        .shell("echo hi > ~/notes.txt && cat ~/notes.txt")
        .await;
    assert_eq!(done.unwrap(), "hi");
}

/// A command in the sandbox can't read `lexebot`'s memory.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn commands_cant_read_lexebots_memory() {
    let Some(world) = World::in_force().await else {
        return;
    };
    // As `lexebot run` does at start.
    crate::memory::guard().unwrap();
    let pid = process::id();
    world
        .refused(&format!("exec 3</proc/{pid}/mem && echo opened"))
        .await;
    world.refused(&format!("cat /proc/{pid}/environ")).await;
}

/// A process of the user's outside the sandbox gives no way around it: its
/// root and working directory in `/proc` would lead to the state directory,
/// but commands run in a user namespace of their own, where the kernel
/// refuses them other processes' `/proc` entries and ptrace.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn commands_cant_reach_through_other_processes() {
    let Some(world) = World::in_force().await else {
        return;
    };
    // Dumpable, as the test's own process may not be once `memory::guard`
    // runs, working in the state directory, with the secret open on fd 3.
    let mut outside = process::Command::new("/bin/sh")
        .args(["-c", "exec 3< secret; exec sleep 60"])
        .current_dir(&world.state_dir)
        .spawn()
        .unwrap();
    let pid = outside.id();
    let fd = format!("/proc/{pid}/fd/3");
    for _ in 0..200 {
        if fs::read_link(&fd).is_ok_and(|file| file.ends_with("secret")) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let root = format!("/proc/{pid}/root{}", world.state_dir.display());
    for command in [
        format!("cat {root}/secret"),
        format!("cat /proc/{pid}/cwd/secret"),
        format!("cat {fd}"),
        format!("head -c 1 /proc/{pid}/mem"),
    ] {
        world.refused(&command).await;
    }
    let curl = format!(
        "curl -s -m 2 --unix-socket {root}/lexebot.sock http://lexebot/"
    );
    let refused = world.shell(&curl).await.unwrap_err();
    assert!(refused.contains("code 7"), "{refused}");
    // Outside, the same paths lead there.
    let secrets = [
        fs::read_to_string(format!("{root}/secret")),
        fs::read_to_string(&fd),
    ];
    outside.kill().unwrap();
    outside.wait().unwrap();
    for secret in secrets {
        assert_eq!(secret.unwrap(), "the secret");
    }
}

/// `lexebot` runs the first bubblewrap on the `PATH` that the user can't
/// replace: a fake of the user's, earlier on the `PATH`, is passed over,
/// and with only the fake the sandbox is off.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn only_a_bubblewrap_the_user_cant_replace_runs() {
    use std::os::unix::fs::PermissionsExt;

    let path = std::env::var_os("PATH").unwrap_or_default();
    let Ok(real) = Machine::trusted_bwrap(&path) else {
        eprintln!("No bubblewrap the user can't replace: skipped");
        return;
    };
    // A fake that runs the command as it is, where the user can write.
    let fakes = tempfile::tempdir().unwrap();
    let fake = fakes.path().join("bwrap");
    let script = "#!/bin/sh\nwhile [ \"$1\" != -- ]; do shift; done\n\
                  shift\nexec \"$@\"\n";
    fs::write(&fake, script).unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();

    // Earlier on the `PATH` than the real one, it is passed over.
    let system = real.parent().unwrap();
    let both = std::env::join_paths([fakes.path(), system]).unwrap();
    assert_eq!(Machine::trusted_bwrap(&both), Ok(real.clone()));
    let world = World::with(true, |_, machine| Machine {
        bwrap: Machine::trusted_bwrap(&both),
        ..machine
    })
    .await;
    match &world.walls.sandbox {
        Sandbox::InForce(wrapper) =>
            assert_eq!(wrapper[0], real.to_str().unwrap()),
        Sandbox::Off(why) => eprintln!("Skipped, as the sandbox is off: {why}"),
    }

    // Alone, it leaves the sandbox off.
    let only = std::env::join_paths([fakes.path()]).unwrap();
    let why = Machine::trusted_bwrap(&only).unwrap_err();
    assert!(
        why.starts_with("no bubblewrap that the user can't"),
        "{why}"
    );
    let world = World::with(true, |_, machine| Machine {
        bwrap: Machine::trusted_bwrap(&only),
        ..machine
    })
    .await;
    assert_eq!(world.walls.off(), Some(why.as_str()));
}

/// A root where drives mount that appears after the walls were built is
/// closed to commands: Seatbelt's rules are by path, and bubblewrap's
/// mounts are built again once the roots there change.
#[tokio::test]
async fn a_drive_root_that_appears_later_is_closed() {
    // A stand-in for `/run/media`, which the first drive makes.
    let drives = tempfile::tempdir_in("/tmp").unwrap();
    let root = drives.path().canonicalize().unwrap().join("media");
    let world = World::in_force_on(|_, machine| Machine {
        drives: vec![root.clone()],
        ..machine
    });
    let Some(world) = world.await else {
        return;
    };

    let drive = root.join("disk");
    fs::create_dir_all(&drive).unwrap();
    fs::write(drive.join("notes.txt"), "the secret").unwrap();
    let drive = drive.display();
    world.refused(&format!("cat {drive}/notes.txt")).await;
    world
        .refused(&format!("echo hi >> {drive}/notes.txt"))
        .await;
}

/// The user's tmux servers, on their default sockets, are out of a
/// command's reach, while a command's own server works across commands.
#[tokio::test]
async fn commands_keep_to_their_own_tmux() {
    // Where the user's servers listen by default.
    let home = tempfile::tempdir().unwrap();
    let machine = Machine::of(home.path(), &home.path().join(".lexe-bot"));
    let uid = fs::metadata(home.path()).unwrap().uid();
    let default = PathBuf::from(format!("/tmp/tmux-{uid}"));
    assert_eq!(machine.tmux.first(), Some(&default));

    let Some(world) = World::in_force().await else {
        return;
    };
    if process::Command::new("tmux").arg("-V").output().is_err() {
        eprintln!("tmux isn't installed: skipped");
        return;
    }
    // A server of the user's, in this world's stand-in for that directory.
    let socket = world.home.join("tmux/default");
    let user = |args: &[&str]| {
        process::Command::new("tmux")
            .arg("-S")
            .arg(&socket)
            .args(["-f", "/dev/null"])
            .args(args)
            .status()
            .unwrap()
    };
    assert!(user(&["new-session", "-d", "sleep 60"]).success());
    let reached = world.shell("tmux -S ~/tmux/default has-session").await;
    let _ = user(&["kill-server"]);
    assert!(reached.is_err(), "{reached:?}");

    // A command's own server, which a later command reaches. `TMUX` would
    // name the server this test runs in, if any.
    let own = "unset TMUX; tmux -f /dev/null new-session -d -s own 'sleep 60'";
    world.shell(own).await.unwrap();
    let up = world.shell("unset TMUX; tmux has-session -t own && echo up");
    let up = up.await;
    let _ = world.shell("unset TMUX; tmux kill-server").await;
    assert_eq!(up.unwrap(), "up");
}

/// A tmux directory that another user made first, as they can in `/tmp`,
/// is neither protected nor given to commands: a link, whose protection
/// would land where it leads, or a directory open to others.
#[tokio::test]
async fn tmux_directories_planted_by_others_go_unused() {
    // Links where the user's and the commands' tmux directories go.
    let world = World::with(true, |home, machine| {
        let elsewhere = home.join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        fs::write(elsewhere.join("notes"), "notes").unwrap();
        symlink(&elsewhere, &machine.tmux[0]).unwrap();
        symlink(&elsewhere, &machine.own_tmux).unwrap();
        machine
    })
    .await;
    let elsewhere = world.home.join("elsewhere");
    let tmux = world.home.join("tmux");
    let protected = world.walls.protected.iter().map(|place| &place.path);
    for path in protected {
        assert!(*path != tmux && !path.starts_with(&elsewhere), "{path:?}");
    }
    assert!(world.walls.env.is_empty(), "{:?}", world.walls.env);
    if world.walls.off().is_none() {
        let notes = world.shell("cat ~/elsewhere/notes").await;
        assert_eq!(notes.unwrap(), "notes");
    }

    // The commands' directory, open to others.
    let world = World::with(true, |_, machine| {
        fs::DirBuilder::new()
            .mode(0o755)
            .create(&machine.own_tmux)
            .unwrap();
        machine
    })
    .await;
    assert!(world.walls.env.is_empty(), "{:?}", world.walls.env);
}

/// Each protected place is refused through each file tool, as the sandbox
/// refuses it to commands, and a place to read can still be read.
#[tokio::test]
async fn the_file_tools_refuse_the_protected_places() {
    let world = World::new(false).await;
    assert!(
        world.walls.protected.len() > 2,
        "{:?}",
        world.walls.protected
    );
    for place in &world.walls.protected {
        let hidden = place.access == Access::None;
        let path = place.path.display().to_string();
        let (file, dir) = match place.path.is_dir() {
            true => (format!("{path}/new"), Some(path.clone())),
            false => (path.clone(), None),
        };
        let wrote =
            world.call("write", json!({ "path": file, "content": "x" }));
        assert!(wrote.await.is_err(), "write {file}");
        let edit = json!({ "oldText": "a", "newText": "b" });
        let edited =
            world.call("edit", json!({ "path": file, "edits": [edit] }));
        assert!(edited.await.is_err(), "edit {file}");
        if place.path.is_file() {
            let read = world.call("read", json!({ "path": path })).await;
            assert_eq!(read.is_err(), hidden, "read {path}: {read:?}");
        }
        if let Some(dir) = dir {
            let listed = world.call("list", json!({ "path": dir })).await;
            assert_eq!(listed.is_err(), hidden, "list {dir}: {listed:?}");
            let found =
                world.call("search", json!({ "pattern": "x", "path": dir }));
            if hidden {
                assert!(found.await.is_err(), "search {dir}");
            }
        }
    }
    let read = world
        .call("read", json!({ "path": "~/.lexe-bot/secret" }))
        .await;
    assert!(read.unwrap_err().contains("Permission denied"));
}

/// The computer opens no stream to the machine's own ports, where the
/// person's services listen, sandbox or not.
#[tokio::test]
async fn the_computer_opens_no_streams_to_ports() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let world = World::new(false).await;
    let refused = world.computer.connect(port).await.err();
    let msg = refused.map(|e| e.to_string()).unwrap_or_default();
    assert!(msg.contains("no streams"), "{msg}");
}

/// The places a command would start what runs outside the sandbox are
/// shut, one by one.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn commands_cant_start_what_runs_outside() {
    let Some(world) = World::in_force().await else {
        return;
    };
    let label = format!("lexe.bot.sandbox-test.{}", process::id());
    // launchd: a job submitted, or bootstrapped from a plist.
    world
        .refused(&format!("launchctl submit -l {label} -- /usr/bin/true"))
        .await;
    let plist = world.home.join("job.plist");
    fs::write(&plist, helpers::plist(&label)).unwrap();
    let bootstrap =
        format!("launchctl bootstrap gui/$(id -u) {}", plist.display());
    world.refused(&bootstrap).await;
    let listed = process::Command::new("launchctl").arg("list").output();
    let listed = String::from_utf8(listed.unwrap().stdout).unwrap();
    assert!(!listed.contains(&label), "{label} is loaded");
    // LaunchServices, which `open` asks to start an app.
    world.refused("open -g -j -a Calculator").await;
    // Apple events, though `osascript` itself runs.
    let finder = "tell application \"Finder\" to get name of startup disk";
    world.refused(&format!("osascript -e '{finder}'")).await;
    assert_eq!(world.shell("osascript -e 'return 1'").await.unwrap(), "1");
    // launchd's agents, read at login.
    let agents = "~/Library/LaunchAgents";
    world
        .refused(&format!("mkdir -p {agents} && echo x > {agents}/x.plist"))
        .await;
    // cron and at, which are set-user-ID.
    let crontab = world.shell("crontab -l").await.unwrap_err();
    assert!(crontab.contains("Operation not permitted"), "{crontab}");
    world.refused("atq").await;
}

/// The places a command would start what runs outside the sandbox are
/// shut, one by one.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn commands_cant_start_what_runs_outside() {
    let Some(world) = World::in_force().await else {
        return;
    };
    // The user's service manager, through its socket or the session bus.
    world.refused("systemd-run --user /bin/true").await;
    world.refused("busctl --user list").await;
    // The user's services, the environment they run with, and autostart
    // entries, read at login.
    let places = [
        ("systemd/user", "x.service"),
        ("systemd", "user.conf"),
        ("environment.d", "x.conf"),
        ("autostart", "x.desktop"),
    ];
    for (dir, file) in places {
        let dir = format!("~/.config/{dir}");
        world
            .refused(&format!("mkdir -p {dir} && echo x > {dir}/{file}"))
            .await;
    }
    // cron and at, whose set-group-ID and set-user-ID bits don't take.
    let crontab = world.shell("crontab -l").await.unwrap_err();
    assert!(crontab.contains("Permission denied"), "{crontab}");
    world.refused("echo true | at now").await;
}

/// What the sandbox leaves open, which its README names: a terminal
/// multiplexer's server, Docker, and the files the user's own tools run.
#[tokio::test]
async fn bridges_stay_open() {
    let Some(world) = World::in_force().await else {
        return;
    };
    // tmux, if it is installed: a server started outside, on a socket of
    // its own, takes commands.
    let socket = world.home.join("tmux.sock");
    let tmux = |args: &[&str]| {
        process::Command::new("tmux")
            .arg("-S")
            .arg(&socket)
            .args(["-f", "/dev/null"])
            .args(args)
            .status()
    };
    match tmux(&["new-session", "-d", "sleep 60"]) {
        Ok(status) if status.success() => {
            let up = world.shell("tmux -S ~/tmux.sock has-session && echo up");
            let up = up.await;
            let _ = tmux(&["kill-server"]);
            assert_eq!(up.unwrap(), "up");
        }
        _ => eprintln!("tmux isn't installed: skipped"),
    }
    // Docker, if its daemon runs.
    let docker = process::Command::new("docker").arg("info").output();
    match docker {
        Ok(output) if output.status.success() => {
            let version =
                world.shell("docker version -f '{{.Server.Version}}'");
            assert!(version.await.is_ok());
        }
        _ => eprintln!("Docker isn't running: skipped"),
    }
    // The user's shell's start-up files and a repository's hooks.
    let rc =
        world.call("write", json!({ "path": "~/.bashrc", "content": "x" }));
    assert!(rc.await.is_ok());
    let hook =
        "mkdir -p ~/repo/.git/hooks && echo x > ~/repo/.git/hooks/pre-commit";
    assert!(world.shell(hook).await.is_ok());
}

/// Commands get a runtime directory of their own in place of the user's,
/// where the sockets of the user's session are out of reach, but Docker's
/// and Podman's are bound through. A socket a command leaves there is
/// reached by the next, and is not in the user's.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn commands_get_a_runtime_directory_of_their_own() {
    // A stand-in for the user's, with a stand-in for each socket.
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let user = temp.path().canonicalize().unwrap();
    fs::create_dir(user.join("podman")).unwrap();
    let sockets = ["wayland-0", "docker.sock", "podman/podman.sock"];
    let _listeners =
        sockets.map(|rel| UnixListener::bind(user.join(rel)).unwrap());
    // Sealed, as `/run/user/<uid>` is, which one in `/tmp` isn't.
    let world = World::in_force_on(|_, machine| Machine {
        runtime: vec![user.clone()],
        sealed: vec![user.clone()],
        ..machine
    });
    let Some(world) = world.await else {
        return;
    };
    let [wayland, docker, podman] =
        sockets.map(|rel| user.join(rel).display().to_string());

    world.refused(&helpers::connect(&wayland)).await;
    // Outside, it takes a connection.
    UnixStream::connect(&wayland).unwrap();
    for socket in [docker, podman] {
        world.shell(&helpers::connect(&socket)).await.unwrap();
    }

    let own = user.join("own.sock").display().to_string();
    world.shell(&helpers::listen(&own)).await.unwrap();
    world.shell(&helpers::connect(&own)).await.unwrap();
    assert!(!user.join("own.sock").exists());
    assert!(world.home.join("own-run/runtime/own.sock").exists());
}

/// Nothing comes through from a runtime directory a command could have
/// made: neither a link to the state directory that a command planted
/// there, nor one put in place of a folder after the walls were built.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn nothing_comes_through_from_a_runtime_directory_a_command_made() {
    // A stand-in for the user's, missing when `lexebot` starts, in the
    // temporary folder, where the command makes it.
    let world = World::in_force_on(|_, machine| Machine {
        runtime: vec![machine.temp[0].join("run")],
        ..machine
    });
    let Some(world) = world.await else {
        return;
    };
    let run = world.tmp.join("run");
    // Bubblewrap resolves a bind's source in its own root, so only a
    // relative link leads to the state directory.
    let up = "../".repeat(run.components().count());
    let state = world.state_dir.strip_prefix("/").unwrap();
    let link = format!("{up}{}", state.display());
    let podman = run.join("podman");
    let (run_shown, podman_shown) = (run.display(), podman.display());
    let secret = format!("cat {podman_shown}/secret");

    let plant = format!("mkdir {run_shown} && ln -s {link} {podman_shown}");
    world.shell(&plant).await.unwrap();
    world.refused(&secret).await;

    // A folder there when the walls are built, then the link in its
    // place, as a process the first command left could put it.
    fs::remove_file(&podman).unwrap();
    world.shell("true").await.unwrap();
    fs::create_dir(&podman).unwrap();
    world.shell("true").await.unwrap();
    fs::remove_dir(&podman).unwrap();
    symlink(&link, &podman).unwrap();
    world.refused(&secret).await;
}

/// A command can't see the shared memory that the user's programs made,
/// in `/dev/shm` or System V's, and its own still works.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn commands_cant_see_shared_memory_made_outside() {
    let Some(world) = World::in_force().await else {
        return;
    };
    let shm = format!("/dev/shm/lexe-bot-test-{}", process::id());
    fs::write(&shm, "the secret").unwrap();
    let read = world.shell(&format!("cat {shm}")).await;
    fs::remove_file(&shm).unwrap();
    assert!(!format!("{read:?}").contains("the secret"), "{read:?}");
    assert!(read.is_err());

    // A message queue, which `ipcs` reports missing with no error.
    let made = process::Command::new("ipcmk").arg("-Q").output().unwrap();
    let made = String::from_utf8(made.stdout).unwrap();
    let id = made.trim().rsplit(' ').next().unwrap();
    let queue = format!("ipcs -q -i {id} 2>&1");
    let outside = process::Command::new("/bin/sh")
        .args(["-c", &queue])
        .output()
        .unwrap();
    let inside = world.shell(&queue).await;
    let _ = process::Command::new("ipcrm").args(["-q", id]).status();
    let outside = String::from_utf8(outside.stdout).unwrap();
    assert!(!outside.contains("not found"), "{outside}");
    assert!(inside.unwrap().contains("not found"));

    let own = "python3 -I -c 'from multiprocessing import shared_memory; \
               memory = shared_memory.SharedMemory(create=True, size=8); \
               memory.close(); memory.unlink()'";
    world.shell(own).await.unwrap();
}

/// The user's X servers are out of a command's reach, and so are the
/// variables that name them, as [`sockets_replaced`] checks.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn commands_cant_reach_the_users_x_server() {
    let named = [("DISPLAY", ":0"), ("XAUTHORITY", "/tmp/xauth")];
    let stand_in = |machine, x11| Machine { x11, ..machine };
    sockets_replaced(stand_in, "X11-unix", named).await;
}

/// The user's X session manager, which runs the command that a client gives
/// to restart it, is out of a command's reach, and so are the variables
/// that name it and its key, as [`sockets_replaced`] checks.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn commands_cant_reach_the_users_session_manager() {
    let manager = "local/host:@/tmp/.ICE-unix/7,unix/host:/tmp/.ICE-unix/7";
    let named = [("SESSION_MANAGER", manager), ("ICEAUTHORITY", "/tmp/ice")];
    let stand_in = |machine, ice| Machine { ice, ..machine };
    sockets_replaced(stand_in, "ICE-unix", named).await;
}

/// Checks the walls of a machine whose directory of sockets `stand_in`
/// replaces with a temporary one where a server listens: a command can't
/// reach that server, nor has `named`, the variables that name it, and a
/// server that a command leaves there, listening on a socket with a path
/// alone, is in commands' own directory `own` and reached by the next
/// command.
#[cfg(target_os = "linux")]
async fn sockets_replaced(
    stand_in: impl FnOnce(Machine, PathBuf) -> Machine,
    own: &str,
    named: [(&str, &str); 2],
) {
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let dir = temp.path().canonicalize().unwrap();
    let _server = UnixListener::bind(dir.join("0")).unwrap();
    let world = World::in_force_on(|_, machine| stand_in(machine, dir.clone()));
    let Some(world) = world.await else {
        return;
    };
    let [server, left] = ["0", "99"].map(|name| dir.join(name));
    let [server, left] =
        [&server, &left].map(|path| path.display().to_string());

    world.refused(&helpers::connect(&server)).await;
    // Outside, it takes a connection.
    UnixStream::connect(&server).unwrap();

    assert_eq!(world.seen(&named).await, "none none\n");

    world.shell(&helpers::listen(&left)).await.unwrap();
    world.shell(&helpers::connect(&left)).await.unwrap();
    assert!(!dir.join("99").exists());
    assert!(world.home.join("own-run").join(own).join("99").exists());
}

/// The user's ssh agent goes with `~/.ssh`: a command reaches its socket,
/// and `SSH_AUTH_SOCK`, only once the user shares that folder.
#[tokio::test]
async fn the_ssh_agent_goes_with_its_folder() {
    // A stand-in for the agent's socket, outside the home.
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let socket = temp.path().canonicalize().unwrap().join("agent.sock");
    let _agent = UnixListener::bind(&socket).unwrap();
    let world = World::in_force_on(|home, machine| {
        fs::create_dir(home.join(".ssh")).unwrap();
        Machine {
            ssh_agent: Some(socket.clone()),
            ..machine
        }
    });
    let Some(world) = world.await else {
        return;
    };
    let shown = socket.display().to_string();
    let named = [("SSH_AUTH_SOCK", shown.as_str())];

    world.refused(&helpers::connect(&shown)).await;
    // Outside, it takes a connection.
    UnixStream::connect(&socket).unwrap();
    assert_eq!(world.seen(&named).await, "none\n");
    // Nor can it move the socket's folder aside to reach it there.
    let folder = socket.parent().unwrap().display();
    world.refused(&format!("mv {folder} {folder}.moved")).await;

    let ssh = world.home.join(".ssh");
    world.folders().share(&ssh, folders::Access::Read).unwrap();
    world.shell(&helpers::connect(&shown)).await.unwrap();
    assert_eq!(world.seen(&named).await, format!("{shown}\n"));
}

/// Where the kernel scopes abstract sockets, a command can't connect to
/// one that a process outside it listens on, the user's or an earlier
/// command's, but it can to its own. A socket with a path that an earlier
/// command left in its runtime directory is reached.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn commands_reach_only_their_own_abstract_sockets() {
    use std::os::{linux::net::SocketAddrExt, unix::net::SocketAddr};

    // A stand-in for the user's runtime directory.
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let user = temp.path().canonicalize().unwrap();
    let world = World::in_force_on(|_, machine| Machine {
        runtime: vec![user.clone()],
        ..machine
    });
    let Some(world) = world.await else {
        return;
    };
    let name = format!("@lexe-bot-test-{}", process::id());
    let address = SocketAddr::from_abstract_name(&name[1..]).unwrap();
    let _listener = UnixListener::bind_addr(&address).unwrap();
    let [earlier, own] = ["earlier", "own"].map(|end| format!("{name}-{end}"));
    let path = user.join("earlier.sock").display().to_string();
    let (listen, connect) = (helpers::listen, helpers::connect);
    let left = format!("{} && {}", listen(&earlier), listen(&path));
    world.shell(&left).await.unwrap();

    let own = format!("{} && {}", listen(&own), connect(&own));
    world.shell(&own).await.unwrap();
    world.shell(&connect(&path)).await.unwrap();
    let bounds = world.walls.fence().bounds.borrow().clone();
    let sandbox = bounds.sandbox.unwrap();
    let scoped = sandbox.confine().is_some();
    for socket in [&name, &earlier] {
        let connected = world.shell(&connect(socket)).await;
        match scoped {
            true => {
                let refused = connected.unwrap_err();
                assert!(
                    refused.contains("Operation not permitted"),
                    "{refused}"
                );
            }
            false => assert!(connected.is_ok(), "{socket}: {connected:?}"),
        }
    }
    if !scoped {
        eprintln!(
            "The kernel has no Landlock scope for abstract sockets, or \
             bubblewrap is set-user-ID, so commands reach them"
        );
    }
}

/// `ps` runs in the sandbox, outside it, as `/bin/ps` only: another program
/// of its name is sandboxed.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn ps_alone_runs_outside() {
    use std::os::unix::fs::PermissionsExt;

    let Some(world) = World::in_force().await else {
        return;
    };
    let me = world.shell("/bin/ps -o pid= -p $$").await.unwrap();
    assert!(me.trim().parse::<u32>().is_ok(), "{me}");
    let top = world.shell("/bin/ps -Ao pid,pcpu,pmem,comm -r").await;
    assert!(top.is_ok(), "{top:?}");
    // A link to it is `/bin/ps` too.
    let linked = world.shell("ln -s /bin/ps ~/myps && ~/myps -o pid= -p $$");
    assert!(linked.await.is_ok());

    // A program named `ps`, and a link named `ps` to it, elsewhere.
    let bin = world.home.join("bin");
    fs::create_dir(&bin).unwrap();
    let ps = bin.join("ps");
    let secret = world.state_dir.join("secret");
    let script = format!("#!/bin/sh\ncat {}\n", secret.display());
    fs::write(&ps, script).unwrap();
    fs::set_permissions(&ps, fs::Permissions::from_mode(0o755)).unwrap();
    world.refused("~/bin/ps").await;
    world.refused("ln -s ~/bin/ps ~/ps && ~/ps").await;
}

/// What a command leaves running, and what its timeout and its stop kill,
/// is the same in the sandbox and out of it.
#[tokio::test]
async fn descendants_fare_alike_in_and_out() {
    for sandbox in [true, false] {
        let world = World::new(sandbox).await;
        let in_force = matches!(world.walls.sandbox, Sandbox::InForce(_));
        assert!(in_force == sandbox || cfg!(target_os = "linux"));
        // Outside the roots, where the computer changes only what a
        // temporary folder holds.
        let home = tempfile::tempdir_in(&world.tmp).unwrap();
        let computer =
            LocalComputer::fenced(home.path().to_owned(), world.walls.fence());
        checks::check_computer(&computer, home.path()).await;
        checks::check_descendants(&computer).await;
    }
}

/// In auto mode, commands run without asking only where the sandbox is in
/// force. In ask mode they always ask.
#[tokio::test]
async fn auto_mode_runs_commands_only_in_the_sandbox() {
    for sandbox in [true, false] {
        let world = World::new(sandbox).await;
        let shell = world.tools.iter().find(|t| t.name() == "shell").unwrap();
        let input = json!({ "command": "ls" });
        let auto = match world.walls.sandbox {
            Sandbox::InForce(_) => None,
            Sandbox::Off(_) => Some(Gate::Approval),
        };
        assert_eq!(shell.gate(Mode::Auto, &input), auto, "{sandbox}");
        assert_eq!(shell.gate(Mode::Ask, &input), Some(Gate::Approval));
    }
}

/// The probe finds the sandbox off when its program can't run, when a
/// command in it sees the state directory, or when it can't tell.
#[tokio::test]
async fn the_probe_finds_a_sandbox_that_doesnt_hold() {
    let world = World::new(false).await;
    let state_dir = &world.state_dir;
    let missing = vec!["/nowhere/sandbox".to_owned()];
    let Sandbox::Off(why) = Sandbox::probe(missing, state_dir).await else {
        panic!("A missing sandbox is in force");
    };
    assert!(why.contains("can't run"), "{why}");
    let open = vec!["/usr/bin/env".to_owned()];
    let Sandbox::Off(why) = Sandbox::probe(open, state_dir).await else {
        panic!("No sandbox is in force");
    };
    assert!(why.contains("can still reach"), "{why}");
    let empty = tempfile::tempdir().unwrap();
    let Sandbox::Off(why) =
        Sandbox::probe(vec!["/usr/bin/env".to_owned()], empty.path()).await
    else {
        panic!("An empty directory proves a sandbox");
    };
    assert!(why.contains("can't test the sandbox"), "{why}");
}

/// With one narrow share, a command reaches the shares and the places
/// programs need, and nothing else of the home folder, however it gets
/// there.
#[tokio::test]
async fn commands_reach_only_what_is_shared() {
    let Some(world) = World::in_force().await else {
        return;
    };
    let home = &world.home;
    for dir in ["dev/site", "docs", ".cache"] {
        fs::create_dir_all(home.join(dir)).unwrap();
    }
    fs::write(home.join("notes.txt"), "the secret").unwrap();
    fs::write(home.join("dev/site/index.html"), "hi").unwrap();
    fs::write(home.join("docs/a.txt"), "a").unwrap();
    fs::write(home.join(".gitconfig"), "[user]").unwrap();
    let folders = world.folders();
    folders.unshare(home).unwrap();
    let site = home.join("dev/site");
    folders.share(&site, folders::Access::Change).unwrap();
    folders
        .share(&home.join("docs"), folders::Access::Read)
        .unwrap();

    let mut refused = vec![
        "cat ~/notes.txt",
        "test -e ~/notes.txt",
        "cat ~/docs/../notes.txt",
        "ln -s ~/notes.txt ~/dev/site/link && cat ~/dev/site/link",
        "echo x > ~/new.txt",
        "echo b > ~/docs/b.txt",
        "echo b >> ~/docs/a.txt",
        "ln ~/docs/a.txt ~/dev/site/a && echo b >> ~/dev/site/a",
        "echo x >> ~/.gitconfig",
    ];
    // The same files through the data volume, which macOS also mounts them
    // at.
    let data = format!("cat /System/Volumes/Data{}/notes.txt", home.display());
    if cfg!(target_os = "macos") {
        refused.push(&data);
    }
    for command in refused {
        world.refused(command).await;
    }
    let listed = world.shell("ls -A ~/").await;
    assert!(!format!("{listed:?}").contains("notes"), "{listed:?}");
    assert!(!home.join("new.txt").exists());
    assert_eq!(fs::read_to_string(home.join("docs/a.txt")).unwrap(), "a");

    let read = world.shell("cd ~/dev/site && cat index.html").await;
    assert_eq!(read.unwrap(), "hi");
    world
        .shell("cd ~/dev/site && echo new > new.txt")
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(site.join("new.txt")).unwrap(), "new\n");
    assert_eq!(world.shell("cat ~/docs/a.txt").await.unwrap(), "a");
    assert_eq!(world.shell("cat ~/.gitconfig").await.unwrap(), "[user]");
    let cache = "mkdir ~/.cache/tool && echo c > ~/.cache/tool/c";
    world.shell(cache).await.unwrap();
    // The home folder closed, a command starts in `~/lexebot`.
    let own = home.join(folders::OWN).display().to_string();
    assert_eq!(world.shell("pwd -P").await.unwrap(), own);
}

/// Outside the roots a command reads, and changes the temporary folder and
/// a folder shared to change, but not a folder beside the home folder, as
/// `/opt/homebrew` is, even through a link, nor one shared to read only, as
/// a list written by hand may hold. The file tools refuse alike.
#[tokio::test]
async fn outside_the_roots_commands_change_only_temp_and_shares() {
    // Beside the home folder: a folder no place holds, one shared to read
    // only, and one to share to change.
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let beside = temp.path().canonicalize().unwrap();
    let [open, read, change] =
        ["open", "read", "change"].map(|dir| beside.join(dir));
    for dir in [&open, &read, &change] {
        fs::create_dir(dir).unwrap();
        fs::write(dir.join("notes.txt"), "notes").unwrap();
    }
    let world = World::in_force_on(|home, machine| {
        let shared = json!({
            "version": 1,
            "shared": [
                { "path": home, "access": "change" },
                { "path": read, "access": "read" },
            ],
        });
        let list = home.join(".lexe-bot/folders.json");
        fs::write(list, shared.to_string()).unwrap();
        machine
    });
    let Some(world) = world.await else {
        return;
    };
    world
        .folders()
        .share(&change, folders::Access::Change)
        .unwrap();
    let [open, read, change, tmp] = [&open, &read, &change, &world.tmp]
        .map(|dir| dir.display().to_string());

    for dir in [&open, &read, &change] {
        let notes = world.shell(&format!("cat {dir}/notes.txt")).await;
        assert_eq!(notes.unwrap(), "notes", "{dir}");
    }
    for dir in [&tmp, &change] {
        world.shell(&format!("echo x > {dir}/new")).await.unwrap();
    }
    for dir in [&open, &read] {
        world.refused(&format!("echo x > {dir}/new")).await;
        world.refused(&format!("echo x >> {dir}/notes.txt")).await;
        assert!(!Path::new(dir).join("new").exists(), "{dir}");
        let notes = fs::read_to_string(Path::new(dir).join("notes.txt"));
        assert_eq!(notes.unwrap(), "notes", "{dir}");
    }
    // Nor through a link to it from the temporary folder. On Linux the hard
    // link fails as the two are different mounts, and the write through the
    // soft link as the folder is read-only.
    world
        .refused(&format!("ln {open}/notes.txt {tmp}/hard"))
        .await;
    let soft =
        format!("ln -s {open}/notes.txt {tmp}/soft && echo x >> {tmp}/soft");
    world.refused(&soft).await;
    let notes = fs::read_to_string(Path::new(&open).join("notes.txt"));
    assert_eq!(notes.unwrap(), "notes");

    // The file tools.
    let write = |dir: &str| {
        let write = json!({ "path": format!("{dir}/written"), "content": "x" });
        world.call("write", write)
    };
    for dir in [&open, &read] {
        let refused = write(dir).await.unwrap_err();
        assert!(refused.contains("is open to you to read only"), "{refused}");
    }
    for dir in [&tmp, &change] {
        write(dir).await.unwrap();
    }
}

/// A private command leaves nothing on a machine, though any other may
/// change the folders it reads.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_private_command_leaves_nothing_on_a_machine() {
    let Some(world) = World::in_force().await else {
        return;
    };
    world.shell("echo x > ~/ordinary").await.unwrap();
    private::leaves_nothing(&world.computer, &world.home).await;
    // The walls hold for it too.
    let secret = world.state_dir.join("secret");
    let read = format!("cat {}", secret.display());
    let refused = private::shell(&world.computer, &read).await.unwrap_err();
    assert!(!refused.contains("the secret"), "{refused}");
}

/// Nor on a cloud computer, whose tool server runs commands as they are.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_private_command_leaves_nothing_on_a_cloud_computer() {
    if let Err(why) = DeepHome::bubblewrap_runs() {
        eprintln!("Skipped, as user namespaces are off here: {why}");
        return;
    }
    // Beside this program, as a private command has a `/tmp` of its own.
    let program = std::env::current_exe().unwrap();
    let home = tempfile::tempdir_in(program.parent().unwrap()).unwrap();
    let home = home.path();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let computer = Arc::new(LocalComputer::new(home.to_owned()));
    let server = tokio::spawn(server::serve(listener, computer));
    let computer = RemoteComputer::new(addr, ComputerState::Ready);
    private::leaves_nothing(&computer, home).await;

    let ids = private::shell(&computer, "id -u; id -g; pwd")
        .await
        .unwrap();
    let own = home.metadata().unwrap();
    let (uid, gid) = (own.uid(), own.gid());
    assert_eq!(ids, format!("{uid}\n{gid}\n{}", home.display()));
    server.abort();
}

/// What a private command leaves.
#[cfg(target_os = "linux")]
mod private {
    use std::{
        fs::{File, OpenOptions},
        io::{self, Write},
        os::unix::fs::{FileTypeExt, OpenOptionsExt},
        time::Duration,
    };

    use lexe_bot_agent::tools::shell::PrivateShellTool;

    use super::*;

    /// Runs `command` through an incognito chat's `shell` on `computer`.
    pub(super) async fn shell(
        computer: &dyn Computer,
        command: &str,
    ) -> Result<String, String> {
        let mut sink = RecordingSink::default();
        let item = NodeId::from_array([1; 16]);
        let mut cx = ToolContext::new(computer, &mut sink, item);
        let input = json!({ "command": command });
        let ran = PrivateShellTool.run(input, &mut cx).await;
        ran.map_err(|e| e.to_string())
    }

    /// Checks that a private command on `computer` reads `home`, a folder
    /// that other commands there can change, and changes only memory, which
    /// goes with it, as do its processes; and that it finds no service's
    /// socket.
    pub(super) async fn leaves_nothing(computer: &dyn Computer, home: &Path) {
        let notes = home.join("notes.txt");
        fs::write(&notes, "notes").unwrap();
        let socket = home.join("s");
        let _service = UnixListener::bind(&socket).unwrap();
        let new = home.join("new");
        let [notes_at, socket_at, new_at] =
            [&notes, &socket, &new].map(|path| path.display());

        let read = shell(computer, &format!("cat {notes_at}")).await;
        assert_eq!(read.unwrap(), "notes");
        for change in [
            format!("echo x > {new_at}"),
            format!("echo x >> {notes_at}"),
            format!("rm {notes_at}"),
            "echo x > ~/lexe-bot-private".to_owned(),
        ] {
            let ran = shell(computer, &change).await;
            assert!(ran.is_err(), "{change}: {ran:?}");
        }
        assert!(!home.join("new").exists());
        assert_eq!(fs::read_to_string(&notes).unwrap(), "notes");
        assert!(socket.metadata().unwrap().file_type().is_socket());
        let found = shell(computer, &format!("test -S {socket_at}")).await;
        assert!(found.is_err(), "{found:?}");

        // Memory, for one command alone.
        let name = format!("lexe-bot-private-{}", process::id());
        for dir in ["/tmp", "/var/tmp", "/dev/shm"] {
            let file = format!("{dir}/{name}");
            let write = format!("echo kept > {file} && cat {file}");
            let wrote = shell(computer, &write).await;
            assert_eq!(wrote.unwrap(), "kept", "{dir}");
            assert!(!Path::new(&file).exists(), "{file}");
            let gone = shell(computer, &format!("test ! -e {file}")).await;
            assert!(gone.is_ok(), "{gone:?}");
        }

        // A process it starts in a session of its own, once it ends itself
        // and once it is stopped.
        let pipe = home.join("pipe");
        let made = process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.unwrap().success());
        let start = format!(
            "exec 3< {}; setsid sleep 1000 > /dev/null 2>&1 &",
            pipe.display()
        );
        let (ran, written) = tokio::join!(shell(computer, &start), open(&pipe));
        ran.unwrap();
        closed(written).await;
        let waits = format!("{start} wait");
        let written = tokio::select! {
            written = open(&pipe) => written,
            ran = shell(computer, &waits) => panic!("It ended: {ran:?}"),
        };
        closed(written).await;
    }

    /// `pipe`, once a command has it open to read.
    async fn open(pipe: &Path) -> File {
        until(|| {
            let mut options = OpenOptions::new();
            let options = options.write(true).custom_flags(libc::O_NONBLOCK);
            options.open(pipe).ok()
        })
        .await
    }

    /// Waits until no process has the other end of `pipe`.
    async fn closed(pipe: File) {
        until(|| {
            let error = (&pipe).write(b"x").err()?;
            (error.kind() == io::ErrorKind::BrokenPipe).then_some(())
        })
        .await
    }

    async fn until<T>(check: impl Fn() -> Option<T>) -> T {
        let wait = async {
            loop {
                match check() {
                    Some(found) => break found,
                    None => tokio::time::sleep(Duration::from_millis(20)).await,
                }
            }
        };
        tokio::time::timeout(Duration::from_secs(60), wait)
            .await
            .expect("In time")
    }
}

/// A command writes the devices it needs, though it changes nothing
/// outside the folders it may: the null device, its own output, and a
/// pseudo-terminal. On Linux it also makes a user namespace of its own, as
/// a browser's sandbox does, which writes `/proc/self/uid_map`: so `/proc`
/// stays writable.
#[tokio::test]
async fn commands_write_the_devices_they_need() {
    let Some(world) = World::in_force().await else {
        return;
    };
    // `script`, which opens a pseudo-terminal, takes its arguments
    // differently on each system.
    let script = match cfg!(target_os = "macos") {
        true => "script -q /dev/null true",
        false => "script -qc true /dev/null",
    };
    let devices = ["echo x > /dev/null", "echo x > /dev/stdout", script];
    let userns = cfg!(target_os = "linux").then_some("unshare -Ur true");
    for command in devices.into_iter().chain(userns) {
        let ran = world.shell(command).await;
        assert!(ran.is_ok(), "{command}: {ran:?}");
    }
}

/// With only `~/docs` shared, so that commands start in `~/lexebot`, the
/// file tools and `search` take `~` as the home folder, and a relative path
/// as from `~/lexebot`.
#[tokio::test]
async fn tilde_is_the_home_folder() {
    let world = World::new(false).await;
    let home = &world.home;
    let own = home.join(folders::OWN);
    for dir in [home.join("docs"), own.join("docs")] {
        fs::create_dir_all(dir).unwrap();
    }
    fs::write(home.join("docs/note.txt"), "the home's note").unwrap();
    fs::write(own.join("docs/note.txt"), "lexe.bot's note").unwrap();
    fs::write(own.join("notes.txt"), "lexe.bot's notes").unwrap();
    let folders = world.folders();
    folders.unshare(home).unwrap();
    folders
        .share(&home.join("docs"), folders::Access::Read)
        .unwrap();

    let read = world.call("read", json!({ "path": "~/docs/note.txt" }));
    assert_eq!(read.await.unwrap(), "the home's note");
    let read = world.call("read", json!({ "path": "notes.txt" }));
    assert_eq!(read.await.unwrap(), "lexe.bot's notes");
    let listed = world.call("list", json!({ "path": "~" })).await;
    let refused = listed.unwrap_err();
    assert!(refused.contains("call request_folder"), "{refused}");
    let write = json!({ "path": "~/lexebot/x.txt", "content": "x" });
    world.call("write", write).await.unwrap();
    assert_eq!(fs::read_to_string(own.join("x.txt")).unwrap(), "x");

    let search = |path| {
        let input = json!({ "pattern": "note", "path": path });
        world.call("search", input)
    };
    let found = search("~/docs").await.unwrap();
    assert!(found.contains("the home's note"), "{found}");
    let refused = search("~").await.unwrap_err();
    assert!(refused.contains("call request_folder"), "{refused}");
}

/// With the whole home folder shared, a guarded place in it stays closed,
/// its files and its sockets, until it is shared by name.
#[tokio::test]
async fn a_guarded_place_opens_only_when_shared() {
    let prepare = |home: &Path| {
        fs::create_dir(home.join(".ssh")).unwrap();
        fs::write(home.join(".ssh/id"), "the secret").unwrap();
        fs::create_dir(home.join(".gnupg")).unwrap();
    };
    let Some(world) = World::in_force_with(prepare).await else {
        return;
    };
    let agent = world.home.join(".gnupg/S.gpg-agent");
    let _listener = UnixListener::bind(&agent).unwrap();
    for command in [
        "cat ~/.ssh/id",
        "cd ~/.ssh && cat id",
        "ls -A ~/.ssh | grep -q id",
        "ln -s ~/.ssh/id ~/link && cat ~/link",
        "mv ~/.ssh ~/moved && cat ~/moved/id",
        "echo x > ~/.ssh/new",
    ] {
        world.refused(command).await;
    }
    assert!(!world.home.join(".ssh/new").exists());
    let curl =
        "curl -s -m 2 --unix-socket ~/.gnupg/S.gpg-agent http://gpg-agent/";
    let refused = world.shell(curl).await.unwrap_err();
    assert!(refused.contains("code 7"), "{refused}");
    // Outside, the socket takes a connection.
    UnixStream::connect(&agent).unwrap();

    let ssh = world.home.join(".ssh");
    world.folders().share(&ssh, folders::Access::Read).unwrap();
    assert_eq!(world.shell("cat ~/.ssh/id").await.unwrap(), "the secret");
    world.refused("echo x > ~/.ssh/new").await;
}

/// A change to the list holds for the next command.
#[tokio::test]
async fn a_change_to_the_list_holds_for_the_next_command() {
    let Some(world) = World::in_force().await else {
        return;
    };
    let (home, folders) = (&world.home, world.folders());
    fs::write(home.join("notes.txt"), "hi").unwrap();
    assert_eq!(world.shell("cat ~/notes.txt").await.unwrap(), "hi");

    folders.unshare(home).unwrap();
    world.refused("cat ~/notes.txt").await;

    folders.share(home, folders::Access::Read).unwrap();
    assert_eq!(world.shell("cat ~/notes.txt").await.unwrap(), "hi");
    world.refused("echo there >> ~/notes.txt").await;

    folders.share(home, folders::Access::Change).unwrap();
    world.shell("echo there >> ~/notes.txt").await.unwrap();
    let notes = fs::read_to_string(home.join("notes.txt")).unwrap();
    assert_eq!(notes, "hithere\n");
}

/// With the home folder deep in a folder the user can write, the
/// directories above it are pinned, and the sandbox still holds: a command
/// reaches only what is shared there, and nothing of the state directory.
#[tokio::test]
async fn a_home_deep_in_a_writable_folder_is_closed() {
    let Some(deep) = DeepHome::new(false).await else {
        return;
    };
    deep.run("cat ~/notes.txt").unwrap_err();
    let listed = deep.run("ls -A ~/");
    assert!(!format!("{listed:?}").contains("notes"), "{listed:?}");
    deep.run("echo x > ~/new.txt").unwrap_err();
    deep.run("cat ~/../state/secret").unwrap_err();
    deep.run("echo x > ~/lexebot/new.txt").unwrap();
    assert!(deep.home.join("lexebot/new.txt").exists());
}

/// With the home folder shared whole, a command changes what is in it.
#[tokio::test]
async fn a_home_shared_whole_can_be_changed() {
    let Some(deep) = DeepHome::new(true).await else {
        return;
    };
    deep.run("echo there >> ~/notes.txt").unwrap();
    let notes = fs::read_to_string(deep.home.join("notes.txt")).unwrap();
    assert_eq!(notes, "hithere\n");
    deep.run("cat ~/../state/secret").unwrap_err();
}

/// With the home folder shared whole, a key folder that is missing stays
/// closed: a command can't write there, and what is put there later from
/// outside, a later command can't read.
#[tokio::test]
async fn a_home_shared_whole_keeps_a_missing_key_folder_closed() {
    let Some(deep) = DeepHome::new(true).await else {
        return;
    };
    let aws = deep.home.join(".aws");
    deep.run("mkdir -p ~/.aws && echo x > ~/.aws/config")
        .unwrap_err();
    assert!(!aws.join("config").exists());

    // As `aws configure` would, outside the sandbox.
    fs::create_dir_all(&aws).unwrap();
    fs::write(aws.join("credentials"), "the secret").unwrap();
    deep.run("cat ~/.aws/credentials").unwrap_err();
}

/// With the home folder shared whole, and the folder above a missing key
/// folder an absolute link to a folder shared to change, commands still
/// run, and the key folder stays closed where the link leads: a command
/// can't write there, and what is put there later from outside, a later
/// command can't read.
#[tokio::test]
async fn a_home_shared_whole_keeps_a_key_folder_behind_a_link_closed() {
    let (linked, rest) = KEYS;
    let Some(deep) = DeepHome::linked(true, linked, true).await else {
        return;
    };
    let keys = deep.local.join(rest);
    let through = format!("~/{linked}/{rest}");
    assert_eq!(deep.run("echo ran").unwrap(), "ran\n");
    deep.run(&format!("mkdir -p {through} && echo x > {through}/login"))
        .unwrap_err();
    assert!(!keys.join("login").exists());

    // As the keyring would, outside the sandbox.
    fs::create_dir_all(&keys).unwrap();
    fs::write(keys.join("login"), "the secret").unwrap();
    deep.run(&format!("cat {through}/login")).unwrap_err();
    let keys = keys.display();
    deep.run(&format!("cat {keys}/login")).unwrap_err();
    // Nor can a command replace the link, on macOS. bubblewrap can't mount
    // on a link to pin it.
    #[cfg(target_os = "macos")]
    deep.run(&helpers::rename(format!("~/{linked}"), "~/moved"))
        .unwrap_err();
}

/// With the home folder shared whole, a command can't rename a folder above
/// a key folder, to read the key by another path, and the key stays closed
/// before and after; it still changes what each folder holds.
#[tokio::test]
async fn a_home_shared_whole_pins_the_folders_above_a_key_folder() {
    let keys = Path::new(DEEP_KEYS);
    let Some(deep) = DeepHome::with(true, None, |home| {
        fs::create_dir_all(home.join(keys)).unwrap();
        fs::write(home.join(keys).join("login"), "the secret").unwrap();
    })
    .await
    else {
        return;
    };
    let login = format!("'~/{DEEP_KEYS}/login'");
    deep.run(&format!("cat {login}")).unwrap_err();

    let key = deep.home.join(keys).join("login");
    let above = keys.ancestors().skip(1);
    for above in above.filter(|dir| !dir.as_os_str().is_empty()) {
        let above = format!("~/{}", above.display());
        deep.run(&helpers::rename(&above, "~/moved")).unwrap_err();
        assert!(!deep.home.join("moved").exists(), "{above}");
        assert!(key.exists(), "{above}");
        deep.run(&format!("cat {login}")).unwrap_err();
        let rename = helpers::rename("new", "old");
        let change = format!(
            "cd '{above}' && mkdir new && echo hi > new/file && \
             {rename} && rm -r old"
        );
        deep.run(&change).unwrap();
    }
}

/// With the home folder shared whole, a command can't clone a folder above
/// a key folder, nor the home, which would copy the key folder where it
/// can read it; it still clones a file.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_home_shared_whole_cant_clone_a_folder_above_a_key_folder() {
    let keys = Path::new(DEEP_KEYS);
    let Some(deep) = DeepHome::with(true, None, |home| {
        fs::create_dir_all(home.join(keys)).unwrap();
        fs::write(home.join(keys).join("login"), "the secret").unwrap();
    })
    .await
    else {
        return;
    };
    let above = format!("~/{}", keys.parent().unwrap().display());
    let copy = deep.home.with_file_name("copy");
    for from in [above, deep.home.display().to_string()] {
        let clone = helpers::clone(&from, copy.display());
        let refused = deep.run(&clone).unwrap_err();
        assert!(refused.contains("Operation not permitted"), "{refused}");
        assert!(!copy.exists(), "{from}");
    }

    deep.run(&helpers::clone("~/notes.txt", "~/notes-copy.txt"))
        .unwrap();
    let cloned = fs::read_to_string(deep.home.join("notes-copy.txt"));
    assert_eq!(cloned.unwrap(), "hi");
}

/// With the home folder not shared, a command can't clone the folder above
/// it, which would copy the home, and `lexebot`'s state beside it, where it
/// reads them.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_home_not_shared_cant_clone_the_folder_above_it() {
    let Some(deep) = DeepHome::new(false).await else {
        return;
    };
    let above = deep.home.parent().unwrap();
    let copy = above.with_file_name("copy");
    let clone = helpers::clone(above.display(), copy.display());
    let refused = deep.run(&clone).unwrap_err();
    assert!(refused.contains("Operation not permitted"), "{refused}");
    assert!(!copy.exists());
}

/// A command can't mount a volume, at an open path, where a drive from a
/// closed place would open, nor on a closed folder, where programs outside
/// the sandbox would read the volume's files in place of the folder's. The
/// mount names no volume, so outside the sandbox it fails too, but with
/// another error.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn commands_cant_mount_a_volume() {
    let agents = Path::new("Library/LaunchAgents");
    let Some(deep) = DeepHome::with(false, None, |home| {
        fs::create_dir_all(home.join(agents)).unwrap();
    })
    .await
    else {
        return;
    };
    let open = deep.home.with_file_name("open");
    fs::create_dir(&open).unwrap();

    for dir in [open, deep.home.join(agents)] {
        let mount = helpers::mount(dir.display());
        let failed = deep.run_outside(&mount).unwrap_err();
        assert!(failed.contains("Bad address"), "{failed}");
        let refused = deep.run(&mount).unwrap_err();
        assert!(refused.contains("Operation not permitted"), "{refused}");
    }
}

/// A command can't search a volume by name, which would find the names of
/// files in the folders it can't read. The search asks for no match, which
/// the system heeds only after the sandbox's check, so outside the sandbox
/// it ends before it reads anything.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn commands_cant_search_a_volume_by_name() {
    let Some(deep) = DeepHome::new(false).await else {
        return;
    };
    let search = helpers::search("~/");
    deep.run_outside(&search).unwrap();
    let refused = deep.run(&search).unwrap_err();
    assert!(refused.contains("Operation not permitted"), "{refused}");
}

/// A command can't attach a disk image, whose volume macOS would mount at
/// `/Volumes/<name>`. `hdiutil create` attaches an image for a moment to
/// format it, so it fails and leaves no image, while an image left blank is
/// still made.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn commands_cant_attach_a_disk_image() {
    let Some(deep) = DeepHome::new(false).await else {
        return;
    };
    let images = deep.home.with_file_name("images");
    fs::create_dir(&images).unwrap();
    let (formatted, blank) = (images.join("a.dmg"), images.join("b.dmg"));
    let (a, b) = (formatted.display(), blank.display());

    let create = format!("hdiutil create -size 1m -fs HFS+ {a}");
    deep.run(&create).unwrap_err();
    assert!(!formatted.exists());

    let create = format!("hdiutil create -size 1m -layout NONE {b}");
    deep.run(&create).unwrap();
    assert!(blank.exists());
}

/// A command can't open a disk's node, by which it could read or write an
/// image the user attached, wherever its volume is mounted. Outside the
/// sandbox the user opens such nodes, and Unix permissions refuse most
/// others with "Permission denied", though macOS refuses the boot disk's
/// with the sandbox's "Operation not permitted". So each node must be
/// refused with the latter.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn commands_cant_open_a_disk_node() {
    let Some(deep) = DeepHome::new(false).await else {
        return;
    };
    let open = "for node in /dev/rdisk*; do \
                (: < \"$node\") 2>&1 && echo \"$node: opened\"; done; true";
    let opened = deep.run(open).unwrap();
    assert!(!opened.is_empty());
    for line in opened.lines() {
        assert!(line.ends_with(": Operation not permitted"), "{opened}");
    }
}

/// A command can't reach the services that act on drives for any caller,
/// to mount, unmount or rename a volume, or to erase or partition a disk.
/// So `diskutil`, which needs them, fails at once, while outside the
/// sandbox it lists the disks.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn commands_cant_reach_the_disk_services() {
    let Some(deep) = DeepHome::new(false).await else {
        return;
    };
    deep.run_outside("diskutil list").unwrap();
    let refused = deep.run("diskutil list").unwrap_err();
    assert!(refused.contains("DiskManagement framework"), "{refused}");
}

/// A command can't reach the services by which apps act for it outside the
/// sandbox: the list of Services, the port of an app that performs them,
/// the pasteboard service and Universal Clipboard's, Shortcuts, and the
/// service that shows system alerts. Each name is only looked up, which
/// sends its service nothing, and outside the sandbox each is found.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn commands_cant_reach_services() {
    let Some(deep) = DeepHome::new(false).await else {
        return;
    };
    for name in [
        "com.apple.pbs.fetch_services",
        "com.apple.finder.ServiceProvider",
        "com.apple.pasteboard.1",
        "com.apple.coreservices.uauseractivitypasteboardclient.xpc",
        "com.apple.coreservices.uasharedpasteboardmanager.xpc",
        "com.apple.siri.VoiceShortcuts.xpc",
        "com.apple.UNCUserNotification",
    ] {
        let look_up = helpers::look_up(name);
        let found = deep.run_outside(&look_up);
        assert!(found.is_ok(), "{name}: {found:?}");
        let refused = deep.run(&look_up).unwrap_err();
        assert!(refused.contains("error 1100"), "{name}: {refused}");
    }
}

/// With the home folder shared whole, and `~/.local` an absolute link to a
/// folder of a drive not shared, a program in `~/.local/bin` is read, and
/// not changed.
#[tokio::test]
async fn a_home_shared_whole_reads_a_tool_behind_a_link() {
    let Some(deep) = DeepHome::linked(true, ".local", false).await else {
        return;
    };
    assert_eq!(deep.run("cat ~/.local/bin/tool").unwrap(), "a tool");
    deep.run("echo x >> ~/.local/bin/tool").unwrap_err();
}

/// With the home folder not shared, so that its links are gone, and
/// `~/.local` an absolute link to a folder of a drive not shared, a program
/// in `~/.local/bin` is still read, and not changed.
#[tokio::test]
async fn a_home_closed_reads_a_tool_behind_a_link() {
    let Some(deep) = DeepHome::linked(false, ".local", false).await else {
        return;
    };
    assert_eq!(deep.run("cat ~/.local/bin/tool").unwrap(), "a tool");
    deep.run("echo x >> ~/.local/bin/tool").unwrap_err();
}

/// A place that holds keys, two folders or more deep in the home folder.
#[cfg(target_os = "macos")]
const DEEP_KEYS: &str = "Library/Application Support/Google/Chrome";
#[cfg(not(target_os = "macos"))]
const DEEP_KEYS: &str = ".local/share/keyrings";

/// A folder of the home folder, and in it a place that holds keys.
#[cfg(target_os = "macos")]
const KEYS: (&str, &str) = ("Library", "Keychains");
#[cfg(not(target_os = "macos"))]
const KEYS: (&str, &str) = (".local", "share/keyrings");

mod helpers {
    use std::fmt::Display;

    /// A command that leaves a server listening on the unix socket at
    /// `socket`, or on the abstract one named `@<name>`, for ten seconds. It
    /// exits once the server listens.
    #[cfg(target_os = "linux")]
    pub(super) fn listen(socket: &str) -> String {
        format!(
            "python3 -I -c 'import os, socket, sys, time; \
             name = sys.argv[1]; \
             server = socket.socket(socket.AF_UNIX); \
             server.bind(\"\\0\" + name[1:] if name[0] == \"@\" else name); \
             server.listen(); \
             os.fork() and os._exit(0); \
             time.sleep(10)' \
             '{socket}' > /dev/null 2>&1"
        )
    }

    /// A command that connects to the unix socket at `socket`, or to the
    /// abstract one named `@<name>`. It fails with the call's error.
    pub(super) fn connect(socket: &str) -> String {
        format!(
            "python3 -I -c 'import socket, sys; \
             name = sys.argv[1]; \
             client = socket.socket(socket.AF_UNIX); \
             client.connect(\"\\0\" + name[1:] if name[0] == \"@\" else name)' \
             '{socket}'"
        )
    }

    /// A command that renames `from` to `to` by one `rename` call, as `mv`
    /// copies a folder it can't rename. It fails with the call's error.
    pub(super) fn rename(from: impl Display, to: impl Display) -> String {
        format!(
            "perl -e 'rename($ARGV[0], $ARGV[1]) or die \"$!\\n\"' \
             '{from}' '{to}'"
        )
    }

    /// A command that clones `from` to `to` by one `clonefile` call, as no
    /// shell tool clones a folder whole. It fails with the call's error.
    #[cfg(target_os = "macos")]
    pub(super) fn clone(from: impl Display, to: impl Display) -> String {
        format!(
            "python3 -I -c 'import ctypes, os, sys; \
             libc = ctypes.CDLL(None, use_errno=True); \
             paths = map(os.fsencode, sys.argv[1:]); \
             failed = libc.clonefile(*paths, 0); \
             sys.exit(failed and os.strerror(ctypes.get_errno()))' \
             '{from}' '{to}'"
        )
    }

    /// A command that mounts an APFS volume on `dir` by one `mount` call,
    /// which names no volume, so that it mounts nothing. It fails with the
    /// call's error.
    #[cfg(target_os = "macos")]
    pub(super) fn mount(dir: impl Display) -> String {
        format!(
            "python3 -I -c 'import ctypes, os, sys; \
             libc = ctypes.CDLL(None, use_errno=True); \
             dir = os.fsencode(sys.argv[1]); \
             failed = libc.mount(b\"apfs\", dir, 0, None); \
             sys.exit(failed and os.strerror(ctypes.get_errno()))' \
             '{dir}'"
        )
    }

    /// A command that searches the volume of `path` for files and folders
    /// whose names hold `notes` by one `searchfs` call, which asks for no
    /// match, so that it ends before it reads anything. It fails with the
    /// call's error. The call's block: the name to return and a buffer for
    /// it, no match, a second's limit, the name to match, given twice as
    /// the call reads both, and the attribute matched, the name.
    #[cfg(target_os = "macos")]
    pub(super) fn search(path: impl Display) -> String {
        format!(
            "python3 -I -c 'import ctypes, os, struct, sys; \
             libc = ctypes.CDLL(None, use_errno=True); \
             at, buf = ctypes.addressof, ctypes.create_string_buffer; \
             name = b\"notes\\0\"; \
             ref = struct.pack(\"IiI\", 12 + len(name), 8, len(name)); \
             params = buf(ref + name); \
             size = len(params) - 1; \
             attrs = struct.pack(\"HHIIIII\", 5, 0, 1, 0, 0, 0, 0); \
             names, out, state = buf(attrs), buf(1024), buf(1024); \
             block = buf(struct.pack(\"PPQQqiPQPQ\", at(names), at(out), \
             1024, 0, 1, 0, at(params), size, at(params), size) + attrs); \
             found = ctypes.c_ulong(); \
             path = os.fsencode(sys.argv[1]); \
             failed = libc.searchfs(path, block, ctypes.byref(found), \
             0x08000103, 15, state); \
             sys.exit(failed and os.strerror(ctypes.get_errno()))' \
             '{path}'"
        )
    }

    /// A command that looks up the Mach service `name` by one
    /// `bootstrap_look_up` call, which sends the service nothing. It fails
    /// with the call's error, 1100 ("not privileged") for a name the
    /// sandbox refuses.
    #[cfg(target_os = "macos")]
    pub(super) fn look_up(name: &str) -> String {
        format!(
            "python3 -I -c 'import ctypes, sys; \
             libc = ctypes.CDLL(None); \
             bootstrap = ctypes.c_uint.in_dll(libc, \"bootstrap_port\"); \
             port = ctypes.c_uint(); \
             failed = libc.bootstrap_look_up(bootstrap, \
             sys.argv[1].encode(), ctypes.byref(port)); \
             sys.exit(failed and \"error %d\" % failed)' \
             '{name}'"
        )
    }

    /// A launchd job labelled `label` that does nothing.
    #[cfg(target_os = "macos")]
    pub(super) fn plist(label: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <plist version=\"1.0\"><dict>\
             <key>Label</key><string>{label}</string>\
             <key>ProgramArguments</key>\
             <array><string>/usr/bin/true</string></array>\
             </dict></plist>\n"
        )
    }
}
