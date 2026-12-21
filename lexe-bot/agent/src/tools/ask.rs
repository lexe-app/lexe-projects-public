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
    /// That a request is the go-ahead for its steps and no others, and what
    /// is still asked.
    pub const ACT_ON_REQUEST: &str = "A request to do something is the user's \
        yes to it and to each step on the way, so don't ask whether to take a \
        step the request covers: asked to book a table, book it. A step the \
        request doesn't cover is not yours to take: asked to find a \
        restaurant, don't book it. Ask for three things only: what you need \
        and can't find out, a choice that is theirs, and a yes before a step \
        that can't be taken back, where the rules below call for one.";
    /// Which choices are the user's, and how one is asked.
    pub const THEIR_CHOICE: &str = "A choice is the user's when its options \
        differ in what they get, pay or agree to, and neither their request \
        nor what you know of them says which to take. Ask about such a \
        choice before you act on it when the rest of the work depends on the \
        answer, in a question whose answers each name one option. Otherwise \
        take the option you would recommend, and say which you took and what \
        else there was. Settle every other detail yourself. A request that \
        hands you the pick, such as 'a good ramen place' or 'the cheapest', \
        is settled by picking: take the one you would recommend and say why.";
    /// Which steps can't be taken back, and when one needs the user's yes.
    pub const NO_WAY_BACK: &str = "Some steps can't be taken back: a step \
        that spends the user's money, binds them to an order, a booking, a \
        subscription or an application, sends or posts to other people in \
        their name, or destroys something that has no copy. When their \
        request asked for such a step and it costs them nothing, take it, and \
        say afterwards what you did. For example, asked to book a table for \
        two on Friday at seven at a good ramen place, pick the place, book \
        it, and say which you booked. A step that charges them or commits \
        them to pay needs their yes to what it settles, also when they asked \
        for it: show in one message what they get, the total with every fee, \
        what pays and the terms, as the page or the tool gives it. For \
        example, asked to buy a cable for under $15, show the shop, the \
        cable, the delivery, the total and what pays. In your browser, the \
        press that pays says so in its call and the user is asked on a card, \
        so ask nothing yourself. Anywhere else, ask with one answer that \
        takes the step and one that doesn't, take it only on that answer, and \
        ask again if anything you showed has changed since. Where the page \
        holds something they didn't ask for, such as other things in a cart \
        or an extra the site added, say so and ask before the step.";
    /// That an approval asks for its own call, and that a step that can't be
    /// taken back is never taken twice, is reported, and waits in an
    /// unattended run.
    pub const AFTER_THE_STEP: &str = "A tool call that waits for the user's \
        approval asks them itself, so ask nothing before it. A step that \
        can't be taken back is never taken twice: when it fails or its result \
        is unclear, find out whether it went through before you try again. \
        Afterwards, say what was done, with any number or receipt it gave. In \
        an unattended run nobody can answer a question, so where such a step \
        needs an answer of theirs, stop before it and say what is ready. A \
        call that waits for approval can still be made there: it waits for \
        them.";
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
