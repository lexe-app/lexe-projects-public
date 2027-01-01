//! A server's tools, checked before the model sees one, and what a call
//! returns, as the model reads it.

use std::{collections::HashSet, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD};
use lexe_byte_array::ByteArray;
use lexe_sha256::sha256;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{Map, Value, json};

use super::{
    MAX_DESCRIPTION_CHARS, MAX_NAME_LEN, MAX_SCHEMA_LEN, MAX_TEXT_CHARS,
    MAX_TOOLS, MCP_NAME, McpError, helpers::is_tchar,
};
use crate::untrusted;

/// The largest integer a header carries: JavaScript's safe ones.
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;
/// What a tool's hash starts with, so that it hashes nothing else alike.
const HASH_DOMAIN: &[u8] = b"lexe.bot/connector-tool/v1";

/// A server's tool, checked: its name is safe, its texts are cut, and its
/// schema is small and mirrors arguments into headers by the rules.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Tool {
    pub name: String,
    /// Its `title`, or else its annotations', cut.
    pub title: Option<String>,
    /// Cut to [`MAX_DESCRIPTION_CHARS`].
    pub description: Option<String>,
    /// Its `inputSchema`, with every `description` and `title` in it cut.
    pub input_schema: Value,
    pub annotations: Annotations,
    /// The arguments its calls carry in headers too (`x-mcp-header`): each
    /// header's name, and the `properties` keys down to its argument.
    params: Vec<(HeaderName, Vec<String>)>,
}

/// A tool's hints about what it does: a stranger's word, unless the
/// server is trusted.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Annotations {
    pub read_only: Option<bool>,
    pub destructive: Option<bool>,
    pub idempotent: Option<bool>,
    pub open_world: Option<bool>,
}

/// A server's tools, as many as were read.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ToolList {
    pub tools: Vec<Tool>,
    /// How long the server says the list stays fresh: the least of its
    /// pages' `ttlMs`.
    pub ttl: Option<Duration>,
    /// How many tools were left out for breaking a rule.
    pub dropped: usize,
    /// The server has more tools than were read.
    pub cut: bool,
}

/// What a call returned.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CallOutput {
    /// Its content as text, a stranger's, framed and cut by
    /// [`untrusted::long`].
    pub content: Value,
    /// The tool said the call failed.
    pub is_error: bool,
}

impl Tool {
    /// `tool`, from a list, if it keeps the rules; else why not.
    pub(super) fn checked(tool: Value) -> Result<Self, &'static str> {
        let Value::Object(mut tool) = tool else {
            return Err("isn't an object");
        };
        let name = match tool.remove("name") {
            Some(Value::String(name)) if helpers::is_name(&name) => name,
            _ => return Err("has no name of 1 to 64 of A-Z a-z 0-9 _ . -"),
        };
        let mut schema = match tool.remove("inputSchema") {
            Some(Value::Object(schema))
                if schema.get("type").and_then(Value::as_str)
                    == Some("object") =>
                Value::Object(schema),
            _ => return Err("has no input schema of an object"),
        };
        let mut params = Vec::new();
        helpers::check_schema(&mut schema, Some(Vec::new()), &mut params)?;
        let mut names = HashSet::new();
        if !params.iter().all(|(name, _)| names.insert(name)) {
            return Err("has an x-mcp-header twice");
        }
        if schema.to_string().len() > MAX_SCHEMA_LEN {
            return Err("has an input schema over 8 KiB");
        }

        let annotations = tool.remove("annotations").unwrap_or_default();
        let hint = |key| annotations.get(key).and_then(Value::as_bool);
        let title = tool
            .remove("title")
            .or_else(|| annotations.get("title").cloned());
        Ok(Self {
            name,
            title: helpers::cut(title, MAX_TEXT_CHARS),
            description: helpers::cut(
                tool.remove("description"),
                MAX_DESCRIPTION_CHARS,
            ),
            input_schema: schema,
            annotations: Annotations {
                read_only: hint("readOnlyHint"),
                destructive: hint("destructiveHint"),
                idempotent: hint("idempotentHint"),
                open_world: hint("openWorldHint"),
            },
            params,
        })
    }

    /// The SHA-256 of its definition as the model reads it, to which an
    /// allowance is tied: its name, texts, input schema and annotations,
    /// as JSON whose keys are sorted at every depth, so that a server that
    /// reorders them changes no hash.
    pub(crate) fn hash(&self) -> [u8; 32] {
        let hints = &self.annotations;
        let definition = json!({
            "name": self.name,
            "title": self.title,
            "description": self.description,
            "inputSchema": self.input_schema,
            "annotations": {
                "readOnlyHint": hints.read_only,
                "destructiveHint": hints.destructive,
                "idempotentHint": hints.idempotent,
                "openWorldHint": hints.open_world,
            },
        });
        let canonical = helpers::sorted(definition).to_string();
        sha256::digest_many(&[HASH_DOMAIN, canonical.as_bytes()]).to_array()
    }

    /// The headers a call with `arguments` carries: `Mcp-Name`, and each
    /// `x-mcp-header` argument given.
    pub(super) fn headers(
        &self,
        arguments: &Map<String, Value>,
    ) -> Result<HeaderMap, McpError> {
        let mut headers = HeaderMap::new();
        headers.insert(MCP_NAME, helpers::header_value(&self.name));
        for (name, path) in &self.params {
            let mut value = arguments.get(&path[0]);
            for key in &path[1..] {
                value = value.and_then(|value| value.get(key));
            }
            let text = match value {
                None | Some(Value::Null) => continue,
                Some(Value::String(text)) => text.clone(),
                Some(Value::Bool(bool)) => bool.to_string(),
                Some(Value::Number(number))
                    if number.as_i64().is_some_and(|n| {
                        n.unsigned_abs() <= MAX_SAFE_INTEGER
                    }) =>
                    number.to_string(),
                Some(_) => {
                    let msg = "An argument this tool sends in a header too \
                               must be text, a whole number, or true or false";
                    return Err(McpError::Failed(msg.to_owned()));
                }
            };
            headers.insert(name.clone(), helpers::header_value(&text));
        }
        Ok(headers)
    }
}

impl ToolList {
    /// Adds a page of `tools/list`'s results, and returns its cursor to the
    /// next if there is one and more tools are wanted.
    pub(super) fn add(
        &mut self,
        mut page: Map<String, Value>,
    ) -> Result<Option<Value>, McpError> {
        let Some(Value::Array(tools)) = page.remove("tools") else {
            let msg = "The server's list of tools isn't one";
            return Err(McpError::Failed(msg.to_owned()));
        };
        if let Some(ttl) = page.get("ttlMs").and_then(Value::as_u64) {
            let ttl = Duration::from_millis(ttl);
            self.ttl = Some(self.ttl.map_or(ttl, |least| least.min(ttl)));
        }
        for tool in tools {
            if self.tools.len() == MAX_TOOLS {
                self.cut = true;
                return Ok(None);
            }
            match Tool::checked(tool) {
                Ok(tool) => self.tools.push(tool),
                Err(why) => {
                    tracing::warn!("Dropped a server's tool, which {why}");
                    self.dropped += 1;
                }
            }
        }
        let next = page.remove("nextCursor").filter(|next| !next.is_null());
        if self.tools.len() == MAX_TOOLS && next.is_some() {
            self.cut = true;
            return Ok(None);
        }
        Ok(next)
    }
}

impl CallOutput {
    /// What `result`, a `tools/call` result, gives the model: its content
    /// as text, images and audio as a note, or else its structured content.
    pub(super) fn of(result: &Map<String, Value>) -> Self {
        let content = result.get("content").and_then(Value::as_array);
        let mut parts = content
            .into_iter()
            .flatten()
            .map(helpers::text_of)
            .collect::<Vec<_>>();
        if parts.is_empty()
            && let Some(structured) = result.get("structuredContent")
        {
            parts.push(structured.to_string());
        }
        Self {
            content: untrusted::long(&parts.join("\n\n")),
            is_error: result.get("isError").and_then(Value::as_bool)
                == Some(true),
        }
    }
}

mod helpers {
    use super::*;

    /// A content block as text, or a note of what it was.
    pub(super) fn text_of(block: &Value) -> String {
        let field = |value: &Value, key| {
            value
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        match block["type"].as_str() {
            Some("text") => field(block, "text"),
            Some("image") => "[An image, not shown]".to_owned(),
            Some("audio") => "[A recording, not shown]".to_owned(),
            Some("resource_link") => {
                let (name, uri) = (field(block, "name"), field(block, "uri"));
                format!("[A link, {name}: {uri}]")
            }
            Some("resource") => match block["resource"]["text"].as_str() {
                Some(text) => text.to_owned(),
                None => format!(
                    "[A file, not shown: {}]",
                    field(&block["resource"], "uri")
                ),
            },
            _ => "[Content of a kind not shown]".to_owned(),
        }
    }

    /// Whether `name` is 1 to [`MAX_NAME_LEN`] of `[A-Za-z0-9_.-]`.
    pub(super) fn is_name(name: &str) -> bool {
        (1..=MAX_NAME_LEN).contains(&name.len())
            && name.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || b"_.-".contains(&byte)
            })
    }

    /// `text`, if it is a string, cut to `max` characters.
    pub(super) fn cut(text: Option<Value>, max: usize) -> Option<String> {
        match text? {
            Value::String(text) => Some(text.chars().take(max).collect()),
            _ => None,
        }
    }

    /// Checks `schema`, a part of an input schema, which `path` reaches from
    /// its root by `properties` keys alone, if it does: cuts each `description`
    /// and `title` in it, and collects its `x-mcp-header` annotations into
    /// `params`, each of which must be on a property of a primitive type that
    /// such a path reaches. Values that are data, such as a `default`, are left
    /// alone.
    pub(super) fn check_schema(
        schema: &mut Value,
        path: Option<Vec<String>>,
        params: &mut Vec<(HeaderName, Vec<String>)>,
    ) -> Result<(), &'static str> {
        let schema = match schema {
            Value::Array(items) => {
                return items
                    .iter_mut()
                    .try_for_each(|item| check_schema(item, None, params));
            }
            Value::Object(schema) => schema,
            _ => return Ok(()),
        };
        let primitive = matches!(
            schema.get("type").and_then(Value::as_str),
            Some("string" | "integer" | "boolean")
        );
        for (key, value) in schema.iter_mut() {
            match key.as_str() {
                "description" | "title" =>
                    if let Value::String(text) = value {
                        *text = text.chars().take(MAX_TEXT_CHARS).collect();
                    },
                "x-mcp-header" => {
                    let path = path
                        .as_ref()
                        .filter(|path| !path.is_empty() && primitive)
                        .ok_or(
                            "has an x-mcp-header off a primitive property",
                        )?;
                    let name = value
                        .as_str()
                        .filter(|name| {
                            !name.is_empty() && name.chars().all(is_tchar)
                        })
                        .and_then(|name| {
                            let name = format!("mcp-param-{name}");
                            HeaderName::from_bytes(name.as_bytes()).ok()
                        })
                        .ok_or(
                            "has an x-mcp-header that isn't a header's name",
                        )?;
                    params.push((name, path.clone()));
                }
                "properties" | "$defs" | "definitions"
                | "patternProperties" | "dependentSchemas" =>
                    if let Value::Object(schemas) = value {
                        let reaches = key == "properties";
                        for (name, schema) in schemas.iter_mut() {
                            let path =
                                path.as_ref().filter(|_| reaches).map(|path| {
                                    let mut path = path.clone();
                                    path.push(name.clone());
                                    path
                                });
                            check_schema(schema, path, params)?;
                        }
                    },
                "default" | "const" | "enum" | "examples" => (),
                _ => check_schema(value, None, params)?,
            }
        }
        Ok(())
    }

    /// `value` with each object's keys in order, at every depth.
    pub(super) fn sorted(value: Value) -> Value {
        match value {
            Value::Object(object) => {
                let mut entries = object.into_iter().collect::<Vec<_>>();
                entries.sort_by(|(a, _), (b, _)| a.cmp(b));
                let entries = entries
                    .into_iter()
                    .map(|(key, value)| (key, sorted(value)));
                Value::Object(entries.collect())
            }
            Value::Array(items) =>
                Value::Array(items.into_iter().map(sorted).collect()),
            value => value,
        }
    }

    /// `value` as a header's value: as it is if it is plain ASCII, else in the
    /// `=?base64?...?=` form, which a value that looks like one takes too.
    pub(super) fn header_value(value: &str) -> HeaderValue {
        let blank = [' ', '\t'];
        let printable = value
            .bytes()
            .all(|byte| byte == b'\t' || (0x20..0x7f).contains(&byte));
        let encoded = value.starts_with("=?base64?") && value.ends_with("?=");
        let plain = printable
            && !value.starts_with(blank)
            && !value.ends_with(blank)
            && !encoded;
        let value = match plain {
            true => value.to_owned(),
            false => format!("=?base64?{}?=", STANDARD.encode(value)),
        };
        HeaderValue::from_str(&value).expect("Visible ASCII, spaces and tabs")
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{
        ids::{ConnectorId, HomeId},
        log::{Connector, ConnectorState},
    };
    use lexe_byte_array::ByteArray;
    use serde_json::json;

    use super::*;
    use crate::connectors::{Connectors, catalog::Listed};

    /// A tool named `name` whose input has `properties`.
    fn tool(name: &str, properties: Value) -> Value {
        let schema = json!({ "type": "object", "properties": properties });
        json!({ "name": name, "inputSchema": schema })
    }

    /// Keeps the service's send rules and the existing approval flags.
    #[test]
    fn kept_tools_use_the_services_rules_for_sends() {
        // Service key, tool name, server hint, read-only, sends, always asks.
        let cases = [
            (Some("hey"), "send_draft", false, false, Some(true), true),
            (Some("hey"), "send_draft", true, true, Some(true), true),
            (
                Some("hey"),
                "create_draft",
                false,
                false,
                Some(false),
                false,
            ),
            (Some("hey"), "a_new_tool", false, false, Some(true), true),
            (Some("hey"), "search_mail", true, true, Some(false), false),
            (Some("cloudflare"), "execute", true, false, Some(true), true),
            (Some("fastmail"), "edit", false, false, None, true),
            (Some("fastmail"), "read", true, true, None, false),
            (None, "read", true, false, None, false),
        ];
        for (listed, name, hint, read_only, sends, always_asks) in cases {
            let server = listed
                .and_then(Listed::find)
                .map_or("https://example.com/mcp", |service| service.server);
            let connector = Connector {
                id: ConnectorId::from_array([1; 16]),
                home: HomeId::from_array([2; 16]),
                server: server.to_owned(),
                name: "Service".to_owned(),
                listed: listed.map(str::to_owned),
                tools: Vec::new(),
                state: ConnectorState::Connected,
                rest: Map::new(),
            };
            let mut raw = tool(name, json!({}));
            raw["annotations"] = json!({ "readOnlyHint": hint });
            let tool = Tool::checked(raw).unwrap();
            let kept = Connectors::kept(&connector, &tool);
            assert_eq!(kept.read_only, read_only, "{listed:?} {name}");
            assert_eq!(kept.sends, sends, "{listed:?} {name}");
            assert_eq!(
                kept.always_asks,
                Some(always_asks),
                "{listed:?} {name}"
            );
        }
    }

    #[test]
    fn header_values_are_encoded_as_the_spec_shows() {
        let cases = [
            ("us-west1", "us-west1"),
            ("Hello, 世界", "=?base64?SGVsbG8sIOS4lueVjA==?="),
            (" padded ", "=?base64?IHBhZGRlZCA=?="),
            ("line1\nline2", "=?base64?bGluZTEKbGluZTI=?="),
            ("=?base64?literal?=", "=?base64?PT9iYXNlNjQ/bGl0ZXJhbD89?="),
        ];
        for (value, header) in cases {
            assert_eq!(helpers::header_value(value), header, "{value}");
        }
    }

    #[test]
    fn a_tool_is_checked_and_cut() {
        let long = "d".repeat(2000);
        let tool = json!({
            "name": "find.items_v2",
            "title": "t".repeat(400),
            "description": long,
            "inputSchema": {
                "type": "object",
                "properties": {
                    "region": {
                        "type": "string",
                        "description": long,
                        "x-mcp-header": "Region",
                    },
                    "filter": {
                        "type": "object",
                        "properties": {
                            "limit": {
                                "type": "integer",
                                "x-mcp-header": "Limit",
                            },
                        },
                    },
                    "description": { "type": "string", "default": long },
                },
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": "no" },
        });
        let tool = Tool::checked(tool).unwrap();
        let title = tool.title.as_deref().unwrap();
        assert_eq!(title.len(), MAX_TEXT_CHARS);
        let description = tool.description.as_deref().unwrap();
        assert_eq!(description.len(), MAX_DESCRIPTION_CHARS);
        let properties = &tool.input_schema["properties"];
        let region = properties["region"]["description"].as_str().unwrap();
        assert_eq!(region.len(), MAX_TEXT_CHARS);
        // A property named `description` is a property, and data is data.
        assert_eq!(properties["description"]["default"], long);
        let read_only = Annotations {
            read_only: Some(true),
            ..Annotations::default()
        };
        assert_eq!(tool.annotations, read_only);

        let arguments = json!({
            "region": "eu",
            "filter": { "limit": 5 },
            "description": "x",
        });
        let headers = tool.headers(arguments.as_object().unwrap()).unwrap();
        let header = |name| headers.get(name).unwrap().to_str().unwrap();
        assert_eq!(header("mcp-name"), "find.items_v2");
        assert_eq!(header("mcp-param-region"), "eu");
        assert_eq!(header("mcp-param-limit"), "5");
        assert_eq!(headers.len(), 3);
        // An argument not given has no header; one of another type fails.
        let headers = tool.headers(&Map::new()).unwrap();
        assert_eq!(headers.len(), 1);
        let float = json!({ "filter": { "limit": 2.5 } });
        tool.headers(float.as_object().unwrap()).unwrap_err();
    }

    /// A tool's hash covers what the model reads of it, whatever the order
    /// of its keys.
    #[test]
    fn a_tools_hash_is_its_definitions() {
        let defined = json!({
            "name": "add_task",
            "description": "Adds a task",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "maxLength": 80 },
                    "due": { "type": "string" },
                },
            },
            "annotations": { "readOnlyHint": false },
        });
        let hash = |tool: Value| Tool::checked(tool).unwrap().hash();
        let reordered = json!({
            "annotations": { "readOnlyHint": false },
            "inputSchema": {
                "properties": {
                    "due": { "type": "string" },
                    "title": { "maxLength": 80, "type": "string" },
                },
                "type": "object",
            },
            "description": "Adds a task",
            "name": "add_task",
        });
        assert_eq!(hash(defined.clone()), hash(reordered));

        let changes = [
            ("/name", json!("add_tasks")),
            ("/description", json!("Adds a task for you")),
            ("/inputSchema/properties/title/maxLength", json!(81)),
            ("/annotations/readOnlyHint", json!(true)),
        ];
        for (at, to) in changes {
            let mut changed = defined.clone();
            *changed.pointer_mut(at).unwrap() = to;
            assert_ne!(hash(defined.clone()), hash(changed), "{at}");
        }
        let mut titled = defined.clone();
        titled["title"] = json!("Add a task");
        assert_ne!(hash(defined), hash(titled));
    }

    #[test]
    fn a_tool_that_breaks_a_rule_is_dropped() {
        let named = |name: &str| tool(name, json!({}));
        let header = |header: Value| {
            let region = json!({ "type": "string", "x-mcp-header": header });
            tool("t", json!({ "region": region }))
        };
        let broken = [
            named(""),
            named(&"n".repeat(65)),
            named("has space"),
            named("ünicode"),
            json!({ "name": "t" }),
            json!({ "name": "t", "inputSchema": { "type": "array" } }),
            // Data isn't cut, so it may make a schema too large.
            tool("t", json!({ "a": { "enum": ["e".repeat(9000)] } })),
            header(json!("")),
            header(json!("Bad Name")),
            header(json!(7)),
            // On a number, an array's items, a branch, or the root.
            tool(
                "t",
                json!({ "n": { "type": "number", "x-mcp-header": "N" } }),
            ),
            tool(
                "t",
                json!({
                    "list": {
                        "type": "array",
                        "items": { "type": "string", "x-mcp-header": "Item" },
                    },
                }),
            ),
            json!({
                "name": "t",
                "inputSchema": {
                    "type": "object",
                    "anyOf": [{
                        "properties": {
                            "a": { "type": "string", "x-mcp-header": "A" },
                        },
                    }],
                },
            }),
            json!({
                "name": "t",
                "inputSchema": { "type": "object", "x-mcp-header": "Root" },
            }),
            // The same header twice, whatever its case.
            tool(
                "t",
                json!({
                    "a": { "type": "string", "x-mcp-header": "Id" },
                    "b": { "type": "string", "x-mcp-header": "ID" },
                }),
            ),
        ];
        for tool in broken {
            Tool::checked(tool.clone()).expect_err(&tool.to_string());
        }
        Tool::checked(named(&"n".repeat(64))).unwrap();
        Tool::checked(header(json!("Region"))).unwrap();
    }

    #[test]
    fn a_result_is_text_for_the_model() {
        let link = "https://x.example/1";
        let result = json!({
            "content": [
                { "type": "text", "text": "Found 2" },
                { "type": "image", "data": "AAAA", "mimeType": "image/png" },
                { "type": "audio", "data": "AAAA", "mimeType": "audio/wav" },
                { "type": "resource_link", "uri": link, "name": "One" },
                {
                    "type": "resource",
                    "resource": { "uri": "file:///a", "text": "A's text" },
                },
                {
                    "type": "resource",
                    "resource": { "uri": "file:///b", "blob": "AAAA" },
                },
                { "type": "hologram" },
            ],
            "isError": true,
        });
        let output = CallOutput::of(result.as_object().unwrap());
        let text = "Found 2\n\n[An image, not shown]\
                    \n\n[A recording, not shown]\
                    \n\n[A link, One: https://x.example/1]\n\nA's text\
                    \n\n[A file, not shown: file:///b]\
                    \n\n[Content of a kind not shown]";
        assert_eq!(output.content, json!({ "untrusted": text }));
        assert!(output.is_error);

        // Structured content alone, as text.
        let result = json!({ "content": [], "structuredContent": { "n": 1 } });
        let output = CallOutput::of(result.as_object().unwrap());
        assert_eq!(output.content, json!({ "untrusted": "{\"n\":1}" }));
        assert!(!output.is_error);
    }
}
