//! A question the agent asks the user with a few answers to choose from, by
//! a call to its `ask_user` tool. Its input is the model's, so the tool and
//! the clients read it alike: a client shows as a question only what the
//! tool took as one.

use serde::Deserialize;
use serde_json::Value;

use crate::text;

/// A question and its options, each cleaned to a [`text::label`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Question {
    pub question: String,
    pub options: Vec<String>,
}

#[derive(Deserialize)]
struct Input {
    question: String,
    options: Vec<String>,
}

impl Question {
    /// The name the model calls the tool by.
    pub const TOOL: &str = "ask_user";
    pub const MAX_QUESTION_CHARS: usize = 300;
    pub const MAX_OPTION_CHARS: usize = 80;
    pub const MIN_OPTIONS: usize = 2;
    pub const MAX_OPTIONS: usize = 6;

    /// The question that a call's `input`, JSON text, asks. The harness
    /// reads a call's text to a JSON value before the tool takes it, so this
    /// reads it the same way, and a client shows what the tool took: of a
    /// field given twice, for one, the last counts.
    pub fn parse(input: &str) -> Result<Self, String> {
        let input = serde_json::from_str::<Value>(input)
            .map_err(|e| format!("Invalid arguments: {e}"))?;
        Self::from_value(input)
    }

    /// The question that a call's `input` asks, cleaned; or why it asks
    /// none, in words the model can act on.
    pub fn from_value(input: Value) -> Result<Self, String> {
        let input = serde_json::from_value::<Input>(input)
            .map_err(|e| format!("Invalid arguments: {e}"))?;
        let (min, max) = (Self::MIN_OPTIONS, Self::MAX_OPTIONS);
        if !(min..=max).contains(&input.options.len()) {
            return Err(format!("Give {min} to {max} options."));
        }
        let question = helpers::clean(
            &input.question,
            "The question",
            Self::MAX_QUESTION_CHARS,
        )?;
        let mut options = Vec::<String>::with_capacity(input.options.len());
        for (n, option) in (1..).zip(&input.options) {
            let what = format!("Option {n}");
            let option = helpers::clean(option, &what, Self::MAX_OPTION_CHARS)?;
            let lower = option.to_lowercase();
            let alike = |other: &String| other.to_lowercase() == lower;
            if let Some(at) = options.iter().position(alike) {
                let first = at + 1;
                return Err(format!("Options {first} and {n} are alike."));
            }
            options.push(option);
        }
        Ok(Self { question, options })
    }
}

mod helpers {
    use super::*;

    /// `text` as a label of at most `max` characters, or why `what` isn't
    /// one.
    pub(super) fn clean(
        text: &str,
        what: &str,
        max: usize,
    ) -> Result<String, String> {
        let label = text::label(text, usize::MAX)
            .ok_or_else(|| format!("{what} is empty."))?;
        match label.chars().count() > max {
            true => Err(format!("{what} is over {max} characters.")),
            false => Ok(label),
        }
    }
}

#[cfg(test)]
mod test {
    use serde_json::json;

    use super::*;

    fn parse(question: &str, options: &[&str]) -> Result<Question, String> {
        let input = json!({ "question": question, "options": options });
        Question::parse(&input.to_string())
    }

    #[test]
    fn a_question_is_cleaned() {
        let question =
            parse(" Which\nsize? \u{202E}", &["Small\u{200B}", "Large\t one"]);
        let expected = Question {
            question: "Which size?".to_owned(),
            options: vec!["Small".to_owned(), "Large one".to_owned()],
        };
        assert_eq!(question, Ok(expected));
    }

    #[test]
    fn a_question_out_of_bounds_is_refused() {
        let six = ["a", "b", "c", "d", "e", "f"];
        assert!(parse("Which?", &six).is_ok());
        let options = "Give 2 to 6 options.";
        assert_eq!(parse("Which?", &["a"]), Err(options.to_owned()));
        let seven = ["a", "b", "c", "d", "e", "f", "g"];
        assert_eq!(parse("Which?", &seven), Err(options.to_owned()));

        let long = "a".repeat(Question::MAX_QUESTION_CHARS);
        assert!(parse(&long, &["a", "b"]).is_ok());
        let longer = format!("{long}a");
        let refused = "The question is over 300 characters.";
        assert_eq!(parse(&longer, &["a", "b"]), Err(refused.to_owned()));
        let option = "語".repeat(Question::MAX_OPTION_CHARS);
        assert!(parse("Which?", &["a", &option]).is_ok());
        let option = format!("{option}語");
        let refused = "Option 2 is over 80 characters.";
        assert_eq!(parse("Which?", &["a", &option]), Err(refused.to_owned()));

        let empty = parse(" \u{200F}", &["a", "b"]);
        assert_eq!(empty, Err("The question is empty.".to_owned()));
        let empty = parse("Which?", &["a", "\n"]);
        assert_eq!(empty, Err("Option 2 is empty.".to_owned()));
        let alike = parse("Which?", &["Small", "Large", " small"]);
        let refused = "Options 1 and 3 are alike.";
        assert_eq!(alike, Err(refused.to_owned()));

        let refused = Question::parse(r#"{"question":"Which?"}"#).unwrap_err();
        assert!(refused.starts_with("Invalid arguments: missing field"));
    }

    /// A client reads a call's text as the tool takes it, read by the
    /// harness to a JSON value, whatever else the text holds.
    #[test]
    fn a_question_reads_as_its_tool_takes_it() {
        let tool = |text: &str| {
            let input = serde_json::from_str::<Value>(text).ok()?;
            Question::from_value(input).ok()
        };
        let which = Question {
            question: "Which?".to_owned(),
            options: vec!["S".to_owned(), "L".to_owned()],
        };
        let deep = "[".repeat(200) + &"]".repeat(200);
        let deep = format!(r#""question":"Which?","why":{deep}"#);
        let texts = [
            // Of a field given twice, the last counts.
            (r#""question":"a","question":"Which?""#, Some(which.clone())),
            // A field the tool doesn't know is ignored, unless a JSON value
            // can't hold it.
            (r#""question":"Which?","why":"x""#, Some(which)),
            (r#""question":"Which?","why":1e400"#, None),
            (r#""question":"Which?","why":"\ud800""#, None),
            (deep.as_str(), None),
            // A field of the wrong type.
            (r#""question":null"#, None),
            (r#""question":1"#, None),
        ]
        .map(|(fields, question)| {
            (format!(r#"{{{fields},"options":["S","L"]}}"#), question)
        });
        for (text, question) in &texts {
            assert_eq!(tool(text), *question, "{text}");
        }
        let misread = texts
            .iter()
            .filter(|(text, question)| Question::parse(text).ok() != *question)
            .map(|(text, _)| text)
            .collect::<Vec<_>>();
        assert!(misread.is_empty(), "Read unlike the tool: {misread:?}");
    }
}
