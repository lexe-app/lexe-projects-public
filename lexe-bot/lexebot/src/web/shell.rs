//! `shell`, held to the limits of `read_page` as far as a command's text
//! shows. A command that sends a browser's User-Agent, names a service that
//! fetches pages for others, or names a host that `read_page` leaves after
//! a 429 Too Many Requests, isn't run. Each address a command names counts
//! as a page read. The checks read only the command, so a script it runs
//! goes unchecked.

use std::{collections::BTreeSet, sync::Arc};

use async_trait::async_trait;
use lexe_bot_agent::{
    computer::Computer,
    tools::{Bound, Tool, ToolContext, ToolError},
};
use lexe_bot_core::{
    ids::NodeId,
    log::{Gate, GateReason, Mode},
};
use reqwest::Url;
use serde_json::Value;

use super::{Proxies, Refusals};

/// `shell`, which refuses a command that fetches as a browser, through a
/// service that fetches pages for others, or from a host that `read_page`
/// leaves.
pub(super) struct GuardedShell {
    shell: Arc<dyn Tool>,
    refusals: Arc<Refusals>,
}

impl GuardedShell {
    /// What a browser's User-Agent starts with, before its version.
    const BROWSER: &str = "Mozilla/";
    /// Why a command that sends a browser's User-Agent isn't run.
    pub(super) const AS_BROWSER: &str = "Not run: the command sends a \
                                         browser's User-Agent. Fetch an \
                                         API or a file with the program's \
                                         own, and read a web page with \
                                         read_page.";

    /// `shell`, which leaves the hosts of `refusals`.
    pub(super) fn new(shell: Arc<dyn Tool>, refusals: Arc<Refusals>) -> Self {
        Self { shell, refusals }
    }

    /// Fails a call with `input` that isn't run, saying why.
    fn check(&self, input: &Value) -> Result<(), ToolError> {
        let command = input.get("command").and_then(Value::as_str);
        let command = command.unwrap_or_default();
        if Self::as_browser(command) {
            return Err(ToolError::Failed(Self::AS_BROWSER.to_owned()));
        }
        if let Some(why) = Proxies::refused(command) {
            return Err(ToolError::Failed(format!("Not run: {why}")));
        }
        let left = Self::addresses(command).find_map(|url| {
            let host = url.host_str()?;
            let at = self.refusals.at(host)?;
            let minutes = Refusals::LEAVE_FOR.as_secs() / 60;
            Some(format!(
                "Not run: {host} answered read_page Too Many Requests at \
                 {at}, so the shell leaves it for {minutes} minutes too. Use \
                 another site."
            ))
        });
        left.map_or(Ok(()), |why| Err(ToolError::Failed(why)))
    }

    /// Whether `command` sends a browser's User-Agent, as it names
    /// [`Self::BROWSER`] and a version.
    fn as_browser(command: &str) -> bool {
        command.match_indices(Self::BROWSER).any(|(at, browser)| {
            let version = &command[at + browser.len()..];
            version.starts_with(|c: char| c.is_ascii_digit())
        })
    }

    /// The http and https addresses that `command` names, each up to the
    /// next character that ends a shell word or a quoted string.
    fn addresses(command: &str) -> impl Iterator<Item = Url> + '_ {
        let ends = |c: char| c.is_whitespace() || "\"'`()<>|;\\".contains(c);
        command.split(ends).filter_map(|word| {
            let at = word.find("http://").or_else(|| word.find("https://"))?;
            Url::parse(&word[at..]).ok()
        })
    }
}

#[async_trait]
impl Tool for GuardedShell {
    fn name(&self) -> &str {
        self.shell.name()
    }

    fn description(&self) -> &str {
        self.shell.description()
    }

    fn schema(&self) -> Value {
        self.shell.schema()
    }

    fn gate(&self, mode: Mode, input: &Value) -> Option<Gate> {
        self.shell.gate(mode, input)
    }

    fn needs_computer(&self) -> bool {
        self.shell.needs_computer()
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

    fn cancellable(&self) -> bool {
        self.shell.cancellable()
    }

    fn ends_turn(&self) -> bool {
        self.shell.ends_turn()
    }

    fn pages_read(&self, input: &Value) -> usize {
        let command = input.get("command").and_then(Value::as_str);
        let addresses = Self::addresses(command.unwrap_or_default());
        addresses.collect::<BTreeSet<_>>().len()
    }

    async fn ready(&self) {
        self.shell.ready().await
    }

    /// Refuses a command that isn't run before anyone is asked to approve
    /// it.
    async fn bind(
        &self,
        input: &Value,
        computer: &dyn Computer,
        chat: Option<NodeId>,
        time_zone: Option<&str>,
    ) -> Result<Bound, ToolError> {
        self.check(input)?;
        self.shell.bind(input, computer, chat, time_zone).await
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.check(&input)?;
        self.shell.run(input, cx).await
    }
}
