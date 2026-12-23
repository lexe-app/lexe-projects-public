//! The agent's browser, as the clients show it beside the session's
//! messages for its live view.
//!
//! - [`HandOver`]: a task the agent hands the user in its browser, as a
//!   sign-in, by a call to its `browser_hand_over` tool, which ends the turn. A
//!   client shows the call as a card with the task, a way into the live view
//!   with control, and the two answers, each sent as the user's next message as
//!   it is. As for a [`Question`](crate::question::Question), a client shows as
//!   a hand-over only what the tool took as one, and an older client shows the
//!   plain call.
//! - [`WAITING`]: what a browser call says while it waits for the user to give
//!   back the control they took.

use serde::Deserialize;
use serde_json::Value;

use crate::text;

/// The line a browser call's output ends with while it waits for the user
/// to give back control of its tab, which a client may show as the call's
/// title.
pub const WAITING: &str = "Waiting for you to give back the browser";

/// A hand-over's task, cleaned to a [`text::label`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HandOver {
    pub task: String,
}

#[derive(Deserialize)]
struct Input {
    task: String,
}

impl HandOver {
    /// The name the model calls the tool by.
    pub const TOOL: &str = "browser_hand_over";
    pub const MAX_TASK_CHARS: usize = 80;
    /// The answer of a user who did the task.
    pub const DONE: &str = "Done";
    /// The answer of a user who couldn't.
    pub const COULD_NOT: &str = "I couldn't";

    /// The hand-over that a call's `input`, JSON text, asks for, read as
    /// [`Question::parse`](crate::question::Question::parse) reads a
    /// question's.
    pub fn parse(input: &str) -> Result<Self, String> {
        let input = serde_json::from_str::<Value>(input)
            .map_err(|e| format!("Invalid arguments: {e}"))?;
        Self::from_value(input)
    }

    /// The hand-over that a call's `input` asks for, cleaned; or why it
    /// asks for none, in words the model can act on.
    pub fn from_value(input: Value) -> Result<Self, String> {
        let input = serde_json::from_value::<Input>(input)
            .map_err(|e| format!("Invalid arguments: {e}"))?;
        let task =
            text::checked_label(&input.task, "The task", Self::MAX_TASK_CHARS)?;
        Ok(Self { task })
    }
}

#[cfg(test)]
mod test {
    use serde_json::json;

    use super::*;

    fn parse(task: &str) -> Result<HandOver, String> {
        HandOver::parse(&json!({ "task": task }).to_string())
    }

    #[test]
    fn a_task_is_cleaned() {
        let task = parse(" Sign in to\nexample.com \u{202E}");
        let expected = HandOver {
            task: "Sign in to example.com".to_owned(),
        };
        assert_eq!(task, Ok(expected));
    }

    #[test]
    fn a_task_out_of_bounds_is_refused() {
        let long = "語".repeat(HandOver::MAX_TASK_CHARS);
        assert!(parse(&long).is_ok());
        let refused = "The task has 81 characters, and may have at most 80.";
        assert_eq!(parse(&format!("{long}a")), Err(refused.to_owned()));
        assert_eq!(parse(" \u{200F}"), Err("The task is empty.".to_owned()));
        let refused = HandOver::parse("{}").unwrap_err();
        assert!(refused.starts_with("Invalid arguments: missing field"));
        // Read as the tool reads it: of a field given twice, the last.
        let twice = r#"{"task":"a","task":"Sign in"}"#;
        assert_eq!(HandOver::parse(twice).unwrap().task, "Sign in");
    }
}
