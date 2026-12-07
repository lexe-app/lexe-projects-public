//! `shell` with `secrets`: the agent crate's `shell`, which sets the user's
//! secrets that a call names in that one command's environment, each under
//! its name in capitals with underscores. The value is kept out of the chat
//! and the log, as the home scrubs the command's output, but the command
//! could still print it changed, or send it.

use std::sync::Arc;

use async_trait::async_trait;
use lexe_bot_agent::{
    computer::Computer,
    tools::{Tool, ToolContext, ToolError, shell::ShellTool},
};
use lexe_bot_core::{
    log::{Gate, GateReason, Mode, SecretUse},
    secret,
};
use serde_json::Value;

use super::SecretSource;

/// `shell`, which takes `secrets`.
pub(super) struct SecretShell {
    shell: ShellTool,
    source: Arc<dyn SecretSource>,
}

impl SecretShell {
    pub(super) fn new(source: Arc<dyn SecretSource>) -> Self {
        Self {
            shell: ShellTool,
            source,
        }
    }

    /// The environment that `secrets`, a call's input, names: each secret's
    /// value under its name in capitals, if each may go to a program.
    async fn env(
        &self,
        secrets: Option<Value>,
    ) -> Result<Vec<(String, String)>, ToolError> {
        let failed = |why: String| ToolError::Failed(why);
        let names = match secrets {
            None | Some(Value::Null) => Vec::new(),
            Some(names) => serde_json::from_value::<Vec<String>>(names)
                .map_err(|_| failed("`secrets` is a list of names".into()))?,
        };
        let mut env = Vec::with_capacity(names.len());
        for name in names {
            let kept = self.source.secret(&name).await.map_err(failed)?;
            if !kept.secret.uses.contains(&SecretUse::Program) {
                let sites = kept.secret.sites.join(", ");
                return Err(failed(format!(
                    "{name} isn't for programs, only for requests to \
                     {sites}: call secret_request with it"
                )));
            }
            let value = kept.value.expose().to_owned();
            env.push((secret::env_name(&name), value));
        }
        Ok(env)
    }
}

#[async_trait]
impl Tool for SecretShell {
    fn name(&self) -> &str {
        self.shell.name()
    }

    fn description(&self) -> &str {
        self.shell.description()
    }

    fn schema(&self) -> Value {
        let mut schema = self.shell.schema();
        schema["properties"]["secrets"] = serde_json::json!({
            "type": "array",
            "items": { "type": "string" },
            "description": "Names of the user's secrets to set in this \
                command's environment, each under its name in capitals \
                with underscores: stripe-key is STRIPE_KEY (optional)",
        });
        schema
    }

    fn gate(&self, mode: Mode, input: &Value) -> Option<Gate> {
        self.shell.gate(mode, input)
    }

    fn gate_reason(&self, mode: Mode, input: &Value) -> Option<GateReason> {
        self.shell.gate_reason(mode, input)
    }

    fn snippet(&self) -> Option<&str> {
        self.shell.snippet()
    }

    fn guidelines(&self) -> &[&str] {
        self.shell.guidelines()
    }

    fn runs_programs(&self) -> bool {
        self.shell.runs_programs()
    }

    async fn bind(
        &self,
        input: &Value,
        computer: &dyn Computer,
    ) -> Result<Value, ToolError> {
        self.shell.bind(input, computer).await
    }

    async fn run(
        &self,
        mut input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let secrets = input
            .as_object_mut()
            .and_then(|input| input.remove("secrets"));
        let env = self.env(secrets).await?;
        cx.set_env(env);
        self.shell.run(input, cx).await
    }
}
