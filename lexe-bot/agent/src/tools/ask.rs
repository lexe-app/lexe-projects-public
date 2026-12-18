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
    /// That a request is the go-ahead for its steps, and what is still
    /// asked.
    pub const ACT_ON_REQUEST: &str = "A request to do something is the \
        user's yes to it and to each step on the way, so don't ask whether to \
        take a step the request covers. Ask for three things only: what you \
        need and can't find out, a choice that is theirs, and a yes before a \
        step that can't be taken back, where the rules below call for one.";
    /// Which choices are the user's, and how one is asked.
    pub const THEIR_CHOICE: &str = "A choice is the user's when its options \
        differ in what they get, pay or agree to, and neither their request \
        nor what you know of them says which to take. Ask about such a \
        choice before you act on it when the rest of the work depends on the \
        answer, in a question whose answers each name one option. Otherwise \
        take the option you would recommend, and say which you took and what \
        else there was. Settle every other detail yourself.";
    /// Which steps can't be taken back, and when one needs the user's yes.
    pub const NO_WAY_BACK: &str = "Some steps can't be taken back: a step \
        that spends the user's money, binds them to an order, a booking, a \
        subscription or an application, sends or posts to other people in \
        their name, or destroys something that has no copy. Before such a \
        step, the user must have said or seen everything it settles: what \
        they get, what they pay, what they agree to, and what other people \
        receive. When their request said all of it, take the step without \
        asking. For example, asked to book a table for two at eight on Friday \
        at a restaurant they named, book it, unless the page adds a charge or \
        a term. When any of it is new to them, show all of it in one message, \
        as the page or the tool gives it, then ask with one answer that takes \
        the step and one that doesn't. A price, a fee, a term, a choice you \
        made for them, and anything already there that they didn't ask for \
        are new to them. For example, asked to buy a cable for under $15, \
        show the shop, the cable, the delivery, the total and what pays \
        before you order. Take the step only on that answer, and ask again if \
        anything you showed has changed since.";
    /// That an approval asks for its own call, and that a step that can't be
    /// taken back is never taken twice, is reported, and waits in an
    /// unattended run.
    pub const AFTER_THE_STEP: &str = "A tool call that waits for the user's \
        approval asks them itself, so ask nothing before it. A step that \
        can't be taken back is never taken twice: when it fails or its result \
        is unclear, find out whether it went through before you try again. \
        Afterwards, say what was done, with any number or receipt it gave. In \
        an unattended run nobody can answer, so where such a step needs a \
        yes, stop before it and say what is ready.";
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
                    "maxLength": Question::MAX_QUESTION_CHARS,
                    "description": "The question, as plain text of at most \
                                    300 characters.",
                },
                "options": {
                    "type": "array",
                    "items": {
                        "type": "string",
                        "maxLength": Question::MAX_OPTION_CHARS,
                    },
                    "minItems": Question::MIN_OPTIONS,
                    "maxItems": Question::MAX_OPTIONS,
                    "description": "2 to 6 answers, such as [\"Small\", \
                                    \"Large\"], each as plain text of at most \
                                    80 characters, in the words the user \
                                    would say it in. For a choice, each \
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
            Self::ACT_ON_REQUEST,
            Self::THEIR_CHOICE,
            Self::NO_WAY_BACK,
            Self::AFTER_THE_STEP,
        ]
    }

    fn ends_turn(&self) -> bool {
        true
    }

    async fn run(
        &self,
        input: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        Question::from_value(input).map_err(ToolError::Failed)?;
        Ok(Self::ASKED.to_owned())
    }
}
