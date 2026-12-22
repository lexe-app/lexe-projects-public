//! Skills: the agent's own methods for tasks that need more than a habit,
//! such as shopping. Each is a text of ours, `skills/<name>.md`, built into
//! `lexebot`. A new chat's prompt lists them in a `skills` section, each
//! with when to read it, and `read_skill` answers a skill's text whole, so
//! that a chat carries a text only once it needs it.
//!
//! The texts are ours, not what strangers wrote, so `read_skill` answers
//! with the text as it is, not framed as [`crate::untrusted`] frames a mail
//! or a page, and the section tells the agent to follow it.
//!
//! A skill may carry a kit of files, such as the templates of `documents`,
//! which it needs on the computer: reading the skill writes them there,
//! whole, so that a newer `lexebot`'s kit replaces an older one. Such a
//! skill is listed only on a home with a computer.

use std::{path::Path, sync::Arc};

use async_trait::async_trait;
use lexe_bot_agent::tools::{Tool, ToolContext, ToolError};
use lexe_bot_core::log::{Gate, Mode};
use serde_json::{Value, json};

/// What opens the prompt's skills section, ahead of the list.
const PREFACE: &str = "Skills are your own methods for tasks that need more \
                       than a habit. Before you start a task one covers, \
                       read it with read_skill, and follow it where it \
                       differs from what you would have done.";

/// A kit file's name and content, from `skills/documents/`.
macro_rules! kit_file {
    ($name:literal) => {
        ($name, include_str!(concat!("skills/documents/", $name)))
    };
}

/// Every built-in skill, in the order the prompt lists them, which is
/// that of [`lexe_bot_core::skills::NAMES`] too.
static SKILLS: [Skill; 4] = [
    Skill {
        name: "shopping",
        when: "The user wants to find, compare or buy a product, asks \
               whether a price is good, or wants an order followed.",
        text: include_str!("skills/shopping.md"),
        kit: &[],
    },
    Skill {
        name: "booking",
        when: "The user wants to find or book a table at a restaurant, or \
               tickets for a film, a show or an event.",
        text: include_str!("skills/booking.md"),
        kit: &[],
    },
    Skill {
        name: "travel",
        when: "The user wants to find, compare or book a flight or a place \
               to stay, such as a hotel.",
        text: include_str!("skills/travel.md"),
        kit: &[],
    },
    Skill {
        name: "documents",
        when: "The user wants a designed report, a dashboard or slides \
               to show someone, or asks for such a file.",
        text: include_str!("skills/documents.md"),
        kit: &[
            kit_file!("page.html"),
            kit_file!("dashboard.html"),
            kit_file!("deck.html"),
            kit_file!("house.css"),
            kit_file!("chart.js"),
            kit_file!("deck.js"),
            kit_file!("inline.py"),
        ],
    },
];

/// A built-in skill.
struct Skill {
    /// What the agent reads it by.
    name: &'static str,
    /// When the agent should read it, as the prompt lists it.
    when: &'static str,
    /// Its markdown, in which `{kit}` stands for where its kit is and
    /// `{made}` for where the agent puts what it makes.
    text: &'static str,
    /// The files it writes to the computer, by name and content.
    kit: &'static [(&'static str, &'static str)],
}

/// Where a home's computer keeps the skills' kits, and what the agent makes
/// with them: on a machine, in the agent's own folder,
/// [`crate::folders::OWN`].
#[derive(Clone, Copy)]
pub struct Places {
    kit: &'static str,
    made: &'static str,
}

impl Places {
    pub const CLOUD: Self = Self {
        kit: "~/.kit",
        made: "~/artifacts",
    };
    pub const MACHINE: Self = Self {
        kit: "~/lexebot/.kit",
        made: "~/lexebot/artifacts",
    };
}

/// The prompt's skills section: the preface, then each skill's name and
/// when to read it, those with a kit only if the home has a computer.
pub fn section(computer: bool) -> String {
    let listed = SKILLS
        .iter()
        .filter(|skill| computer || skill.kit.is_empty())
        .map(|skill| format!("- {}: {}", skill.name, skill.when))
        .collect::<Vec<_>>();
    format!("{PREFACE}\n\n{}", listed.join("\n"))
}

/// The skill tool: `read_skill`, which writes a skill's kit to `places`
/// on the home's computer, if it has one.
pub fn tools(places: Option<Places>) -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(ReadSkill { places })]
}

struct ReadSkill {
    places: Option<Places>,
}

#[async_trait]
impl Tool for ReadSkill {
    fn name(&self) -> &str {
        "read_skill"
    }

    fn description(&self) -> &str {
        "Read one of your skills, whole, by its name in the list of skills. \
         A skill with files, such as templates, also writes them to your \
         computer, where its text says."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "name": {
                    "type": "string",
                    "description": "The skill's name, as the list gives it.",
                },
            },
            "required": ["name"],
        })
    }

    fn snippet(&self) -> Option<&str> {
        Some("Read one of your skills")
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    async fn run(
        &self,
        input: Value,
        ctx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let name = input.get("name").and_then(Value::as_str);
        let Some(skill) = SKILLS.iter().find(|skill| Some(skill.name) == name)
        else {
            let names = lexe_bot_core::skills::NAMES.join(", ");
            let why = format!("No such skill. Yours are: {names}");
            return Err(ToolError::Failed(why));
        };
        if skill.kit.is_empty() {
            return Ok(skill.text.to_owned());
        }
        let Some(Places { kit, made }) = self.places else {
            let why = "This skill needs a computer, and you have none here.";
            return Err(ToolError::Failed(why.to_owned()));
        };

        // The kit, file by file, then the text, with what failed after it.
        let computer = ctx.computer().await?;
        let mut failed = Vec::new();
        for (file, data) in skill.kit {
            let path = format!("{kit}/{file}");
            let written = computer.write(Path::new(&path), data.as_bytes());
            if let Err(e) = written.await {
                failed.push(format!("- {path}: {e}"));
            }
        }
        let text = skill.text.replace("{kit}", kit).replace("{made}", made);
        if failed.is_empty() {
            return Ok(text);
        }
        let failed = failed.join("\n");
        Ok(format!(
            "{text}\n\nThese files of the kit could not be written, so the \
             steps that use them can't be followed until they are:\n{failed}"
        ))
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_agent::tools::truncate;

    use super::*;
    use crate::folders::OWN;

    /// Each skill's name is its own, lowercase, one word or hyphenated, as
    /// `[a-z][a-z0-9-]{0,31}`, and the clients know it; its "when" is one
    /// line of at most 200 characters; and its text is at most 12 KiB, in
    /// lines of at most 500 characters, which `read`'s limits would pass
    /// whole, with no control character but newlines, which the harness
    /// would replace.
    #[test]
    fn the_skills_keep_within_bounds() {
        let mut names =
            SKILLS.iter().map(|skill| skill.name).collect::<Vec<_>>();
        assert_eq!(names, lexe_bot_core::skills::NAMES);
        names.sort();
        names.dedup();
        assert_eq!(names.len(), SKILLS.len(), "A name given twice");

        for skill in &SKILLS {
            let (name, when, text) = (skill.name, skill.when, skill.text);
            let mut chars = name.chars();
            let first = chars.next().is_some_and(|c| c.is_ascii_lowercase());
            let rest = chars.all(|c| matches!(c, 'a'..='z' | '0'..='9' | '-'));
            assert!(first && rest && name.len() <= 32, "{name}");

            assert!(!when.is_empty() && !when.contains('\n'), "{name}");
            assert!(when.chars().count() <= 200, "{name}");

            assert!(text.len() <= 12 * 1024, "{name}");
            let read =
                truncate::head(text, truncate::MAX_LINES, truncate::MAX_BYTES);
            assert_eq!(read.cut_by, None, "{name}");
            let longest = text.lines().map(|line| line.chars().count()).max();
            assert!(longest <= Some(truncate::MAX_LINE_CHARS), "{name}");
            let control = text.chars().any(|c| c.is_control() && c != '\n');
            assert!(!control, "{name}");
        }

        // A machine home's agent may write only in its own folder.
        let own = format!("~/{OWN}/");
        let Places { kit, made } = Places::MACHINE;
        assert!(kit.starts_with(&own) && made.starts_with(&own));
    }
}
