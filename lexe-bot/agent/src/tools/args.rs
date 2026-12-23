//! A call's input, read as its tool's own type, or why it can't be.
//!
//! serde says why in Rust's terms, mostly without the field, which a weak
//! model can't act on. The tool's entry says what each field is, so once
//! serde has refused an input, the refusal is made from the entry instead.

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::Tool;

/// The most faults a refusal names.
const MAX_FAULTS: usize = 5;

/// Reads `tool`'s `input` as `T`. An input that doesn't fit is refused in
/// the words of [`misfit`], or else in the JSON library's.
pub fn read<T: DeserializeOwned>(
    tool: &dyn Tool,
    input: &Value,
) -> Result<T, String> {
    T::deserialize(input).map_err(|e| {
        let why = format!("Invalid arguments: {e}");
        refusal(tool, input, why)
    })
}

/// The refusal of `tool`'s `input`, which its type refused as `why` says:
/// in the words of [`misfit`], or else `why`.
pub fn refusal(tool: &dyn Tool, input: &Value, why: String) -> String {
    misfit(&tool.schema(), input).unwrap_or(why)
}

/// Why `input` doesn't fit `schema`, a tool's entry for its input: each
/// field that is missing or of the wrong kind, by its path, with what to
/// give. `None` if the schema finds no fault.
///
/// It reads a schema's `type`, `properties`, `required`, `items` and
/// `enum`, and finds no fault by anything else.
pub fn misfit(schema: &Value, input: &Value) -> Option<String> {
    let mut faults = helpers::faults(schema, input, "");
    faults.truncate(MAX_FAULTS);
    (!faults.is_empty()).then(|| faults.join(" "))
}

mod helpers {
    use serde_json::json;

    use super::*;

    /// Each fault of `value`, at `path` in the input, which is empty for
    /// the input itself: in the order of `schema`'s properties, and none
    /// below another.
    pub(super) fn faults(
        schema: &Value,
        value: &Value,
        path: &str,
    ) -> Vec<String> {
        let whole = |n: f64| n.fract() == 0.0;
        let (kind, fits) = match schema["type"].as_str() {
            Some("string") => ("a text", value.is_string()),
            Some("number") => ("a number", value.is_number()),
            Some("integer") =>
                ("a whole number", value.as_f64().is_some_and(whole)),
            Some("boolean") => ("true or false", value.is_boolean()),
            Some("array") => ("a list", value.is_array()),
            Some("object") => ("an object", value.is_object()),
            _ => ("", true),
        };
        if !fits && path.is_empty() {
            let why = "Give the input as an object with the tool's fields.";
            return vec![why.to_owned()];
        }
        if !fits {
            let example = example(schema, value)
                .map(|example| format!(", such as {example}"))
                .unwrap_or_default();
            return vec![format!("Give `{path}` as {kind}{example}.")];
        }
        if let Some(allowed) = schema["enum"].as_array()
            && !allowed.contains(value)
        {
            let allowed = allowed.iter().map(Value::to_string);
            let allowed = allowed.collect::<Vec<_>>().join(", ");
            return vec![format!("Give `{path}` as one of {allowed}.")];
        }

        match value {
            Value::Object(fields) => {
                let properties = schema["properties"].as_object();
                let properties = properties.into_iter().flatten();
                let found = properties.flat_map(|(name, schema_of)| {
                    let path = match path {
                        "" => name.clone(),
                        path => format!("{path}.{name}"),
                    };
                    match fields.get(name).filter(|value| !value.is_null()) {
                        Some(value) => faults(schema_of, value, &path),
                        None if requires(schema, name) =>
                            vec![missing(schema_of, &path)],
                        None => Vec::new(),
                    }
                });
                found.collect()
            }
            Value::Array(items) => {
                let found = items.iter().enumerate().flat_map(|(i, item)| {
                    faults(&schema["items"], item, &format!("{path}[{i}]"))
                });
                found.collect()
            }
            _ => Vec::new(),
        }
    }

    /// Whether `schema`, an object's, requires its field `name`.
    fn requires(schema: &Value, name: &str) -> bool {
        let required = schema["required"].as_array();
        required.is_some_and(|required| required.iter().any(|r| r == name))
    }

    /// The fault of a required field at `path` that isn't given: its
    /// description, as a sentence, so that another fault can follow it.
    fn missing(schema: &Value, path: &str) -> String {
        let description = schema["description"].as_str().unwrap_or_default();
        match description.trim_end() {
            "" => format!("Give `{path}`."),
            sentence if sentence.ends_with(['.', '!', '?']) =>
                format!("Give `{path}`: {sentence}"),
            words => format!("Give `{path}`: {words}."),
        }
    }

    /// `value`, of the wrong kind for `schema`, as the kind it wants, if it
    /// reads as one: a text that holds it as JSON, or an item alone, as a
    /// list of it. A list or an object held in a text is no item.
    fn example(schema: &Value, value: &Value) -> Option<Value> {
        let kind = schema["type"].as_str().filter(|kind| *kind != "boolean")?;
        let fits = |schema: &Value, value: &Value| {
            schema["type"].is_string() && faults(schema, value, "").is_empty()
        };
        let text = value.as_str().map(str::trim);
        let held = text.and_then(|t| serde_json::from_str::<Value>(t).ok());
        let holds_many =
            held.as_ref().is_some_and(|v| v.is_array() || v.is_object());

        held.filter(|held| fits(schema, held)).or_else(|| {
            let alone = kind == "array" && !holds_many;
            (alone && fits(&schema["items"], value)).then(|| json!([value]))
        })
    }
}

#[cfg(test)]
mod test {
    use serde_json::json;

    use super::*;

    /// An entry with a field of each kind.
    fn entry() -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "The file." },
                "title": { "type": "string" },
                "offset": { "type": "number" },
                "count": { "type": "integer" },
                "all": { "type": "boolean" },
                "stage": { "type": "string", "enum": ["new", "old"] },
                "to": { "type": "array", "items": { "type": "string" } },
                "repeat": {
                    "type": "object",
                    "properties": {
                        "every": {
                            "type": "string",
                            "description": "How often.",
                        },
                        "days": {
                            "type": "array",
                            "items": {
                                "type": "string",
                                "enum": ["mon", "tue"],
                            },
                        },
                    },
                    "required": ["every"],
                },
                "edits": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": { "old": { "type": "string" } },
                        "required": ["old"],
                    },
                },
            },
            "required": ["path", "title"],
        })
    }

    /// [`misfit`] of an input that fits [`entry`], but for `fields`.
    fn misfit_of(fields: Value) -> Option<String> {
        let mut input = json!({ "path": "a.txt", "title": "A" });
        for (name, value) in fields.as_object().unwrap() {
            input[name] = value.clone();
        }
        misfit(&entry(), &input)
    }

    /// Each kind of fault, in the words that say what to give.
    #[test]
    fn faults() {
        let cases = [
            // Required, and absent or null.
            (json!({ "path": null }), "Give `path`: The file."),
            (json!({ "title": null }), "Give `title`."),
            (json!({ "repeat": {} }), "Give `repeat.every`: How often."),
            // Of the wrong kind.
            (json!({ "path": 1 }), "Give `path` as a text."),
            (json!({ "offset": true }), "Give `offset` as a number."),
            (json!({ "count": 1.5 }), "Give `count` as a whole number."),
            (json!({ "all": "true" }), "Give `all` as true or false."),
            (json!({ "to": 1 }), "Give `to` as a list."),
            (json!({ "repeat": "week" }), "Give `repeat` as an object."),
            // One item, where a list is wanted.
            (
                json!({ "to": "a@b.example" }),
                "Give `to` as a list, such as [\"a@b.example\"].",
            ),
            (
                json!({ "repeat": { "every": "week", "days": "mon" } }),
                "Give `repeat.days` as a list, such as [\"mon\"].",
            ),
            (
                json!({ "edits": { "old": "a" } }),
                "Give `edits` as a list, such as [{\"old\":\"a\"}].",
            ),
            // A text that holds what is wanted as JSON.
            (
                json!({ "to": " [\"a@b.example\"] " }),
                "Give `to` as a list, such as [\"a@b.example\"].",
            ),
            (
                json!({ "repeat": "{\"every\":\"week\"}" }),
                "Give `repeat` as an object, such as {\"every\":\"week\"}.",
            ),
            // One that holds a list or an object that doesn't fit.
            (json!({ "to": "[1, 2]" }), "Give `to` as a list."),
            (json!({ "to": "{\"a\":1}" }), "Give `to` as a list."),
            (json!({ "repeat": "{}" }), "Give `repeat` as an object."),
            // One that the list wouldn't take.
            (
                json!({ "repeat": { "every": "week", "days": "monday" } }),
                "Give `repeat.days` as a list.",
            ),
            // A text that reads as a number, or doesn't.
            (
                json!({ "offset": "10" }),
                "Give `offset` as a number, such as 10.",
            ),
            (
                json!({ "count": "10" }),
                "Give `count` as a whole number, such as 10.",
            ),
            (json!({ "count": "1.5" }), "Give `count` as a whole number."),
            (json!({ "offset": "ten" }), "Give `offset` as a number."),
            // Not one of the values it may have.
            (
                json!({ "stage": "older" }),
                "Give `stage` as one of \"new\", \"old\".",
            ),
            // An item of a list, from 0.
            (json!({ "to": ["a", 1] }), "Give `to[1]` as a text."),
            (json!({ "to": [null] }), "Give `to[0]` as a text."),
            (
                json!({ "edits": [{ "old": "a" }, {}] }),
                "Give `edits[1].old`.",
            ),
            // Several, in the entry's order, none below another.
            (
                json!({ "repeat": 1, "offset": "ten", "title": null }),
                "Give `title`. Give `offset` as a number. Give `repeat` as \
                 an object.",
            ),
            // At most five.
            (
                json!({ "to": [1, 2, 3, 4, 5, 6] }),
                "Give `to[0]` as a text. Give `to[1]` as a text. Give \
                 `to[2]` as a text. Give `to[3]` as a text. Give `to[4]` as \
                 a text.",
            ),
        ];
        for (fields, refusal) in cases {
            let found = misfit_of(fields.clone());
            assert_eq!(found.as_deref(), Some(refusal), "{fields}");
        }

        let refusal = "Give the input as an object with the tool's fields.";
        for input in [json!(null), json!("a.txt"), json!(["a.txt"])] {
            assert_eq!(misfit(&entry(), &input).as_deref(), Some(refusal));
        }
    }

    /// A missing field's description ends its sentence before the next
    /// fault, whether or not the entry's does, and an empty one is none.
    #[test]
    fn descriptions_end() {
        fn described(description: &str) -> Value {
            json!({ "type": "string", "description": description })
        }

        let schema = json!({
            "type": "object",
            "properties": {
                "secret": described("The secret's name"),
                "url": described("Its address."),
                "why": described("What for? "),
                "note": described(" "),
                "body": described(""),
            },
            "required": ["secret", "url", "why", "note", "body"],
        });
        let refusal = "Give `secret`: The secret's name. Give `url`: Its \
                       address. Give `why`: What for? Give `note`. Give \
                       `body`.";
        assert_eq!(misfit(&schema, &json!({})).as_deref(), Some(refusal));
    }

    /// No fault in an input that fits: a null in a field that isn't
    /// required, a whole number written as a float, and a field the entry
    /// doesn't name. Nor by what of a schema isn't read.
    #[test]
    fn what_fits() {
        for fields in [
            json!({}),
            json!({ "offset": 1.5, "count": 3.0, "all": false }),
            json!({ "stage": "old", "to": ["a"], "edits": [{ "old": "a" }] }),
            json!({ "repeat": { "every": "week", "days": ["mon", "tue"] } }),
            json!({ "stage": null, "count": null, "repeat": null }),
            json!({ "mode": 1 }),
        ] {
            assert_eq!(misfit_of(fields.clone()), None, "{fields}");
        }

        let unread = json!({
            "type": "object",
            "properties": {
                "either": { "oneOf": [{ "type": "string" }] },
                "any": { "anyOf": [{ "type": "string" }] },
                "named": { "type": ["string", "null"] },
                "elsewhere": { "$ref": "#/$defs/a" },
                "short": { "type": "string", "maxLength": 1 },
                "list": { "type": "array" },
            },
        });
        let input = json!({
            "either": 1, "any": 1, "named": 1, "elsewhere": 1,
            "short": "long", "list": [1, "a"],
        });
        assert_eq!(misfit(&unread, &input), None);
        assert_eq!(misfit(&json!({}), &input), None);
        // Nor is there an example of an item it can't check.
        let list = misfit(&unread, &json!({ "list": "a" }));
        assert_eq!(list.as_deref(), Some("Give `list` as a list."));
    }
}
