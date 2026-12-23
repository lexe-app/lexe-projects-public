//! `request_folder`: the agent asks the user to share a folder of this
//! computer. Only the user shares one, on the computer itself, so an
//! approval shares nothing: the approved call reads the list, and the home
//! approves a waiting call itself once the list shares what it asks.

use std::{
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use async_trait::async_trait;
use lexe_bot_agent::{
    computer::{self, local::reach::Reach},
    tools::{Tool, ToolContext, ToolError, args},
};
use lexe_bot_core::{
    folders,
    ids::ChatId,
    log::{Gate, GateReason, Mode, Payload, Request, model::Model},
    text,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Access, Folders};

/// Asks the user to share a folder of this computer.
pub(crate) struct RequestFolder(pub Arc<Folders>);

#[derive(Deserialize)]
struct Input {
    path: String,
    access: String,
}

/// What a call that can ask asks for.
struct Asked {
    /// The folder's plain path, as the call gives it.
    path: String,
    /// Its real path. A call can't ask for a link, so it is the plain path.
    real: PathBuf,
    access: Access,
}

impl RequestFolder {
    pub(crate) const NAME: &str = "request_folder";
    const DESCRIPTION: &str = "Ask the user to share a folder of this \
        computer with you. Use it when the task needs a folder that is not \
        in <folders>, or needs to change one shared to read only. The user \
        decides on the computer itself, and the call waits until then. Ask \
        for the folder the task needs, not for a parent of it.";

    /// What a call with `input` asks for, if it asks: it can, and the list
    /// doesn't share the folder to that access yet.
    fn asking(&self, input: &Value) -> Option<Asked> {
        let input = Input::deserialize(input).ok()?;
        let asked = Asked::of(&self.0, input).ok()?;
        (!asked.shared(&self.0)).then_some(asked)
    }
}

#[async_trait]
impl Tool for RequestFolder {
    fn name(&self) -> &str {
        Self::NAME
    }

    fn description(&self) -> &str {
        Self::DESCRIPTION
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "The folder's plain path, absolute or \
                                    from ~, with no .. in it.",
                },
                "access": {
                    "type": "string",
                    "enum": ["read", "change"],
                    "description": "\"read\" to read its files, \"change\" \
                                    to also add to and change them.",
                },
                "why": {
                    "type": "string",
                    "description": "One short sentence the user will read: \
                                    what you need it for.",
                },
            },
            "required": ["path", "access"],
        })
    }

    /// The card asks in every mode.
    fn gate(&self, _: Mode, input: &Value) -> Option<Gate> {
        self.asking(input).map(|_| Gate::Approval)
    }

    fn gate_reason(&self, _: Mode, input: &Value) -> Option<GateReason> {
        let asked = self.asking(input)?;
        match Folders::guarded(&self.0.home, &asked.real) {
            true => Some(GateReason::ShareGuarded),
            false => Some(GateReason::Share),
        }
    }

    fn snippet(&self) -> Option<&str> {
        Some("Ask the user to share a folder of this computer")
    }

    /// An approved call answers whether the list shares the folder now; one
    /// that didn't ask, that it does already.
    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let input =
            args::read::<Input>(self, &input).map_err(ToolError::Failed)?;
        let asked = Asked::of(&self.0, input).map_err(ToolError::Failed)?;
        let path = &asked.path;
        match (asked.shared(&self.0), cx.bound().is_some()) {
            (true, true) => {
                let access = asked.access();
                Ok(format!("The user shares {path} with you now, to {access}."))
            }
            (true, false) => Err(ToolError::Failed(format!(
                "The user shares {path} with you already."
            ))),
            (false, _) => Err(ToolError::Failed(asked.unshared())),
        }
    }
}

impl Asked {
    /// What a call with `input` asks for, or why it can't ask: its path
    /// isn't plain, isn't the folder's real path, or is one that `lexebot
    /// folders add` refuses.
    fn of(folders: &Folders, input: Input) -> Result<Self, String> {
        let Input { path, access } = input;
        let access = match access.as_str() {
            "read" => Access::Read,
            "change" => Access::Change,
            _ => return Err(helpers::NOT_ACCESS.to_owned()),
        };
        let plain =
            helpers::plain(&folders.home, &path).ok_or(helpers::NOT_PLAIN)?;
        let real = plain
            .canonicalize()
            .map_err(|_| format!("{path} isn't an existing folder"))?;
        // Only a folder is shared, so a file's refusal names its folder, or
        // why that folder can't be shared either.
        if real.is_file()
            && let Some(folder) = real.parent()
        {
            return Err(folders.refusal(folder, access).unwrap_or_else(|| {
                let folder = super::helpers::escaped(folder);
                format!(
                    "{path} is a file: ask for the folder it is in, {folder}."
                )
            }));
        }
        if real != plain {
            let real = real.display();
            return Err(format!(
                "{path} is a link to {real}: ask for that folder itself."
            ));
        }
        if let Some(why) = folders.refusal(&real, access) {
            return Err(why);
        }
        Ok(Self { path, real, access })
    }

    /// Whether `folders` shares the folder to the access asked, or more.
    fn shared(&self, folders: &Folders) -> bool {
        Reach::from(self.access) <= folders.reach(&self.real)
    }

    /// What the access asked lets the agent do, in words.
    fn access(&self) -> &'static str {
        match self.access {
            Access::Read => "read",
            Access::Change => "read and change",
        }
    }

    /// What an approved call answers while the list doesn't share the
    /// folder: how the user shares it.
    fn unshared(&self) -> String {
        let path = &self.path;
        let change = self.access == Access::Change;
        let command = folders::share_command(path, change);
        format!(
            "{path} isn't shared yet. The user shares it on the computer \
             itself, by running this there: {command}; nothing else can."
        )
    }
}

/// The approval the home writes for `chat`, as its own request, if the chat
/// waits at a `request_folder` call whose folder `folders` now shares to
/// the access it asks. It follows from the log and the list alone, so a
/// home that restarts while a chat waits still writes it.
pub(crate) fn approval(
    model: &Model,
    chat: ChatId,
    folders: &Folders,
) -> Option<Request> {
    let head = model.node(&model.chat(&chat)?.head?)?;
    let Payload::ToolCall {
        name,
        input,
        gate: Some(Gate::Approval),
        ..
    } = &head.node.payload
    else {
        return None;
    };
    if name != RequestFolder::NAME {
        return None;
    }
    let input = serde_json::from_str::<Value>(input).ok()?;
    let input = Input::deserialize(&input).ok()?;
    let asked = Asked::of(folders, input).ok()?;
    asked.shared(folders).then_some(Request::Approve {
        call: head.node.id,
        allow: true,
        sig: None,
    })
}

mod helpers {
    use super::*;

    pub(super) const NOT_ACCESS: &str =
        "Invalid arguments: access is \"read\" or \"change\"";

    pub(super) const NOT_PLAIN: &str = "Give the folder's plain path: \
        absolute or from ~, with no .. and no control characters in it.";

    /// The path that `path` stands for, `~` the home folder at `home`, if it
    /// is plain: absolute or from `~`, with no `..` in it, nor a char that
    /// could make it read as another path on its card.
    pub(super) fn plain(home: &Path, path: &str) -> Option<PathBuf> {
        let mut components = Path::new(path).components();
        let dotted = components.any(|c| c == Component::ParentDir);
        let misleads = |c: char| c.is_control() || text::misleads(c);
        if dotted || path.chars().any(misleads) {
            return None;
        }
        match computer::in_home(Path::new(path)) {
            Some(rest) => Some(home.join(rest)),
            None => path.starts_with('/').then(|| PathBuf::from(path)),
        }
    }
}

#[cfg(test)]
mod test {
    use std::{fs, os::unix::fs::symlink};

    use lexe_bot_agent::test_utils::{MemoryComputer, RecordingSink};
    use lexe_bot_core::{ids::NodeId, session::ComputerState};
    use lexe_byte_array::ByteArray;

    use super::{super::test as folders, *};

    /// Runs a call with `input`, approved if `approved`.
    async fn run(
        tool: &RequestFolder,
        input: Value,
        approved: bool,
    ) -> Result<String, String> {
        let computer = MemoryComputer::new(ComputerState::Ready);
        let mut sink = RecordingSink::default();
        let item = NodeId::from_array([1; 16]);
        let cx = ToolContext::new(&computer, &mut sink, item);
        let mut cx = match approved {
            true => cx.with_bound(Value::Null),
            false => cx,
        };
        tool.run(input, &mut cx).await.map_err(|e| e.to_string())
    }

    fn input(path: &str, access: &str) -> Value {
        json!({ "path": path, "access": access, "why": "To read the notes." })
    }

    /// A call asks only for a plain path to a folder that can be shared and
    /// isn't to that access yet, and refuses the rest before asking: outside
    /// the home folder, one that holds it, and one to read only, which the
    /// agent reads already.
    #[tokio::test]
    async fn a_call_asks_only_for_what_can_be_shared() {
        let temp = tempfile::tempdir().unwrap();
        let machine = folders::machine(temp.path());
        let home = &machine.home;
        let outside = temp.path().canonicalize().unwrap();
        let beside = outside.join("beside");
        fs::create_dir(&beside).unwrap();
        fs::create_dir_all(home.join("docs/old")).unwrap();
        fs::create_dir(home.join(".ssh")).unwrap();
        symlink(home.join("docs"), home.join("papers")).unwrap();
        let shared = vec![folders::share(&home.join("docs"), Access::Read)];
        let tool = RequestFolder(Arc::new(folders::folders(&machine, shared)));
        let gated = |input: &Value| {
            let gate = tool.gate(Mode::Auto, input);
            (gate, tool.gate_reason(Mode::Auto, input))
        };

        // A folder not shared asks in every mode, and a guarded one says so.
        let asks = (Some(Gate::Approval), Some(GateReason::Share));
        for mode in [Mode::Auto, Mode::Ask] {
            assert_eq!(tool.gate(mode, &input("~/docs", "change")), asks.0);
        }
        assert_eq!(gated(&input("~/docs", "change")), asks);
        let absolute = home.join("docs").display().to_string();
        assert_eq!(gated(&input(&absolute, "change")), asks);
        let guarded = (Some(Gate::Approval), Some(GateReason::ShareGuarded));
        assert_eq!(gated(&input("~/.ssh", "read")), guarded);
        let beside = beside.display().to_string();
        assert_eq!(gated(&input(&beside, "change")), asks);

        // The rest neither asks nor runs.
        let outside = outside.display().to_string();
        let state_dir = machine.state_dir.display().to_string();
        let plain = helpers::NOT_PLAIN.to_owned();
        let link = format!(
            "~/papers is a link to {absolute}: ask for that folder itself."
        );
        let own = format!("{state_dir} is lexebot's own, never shared");
        let holds = format!(
            "{outside} holds {}, so it is never shared whole",
            home.display()
        );
        let open = format!("{beside} is already open to the agent to read");
        let already = "The user shares ~/docs/old with you already.";
        let refused = [
            ("~/docs/../.ssh", plain.clone()),
            ("docs", plain.clone()),
            ("~root/docs", plain.clone()),
            ("~/do\ncs", plain.clone()),
            ("~/docs\u{202E}", plain),
            ("~/nowhere", "~/nowhere isn't an existing folder".to_owned()),
            ("~/papers", link),
            (&state_dir, own),
            (&outside, holds),
            (&beside, open),
            ("~/docs/old", already.to_owned()),
        ];
        for (path, why) in refused {
            let input = input(path, "read");
            assert_eq!(gated(&input), (None, None), "{path}");
            assert_eq!(run(&tool, input, false).await, Err(why), "{path}");
        }
        let input = json!({ "path": "~/docs", "access": "write" });
        assert_eq!(gated(&input), (None, None));
        let refused = Err(helpers::NOT_ACCESS.to_owned());
        assert_eq!(run(&tool, input, false).await, refused);
    }

    /// A call that gives a file is refused with the folder it is in, which
    /// then asks as any folder does, or with why that folder can't be
    /// shared either. A missing path and a folder are as before.
    #[tokio::test]
    async fn a_file_names_its_folder() {
        let temp = tempfile::tempdir().unwrap();
        let machine = folders::machine(temp.path());
        let (home, state_dir) = (&machine.home, &machine.state_dir);
        let outside = temp.path().canonicalize().unwrap();
        for dir in ["notes", "docs", ".ssh"] {
            fs::create_dir(home.join(dir)).unwrap();
        }
        let (own, open) = (state_dir.join("c"), outside.join("d"));
        let files = ["notes/a", "docs/b", ".ssh/key"].map(|f| home.join(f));
        for file in files.iter().chain([&own, &open]) {
            fs::write(file, "x").unwrap();
        }
        symlink(home.join("docs/b"), home.join("notes/to-b")).unwrap();
        let shared = vec![folders::share(&home.join("docs"), Access::Read)];
        let tool = RequestFolder(Arc::new(folders::folders(&machine, shared)));
        let gated = |input: &Value| {
            let gate = tool.gate(Mode::Auto, input);
            (gate, tool.gate_reason(Mode::Auto, input))
        };

        // Not shared, shared to read only, guarded, and reached by a link:
        // the file names its folder, which then asks.
        let cases = [
            ("~/notes/a", "read", "notes", GateReason::Share),
            ("~/docs/b", "change", "docs", GateReason::Share),
            ("~/.ssh/key", "read", ".ssh", GateReason::ShareGuarded),
            ("~/notes/to-b", "change", "docs", GateReason::Share),
        ];
        for (file, access, dir, reason) in cases {
            let call = input(file, access);
            assert_eq!(gated(&call), (None, None), "{file}");
            let folder = home.join(dir).display().to_string();
            let why = format!(
                "{file} is a file: ask for the folder it is in, {folder}."
            );
            assert_eq!(run(&tool, call, false).await, Err(why));
            let asks = (Some(Gate::Approval), Some(reason));
            assert_eq!(gated(&input(&folder, access)), asks, "{folder}");
        }

        // A file in a folder that can't be shared says why.
        let (state_dir, outside) = (state_dir.display(), outside.display());
        let holds = format!(
            "{outside} holds {}, so it is never shared whole",
            home.display()
        );
        let refused = [
            (own, format!("{state_dir} is lexebot's own, never shared")),
            (open, holds),
        ];
        for (file, why) in refused {
            let call = input(&file.display().to_string(), "read");
            assert_eq!(gated(&call), (None, None), "{why}");
            assert_eq!(run(&tool, call, false).await, Err(why));
        }

        // A missing path and a folder, as before.
        let missing = "~/notes/gone isn't an existing folder".to_owned();
        let call = input("~/notes/gone", "read");
        assert_eq!(run(&tool, call, false).await, Err(missing));
        let asks = (Some(Gate::Approval), Some(GateReason::Share));
        assert_eq!(gated(&input("~/notes", "read")), asks);
    }

    /// An approval shares nothing: the call says how the user shares the
    /// folder until the list shares it.
    #[tokio::test]
    async fn an_approval_shares_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let machine = folders::machine(temp.path());
        fs::create_dir(machine.home.join("docs")).unwrap();
        let tool = RequestFolder(Arc::new(folders::folders(&machine, vec![])));

        let unshared = "~/docs isn't shared yet. The user shares it on the \
            computer itself, by running this there: lexebot folders add \
            ~/docs --read-only; nothing else can.";
        let read = input("~/docs", "read");
        assert_eq!(run(&tool, read.clone(), true).await, Err(unshared.into()));

        tool.0
            .share(&machine.home.join("docs"), Access::Read)
            .unwrap();
        let shared = "The user shares ~/docs with you now, to read.";
        assert_eq!(run(&tool, read, true).await, Ok(shared.to_owned()));
        let unshared = "~/docs isn't shared yet. The user shares it on the \
            computer itself, by running this there: lexebot folders add \
            ~/docs; nothing else can.";
        let change = input("~/docs", "change");
        assert_eq!(run(&tool, change, true).await, Err(unshared.into()));
    }

    /// The command an approved call answers holds the folder as one shell
    /// word, whatever its name, and no path can start with `-`.
    #[tokio::test]
    async fn the_answer_quotes_the_folder() {
        let temp = tempfile::tempdir().unwrap();
        let machine = folders::machine(temp.path());
        let tool = RequestFolder(Arc::new(folders::folders(&machine, vec![])));
        let cases = [
            ("a; touch x", "~/'a; touch x'"),
            ("$(id)", "~/'$(id)'"),
            ("it's", r"~/'it'\''s'"),
            ("say \"hi\"", r#"~/'say "hi"'"#),
            ("a b", "~/'a b'"),
            ("-rf", "~/-rf"),
        ];
        for (name, word) in cases {
            fs::create_dir(machine.home.join(name)).unwrap();
            let input = input(&format!("~/{name}"), "change");
            let answer = run(&tool, input, true).await.unwrap_err();
            let command = format!("there: lexebot folders add {word}; nothing");
            assert!(answer.contains(&command), "{answer}");
        }

        let input = input("-rf", "change");
        let refused = Err(helpers::NOT_PLAIN.to_owned());
        assert_eq!(run(&tool, input, true).await, refused);
    }
}
