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
    /// none, in words the model can act on. A refusal says all that is
    /// wrong with the texts at once, and how long each over-long one is: a
    /// model can't count characters, and each refusal costs it a call.
    pub fn from_value(input: Value) -> Result<Self, String> {
        let (min, max) = (Self::MIN_OPTIONS, Self::MAX_OPTIONS);
        // The reader's own words, as "expected a sequence", say what it met
        // and not what to give.
        let input = serde_json::from_value::<Input>(input).map_err(|_| {
            format!(
                "Give `question` as a text, and `options` as a list of \
                 {min} to {max} texts, such as [\"Small\", \"Large\"]."
            )
        })?;
        if !(min..=max).contains(&input.options.len()) {
            return Err(format!("Give {min} to {max} options."));
        }

        let mut wrong = Vec::<String>::new();
        let question = text::label(&input.question, usize::MAX);
        match question.as_ref().map(|question| question.chars().count()) {
            None => wrong.push("The question is empty.".to_owned()),
            Some(chars) if chars > Self::MAX_QUESTION_CHARS => {
                let max = Self::MAX_QUESTION_CHARS;
                wrong.push(format!(
                    "The question has {chars} characters, and may have at \
                     most {max}."
                ));
            }
            Some(_) => (),
        }

        // Each option that isn't empty, by its number.
        let mut options = Vec::<(usize, String)>::new();
        // Each over the limit, by its number, with its length.
        let mut long = Vec::<(usize, usize)>::new();
        // The first two alike, by their numbers.
        let mut alike = None;
        for (n, option) in (1..).zip(&input.options) {
            let Some(option) = text::label(option, usize::MAX) else {
                wrong.push(format!("Option {n} is empty."));
                continue;
            };
            let chars = option.chars().count();
            if chars > Self::MAX_OPTION_CHARS {
                long.push((n, chars));
            }
            let lower = option.to_lowercase();
            let same =
                |(_, other): &&(usize, String)| other.to_lowercase() == lower;
            if let Some((first, _)) = options.iter().find(same) {
                alike.get_or_insert((*first, n));
            }
            options.push((n, option));
        }
        wrong.extend(helpers::too_long(&long, Self::MAX_OPTION_CHARS));
        if let Some((first, n)) = alike {
            wrong.push(format!("Options {first} and {n} are alike."));
        }

        match question {
            Some(question) if wrong.is_empty() => {
                let options =
                    options.into_iter().map(|(_, option)| option).collect();
                Ok(Self { question, options })
            }
            _ => Err(wrong.join(" ")),
        }
    }
}

mod helpers {
    /// That the options in `long`, each by its number with its length, are
    /// over `max` characters; `None` if none is.
    pub(super) fn too_long(
        long: &[(usize, usize)],
        max: usize,
    ) -> Option<String> {
        let (&(n, chars), rest) = long.split_first()?;
        let first = format!("Option {n} has {chars} characters");
        let Some((last, between)) = rest.split_last() else {
            return Some(format!("{first}, and may have at most {max}."));
        };
        let said =
            |(n, chars): &(usize, usize)| format!("option {n} has {chars}");
        let between = between
            .iter()
            .map(|each| format!(", {}", said(each)))
            .collect::<String>();
        let last = said(last);
        Some(format!(
            "{first}{between} and {last}. Each may have at most {max}."
        ))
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
        let refused =
            "The question has 301 characters, and may have at most 300.";
        assert_eq!(parse(&longer, &["a", "b"]), Err(refused.to_owned()));
        let option = "語".repeat(Question::MAX_OPTION_CHARS);
        assert!(parse("Which?", &["a", &option]).is_ok());
        let option = format!("{option}語");
        let refused = "Option 2 has 81 characters, and may have at most 80.";
        assert_eq!(parse("Which?", &["a", &option]), Err(refused.to_owned()));

        let empty = parse(" \u{200F}", &["a", "b"]);
        assert_eq!(empty, Err("The question is empty.".to_owned()));
        let empty = parse("Which?", &["a", "\n"]);
        assert_eq!(empty, Err("Option 2 is empty.".to_owned()));
        let alike = parse("Which?", &["Small", "Large", " small"]);
        let refused = "Options 1 and 3 are alike.";
        assert_eq!(alike, Err(refused.to_owned()));
    }

    /// An input of another shape is told the shape to give, whichever field
    /// is wrong: a missing one, or one text where the list goes.
    #[test]
    fn an_input_of_another_shape_is_told_the_shape() {
        let shape = "Give `question` as a text, and `options` as a list of 2 \
                     to 6 texts, such as [\"Small\", \"Large\"].";
        let inputs = [
            r#"{"question":"Which?"}"#,
            r#"{"options":["Small","Large"]}"#,
            r#"{"question":"Which?","options":"Small"}"#,
            r#"{"question":"Which?","options":["Small",2]}"#,
            r#"["Which?"]"#,
        ];
        for input in inputs {
            assert_eq!(
                Question::parse(input),
                Err(shape.to_owned()),
                "{input}"
            );
        }
        let refused = Question::parse("{").unwrap_err();
        assert!(refused.starts_with("Invalid arguments: "));
    }

    /// A refusal says all that is wrong with the texts at once, and how long
    /// each over-long one is.
    #[test]
    fn a_refusal_says_all_that_is_wrong() {
        let question = "q".repeat(301);
        let (a, b, c) = ("a".repeat(93), "b".repeat(87), "c".repeat(81));
        let refused = parse(&question, &[&a, "Small", &b, " ", "small", &c]);
        let all = "The question has 301 characters, and may have at most 300. \
                   Option 4 is empty. Option 1 has 93 characters, option 3 \
                   has 87 and option 6 has 81. Each may have at most 80. \
                   Options 2 and 5 are alike.";
        assert_eq!(refused, Err(all.to_owned()));

        let refused = parse("Which?", &[&a, &b]);
        let both = "Option 1 has 93 characters and option 2 has 87. Each may \
                    have at most 80.";
        assert_eq!(refused, Err(both.to_owned()));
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
