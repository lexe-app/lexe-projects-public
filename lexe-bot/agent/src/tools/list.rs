//! `list`: what a directory holds.

use async_trait::async_trait;
use lexe_bot_core::log::{Gate, Mode};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    computer::{ComputerError, EntryKind},
    tools::{Tool, ToolContext, ToolError, args, model_path, truncate},
};

/// How many entries are shown unless the model asks for more.
const DEFAULT_LIMIT: usize = 500;

pub struct ListTool;

#[derive(Deserialize)]
struct Input {
    path: Option<String>,
    limit: Option<f64>,
}

#[async_trait]
impl Tool for ListTool {
    fn name(&self) -> &str {
        "list"
    }

    fn description(&self) -> &str {
        "List directory contents. Returns entries sorted alphabetically, with \
         '/' suffix for directories. Includes dotfiles. Output is truncated \
         to 500 entries or 50KB (whichever is hit first)."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Directory to list (default: current \
                        directory)",
                },
                "limit": {
                    "type": "number",
                    "description": "Maximum number of entries to return \
                        (default: 500)",
                },
            },
        })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn needs_computer(&self) -> bool {
        true
    }

    fn snippet(&self) -> Option<&str> {
        Some("List directory contents")
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let Input { path: shown, limit } =
            args::read(self, &input).map_err(ToolError::Failed)?;
        let shown = shown.filter(|path| !path.is_empty());
        let shown = shown.as_deref().unwrap_or(".");
        // Models send numbers as floats; a count is whole.
        let limit =
            limit.map_or(DEFAULT_LIMIT, |limit| limit.max(1.0) as usize);

        let computer = cx.computer().await?;
        let mut entries = match computer.list(model_path(shown)).await {
            Ok(entries) => entries,
            Err(ComputerError::NotFound(_)) =>
                return Err(ToolError::Failed(format!(
                    "Path not found: {shown}"
                ))),
            Err(e) => return Err(e.into()),
        };
        if entries.is_empty() {
            return Ok("(empty directory)".to_owned());
        }
        entries.sort_by(|a, b| {
            let (a, b) = (&a.name, &b.name);
            a.to_lowercase()
                .cmp(&b.to_lowercase())
                .then_with(|| a.cmp(b))
        });

        let names = entries
            .iter()
            .take(limit)
            .map(|entry| match entry.kind {
                EntryKind::Dir => {
                    let name = &entry.name;
                    format!("{name}/")
                }
                _ => entry.name.clone(),
            })
            .collect::<Vec<_>>();
        // The entry limit already caps the lines.
        let kept =
            truncate::head(&names.join("\n"), usize::MAX, truncate::MAX_BYTES);
        let mut notes = Vec::new();
        if entries.len() > limit {
            let more = limit.saturating_mul(2);
            notes.push(format!(
                "{limit} entries limit reached. Use limit={more} for more"
            ));
        }
        if kept.cut_by.is_some() {
            notes.push(format!(
                "{} limit reached",
                truncate::size(truncate::MAX_BYTES)
            ));
        }
        Ok(match notes.is_empty() {
            true => kept.content,
            false => {
                let (content, notes) = (&kept.content, notes.join(". "));
                format!("{content}\n\n[{notes}]")
            }
        })
    }
}

#[cfg(test)]
mod test {
    use std::path::Path;

    use futures_executor::block_on;
    use lexe_bot_core::session::ComputerState;

    use super::*;
    use crate::{
        computer::Computer,
        test_utils::MemoryComputer,
        tools::test::{failure, run},
    };

    #[test]
    fn a_directory_is_listed_in_order() {
        let computer = MemoryComputer::new(ComputerState::Ready);
        for file in ["/h/b.txt", "/h/A.txt", "/h/src/main.rs", "/h/.env"] {
            block_on(computer.write(Path::new(file), b"")).unwrap();
        }
        let list = |input| run(&ListTool, &computer, input).0;
        let all = list(json!({ "path": "/h" }));
        assert_eq!(all.unwrap(), ".env\nA.txt\nb.txt\nsrc/");
        let some = list(json!({ "path": "/h", "limit": 2 }));
        assert_eq!(
            some.unwrap(),
            ".env\nA.txt\n\n[2 entries limit reached. Use limit=4 for more]"
        );
        let missing = list(json!({ "path": "/nowhere" }));
        assert_eq!(failure(missing), "Path not found: /nowhere");
    }
}
