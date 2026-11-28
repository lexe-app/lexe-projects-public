//! The agent's browser tools: `browser_open` goes to a page in a browser
//! on a cloud home's computer, Brave or another Chromium on its desktop,
//! and `browser_read` reads the page as text ([`page`]). The driver
//! ([`driver`]) drives the browser over its DevTools protocol ([`cdp`]).
//! Both tools only read, so neither asks for approval. What a page says
//! reaches the model only framed ([`untrusted`]).

use std::sync::Arc;

use async_trait::async_trait;
use lexe_bot_agent::tools::{Tool, ToolContext, ToolError, truncate};
use lexe_bot_core::log::{Gate, Mode};
use reqwest::Url;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use self::{
    driver::{Config, Driver, Loaded},
    page::View,
};
use crate::untrusted;

mod cdp;
mod driver;
#[cfg(test)]
mod fake;
mod page;
#[cfg(test)]
mod test;

/// The browser tools of a cloud home, which share its one browser.
pub fn tools() -> Vec<Arc<dyn Tool>> {
    let driver = Arc::new(Driver::new(Config::from_env()));
    vec![
        Arc::new(BrowserOpen(driver.clone())),
        Arc::new(BrowserRead(driver)),
    ]
}

/// How the model uses the tools, which both give, so that the prompt holds
/// it once.
const GUIDELINES: &[&str] = &[untrusted::GUIDELINE];

/// Goes to a page in the browser's tab, and answers its top.
struct BrowserOpen(Arc<Driver>);

/// Reads the page in the browser's tab, as it is now.
struct BrowserRead(Arc<Driver>);

#[derive(Deserialize)]
struct OpenInput {
    url: String,
}

#[derive(Deserialize)]
struct ReadInput {
    /// A line number, which models may send as a float.
    from: Option<f64>,
    find: Option<String>,
    #[serde(default)]
    view: View,
}

impl BrowserOpen {
    /// How much of a page's text it answers, as a call's answer counts it
    /// ([`helpers::fit`]).
    const TOP_BYTES: usize = 16 * 1024;

    async fn open(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let input =
            helpers::input::<OpenInput>(input).map_err(ToolError::Failed)?;
        let url = Url::parse(&input.url)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https"))
            .ok_or_else(|| {
                let why = "browser_open opens only http and https addresses";
                ToolError::Failed(why.to_owned())
            })?;

        let computer = cx.computer().await?;
        cx.output(&format!("Opening {url}\n"));
        let mut say = |text: &str| cx.output(text);
        let loaded = self.0.open(computer, &url, &mut say).await?;
        let mut answer = helpers::answer(&loaded);
        let lines = loaded.text.view(View::Full);
        helpers::add_lines(&mut answer, &lines, 1, Self::TOP_BYTES)
            .map_err(ToolError::Failed)?;
        Ok(answer.to_string())
    }
}

#[async_trait]
impl Tool for BrowserOpen {
    fn name(&self) -> &str {
        "browser_open"
    }

    fn description(&self) -> &str {
        "Open a web page in your browser, by its http or https address, and \
         wait for it to load, running its JavaScript: answers its address \
         after any redirects, its title, and the top of its text as \
         browser_read reads it. Use it for a page that needs JavaScript or a \
         sign-in, or that read_page reads badly; read_page is quicker for a \
         plain page. The browser shows on your computer's desktop, and keeps \
         its sign-ins and tabs between calls."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "url": {
                    "type": "string",
                    "format": "uri",
                    "description": "The page's http or https address.",
                },
            },
            "required": ["url"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Open a web page in your browser")
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn runs_programs(&self) -> bool {
        true
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.open(input, cx).await
    }
}

impl BrowserRead {
    async fn read(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let input =
            helpers::input::<ReadInput>(input).map_err(ToolError::Failed)?;
        // Models send numbers as floats; a line number is whole.
        let from = input
            .from
            .filter(|from| *from >= 1.0)
            .map_or(1, |from| from as usize);
        let find = input.find.filter(|find| !find.trim().is_empty());

        let computer = cx.computer().await?;
        let mut say = |text: &str| cx.output(text);
        let loaded = self.0.read(computer, &mut say).await?;
        let mut answer = helpers::answer(&loaded);
        let max = helpers::MAX_TEXT;
        let added = match find {
            None => {
                let lines = loaded.text.view(input.view);
                helpers::add_lines(&mut answer, &lines, from, max)
            }
            Some(find) => {
                let found = loaded.text.find(input.view, &find);
                let total = loaded.text.view(input.view).len();
                helpers::add_found(&mut answer, &found, total, from, max);
                Ok(())
            }
        };
        added.map_err(ToolError::Failed)?;
        Ok(answer.to_string())
    }
}

#[async_trait]
impl Tool for BrowserRead {
    fn name(&self) -> &str {
        "browser_read"
    }

    fn description(&self) -> &str {
        "Read the page open in your browser, as it is now, as lines of text: \
         a heading is a # line, a link is [name](address), and each thing \
         one can act on, such as a button or a field, is `role \"name\"` \
         with its states and a reference, as [e3]. Output is truncated to \
         2000 lines or 50KB (whichever is hit first); continue with from. \
         find answers only the lines that hold some words, each after its \
         number and its place on the page. view=actions answers only what \
         one can act on, under its headings."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "from": {
                    "type": "integer",
                    "description": "The line to start reading from \
                                    (1-indexed).",
                },
                "find": {
                    "type": "string",
                    "description": "Words to look for, ignoring case: \
                                    answers only the lines that hold them.",
                },
                "view": {
                    "type": "string",
                    "enum": ["full", "actions"],
                    "description": "full, the default, for all of the \
                                    page's text; actions for what one can \
                                    act on, under its headings.",
                },
            },
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Read the page open in your browser")
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn runs_programs(&self) -> bool {
        true
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.read(input, cx).await
    }
}

mod helpers {
    use super::*;

    /// The most bytes of lines an answer holds, as [`fit`] counts them,
    /// which leaves room in [`truncate::MAX_BYTES`] for the rest of it.
    pub(super) const MAX_TEXT: usize = truncate::MAX_BYTES - 8 * 1024;
    /// What a page that is still loading says.
    const LOADING: &str = "The page was still loading after 15 seconds, so \
                           it may show more if read again.";
    /// What a page without text says.
    const EMPTY: &str = "The page shows no text.";

    /// A call's input, as `T`.
    pub(super) fn input<T: DeserializeOwned>(
        input: Value,
    ) -> Result<T, String> {
        serde_json::from_value(input)
            .map_err(|e| format!("Invalid arguments: {e}"))
    }

    /// `loaded`'s address and title, framed, and whether it is loading.
    pub(super) fn answer(loaded: &Loaded) -> Value {
        let mut answer = json!({
            "url": untrusted::short(&loaded.url),
            "title": untrusted::short(&loaded.title),
        });
        if loaded.loading {
            answer["loading"] = json!(LOADING);
        }
        answer
    }

    /// Adds to `answer` the lines of `lines` from line `from` on, framed,
    /// as many as fit in `max_bytes`, which they are, and where to read on
    /// from.
    pub(super) fn add_lines(
        answer: &mut Value,
        lines: &[String],
        from: usize,
        max_bytes: usize,
    ) -> Result<(), String> {
        let total = lines.len();
        if total == 0 {
            answer["empty"] = json!(EMPTY);
            return Ok(());
        }
        if from > total {
            return Err(format!("The page's text has {total} lines"));
        }

        let rest = lines[from - 1..].iter().map(String::as_str);
        let (text, shown) = fit(rest, max_bytes);
        let last = from - 1 + shown;
        answer["text"] = json!({ "untrusted": text });
        answer["lines"] = json!(format!("{from}-{last} of {total}"));
        if last < total {
            let next = last + 1;
            answer["more"] =
                json!(format!("Use browser_read with from={next} to read on."));
        }
        Ok(())
    }

    /// Adds to `answer` the lines of `found`, by number, from line `from`
    /// on, framed, as many as fit in `max_bytes`, how many there are of the
    /// `total`, and where to read on from.
    pub(super) fn add_found(
        answer: &mut Value,
        found: &[(usize, String)],
        total: usize,
        from: usize,
        max_bytes: usize,
    ) {
        let found = found.iter().filter(|(number, _)| *number >= from);
        let found = found.collect::<Vec<_>>();
        let count = found.len();
        answer["found"] = match count {
            0 => json!(format!("None of the page's {total} lines")),
            _ => json!(format!("{count} of the page's {total} lines")),
        };
        if count == 0 {
            return;
        }

        let lines = found.iter().map(|(_, line)| line.as_str());
        let (text, shown) = fit(lines, max_bytes);
        answer["text"] = json!({ "untrusted": text });
        if let Some((next, _)) = found.get(shown) {
            answer["more"] = json!(format!(
                "Use browser_read with from={next} and the same find to read \
                 on."
            ));
        }
    }

    /// The first of `lines`, as many as fit in `max_bytes` once escaped in
    /// JSON and at most [`truncate::MAX_LINES`], joined: their text, and how
    /// many there are. The first always fits, as no line of a page is long
    /// ([`page`]).
    pub(super) fn fit<'a>(
        lines: impl Iterator<Item = &'a str>,
        max_bytes: usize,
    ) -> (String, usize) {
        let mut text = String::new();
        let (mut bytes, mut shown) = (0, 0);
        for line in lines.take(truncate::MAX_LINES) {
            // Its quotes, a line's end before it, and what it escapes.
            let escaped = serde_json::to_string(line).map_or(0, |s| s.len());
            if shown > 0 && bytes + escaped > max_bytes {
                break;
            }
            if shown > 0 {
                text.push('\n');
            }
            text.push_str(line);
            bytes += escaped;
            shown += 1;
        }
        (text, shown)
    }
}
