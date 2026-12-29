mod envelope;
pub(super) mod projection;

use super::string;
use crate::io::bridge::sync_policy::{Fault, Host};
use crate::js_json_utf16::{from_units, text_size, truncate, units};
use crate::observation_keys::{
    CONTENT, SAFE_HEADER, SECRET, normalize_observation_key, observation_key_flags, redact_inline_secrets,
};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

const MAX_FIELDS: usize = 64;
const MAX_STRING: usize = 2_048;
const MAX_KEY: usize = 128;
const MAX_ARRAY: u64 = 100;
const MAX_DEPTH: usize = 8;
use super::constants::MAX_EVENT_BYTES as MAX_BYTES;
const TRUNCATED: &str = "observability.truncated";
const REDACTED: &str = "[REDACTED]";

pub(super) fn sanitize(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut state = State {
        host,
        content: string(input.get("content")),
        redactors: input.get("redactors").and_then(Value::as_u64).unwrap_or_default(),
        active: HashSet::new(),
        truncated: false,
        delivery_stable: true,
    };
    let source = input.get("source").cloned().unwrap_or_default();
    if operation == "sanitizeData" {
        return state.data(&source);
    }
    let event = state.event(&source)?;
    if operation == "sanitizeDeliveryEvent" {
        let stable = !state.truncated && state.delivery_stable && envelope::delivery_correlation(&event);
        return Ok(json!({ "event": event, "stable": stable }));
    }
    Ok(event)
}

struct State<'a, 'b, 'c> {
    host: &'a mut Host<'b>,
    content: &'c str,
    redactors: u64,
    active: HashSet<u64>,
    truncated: bool,
    delivery_stable: bool,
}

#[derive(Default)]
struct Described {
    kind: String,
    value: Value,
}

impl Described {
    fn object(&self) -> bool {
        matches!(self.kind.as_str(), "object" | "array" | "error")
    }
}

struct Location<'a> {
    path: &'a mut Vec<String>,
    depth: usize,
    content: bool,
    headers: bool,
}

enum Property<'a> {
    Field(&'a str, bool),
    Index(u64),
}

impl State<'_, '_, '_> {
    fn describe(&mut self, source: &Value) -> Result<Described, Fault> {
        (self.host)("describe", source.clone()).map(Described::from_wire)
    }

    fn read(&mut self, source: &Value, key: impl Into<Value>) -> Result<Value, Fault> {
        (self.host)("read", json!([source, key.into()]))
    }

    fn field(&mut self, source: &Value, key: &str) -> Result<Described, Fault> {
        (self.host)("field", json!([source, key])).map(Described::from_wire)
    }

    fn fields<const N: usize>(&mut self, source: &Value, keys: [&str; N]) -> Result<[Value; N], Fault> {
        let mut fields = (self.host)("fields", json!([source, keys.as_slice()]))?;
        Ok(std::array::from_fn(|index| {
            Described::from_wire(fields.get_mut(index).map_or(Value::Null, Value::take)).value
        }))
    }

    fn read_and_visit(&mut self, source: &Value, key: impl Into<Value>, at: Location<'_>) -> Result<Value, Fault> {
        let mut reply = (self.host)("readDescribe", json!([source, key.into()]))?;
        let described = reply.get_mut(1).map_or(Value::Null, Value::take);
        self.visit_described(
            reply.get(0).unwrap_or(&Value::Null),
            Described::from_wire(described),
            at,
        )
    }
}

impl Described {
    fn from_wire(mut raw: Value) -> Self {
        let kind = string(raw.get(0));
        if kind == "negativeZero" {
            return Self {
                kind: "number".into(),
                value: json!(-0.0),
            };
        }
        Self {
            kind: kind.into(),
            value: raw.get_mut(1).map_or(Value::Null, Value::take),
        }
    }
}

impl State<'_, '_, '_> {
    fn data(&mut self, source: &Value) -> Result<Value, Fault> {
        let mut data = self.root(source, "data")?;
        let fields = data
            .as_object_mut()
            .ok_or_else(|| Fault::invalid("observation data must be an object"))?;
        if self.truncated {
            fields.insert(TRUNCATED.into(), Value::Bool(true));
        }
        Ok(data)
    }

    fn root(&mut self, source: &Value, field: &str) -> Result<Value, Fault> {
        self.visit(
            source,
            Location {
                path: &mut vec![field.into()],
                depth: 0,
                content: false,
                headers: false,
            },
        )
    }

    fn visit(&mut self, source: &Value, at: Location<'_>) -> Result<Value, Fault> {
        let described = self.describe(source)?;
        self.visit_described(source, described, at)
    }

    fn visit_described(&mut self, source: &Value, described: Described, at: Location<'_>) -> Result<Value, Fault> {
        match described.kind.as_str() {
            "string" => Ok(self.text(string(Some(&described.value)), &at)),
            "boolean" | "number" | "null" => Ok(described.value),
            "error" => {
                let record = (self.host)("errorRecord", source.clone())?;
                self.visit(&record, at)
            }
            "array" | "object" => self.container(source, &described, at),
            kind => Ok(self.marker(&format!("[{kind}]"))),
        }
    }

    fn text(&mut self, text: &str, at: &Location<'_>) -> Value {
        let filtered = if at.content && self.content == "redacted" {
            self.redact(text, at.path)
        } else {
            json!(text)
        };
        let text = string(Some(&filtered));
        // Common strings need no allocation for the scanner.
        let redacted = if text.contains(['B', 'b', ':', '=']) {
            redact_inline_secrets(&units(text)).map(from_units)
        } else {
            None
        };
        if redacted.as_deref().is_some_and(|redacted| redacted != text) {
            self.delivery_stable = false;
        }
        let text = redacted.as_deref().unwrap_or(text);
        let size = text_size(text).0;
        self.truncated |= size > MAX_STRING;
        json!(if size > MAX_STRING {
            truncate(text, MAX_STRING)
        } else {
            text.into()
        })
    }

    fn redact(&mut self, text: &str, path: &[String]) -> Value {
        let mut current = json!(text);
        for index in 0..self.redactors {
            let input = if index == 0 {
                json!([index, current, path])
            } else {
                json!([index, current])
            };
            match (self.host)("redact", input) {
                Ok(value) if value.is_string() => current = value,
                _ => return json!("[REDACTION_FAILED]"),
            }
        }
        current
    }

    fn container(&mut self, source: &Value, described: &Described, mut at: Location<'_>) -> Result<Value, Fault> {
        if at.depth >= MAX_DEPTH {
            return Ok(self.marker("[MaxDepth]"));
        }
        let identity = source
            .as_u64()
            .ok_or_else(|| Fault::invalid("invalid observation object handle"))?;
        if !self.active.insert(identity) {
            return Ok(self.marker("[Circular]"));
        }
        at.depth += 1;
        let result = if described.kind == "array" {
            self.array(source, at)
        } else {
            self.record(source, at)
        };
        self.active.remove(&identity);
        result
    }

    fn marker(&mut self, text: &str) -> Value {
        self.truncated = true;
        json!(text)
    }

    fn array(&mut self, source: &Value, mut at: Location<'_>) -> Result<Value, Fault> {
        if self.length(source)? > MAX_ARRAY {
            self.truncated = true;
        }
        let mut data = Vec::new();
        let mut index = 0;
        while index < self.length(source)?.min(MAX_ARRAY) {
            data.push(self.child(source, Property::Index(index), &mut at)?);
            index += 1;
        }
        Ok(Value::Array(data))
    }

    fn length(&mut self, source: &Value) -> Result<u64, Fault> {
        Ok((self.host)("length", source.clone())?.as_u64().unwrap_or_default())
    }

    fn record(&mut self, source: &Value, mut at: Location<'_>) -> Result<Value, Fault> {
        let keys = (self.host)("keys", source.clone())?;
        let Some(keys) = keys.as_array() else {
            return Ok(self.marker("[Uninspectable]"));
        };
        at.headers = at
            .path
            .last()
            .is_some_and(|key| normalize_observation_key(key) == "headers");
        let mut output = Map::new();
        for original in keys.iter().filter_map(Value::as_str) {
            if output.len() >= MAX_FIELDS {
                self.truncated = true;
                break;
            }
            let key = truncate(original, MAX_KEY);
            self.truncated |= key != original;
            if let Some(value) = self.entry(source, original, &mut at)? {
                output.insert(key, value);
            }
        }
        Ok(Value::Object(output))
    }

    fn entry(&mut self, source: &Value, key: &str, at: &mut Location<'_>) -> Result<Option<Value>, Fault> {
        if at.headers && observation_key_flags(&key.to_lowercase()) & SAFE_HEADER == 0 {
            return Ok(Some(json!(REDACTED)));
        }
        let flags = observation_key_flags(&normalize_observation_key(key));
        if flags & SECRET != 0 {
            self.read(source, key)?;
            return Ok(Some(json!(REDACTED)));
        }
        let content = flags & CONTENT != 0;
        if content {
            match self.content {
                "none" => {
                    self.read(source, key)?;
                    return Ok(None);
                }
                "metadata" => {
                    // A second metadata pass describes the first pass's record.
                    self.delivery_stable = false;
                    return self.metadata(source, key).map(Some);
                }
                _ => {}
            }
        }
        self.child(source, Property::Field(key, content), at).map(Some)
    }

    fn metadata(&mut self, source: &Value, key: &str) -> Result<Value, Fault> {
        let described = (self.host)("fieldMetadata", json!([source, key]))?;
        match string(described.get(0)) {
            "string" | "array" => Ok(json!({ "kind": described.get(0), "length": described.get(1) })),
            kind => Ok(json!({ "kind": kind })),
        }
    }

    fn child(&mut self, source: &Value, property: Property<'_>, at: &mut Location<'_>) -> Result<Value, Fault> {
        let (key, path, content) = match property {
            Property::Field(key, content) => (json!(key), key.into(), content),
            Property::Index(index) => (json!(index), index.to_string(), false),
        };
        at.path.push(path);
        let result = self.read_and_visit(
            source,
            key,
            Location {
                path: at.path,
                depth: at.depth,
                content: at.content || content,
                headers: false,
            },
        );
        at.path.pop();
        result
    }
}
