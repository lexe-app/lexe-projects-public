//! Read memory calls before flattening can hide a second encoding or a
//! JSON map can replace the first of two arguments with the same name.

use std::{fmt, marker::PhantomData};

use lexe_bot_core::{
    log::{Node, Part, Payload, Prompt},
    seal,
};
use serde::{
    Deserialize, Deserializer,
    de::{self, value::MapAccessDeserializer},
};
use serde_json::{Map, Value};

use super::{Arguments, Entry, Version};
use crate::agent::AgentHarness;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    #[serde(rename = "v")]
    _version: Version,
    #[serde(default)]
    calls: Vec<Object<MemoryCall>>,
    #[serde(default)]
    cut: bool,
    #[serde(default, rename = "prompt", deserialize_with = "present")]
    _prompt: Option<Object<Prompt>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MemoryCall {
    id: String,
    name: String,
    #[serde(default, deserialize_with = "present")]
    arguments: Option<Input>,
    #[serde(default, deserialize_with = "present")]
    text: Option<String>,
}

/// Keep the legacy writer's insertion order. A plain Value would also
/// keep that order but silently overwrite repeated keys.
struct Input(Map<String, Value>);

impl<'de> Deserialize<'de> for Input {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Fields;

        impl<'de> de::Visitor<'de> for Fields {
            type Value = Input;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a memory argument object")
            }

            fn visit_map<M: de::MapAccess<'de>>(
                self,
                mut map: M,
            ) -> Result<Input, M::Error> {
                let mut fields = Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    if fields.len() == 2 || fields.contains_key(&key) {
                        return Err(de::Error::custom(
                            "extra or repeated memory argument",
                        ));
                    }
                    let value = map.next_value::<String>()?;
                    fields.insert(key, Value::String(value));
                }
                Ok(Input(fields))
            }
        }

        d.deserialize_map(Fields)
    }
}

/// Missing fields default to None. An explicit null must fail.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

/// The assistant stores all calls up front. Consume one consecutive
/// call/result pair per slot, even when provider ids repeat.
pub(super) fn batch<'a>(
    json: &str,
    nodes: &mut impl Iterator<Item = &'a Node>,
) -> Option<()> {
    if json.len() > seal::MAX_RECORD_JSON_LEN {
        return None;
    }
    let Object(response) =
        serde_json::from_str::<Object<Response>>(json).ok()?;
    if response.calls.len() > AgentHarness::MAX_CALLS
        || (response.cut && !response.calls.is_empty())
    {
        return None;
    }
    for Object(call) in response.calls {
        call.validate(nodes.next()?, nodes.next()?)?;
    }
    Some(())
}

impl MemoryCall {
    fn validate(self, node: &Node, result: &Node) -> Option<()> {
        let Payload::ToolCall {
            call,
            name,
            input,
            gate: None,
            reason: None,
            preview: None,
        } = &node.payload
        else {
            return None;
        };
        if node.harness.is_some()
            || call.is_empty()
            || *call != self.id
            || *name != self.name
            || !completed(call, result)
        {
            return None;
        }

        let Input(fields) = match (self.arguments, &self.text) {
            (Some(args), None) => args,
            (None, Some(text)) => serde_json::from_str(text).ok()?,
            _ => return None,
        };
        let keys: &[&str] = match name.as_str() {
            "remember" => &["note"],
            "edit_memory" => &["old", "new"],
            _ => return None,
        };
        if fields.len() != keys.len()
            || !keys.iter().all(|key| fields.contains_key(*key))
        {
            return None;
        }

        // Text is stored verbatim. Compare bytes so a duplicate in the
        // stored input fails too.
        let expected = self
            .text
            .unwrap_or_else(|| Arguments::Json(Value::Object(fields)).text());
        (*input == expected).then_some(())
    }
}

/// A memory result can contain the whole memory even on failure.
fn completed(id: &str, result: &Node) -> bool {
    let Payload::ToolResult { call, output, .. } = &result.payload else {
        return false;
    };
    let [Part::Text { text }, blobs @ ..] = output.as_slice() else {
        return false;
    };
    call == id
        && !text.is_empty()
        && blobs.iter().all(|part| matches!(part, Part::Blob { .. }))
        && result.harness.as_deref().is_none_or(|json| {
            Entry::read(result.id, json)
                .is_ok_and(|entry| entry == Entry::report())
        })
}

/// Derived struct readers also accept positional arrays. Require a map
/// at each level and pass its fields directly to the typed reader.
struct Object<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> de::Visitor<'de> for ObjectVisitor<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object")
            }

            fn visit_map<M: de::MapAccess<'de>>(
                self,
                map: M,
            ) -> Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }

        d.deserialize_map(ObjectVisitor(PhantomData))
    }
}
