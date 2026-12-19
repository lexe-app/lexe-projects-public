//! Sharing a folder that the user names on the terminal, by `lexebot
//! folders add` or when `lexebot login` asks at its end. Both warn alike
//! and refuse in the words of [`Folders::refusal`]. Add warns first, and
//! the service refuses after; login refuses first, so it warns only of a
//! folder it would share.

use std::path::{self, Path, PathBuf};

use super::{Access, Folders, GUARDED_WARNING, OWN, Share, helpers};
use crate::sandbox::{self, Machine};

/// Where `lexebot` asks its user: the terminal, or a test's script.
pub(crate) trait Asker {
    /// Whether a person may answer: stdin and stdout are a terminal.
    fn terminal(&self) -> bool;
    /// Shows `line`.
    fn say(&mut self, line: &str);
    /// Asks `prompt`, and returns the line typed, trimmed.
    fn ask(&mut self, prompt: &str) -> anyhow::Result<String>;
}

/// A folder that the user named, by its real path, with the warnings they
/// read before it is shared.
pub(crate) struct Named {
    pub real: PathBuf,
    warnings: Vec<String>,
}

impl Named {
    /// The folder at `dir`, warned of as in the user's home folder at
    /// `home`. Refused, in words, unless it is an existing folder.
    pub fn new(home: &Path, dir: &Path) -> Result<Self, String> {
        let path = path::absolute(dir).map_err(|e| e.to_string())?;
        let shown = helpers::escaped(&path);
        let Ok(real) = path.canonicalize() else {
            return Err(format!("{shown} isn't an existing folder"));
        };
        let mut warnings = Vec::new();
        if path.ancestors().any(Path::is_symlink) {
            let real = helpers::escaped(&real);
            warnings.push(format!("{shown} is a link to {real}."));
        }
        if Folders::guarded(home, &real) {
            warnings.push(GUARDED_WARNING.to_owned());
        }
        Ok(Self { real, warnings })
    }

    /// Its real path as shown, on one line, control characters escaped.
    pub fn shown(&self) -> String {
        helpers::escaped(&self.real)
    }

    /// Whether the user shares it: at once without a warning, else only
    /// once they read the warnings and type `y`.
    pub fn confirmed(&self, asker: &mut impl Asker) -> anyhow::Result<bool> {
        if self.warnings.is_empty() {
            return Ok(true);
        }
        for warning in &self.warnings {
            asker.say(warning);
        }
        let real = self.shown();
        let asked =
            asker.ask(&format!("Share {real} with the agent? [y/N] "))?;
        Ok(asked == "y")
    }
}

/// What `lexebot login` asks at its end, on `machine`. If the list of
/// shared folders was there before the login began (`listed`), as it may
/// be for a login that resumes, nothing. Without a terminal, it says how
/// to share a folder; else it asks as [`offer`] does. The service hasn't
/// started, so this writes the list that it starts from.
pub(crate) fn after_login(
    machine: &Machine,
    listed: bool,
    asker: &mut impl Asker,
) -> anyhow::Result<()> {
    if listed {
        return Ok(());
    }
    if !asker.terminal() {
        asker.say(&format!(
            "The agent works in ~/{OWN}. Share more with: lexebot folders \
             add <dir>"
        ));
        return Ok(());
    }
    let shared = Folders::read(machine)?;
    let protected = sandbox::protected(machine);
    let folders = Folders::new(machine, protected, shared, false)?;
    offer(&folders, asker)
}

/// Asks what else to share with the agent, one folder at a time, until the
/// user types nothing. After a folder refused, or not shared on a warning,
/// it asks again.
fn offer(folders: &Folders, asker: &mut impl Asker) -> anyhow::Result<()> {
    asker.say(&format!(
        "The agent works in ~/{OWN}. Share another folder with it?"
    ));
    let mut prompt = "Folder (Enter to skip): ";
    loop {
        let typed = asker.ask(prompt)?;
        if typed.is_empty() {
            return Ok(());
        }
        match share(folders, &typed, asker)? {
            Ok(share) => {
                let path = share.shown(&folders.home);
                let access = share.access.shown();
                asker.say(&format!("Shared {path}, to {access}."));
                prompt = "Another folder (Enter to finish): ";
            }
            Err(why) => asker.say(&why),
        }
    }
}

/// Shares the folder that the user `typed`, `~` for the home folder, to
/// what they say the agent may do there, unless it is refused in words.
fn share(
    folders: &Folders,
    typed: &str,
    asker: &mut impl Asker,
) -> anyhow::Result<Result<Share, String>> {
    let home = &folders.home;
    let dir = match typed.strip_prefix("~/") {
        Some(rel) => home.join(rel),
        None if typed == "~" => home.clone(),
        None => PathBuf::from(typed),
    };
    let named = match Named::new(home, &dir) {
        Ok(named) => named,
        Err(why) => return Ok(Err(why)),
    };
    // What `Folders::share` would refuse whatever the access, refused before
    // asking more: a folder that can't be shared to change can't be to read
    // either.
    if let Some(why) = folders.refusal(&named.real, Access::Change) {
        return Ok(Err(why));
    }
    if !named.confirmed(asker)? {
        return Ok(Err("Not shared.".to_owned()));
    }

    let change = asker.ask("May the agent change files there? [Y/n] ")?;
    let access = match change.to_lowercase().as_str() {
        "n" | "no" => Access::Read,
        _ => Access::Change,
    };
    Ok(folders.share(&named.real, access))
}

#[cfg(test)]
mod test {
    use std::{collections::VecDeque, fs, os::unix::fs::symlink};

    use super::{
        super::test::{folders, machine},
        *,
    };
    use crate::start::MachineFiles;

    /// A person at a terminal, or none, who types `typed` in turn, and what
    /// they were told and asked, in order.
    struct Script {
        terminal: bool,
        typed: VecDeque<&'static str>,
        shown: Vec<String>,
    }

    impl Script {
        fn new(terminal: bool, typed: &[&'static str]) -> Self {
            Self {
                terminal,
                typed: typed.iter().copied().collect(),
                shown: Vec::new(),
            }
        }
    }

    impl Asker for Script {
        fn terminal(&self) -> bool {
            self.terminal
        }

        fn say(&mut self, line: &str) {
            self.shown.push(line.to_owned());
        }

        fn ask(&mut self, prompt: &str) -> anyhow::Result<String> {
            let typed = self.typed.pop_front().expect("An answer");
            self.shown.push(format!("{prompt}{typed}"));
            Ok(typed.to_owned())
        }
    }

    /// A machine whose home folder and state directory are in `temp`, with
    /// no other roots, so that nothing outside `temp` is reached.
    fn sealed(temp: &Path) -> Machine {
        Machine {
            drives: Vec::new(),
            tmux: Vec::new(),
            programs: Vec::new(),
            ..machine(temp)
        }
    }

    /// The user shares one folder to change and one to read. A missing
    /// folder is refused, a guarded one isn't shared without a `y`, and
    /// each is asked again. Enter ends it, and the list holds the two.
    #[test]
    fn shares_what_the_user_names() {
        let temp = tempfile::tempdir().unwrap();
        let machine = sealed(temp.path());
        let home = &machine.home;
        for dir in ["code", "notes", ".ssh"] {
            fs::create_dir(home.join(dir)).unwrap();
        }
        let folders = folders(&machine, Vec::new());
        let typed =
            ["~/code", "", "~/missing", "~/.ssh", "", "~/notes", "n", ""];
        let mut script = Script::new(true, &typed);

        offer(&folders, &mut script).unwrap();
        let missing = home.join("missing");
        let ssh = home.join(".ssh");
        let shown = [
            "The agent works in ~/lexebot. Share another folder with it?"
                .to_owned(),
            "Folder (Enter to skip): ~/code".to_owned(),
            "May the agent change files there? [Y/n] ".to_owned(),
            "Shared ~/code, to read and change.".to_owned(),
            "Another folder (Enter to finish): ~/missing".to_owned(),
            format!("{} isn't an existing folder", missing.display()),
            "Another folder (Enter to finish): ~/.ssh".to_owned(),
            GUARDED_WARNING.to_owned(),
            format!("Share {} with the agent? [y/N] ", ssh.display()),
            "Not shared.".to_owned(),
            "Another folder (Enter to finish): ~/notes".to_owned(),
            "May the agent change files there? [Y/n] n".to_owned(),
            "Shared ~/notes, to read only.".to_owned(),
            "Another folder (Enter to finish): ".to_owned(),
        ];
        assert_eq!(script.shown, shown);
        assert!(script.typed.is_empty());
        let shared = [
            Share {
                path: home.join("code"),
                access: Access::Change,
            },
            Share {
                path: home.join("notes"),
                access: Access::Read,
            },
        ];
        assert_eq!(Folders::read(&machine).unwrap(), shared);
    }

    /// A link to a folder whose real path holds a newline, and one to a
    /// folder whose real path holds a tab, each show on one line: in the
    /// warning, the prompt, which `folders add` shows too, and the line
    /// that says it is shared.
    #[test]
    fn a_path_shows_on_one_line() {
        let temp = tempfile::tempdir().unwrap();
        let machine = sealed(temp.path());
        let home = &machine.home;
        for (link, dir) in [("lined", "a\nb"), ("tabbed", "c\td")] {
            fs::create_dir(home.join(dir)).unwrap();
            symlink(home.join(dir), home.join(link)).unwrap();
        }
        let folders = folders(&machine, Vec::new());
        let typed = ["~/lined", "y", "", "~/tabbed", "y", "", ""];
        let mut script = Script::new(true, &typed);

        offer(&folders, &mut script).unwrap();
        let home = home.display();
        let shown = [
            "The agent works in ~/lexebot. Share another folder with it?"
                .to_owned(),
            "Folder (Enter to skip): ~/lined".to_owned(),
            format!("{home}/lined is a link to {home}/a\\nb."),
            format!("Share {home}/a\\nb with the agent? [y/N] y"),
            "May the agent change files there? [Y/n] ".to_owned(),
            "Shared ~/a\\nb, to read and change.".to_owned(),
            "Another folder (Enter to finish): ~/tabbed".to_owned(),
            format!("{home}/tabbed is a link to {home}/c\\td."),
            format!("Share {home}/c\\td with the agent? [y/N] y"),
            "May the agent change files there? [Y/n] ".to_owned(),
            "Shared ~/c\\td, to read and change.".to_owned(),
            "Another folder (Enter to finish): ".to_owned(),
        ];
        assert_eq!(script.shown, shown);
    }

    /// Without a terminal, login says how to share a folder, and asks
    /// nothing.
    #[test]
    fn without_a_terminal_says_how_to_share() {
        let temp = tempfile::tempdir().unwrap();
        let machine = sealed(temp.path());
        let mut script = Script::new(false, &[]);

        after_login(&machine, false, &mut script).unwrap();
        let line = "The agent works in ~/lexebot. Share more with: \
                    lexebot folders add <dir>";
        assert_eq!(script.shown, [line]);
    }

    /// A login that found the list there, as one that resumes may, asks
    /// nothing and changes nothing.
    #[test]
    fn a_resumed_login_asks_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let machine = sealed(temp.path());
        let list = machine.state_dir.join(MachineFiles::FOLDERS);
        Folders::create_empty(&machine.state_dir).unwrap();
        let written = fs::read(&list).unwrap();
        let mut script = Script::new(true, &[]);

        after_login(&machine, true, &mut script).unwrap();
        assert!(script.shown.is_empty());
        assert_eq!(fs::read(&list).unwrap(), written);
    }
}
