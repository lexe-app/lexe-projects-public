//! Skills: the agent's own methods for tasks that need more than a habit,
//! such as shopping. Each is a text of ours, `skills/<name>.md`, built into
//! `lexebot`. A new chat's prompt lists them in a `skills` section, each
//! with when to read it, and `read_skill` answers a skill's text whole, so
//! that a chat carries a text only once it needs it.
//!
//! The texts are ours, not what strangers wrote, so `read_skill` answers
//! with the text as it is, not framed as [`crate::untrusted`] frames a mail
//! or a page, and the section tells the agent to follow it.

use std::sync::Arc;

use async_trait::async_trait;
use lexe_bot_agent::tools::{Tool, ToolContext, ToolError};
use lexe_bot_core::log::{Gate, Mode};
use serde_json::{Value, json};

/// What opens the prompt's skills section, ahead of the list.
const PREFACE: &str = "Skills are your own methods for tasks that need more \
                       than a habit. Before you start a task one covers, \
                       read it with read_skill, and follow it where it \
                       differs from what you would have done.";

/// Every built-in skill, in the order the prompt lists them, which is
/// that of [`lexe_bot_core::skills::NAMES`] too.
static SKILLS: [Skill; 3] = [
    Skill {
        name: "shopping",
        when: "The user wants to find, compare or buy a product, asks \
               whether a price is good, or wants an order followed.",
        text: include_str!("skills/shopping.md"),
    },
    Skill {
        name: "booking",
        when: "The user wants to find or book a table at a restaurant, or \
               tickets for a film, a show or an event.",
        text: include_str!("skills/booking.md"),
    },
    Skill {
        name: "travel",
        when: "The user wants to find, compare or book a flight or a place \
               to stay, such as a hotel.",
        text: include_str!("skills/travel.md"),
    },
];

/// A built-in skill.
struct Skill {
    /// What the agent reads it by.
    name: &'static str,
    /// When the agent should read it, as the prompt lists it.
    when: &'static str,
    /// Its markdown.
    text: &'static str,
}

/// The prompt's skills section: the preface, then each skill's name and
/// when to read it.
pub fn section() -> String {
    let listed = SKILLS
        .iter()
        .map(|skill| format!("- {}: {}", skill.name, skill.when))
        .collect::<Vec<_>>();
    format!("{PREFACE}\n\n{}", listed.join("\n"))
}

/// The skill tool: `read_skill`.
pub fn tools() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(ReadSkill)]
}

struct ReadSkill;

#[async_trait]
impl Tool for ReadSkill {
    fn name(&self) -> &str {
        "read_skill"
    }

    fn description(&self) -> &str {
        "Read one of your skills, whole, by its name in the list of skills."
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
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let name = input.get("name").and_then(Value::as_str);
        match SKILLS.iter().find(|skill| Some(skill.name) == name) {
            Some(skill) => Ok(skill.text.to_owned()),
            None => {
                let names = lexe_bot_core::skills::NAMES.join(", ");
                let why = format!("No such skill. Yours are: {names}");
                Err(ToolError::Failed(why))
            }
        }
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_agent::tools::truncate;

    use super::*;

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

        for Skill { name, when, text } in &SKILLS {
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
    }
}
