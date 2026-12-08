//! A `request_folder` call, by which the agent asks the user to share a
//! folder of a machine home's computer, as its card shows it.

use lexe_bot_core::{folders, text};
use serde::Deserialize;

use crate::tool_title;

/// The tool by which the agent asks the user to share a folder.
pub(crate) const REQUEST_FOLDER: &str = "request_folder";

/// What a call asks for.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Asked {
    /// The folder, as the call gives it.
    pub path: String,
    /// Whether it asks to change the folder, not only to read it.
    pub change: bool,
    /// What the agent says it needs the folder for, as a tool's title shows
    /// a detail.
    pub why: Option<String>,
}

#[derive(Deserialize)]
struct Input {
    path: String,
    access: String,
    why: Option<String>,
}

impl Asked {
    /// What a call with `input` asks for, if its path is absolute or from
    /// `~`, with nothing in it that could make it read as another.
    pub(crate) fn parse(input: &str) -> Option<Self> {
        let Input { path, access, why } = serde_json::from_str(input).ok()?;
        let change = match access.as_str() {
            "read" => false,
            "change" => true,
            _ => return None,
        };
        let plain =
            path.starts_with('/') || path == "~" || path.starts_with("~/");
        let misleads = |c: char| c.is_control() || text::misleads(c);
        if !plain || path.chars().any(misleads) {
            return None;
        }
        let why = why
            .map(|why| tool_title::clipped(&why))
            .filter(|why| !why.is_empty());
        Some(Self { path, change, why })
    }

    /// The command that shares the folder on the computer, as asked.
    pub(crate) fn command(&self) -> String {
        folders::share_command(&self.path, self.change)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::view::ToolTitle;

    fn input(path: &str, access: &str, why: Option<&str>) -> String {
        let input = serde_json::json!({
            "path": path,
            "access": access,
            "why": why,
        });
        input.to_string()
    }

    /// A call's folder shows as it is given, and the command shares it to
    /// the access asked, the folder one shell word whatever its name.
    #[test]
    fn a_request_shows_the_command_that_shares_it() {
        let cases = [
            ("~/docs", "read", "~/docs --read-only"),
            ("~/a; touch x", "change", "~/'a; touch x'"),
            ("~/$(id)", "change", "~/'$(id)'"),
            ("~/it's", "change", r"~/'it'\''s'"),
            ("~/say \"hi\"", "change", r#"~/'say "hi"'"#),
            ("~/a b", "read", "~/'a b' --read-only"),
            ("~/-rf", "change", "~/-rf"),
        ];
        for (path, access, args) in cases {
            let asked = Asked::parse(&input(path, access, None)).unwrap();
            assert_eq!(asked.path, path);
            assert_eq!(asked.change, access == "change");
            let command = format!("lexebot folders add {args}");
            assert_eq!(asked.command(), command, "{path}");
        }
    }

    /// A call's `why` shows on one line, cut; a call whose folder could
    /// read as another, or whose access is unknown, has no card.
    #[test]
    fn a_request_shows_only_what_reads_as_it_is() {
        let why = |why: &str| {
            let input = input("~/docs", "read", Some(why));
            Asked::parse(&input).unwrap().why
        };
        let said = why("To read\nthe notes  you wrote");
        assert_eq!(said.as_deref(), Some("To read the notes you wrote"));
        let max = ToolTitle::MAX_DETAIL_CHARS;
        let cut = format!("{}…", "a".repeat(max - 1));
        assert_eq!(why(&"a".repeat(max + 1)), Some(cut));
        assert_eq!(why(" "), None);

        let refused =
            ["docs", "-rf", "~root", "~/do\ncs", "/docs\u{202E}txt.exe"];
        for path in refused {
            let input = input(path, "read", None);
            assert_eq!(Asked::parse(&input), None, "{path}");
        }
        assert_eq!(Asked::parse(&input("~/docs", "write", None)), None);
        assert_eq!(Asked::parse(r#"{"path": "~/docs"}"#), None);
    }
}
