//! Keep validated arguments as tokens if the bounded JSON tree parser cannot
//! represent them. A tool-use block is selected by position, never by its text.
use crate::model::WireError;
use crate::wire::codec::{invalid, parse_value, utf16};
use serde_json::{Value, value::RawValue};
use std::collections::VecDeque;

type Target<'a> = (&'a Value, &'a RawValue);

#[derive(Default)]
pub(super) struct Replay {
    pub(super) emitted: usize,
    inputs: Vec<(usize, Box<RawValue>)>,
}

impl Replay {
    pub(super) fn argument(&mut self, text: &str) -> Value {
        if let Ok(value) = parse_value(text) {
            return value;
        }
        let raw = utf16::decode(text.into());
        // RawValue validates exactly one JSON document using serde_json's
        // iterative skip. Invalid argument text keeps its existing fallback.
        if let Ok(token) = serde_json::from_str::<Box<RawValue>>(&utf16::encode(&raw)) {
            self.inputs.push((self.emitted, token));
            return Value::Null;
        }
        Value::Object(Default::default())
    }

    pub(super) fn plain(&self, body: Value) -> Result<Value, WireError> {
        if self.inputs.is_empty() {
            return Ok(body);
        }
        Err(invalid(
            "Anthropic tool input exceeds the JSON value depth limit. Use serialize_body.",
        ))
    }

    pub(super) fn encode(self, body: Value, envelope: bool, overridden: bool) -> Result<String, WireError> {
        if self.inputs.is_empty() || overridden {
            return Ok(if envelope {
                crate::wire::codec::body_envelope(&body)
            } else {
                crate::wire::codec::stringify(&body)
            });
        }
        let mut targets = self.targets(&body)?;
        let mut output = String::new();
        if envelope {
            output.push_str(r#"{"value":"#);
        }
        crate::js_json::write_with(
            &body,
            &mut output,
            crate::wire::codec::wire_number(envelope),
            &mut |node| {
                if targets.front().is_some_and(|(input, _)| std::ptr::eq(*input, node)) {
                    return targets.pop_front().map(|(_, raw)| raw);
                }
                None
            },
        );
        if !targets.is_empty() {
            return Err(omitted());
        }
        if envelope {
            output.push('}');
        }
        Ok(utf16::decode_with(output, envelope))
    }

    fn targets<'a>(&'a self, body: &'a Value) -> Result<VecDeque<Target<'a>>, WireError> {
        let rows = body.get("messages").and_then(Value::as_array).ok_or_else(omitted)?;
        let mut slots = rows
            .iter()
            .filter_map(|m| m.get("content").and_then(Value::as_array))
            .flatten()
            .enumerate();
        self.inputs
            .iter()
            .map(|(n, raw)| {
                let (_, block) = slots.find(|(index, _)| index == n).ok_or_else(omitted)?;
                let input = block.get("input").filter(|v| v.is_null()).ok_or_else(omitted)?;
                Ok((input, raw.as_ref()))
            })
            .collect()
    }
}

fn omitted() -> WireError {
    invalid("Anthropic request lost a recorded tool argument")
}
