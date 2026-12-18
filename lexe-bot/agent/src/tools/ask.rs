//! `ask_user`: a question for the user with a few answers to choose from,
//! which ends the turn. The user's answer is their next message.

use async_trait::async_trait;
use lexe_bot_core::{
    log::{Gate, Mode},
    question::Question,
};
use serde_json::{Value, json};

use crate::tools::{Tool, ToolContext, ToolError};

pub struct AskTool;

impl AskTool {
    /// What a call that asked says.
    pub const ASKED: &str =
        "Asked. The user's answer comes as their next message.";
    /// How a choice and the go-ahead to act on it are asked.
    pub const CHOICE_FIRST: &str = "A choice among options, such as which \
                                    product, time, fare or room, is a \
                                    question of its own: it asks only which, \
                                    and each answer names one option. Whether \
                                    to book, buy, reserve or put the choice \
                                    in a cart is a later question, once they \
                                    have chosen. Only after their yes to it, \
                                    ask for what that needs, such as a \
                                    traveller's name and birth date.";
    /// Why a call fails in a turn nobody attends.
    pub const UNATTENDED: &str = "Nobody can answer a question in an \
                                  unattended run. Decide for yourself, or \
                                  say in your reply what you need to know.";
}

#[async_trait]
impl Tool for AskTool {
    fn name(&self) -> &str {
        Question::TOOL
    }

    fn description(&self) -> &str {
        "Ask the user a question with a few answers to choose from. They see \
         the question with a button for each option, and may tap one or \
         write something else. Your turn ends with this call, and their \
         answer comes as their next message."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "question": {
                    "type": "string",
                    "description": "The question, as plain text of at most \
                                    300 characters. A choice asks only which \
                                    option; whether to book or buy it is a \
                                    later question.",
                },
                "options": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "2 to 6 answers, each as plain text of at \
                                    most 80 characters, in the words the \
                                    user would say it in. For a choice, each \
                                    answer names one option.",
                },
            },
            "required": ["question", "options"],
        })
    }

    fn gate(&self, _: Mode, _: &Value) -> Option<Gate> {
        None
    }

    fn snippet(&self) -> Option<&str> {
        Some("Ask the user to choose between a few answers")
    }

    fn guidelines(&self) -> &[&str] {
        &[
            "When you need the user to choose before you can go on, and the \
             choice has a few known answers, ask with ask_user: the user sees \
             a button for each option, and may tap one or write something \
             else. Otherwise ask in words.",
            "Your turn ends with ask_user, so say what you have to say in \
             your message before the call: what you did and found, the \
             figures and the links. The question itself is one or two short \
             sentences. Ask one question at a time.",
            Self::CHOICE_FIRST,
        ]
    }

    fn ends_turn(&self) -> bool {
        true
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        if cx.unattended() {
            return Err(ToolError::Failed(Self::UNATTENDED.to_owned()));
        }
        Question::from_value(input).map_err(ToolError::Failed)?;
        Ok(Self::ASKED.to_owned())
    }
}
