//! `edit`: exact replacements in one file, as Pi makes them.
//!
//! An edit's `oldText` is looked for exactly first. Failing that, the file
//! and the text are compared loosely: Unicode compatibility forms, trailing
//! spaces, and typographic quotes, dashes and spaces are ignored. The lines
//! such a match touches are rewritten, and every other line keeps its bytes.

use async_trait::async_trait;
use lexe_bot_core::log::{Gate, Mode};
use serde::Deserialize;
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use crate::tools::{
    Tool, ToolContext, ToolError, args, changes, model_path, read,
};

pub struct EditTool;

#[derive(Deserialize)]
struct Input {
    path: String,
    edits: Vec<Edit>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Edit {
    old_text: String,
    new_text: String,
}

#[async_trait]
impl Tool for EditTool {
    fn name(&self) -> &str {
        "edit"
    }

    fn description(&self) -> &str {
        "Edit a single file using exact text replacement. Every \
         edits[].oldText must match a unique, non-overlapping region of the \
         original file. If two changes affect the same block or nearby lines, \
         merge them into one edit instead of emitting overlapping edits. Do \
         not include large unchanged regions just to connect distant changes."
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path to the file to edit (relative or \
                        absolute)",
                },
                "edits": {
                    "type": "array",
                    "description": "One or more targeted replacements. Each \
                        edit is matched against the original file, not \
                        incrementally. Do not include overlapping or nested \
                        edits. If two changes touch the same block or nearby \
                        lines, merge them into one edit instead.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "oldText": {
                                "type": "string",
                                "description": "Exact text for one targeted \
                                    replacement. It must be unique in the \
                                    original file and must not overlap with \
                                    any other edits[].oldText in the same \
                                    call.",
                            },
                            "newText": {
                                "type": "string",
                                "description": "Replacement text for this \
                                    targeted edit.",
                            },
                        },
                        "required": ["oldText", "newText"],
                    },
                },
            },
            "required": ["path", "edits"],
        })
    }

    fn gate(&self, mode: Mode, _: &Value) -> Option<Gate> {
        changes(mode)
    }

    fn needs_computer(&self) -> bool {
        true
    }

    fn snippet(&self) -> Option<&str> {
        Some(
            "Make precise file edits with exact text replacement, including \
             multiple disjoint edits in one call",
        )
    }

    fn guidelines(&self) -> &[&str] {
        &[
            "Use edit for precise changes (edits[].oldText must match exactly)",
            "When changing multiple separate locations in one file, use one \
                edit call with multiple entries in edits[] instead of multiple \
                edit calls",
            "Each edits[].oldText is matched against the original file, not \
                after earlier edits are applied. Do not emit overlapping or \
                nested edits. Merge nearby changes into one edit.",
            "Keep edits[].oldText as small as possible while still being \
                unique in the file. Do not pad with large unchanged regions.",
        ]
    }

    async fn run(
        &self,
        input: Value,
        cx: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let input = Self::repair(input);
        let Input { path: shown, edits } =
            args::read(self, &input).map_err(ToolError::Failed)?;
        if edits.is_empty() {
            let msg = "Edit tool input is invalid. edits must contain at \
                       least one replacement.";
            return Err(ToolError::Failed(msg.to_owned()));
        }
        let computer = cx.computer().await?;
        let path = model_path(&shown);
        // One byte past the cap tells a file over it.
        let raw = computer.read(path, Some(0..read::MAX_FILE + 1)).await?.data;
        if u64::try_from(raw.len()).is_ok_and(|len| len > read::MAX_FILE) {
            return Err(ToolError::Failed(format!(
                "{shown} is too large to edit. Use shell to change it."
            )));
        }
        // An edit would garble bytes that aren't UTF-8 elsewhere in the file.
        let Ok(raw) = String::from_utf8(raw) else {
            return Err(ToolError::Failed(format!(
                "{shown} isn't UTF-8 text, which edit can't keep as it is. \
                 Use shell to change it."
            )));
        };

        let (bom, content) = match raw.strip_prefix('\u{FEFF}') {
            Some(content) => ("\u{FEFF}", content),
            None => ("", &*raw),
        };
        let crlf = matches!(
            (content.find("\r\n"), content.find('\n')),
            (Some(crlf), Some(lf)) if crlf < lf
        );
        let content = helpers::to_lf(content);
        let edited = helpers::apply(&content, &edits, &shown)
            .map_err(ToolError::Failed)?;
        let edited = match crlf {
            true => edited.replace('\n', "\r\n"),
            false => edited,
        };
        computer
            .write(path, format!("{bom}{edited}").as_bytes())
            .await?;
        let n = edits.len();
        Ok(format!("Successfully replaced {n} block(s) in {shown}."))
    }
}

impl EditTool {
    /// `input` with the shapes models send besides an array of edits: `edits`
    /// as JSON text, one edit alone, or `oldText` and `newText` beside `path`.
    fn repair(input: Value) -> Value {
        let Value::Object(mut input) = input else {
            return input;
        };
        let is_edit = |value: &Value| {
            matches!(
                (value.get("oldText"), value.get("newText")),
                (Some(Value::String(_)), Some(Value::String(_)))
            )
        };
        match input.get("edits") {
            Some(Value::String(text)) =>
                if let Ok(parsed) = serde_json::from_str::<Value>(text) {
                    if parsed.is_array() {
                        input.insert("edits".to_owned(), parsed);
                    } else if is_edit(&parsed) {
                        input.insert("edits".to_owned(), json!([parsed]));
                    }
                },
            Some(edit) if is_edit(edit) => {
                let edit = edit.clone();
                input.insert("edits".to_owned(), json!([edit]));
            }
            _ => (),
        }
        let flat = matches!(
            (input.get("oldText"), input.get("newText")),
            (Some(Value::String(_)), Some(Value::String(_)))
        );
        if flat {
            let old_text = input.remove("oldText");
            let new_text = input.remove("newText");
            let mut edits = match input.remove("edits") {
                Some(Value::Array(edits)) => edits,
                _ => Vec::new(),
            };
            edits.push(json!({ "oldText": old_text, "newText": new_text }));
            input.insert("edits".to_owned(), Value::Array(edits));
        }
        Value::Object(input)
    }
}

mod helpers {
    use super::*;

    pub(super) fn to_lf(text: &str) -> String {
        text.replace("\r\n", "\n").replace('\r', "\n")
    }

    /// `content` with `edits` made, each matched against `content` as it was.
    /// Every edit must match once, and none may overlap, or none is made.
    pub(super) fn apply(
        content: &str,
        edits: &[Edit],
        shown: &str,
    ) -> Result<String, String> {
        let total = edits.len();
        let edits = edits
            .iter()
            .map(|edit| Edit {
                old_text: to_lf(&edit.old_text),
                new_text: to_lf(&edit.new_text),
            })
            .collect::<Vec<_>>();
        if let Some(index) =
            edits.iter().position(|edit| edit.old_text.is_empty())
        {
            let name = match total {
                1 => "oldText".to_owned(),
                _ => format!("edits[{index}].oldText"),
            };
            return Err(format!("{name} must not be empty in {shown}."));
        }

        // Loosely, if any edit needs it, so that all match the same text.
        let loose = edits.iter().any(|edit| !content.contains(&edit.old_text));
        let base = match loose {
            true => loosen(content),
            false => content.to_owned(),
        };

        let mut matched = Vec::new();
        for (index, edit) in edits.iter().enumerate() {
            let old = match loose {
                true => loosen(&edit.old_text),
                false => edit.old_text.clone(),
            };
            let Some(at) = base.find(&old) else {
                return Err(match total {
                    1 => format!(
                        "Could not find the exact text in {shown}. The old \
                         text must match exactly including all whitespace \
                         and newlines."
                    ),
                    _ => format!(
                        "Could not find edits[{index}] in {shown}. The \
                         oldText must match exactly including all whitespace \
                         and newlines."
                    ),
                });
            };
            let found = base.matches(&old).count();
            if found > 1 {
                return Err(match total {
                    1 => format!(
                        "Found {found} occurrences of the text in {shown}. \
                         The text must be unique. Please provide more context \
                         to make it unique."
                    ),
                    _ => format!(
                        "Found {found} occurrences of edits[{index}] in \
                         {shown}. Each oldText must be unique. Please provide \
                         more context to make it unique."
                    ),
                });
            }
            matched.push(Replacement {
                edit: index,
                at,
                len: old.len(),
                new_text: edit.new_text.clone(),
            });
        }

        matched.sort_by_key(|replacement| replacement.at);
        for pair in matched.windows(2) {
            if pair[0].at + pair[0].len > pair[1].at {
                let (a, b) = (pair[0].edit, pair[1].edit);
                return Err(format!(
                    "edits[{a}] and edits[{b}] overlap in {shown}. Merge \
                     them into one edit or target disjoint regions."
                ));
            }
        }

        let edited = match loose {
            true => replace_keeping_lines(content, &base, &matched)?,
            false => replace(&base, &matched, 0),
        };
        if edited == content {
            return Err(match total {
                1 => format!(
                    "No changes made to {shown}. The replacement produced \
                     identical content. This might indicate an issue with \
                     special characters or the text not existing as \
                     expected."
                ),
                _ => format!(
                    "No changes made to {shown}. The replacements produced \
                     identical content."
                ),
            });
        }
        Ok(edited)
    }

    /// An edit's match, in the text matched against.
    #[derive(Clone, Debug)]
    struct Replacement {
        /// The edit's index.
        edit: usize,
        at: usize,
        len: usize,
        new_text: String,
    }

    /// `text`, which starts at `offset` in the matched text, with
    /// `replacements`, sorted, made in it.
    fn replace(
        text: &str,
        replacements: &[Replacement],
        offset: usize,
    ) -> String {
        let mut text = text.to_owned();
        // The last first, so that earlier offsets hold.
        for replacement in replacements.iter().rev() {
            let start = replacement.at - offset;
            text.replace_range(
                start..start + replacement.len,
                &replacement.new_text,
            );
        }
        text
    }

    /// `original` with `replacements` made, which were matched against
    /// `base`, its loose form. The lines each touches are taken from `base`
    /// and rewritten, and the others are copied from `original`.
    fn replace_keeping_lines(
        original: &str,
        base: &str,
        replacements: &[Replacement],
    ) -> Result<String, String> {
        let original_lines = original.split_inclusive('\n').collect::<Vec<_>>();
        // Each line of `base` as a range of it.
        let mut base_lines = Vec::new();
        let mut offset = 0;
        for line in base.split_inclusive('\n') {
            base_lines.push((offset, offset + line.len()));
            offset += line.len();
        }
        if original_lines.len() != base_lines.len() {
            let msg = "Cannot preserve unchanged lines because the base \
                       content has a different line count.";
            return Err(msg.to_owned());
        }
        let outside =
            || "Replacement range is outside the base content.".to_owned();

        // Runs of lines, from and to, and the replacements in each.
        let mut groups: Vec<(usize, usize, Vec<Replacement>)> = Vec::new();
        for replacement in replacements {
            let start = base_lines
                .iter()
                .position(|(from, to)| (*from..*to).contains(&replacement.at))
                .ok_or_else(outside)?;
            let end_at = replacement.at + replacement.len;
            let mut end = start;
            while end < base_lines.len() && base_lines[end].1 < end_at {
                end += 1;
            }
            if end >= base_lines.len() {
                return Err(outside());
            }
            let end = end + 1;
            match groups.last_mut() {
                Some(group) if start < group.1 => {
                    group.1 = group.1.max(end);
                    group.2.push(replacement.clone());
                }
                _ => groups.push((start, end, vec![replacement.clone()])),
            }
        }

        let mut edited = String::with_capacity(original.len());
        let mut next = 0;
        for (start, end, replacements) in &groups {
            edited.extend(original_lines[next..*start].iter().copied());
            let (from, to) = (base_lines[*start].0, base_lines[end - 1].1);
            edited.push_str(&replace(&base[from..to], replacements, from));
            next = *end;
        }
        edited.extend(original_lines[next..].iter().copied());
        Ok(edited)
    }

    /// The loose form of `text`: NFKC, no trailing whitespace on any line, and
    /// ASCII quotes, hyphens and spaces for their typographic variants.
    fn loosen(text: &str) -> String {
        let nfkc = text.nfkc().collect::<String>();
        nfkc.split('\n')
            .map(|line| line.trim_end_matches(is_js_whitespace))
            .collect::<Vec<_>>()
            .join("\n")
            .chars()
            .map(|c| match c {
                '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => '\'',
                '\u{201C}'..='\u{201F}' => '"',
                '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
                '\u{A0}'
                | '\u{2002}'..='\u{200A}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}' => ' ',
                c => c,
            })
            .collect()
    }

    /// What JavaScript's `trimEnd` trims, by which Pi defines the loose form.
    fn is_js_whitespace(c: char) -> bool {
        matches!(
            c,
            '\t' | '\n'
                | '\u{B}'
                | '\u{C}'
                | '\r'
                | ' '
                | '\u{A0}'
                | '\u{1680}'
                | '\u{2000}'
                ..='\u{200A}'
                    | '\u{2028}'
                    | '\u{2029}'
                    | '\u{202F}'
                    | '\u{205F}'
                    | '\u{3000}'
                    | '\u{FEFF}'
        )
    }
}

#[cfg(test)]
mod test {
    use std::path::Path;

    use futures_executor::block_on;
    use lexe_bot_core::session::ComputerState;

    use super::*;
    use crate::{
        computer::Computer,
        test_utils::MemoryComputer,
        tools::test::{failure, run},
    };

    fn edit(old: &str, new: &str) -> Value {
        json!({ "oldText": old, "newText": new })
    }

    /// Edits `content` in a file, returning the result and the file after.
    fn edit_file(
        content: &str,
        edits: Value,
    ) -> (Result<String, ToolError>, String) {
        let computer = MemoryComputer::new(ComputerState::Ready);
        block_on(computer.write(Path::new("f.txt"), content.as_bytes()))
            .unwrap();
        let input = json!({ "path": "f.txt", "edits": edits });
        let (result, _) = run(&EditTool, &computer, input);
        let after = String::from_utf8(computer.file("f.txt").unwrap()).unwrap();
        (result, after)
    }

    #[test]
    fn edits_replace_exact_text() {
        let (result, after) = edit_file(
            "one\ntwo\nthree\n",
            json!([edit("one", "1"), edit("three", "3")]),
        );
        assert_eq!(
            result.unwrap(),
            "Successfully replaced 2 block(s) in f.txt."
        );
        assert_eq!(after, "1\ntwo\n3\n");

        // Line endings and a byte order mark are kept.
        let (_, after) =
            edit_file("\u{FEFF}a\r\nb\r\n", json!([edit("a\nb", "c\nd")]));
        assert_eq!(after, "\u{FEFF}c\r\nd\r\n");
    }

    #[test]
    fn edits_that_dont_fit_change_nothing() {
        let content = "same\nsame\nother\n";
        let (result, after) = edit_file(content, json!([edit("missing", "x")]));
        assert!(
            failure(result)
                .starts_with("Could not find the exact text in f.txt.")
        );
        assert_eq!(after, content);

        let (result, _) = edit_file(content, json!([edit("same", "x")]));
        assert!(failure(result).starts_with("Found 2 occurrences of the text"));

        let edits = json!([edit("other", "x"), edit("her", "y")]);
        let (result, _) = edit_file(content, edits);
        assert_eq!(
            failure(result),
            "edits[0] and edits[1] overlap in f.txt. Merge them into one edit \
             or target disjoint regions."
        );

        let (result, _) = edit_file(content, json!([edit("other", "other")]));
        assert!(failure(result).starts_with("No changes made to f.txt."));
        let (result, _) = edit_file(content, json!([]));
        assert!(failure(result).contains("at least one replacement"));
        let (result, _) = edit_file(content, json!([edit("", "x")]));
        assert_eq!(failure(result), "oldText must not be empty in f.txt.");
    }

    /// Typographic quotes and trailing spaces in the file still match, and
    /// only the lines matched loosely are rewritten.
    #[test]
    fn edits_match_loosely_when_they_must() {
        let content = "keep “this”  \nsay ‘hi’ there\nend\n";
        let (result, after) =
            edit_file(content, json!([edit("say 'hi' there", "say bye")]));
        result.unwrap();
        assert_eq!(after, "keep “this”  \nsay bye\nend\n");
    }

    /// A file that isn't UTF-8 is left as it is.
    #[test]
    fn a_file_that_isnt_utf8_is_refused() {
        let computer = MemoryComputer::new(ComputerState::Ready);
        let latin1 = b"caf\xe9 au lait\n";
        block_on(computer.write(Path::new("f.txt"), latin1)).unwrap();
        let input = json!({ "path": "f.txt", "edits": [edit("lait", "miel")] });
        let (result, _) = run(&EditTool, &computer, input);
        assert!(failure(result).contains("isn't UTF-8"));
        assert_eq!(computer.file("f.txt").unwrap(), latin1);
    }

    /// A file over `read`'s cap is left as it is.
    #[test]
    fn a_file_too_large_is_refused() {
        let computer = MemoryComputer::new(ComputerState::Ready);
        let len = usize::try_from(read::MAX_FILE).unwrap() + 1;
        block_on(computer.write(Path::new("f.txt"), &vec![b'a'; len])).unwrap();
        let input = json!({ "path": "f.txt", "edits": [edit("aaa", "b")] });
        let (result, _) = run(&EditTool, &computer, input);
        assert!(failure(result).contains("too large to edit"));
        assert_eq!(computer.file("f.txt").unwrap().len(), len);
    }

    #[test]
    fn misshapen_input_is_repaired() {
        let content = "a b c\n";
        let as_text = json!({
            "path": "f.txt",
            "edits": "[{\"oldText\":\"a\",\"newText\":\"x\"}]",
        });
        assert_eq!(EditTool::repair(as_text)["edits"][0], edit("a", "x"));
        let one = json!({ "path": "f.txt", "edits": edit("b", "y") });
        assert_eq!(EditTool::repair(one)["edits"], json!([edit("b", "y")]));
        let flat = json!({ "path": "f.txt", "oldText": "c", "newText": "z" });
        assert_eq!(EditTool::repair(flat)["edits"], json!([edit("c", "z")]));

        let (result, after) = edit_file(content, json!(edit("a b", "ab")));
        result.unwrap();
        assert_eq!(after, "ab c\n");
    }
}
