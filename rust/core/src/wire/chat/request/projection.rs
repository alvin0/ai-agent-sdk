//! Borrow strings and existing JSON payloads until the final transport write.
use serde_json::Value;
use std::borrow::Cow;

use crate::js_json::{array_index, write_string, write_value};

pub(super) enum Json<'a> {
    TextSlot { assistant: bool, index: usize },
    TextMessage { assistant: bool, text: &'a str },
    Text(Cow<'a, str>),
    Borrowed(&'a Value),
    Canonical(&'a serde_json::value::RawValue),
    Boolean(bool),
    Array(Vec<Self>),
    Object(Object<'a>),
}

pub(super) struct Object<'a>(Vec<(Cow<'a, str>, Json<'a>)>);

impl<'a> Object<'a> {
    pub(super) const fn new() -> Self {
        Self(Vec::new())
    }

    pub(super) fn with(key: &'a str, value: Json<'a>) -> Self {
        Self(vec![(Cow::Borrowed(key), value)])
    }

    pub(super) fn insert(&mut self, key: impl Into<Cow<'a, str>>, value: Json<'a>) {
        let key = key.into();
        if let Some((_, destination)) = self.0.iter_mut().find(|(name, _)| *name == key) {
            *destination = value;
        } else {
            self.0.push((key, value));
        }
    }

    pub(super) fn put(&mut self, key: impl Into<Cow<'a, str>>, value: Option<&'a Value>) {
        if let Some(value) = value {
            self.insert(key, Json::Borrowed(value));
        }
    }

    fn write(&self, output: &mut String) {
        output.push('{');
        if self.0.iter().any(|(key, _)| array_index(key).is_some()) {
            let mut fields: Vec<_> = self.0.iter().collect();
            fields.sort_by_key(|(key, _)| array_index(key).unwrap_or(u32::MAX));
            Self::write_fields(fields.into_iter(), output);
        } else {
            Self::write_fields(self.0.iter(), output);
        }
        output.push('}');
    }

    fn write_fields<'b>(fields: impl Iterator<Item = &'b (Cow<'a, str>, Json<'a>)>, output: &mut String)
    where
        'a: 'b,
    {
        for (index, (key, value)) in fields.enumerate() {
            if index > 0 {
                output.push(',');
            }
            write_string(key, output);
            output.push(':');
            value.write(output);
        }
    }
}

impl<'a> Json<'a> {
    pub(super) fn text(value: impl Into<Cow<'a, str>>) -> Self {
        Self::Text(value.into())
    }

    pub(super) fn tagged(kind: &'a str, payload: Object<'a>) -> Self {
        let mut object = Object::with("type", Self::text(kind));
        object.insert(kind, Self::Object(payload));
        Self::Object(object)
    }

    pub(super) fn field(key: &'a str, value: Self) -> Self {
        Self::Object(Object::with(key, value))
    }

    pub(super) fn into_value(self) -> Value {
        match self {
            Self::TextSlot { assistant, index } => serde_json::json!({
                "role": if assistant { "assistant" } else { "user" }, "content": index
            }),
            Self::TextMessage { assistant, text } => {
                let role = if assistant { "assistant" } else { "user" };
                let mut message = Object::with("role", Self::text(role));
                if !assistant || !text.is_empty() {
                    message.insert("content", Self::text(text));
                }
                Self::Object(message).into_value()
            }
            Self::Text(text) => Value::String(text.into_owned()),
            Self::Borrowed(value) => value.clone(),
            Self::Canonical(raw) => serde_json::from_str(raw.get()).unwrap_or_default(),
            Self::Boolean(value) => Value::Bool(value),
            Self::Array(values) => Value::Array(values.into_iter().map(Self::into_value).collect()),
            Self::Object(Object(fields)) => Value::Object(
                fields
                    .into_iter()
                    .map(|(name, value)| (name.into_owned(), value.into_value()))
                    .collect(),
            ),
        }
    }

    pub(super) fn write(&self, output: &mut String) {
        match self {
            Self::TextSlot { assistant, index } => {
                output.push_str(if *assistant {
                    r#"{"role":"assistant","content":"#
                } else {
                    r#"{"role":"user","content":"#
                });
                output.push_str(&index.to_string());
                output.push('}');
            }
            Self::TextMessage { assistant, text } => {
                output.push_str(if *assistant {
                    r#"{"role":"assistant""#
                } else {
                    r#"{"role":"user""#
                });
                if !assistant || !text.is_empty() {
                    output.push_str(r#","content":"#);
                    write_string(text, output);
                }
                output.push('}');
            }
            Self::Text(text) => write_string(text, output),
            Self::Canonical(raw) => output.push_str(raw.get()),
            Self::Borrowed(value) => write_value(value, output, super::super::wire_number),
            Self::Boolean(true) => output.push_str("true"),
            Self::Boolean(false) => output.push_str("false"),
            Self::Object(object) => object.write(output),
            Self::Array(values) => write_array(values, output),
        }
    }
}

fn write_array(values: &[Json<'_>], output: &mut String) {
    output.push('[');
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        value.write(output);
    }
    output.push(']');
}

#[cfg(test)]
pub(in crate::wire::chat) fn timed_body(
    request: &super::Request,
    dialect: &Value,
    capacity: usize,
) -> Result<(String, [std::time::Duration; 2]), super::WireError> {
    let start = std::time::Instant::now();
    let projected = super::project_input(request, dialect)?;
    let projection = start.elapsed();
    let start = std::time::Instant::now();
    let body = write_body(&projected, capacity);
    Ok((body, [projection, start.elapsed()]))
}

pub(super) fn write_body(projected: &Json<'_>, capacity: usize) -> String {
    let mut output = String::with_capacity(capacity.min(1024 * 1024));
    projected.write(&mut output);
    crate::js_json_utf16::decode_with(output, true)
}

/// Write fields in provider order. Decode private UTF-16 markers on each
/// envelope fragment only. Borrowed string tokens are already JSON.stringify
/// output and may themselves contain literal private-use characters.
pub(super) fn envelope(projected: &Json<'_>, capacity: usize) -> Result<(String, String), super::WireError> {
    let Json::Object(fields) = projected else {
        return Err(super::invalid("Invalid Chat Completions envelope"));
    };
    let mut output = String::with_capacity(capacity);
    let mut split = None;
    output.push('{');
    for (index, (key, value)) in fields.0.iter().enumerate() {
        if index > 0 {
            output.push(',');
        }
        write_string(key, &mut output);
        output.push(':');
        if key == "messages"
            && let Json::Array(entries) = value
        {
            output.push('[');
            for message in entries {
                output.push_str(&write_body(message, 64));
                output.push(',');
            }
            split = Some(output.len());
            output.push(']');
        } else {
            output.push_str(&write_body(value, 32));
        }
    }
    output.push('}');
    let end = split.ok_or_else(|| super::invalid("Missing messages"))?;
    let tail = output.split_off(end);
    Ok((output, tail))
}
