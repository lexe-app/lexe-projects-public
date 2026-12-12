//! The browser tools that act on the page in the chat's tab, as a person's
//! hand would ([`driver::act`]): each names what it acts on by a reference
//! from `browser_read`, and by the model's words, `element`, which the
//! call's card shows. Each but `browser_back` asks for approval as `shell`
//! does. `browser_type` also types a secret of the user's by its name into
//! a field at the site the call names, which the card shows; such a call
//! asks as `secret_request` does.
//!
//! [`driver::act`]: lexe_cloud_browser::driver::act

use lexe_bot_agent::tools::shell::ShellTool;
use lexe_bot_core::log::SecretUse;
use lexe_cloud_browser::driver::act::{Act, Admit, Guarded, Key, Typed};

use super::*;
use crate::user_secrets;

#[cfg(test)]
mod test;

/// A browser tool that acts on the page.
pub(super) struct BrowserAct {
    browser: Browser,
    kind: Kind,
    /// The user's secrets, which `browser_type` types by name, and where
    /// their sites are.
    secrets: Arc<dyn SecretSource>,
    reach: Reach,
}

#[derive(Copy, Clone, Debug)]
enum Kind {
    Click,
    Type,
    Choose,
    Key,
    Back,
    Upload,
}

/// Where a secret of the user's is typed: only into a field of a page at
/// the call's site, one of its sites ([`Guarded`]).
struct SecretSites {
    name: String,
    sites: Vec<String>,
    /// The host the call names, which its card shows.
    site: String,
    /// Where its sites' pages are.
    reach: Reach,
}

#[derive(Deserialize)]
struct ThingInput {
    #[serde(rename = "ref")]
    reference: String,
}

#[derive(Deserialize)]
struct TypeInput {
    #[serde(rename = "ref")]
    reference: String,
    text: Option<String>,
    /// A secret's name, typed in place of `text`.
    secret: Option<String>,
    /// The host of the field's page: needed with `secret`, ignored with
    /// `text`.
    site: Option<String>,
    #[serde(default)]
    enter: bool,
}

#[derive(Deserialize)]
struct ChooseInput {
    #[serde(rename = "ref")]
    reference: String,
    option: String,
}

#[derive(Deserialize)]
struct KeyInput {
    key: String,
}

#[derive(Deserialize)]
struct UploadInput {
    #[serde(rename = "ref")]
    reference: String,
    path: String,
}

impl BrowserAct {
    /// Each act's tool, with the user's `secrets`, whose sites are where
    /// `reach` says.
    pub(super) fn all(
        browser: &Browser,
        secrets: &Arc<dyn SecretSource>,
        reach: &Reach,
    ) -> Vec<Self> {
        let kinds = [
            Kind::Click,
            Kind::Type,
            Kind::Choose,
            Kind::Key,
            Kind::Back,
            Kind::Upload,
        ];
        let tool = |kind| Self {
            browser: browser.clone(),
            kind,
            secrets: secrets.clone(),
            reach: reach.clone(),
        };
        kinds.into_iter().map(tool).collect()
    }

    async fn act(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let (act, secret) =
            self.input(input).await.map_err(ToolError::Failed)?;
        let chat = helpers::session(cx.chat())?;
        let computer = &AsMachine(cx.computer().await?);
        let mut say = |text: &str| cx.output(text);
        self.browser.desktop.until_free(&mut say).await;
        let outcome =
            self.browser.driver.act(computer, chat, act, &mut say).await;
        let outcome = outcome.map_err(helpers::tool_error)?;
        let mut answer = helpers::outcome(&outcome)?;
        if let Some(name) = secret {
            let typed = format!("The secret {name}, which you don't see.");
            answer["typed"] = json!(typed);
        }
        Ok(answer.to_string())
    }

    /// The act a call with `input` asks for, and the name of the secret it
    /// types, if it types one.
    async fn input(
        &self,
        input: Value,
    ) -> Result<(Act, Option<String>), String> {
        // As `e3`, which models may send as browser_read shows it, `[e3]`.
        let reference = |reference: String| {
            let reference = reference.trim();
            let reference = reference.trim_start_matches('[');
            reference.trim_end_matches(']').to_owned()
        };
        let mut secret = None;
        let act = match self.kind {
            Kind::Click => {
                let input = helpers::input::<ThingInput>(input)?;
                Act::Click {
                    reference: reference(input.reference),
                }
            }
            Kind::Type => {
                let input = helpers::input::<TypeInput>(input)?;
                let both = "Give either text or a secret, not both.";
                let neither = "Give the text to type, or a secret's name.";
                let no_site = "Give site, the host of the field's page, \
                               with a secret.";
                let text = match (input.text, input.secret) {
                    (Some(text), None) => Typed::Text(text),
                    (None, Some(name)) => {
                        let site = input.site.ok_or(no_site)?;
                        let (name, guarded) = self.secret(&name, site).await?;
                        secret = Some(name);
                        Typed::Guarded(guarded)
                    }
                    (Some(_), Some(_)) => return Err(both.to_owned()),
                    (None, None) => return Err(neither.to_owned()),
                };
                Act::Type {
                    reference: reference(input.reference),
                    text,
                    enter: input.enter,
                }
            }
            Kind::Choose => {
                let input = helpers::input::<ChooseInput>(input)?;
                Act::Choose {
                    reference: reference(input.reference),
                    option: input.option,
                }
            }
            Kind::Key => {
                let input = helpers::input::<KeyInput>(input)?;
                let key = Key::named(&input.key).ok_or_else(|| {
                    let names = Key::ALL.map(|key| key.name).join(", ");
                    format!("browser_key presses only these keys: {names}")
                })?;
                Act::Press(key)
            }
            Kind::Back => Act::Back,
            Kind::Upload => {
                let input = helpers::input::<UploadInput>(input)?;
                Act::Upload {
                    reference: reference(input.reference),
                    path: input.path,
                }
            }
        };
        Ok((act, secret))
    }

    /// The secret named `name`, to type into a field of a page at `site`:
    /// its name as kept, and its value, guarded.
    async fn secret(
        &self,
        name: &str,
        site: String,
    ) -> Result<(String, Guarded), String> {
        let kept = self.secrets.secret(name).await?;
        user_secrets::check_use(&kept.secret, SecretUse::Page)?;
        let sites = SecretSites {
            name: kept.secret.name.clone(),
            sites: kept.secret.sites,
            site,
            reach: self.reach.clone(),
        };
        let value = kept.value.expose().to_owned();
        Ok((kept.secret.name, Guarded::new(value, sites)))
    }

    /// The schema of an act on a thing: its `ref` and `element`, then the
    /// properties `more`, required unless they have a default.
    fn thing(more: Value) -> Value {
        let mut properties = json!({
            "ref": {
                "type": "string",
                "description": "The thing's reference from browser_read, \
                                as e3.",
            },
            "element": {
                "type": "string",
                "description": "The thing in your words, as the user would \
                                name it, such as: the \"Add to cart\" \
                                button. The user sees it.",
            },
        });
        let mut required = vec![json!("ref"), json!("element")];
        for (name, property) in more.as_object().into_iter().flatten() {
            properties[name] = property.clone();
            if property.get("default").is_none() {
                required.push(json!(name));
            }
        }
        json!({
            "type": "object",
            "properties": properties,
            "required": required,
        })
    }
}

#[async_trait]
impl Tool for BrowserAct {
    fn name(&self) -> &str {
        match self.kind {
            Kind::Click => "browser_click",
            Kind::Type => "browser_type",
            Kind::Choose => "browser_choose",
            Kind::Key => "browser_key",
            Kind::Back => "browser_back",
            Kind::Upload => "browser_upload",
        }
    }

    fn description(&self) -> &str {
        match self.kind {
            Kind::Click =>
                "Click a thing on the page in your browser, as a person's \
                 mouse does. Answers what it clicked, then the page it led \
                 to, or else the page's lines that changed, each after its \
                 number, and any dialog the page opened or file it \
                 downloaded. A dialog is answered as it opens: a confirm \
                 accepted, a prompt dismissed.",
            Kind::Type =>
                "Type text into a field on the page in your browser, as a \
                 person's keyboard does, in place of what the field holds; \
                 enter presses Enter after it. Give text, or a secret of the \
                 user's by its name with the field's site. Answers as \
                 browser_click does.",
            Kind::Choose =>
                "Choose an option of a list on the page in your browser, a \
                 select, by the option's name as browser_read shows it. \
                 Choose from a list the page draws itself with \
                 browser_click. Answers as browser_click does.",
            Kind::Key =>
                "Press a key in your browser, on what has the focus: Enter, \
                 Escape, Tab, Shift+Tab, ArrowUp, ArrowDown, ArrowLeft, \
                 ArrowRight, PageUp, PageDown, Home, End, Backspace, Delete \
                 or Space. Answers as browser_click does.",
            Kind::Back =>
                "Go back to the page before in your browser's tab, as its \
                 back button does. Answers as browser_click does.",
            Kind::Upload =>
                "Put a file of your computer into a file field on the page \
                 in your browser, or into the file chooser a button opens. \
                 Answers as browser_click does.",
        }
    }

    fn schema(&self) -> Value {
        match self.kind {
            Kind::Click => Self::thing(json!({})),
            Kind::Type => {
                let mut schema = Self::thing(json!({
                    "text": {
                        "type": "string",
                        "description": "What the field is to hold.",
                    },
                    "secret": {
                        "type": "string",
                        "description": "The name of one of the user's \
                                        secrets to type in place of text. \
                                        lexe.bot types it for you, only on \
                                        a page of one of the secret's \
                                        sites; you never see it.",
                    },
                    "site": {
                        "type": "string",
                        "description": "With secret, and needed with \
                                        it: the host of the page the \
                                        field is on, as \
                                        accounts.example.com. The user \
                                        sees it, and the call is refused \
                                        if the browser is elsewhere.",
                    },
                    "enter": {
                        "type": "boolean",
                        "default": false,
                        "description": "Press Enter after it, as to search.",
                    },
                }));
                // Exactly one of `text` and `secret`, so neither is
                // required, nor `site`, which goes with `secret`.
                schema["required"] = json!(["ref", "element"]);
                schema
            }
            Kind::Choose => Self::thing(json!({
                "option": {
                    "type": "string",
                    "description": "The option's name, as browser_read \
                                    shows it.",
                },
            })),
            Kind::Key => json!({
                "type": "object",
                "properties": {
                    "key": {
                        "type": "string",
                        "enum": Key::ALL.map(|key| key.name),
                    },
                },
                "required": ["key"],
            }),
            Kind::Back => json!({ "type": "object", "properties": {} }),
            Kind::Upload => Self::thing(json!({
                "path": {
                    "type": "string",
                    "description": "The file's path on your computer.",
                },
            })),
        }
    }

    fn snippet(&self) -> Option<&str> {
        Some(match self.kind {
            Kind::Click => "Click a thing on the page in your browser",
            Kind::Type => "Type into a field on the page in your browser",
            Kind::Choose => "Choose an option of a list in your browser",
            Kind::Key => "Press a key in your browser",
            Kind::Back => "Go back a page in your browser",
            Kind::Upload => "Put a file into a field in your browser",
        })
    }

    fn guidelines(&self) -> &[&str] {
        GUIDELINES
    }

    fn gate(&self, mode: Mode, input: &Value) -> Option<Gate> {
        match self.kind {
            Kind::Back => None,
            // As `secret_request`'s.
            Kind::Type if input.get("secret").is_some() =>
                ShellTool.gate(mode, input),
            Kind::Click
            | Kind::Type
            | Kind::Choose
            | Kind::Key
            | Kind::Upload => helpers::changes(mode),
        }
    }

    fn runs_programs(&self) -> bool {
        true
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        self.act(input, cx).await
    }
}

impl Admit for SecretSites {
    fn page(&self, url: &str) -> Result<(), String> {
        match self.admits(url) {
            true => Ok(()),
            false => Err(self.elsewhere("This page is elsewhere.")),
        }
    }

    fn field(&self, url: &str) -> Result<(), String> {
        if !self.at_site(url) {
            return Err(self.off_site());
        }
        match self.admits(url) {
            true => Ok(()),
            false =>
                Err(self.elsewhere("This field is in a frame from elsewhere.")),
        }
    }
}

impl SecretSites {
    /// Whether a page at `url` is on one of its sites: `https` on the
    /// default port, its host one of them. A test's own server serves them
    /// over plain HTTP on its port instead.
    fn admits(&self, url: &str) -> bool {
        let Ok(url) = Url::parse(url) else {
            return false;
        };
        match self.reach {
            Reach::Public => user_secrets::on_sites(&url, &self.sites),
            #[cfg(any(test, feature = "test-utils"))]
            Reach::Local(addr) => {
                let host = url.host_str().unwrap_or_default();
                url.scheme() == "http"
                    && url.port() == Some(addr.port())
                    && self.sites.iter().any(|site| site == host)
            }
        }
    }

    /// Whether a page at `url` has the call's site as its host.
    fn at_site(&self, url: &str) -> bool {
        let url = Url::parse(url);
        url.is_ok_and(|url| url.host_str() == Some(self.site.as_str()))
    }

    /// The refusal of a field whose page isn't at the call's site.
    fn off_site(&self) -> String {
        let site = &self.site;
        format!("The field isn't on a page at {site}: nothing was typed.")
    }

    /// The refusal of a page or a frame not on its sites, which `what`
    /// says.
    fn elsewhere(&self, what: &str) -> String {
        let (name, sites) = (&self.name, self.sites.join(", "));
        format!(
            "{name} is typed only on a page of one of its sites, at an \
             https address without a port: {sites}. {what}"
        )
    }
}
