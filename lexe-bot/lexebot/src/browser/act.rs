//! The browser tools that act on the page in the chat's tab, as a person's
//! hand would ([`driver::act`]): each names what it acts on by a reference
//! from `browser_read`, and by the model's words, `element`, which the
//! call's card shows. Each but `browser_back` asks for approval as `shell`
//! does.

use super::{
    driver::act::{Act, Key},
    *,
};

#[cfg(test)]
mod test;

/// A browser tool that acts on the page.
pub(super) struct BrowserAct {
    driver: Arc<Driver>,
    kind: Kind,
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

#[derive(Deserialize)]
struct ThingInput {
    #[serde(rename = "ref")]
    reference: String,
}

#[derive(Deserialize)]
struct TypeInput {
    #[serde(rename = "ref")]
    reference: String,
    text: String,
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
    /// Each act's tool.
    pub(super) fn all(driver: &Arc<Driver>) -> Vec<Self> {
        let kinds = [
            Kind::Click,
            Kind::Type,
            Kind::Choose,
            Kind::Key,
            Kind::Back,
            Kind::Upload,
        ];
        let tool = |kind| Self {
            driver: driver.clone(),
            kind,
        };
        kinds.into_iter().map(tool).collect()
    }

    async fn act(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let act = self.input(input).map_err(ToolError::Failed)?;
        let chat = cx.chat();
        let computer = cx.computer().await?;
        let mut say = |text: &str| cx.output(text);
        let outcome = self.driver.act(computer, chat, act, &mut say).await?;
        helpers::outcome(&outcome)
    }

    /// The act a call with `input` asks for.
    fn input(&self, input: Value) -> Result<Act, String> {
        // As `e3`, which models may send as browser_read shows it, `[e3]`.
        let reference = |reference: String| {
            let reference = reference.trim();
            let reference = reference.trim_start_matches('[');
            reference.trim_end_matches(']').to_owned()
        };
        let act = match self.kind {
            Kind::Click => {
                let input = helpers::input::<ThingInput>(input)?;
                Act::Click {
                    reference: reference(input.reference),
                }
            }
            Kind::Type => {
                let input = helpers::input::<TypeInput>(input)?;
                Act::Type {
                    reference: reference(input.reference),
                    text: input.text,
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
        Ok(act)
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
                 enter presses Enter after it. Answers as browser_click \
                 does.",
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
            Kind::Type => Self::thing(json!({
                "text": {
                    "type": "string",
                    "description": "What the field is to hold.",
                },
                "enter": {
                    "type": "boolean",
                    "default": false,
                    "description": "Press Enter after it, as to search.",
                },
            })),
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

    fn gate(&self, mode: Mode, _: &Value) -> Option<Gate> {
        match self.kind {
            Kind::Back => None,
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
