//! Validate already decoded values with the existing typed schema rules.
use super::{Json, supported, visit};
use crate::{js_json_utf16, tool_output::schema::Verdict};
use serde_json::Value;
use std::collections::HashMap;

pub(crate) const VOCABULARY: &[&str] = &[
    "type",
    "properties",
    "required",
    "additionalProperties",
    "items",
    "enum",
    "const",
    "minimum",
    "maximum",
    "minLength",
    "maxLength",
    "minItems",
    "maxItems",
    "object",
    "array",
    "string",
    "number",
    "integer",
    "boolean",
    "null",
    "$schema",
    "$id",
    "title",
    "description",
    "default",
    "examples",
    "$comment",
    "deprecated",
    "readOnly",
    "writeOnly",
];

pub(crate) struct Schema {
    schema: Json,
    tokens: HashMap<String, u32>,
    next: u32,
}

struct Encoder<'a> {
    inherited: Option<&'a HashMap<String, u32>>,
    tokens: HashMap<String, u32>,
    next: u32,
    nodes: u32,
}

impl Schema {
    pub(crate) fn capture(value: &Value) -> Option<Self> {
        let mut encoder = Encoder {
            inherited: None,
            tokens: HashMap::new(),
            next: 1,
            nodes: 0,
        };
        for word in VOCABULARY {
            encoder.token(word)?;
        }
        let schema = encoder.tree(value, 0)?;
        supported(&schema).then_some(Self {
            schema,
            tokens: encoder.tokens,
            next: encoder.next,
        })
    }

    pub(crate) fn validate(&self, value: &Value) -> Verdict {
        let mut encoder = Encoder {
            inherited: Some(&self.tokens),
            tokens: HashMap::new(),
            next: self.next,
            nodes: 0,
        };
        let Some(value) = encoder.tree(value, 0) else {
            return Verdict::Unsupported;
        };
        match visit(&self.schema, &value, &mut 0) {
            Some(true) => Verdict::Valid,
            Some(false) => Verdict::Invalid,
            None => Verdict::Unsupported,
        }
    }
}

impl Encoder<'_> {
    fn token(&mut self, value: &str) -> Option<u32> {
        if let Some(token) = self
            .inherited
            .and_then(|symbols| symbols.get(value))
            .or_else(|| self.tokens.get(value))
        {
            return Some(*token);
        }
        let token = self.next;
        self.next = token.checked_add(1)?;
        self.tokens.insert(value.to_owned(), token);
        Some(token)
    }

    fn tree(&mut self, value: &Value, depth: usize) -> Option<Json> {
        self.nodes = self.nodes.checked_add(1)?;
        if depth > 64 || self.nodes > 131_072 {
            return None;
        }
        match value {
            Value::Null => Some(Json::Null),
            Value::Bool(value) => Some(Json::Bool(*value)),
            Value::Number(value) => value.as_f64().filter(|value| value.is_finite()).map(Json::Number),
            Value::String(value) => {
                let length = if value.contains('\u{e000}') {
                    char::decode_utf16(js_json_utf16::units(value)).count()
                } else {
                    value.chars().count()
                };
                Some(Json::String {
                    token: self.token(value)?,
                    length: u32::try_from(length).ok()?,
                })
            }
            Value::Array(items) => items
                .iter()
                .map(|value| self.tree(value, depth + 1))
                .collect::<Option<Vec<_>>>()
                .map(Json::Array),
            Value::Object(fields) => fields
                .iter()
                .map(|(key, value)| Some((self.token(key)?, self.tree(value, depth + 1)?)))
                .collect::<Option<_>>()
                .map(Json::Object),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Schema, Verdict};
    use serde_json::json;

    #[test]
    fn validates_values_using_stable_vocabulary_and_code_point_width() -> Result<(), &'static str> {
        let schema = Schema::capture(&json!({
            "type":"object",
            "required":["text","body"],
            "additionalProperties":false,
            "properties":{
                "text":{"minLength":1,"maxLength":1,"type":"string"},
                "body":{"const":{"x":42,"emoji":"🐕"}},
            },
        }))
        .ok_or("fixture schema is unsupported")?;
        assert_eq!(
            schema.validate(&json!({"body":{"emoji":"🐕","x":42},"text":"🐕"})),
            Verdict::Valid
        );
        assert_eq!(
            schema.validate(&json!({"body":{"emoji":"🐕","x":42},"text":"two"})),
            Verdict::Invalid
        );
        assert_eq!(
            schema.validate(&json!({"body":{"emoji":"🐕","x":42},"text":"🐕","extra":true})),
            Verdict::Invalid
        );
        Ok(())
    }

    #[test]
    fn unsupported_keywords_remain_unsupported_without_visiting_a_value() {
        assert!(Schema::capture(&json!({"properties":{"unvisited":{"anyOf":[true, false]}}})).is_none());
    }
}
