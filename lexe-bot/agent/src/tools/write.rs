//! `write`: a whole file, created or replaced.

use async_trait::async_trait;
use lexe_bot_core::log::{Gate, Mode};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::tools::{Tool, ToolContext, ToolError, args, changes, model_path};

pub struct WriteTool;

#[derive(Deserialize)]
struct Input {
    path: String,
    content: String,
}

#[async_trait]
impl Tool for WriteTool {
    fn name(&self) -> &str {
        "write"
    }

    fn description(&self) -> &str {
        "Write content to a file. Creates the file if it doesn't exist, \
         overwrites if it does. Automatically creates parent directories."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path to the file to write (relative or \
                        absolute)",
                },
                "content": {
                    "type": "string",
                    "description": "Content to write to the file",
                },
            },
            "required": ["path", "content"],
        })
    }

    fn gate(&self, mode: Mode, _: &Value) -> Option<Gate> {
        changes(mode)
    }

    fn needs_computer(&self) -> bool {
        true
    }

    fn snippet(&self) -> Option<&str> {
        Some("Create or overwrite files")
    }

    fn guidelines(&self) -> &[&str] {
        &["Use write only for new files or complete rewrites."]
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let Input {
            path: shown,
            content,
        } = args::read(self, &input).map_err(ToolError::Failed)?;
        let computer = cx.computer().await?;
        computer
            .write(model_path(&shown), content.as_bytes())
            .await?;
        Ok(format!("Successfully wrote to {shown}"))
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::session::ComputerState;

    use super::*;
    use crate::{test_utils::MemoryComputer, tools::test::run};

    #[test]
    fn a_file_is_written() {
        let computer = MemoryComputer::new(ComputerState::Ready);
        let input = json!({ "path": "~/docs/a.md", "content": "# Hi" });
        let (result, _) = run(&WriteTool, &computer, input);
        assert_eq!(result.unwrap(), "Successfully wrote to ~/docs/a.md");
        assert_eq!(computer.file("docs/a.md").unwrap(), b"# Hi");
    }
}
