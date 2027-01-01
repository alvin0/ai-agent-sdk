//! Keep validated arguments as tokens if the bounded JSON tree parser cannot
//! represent them. A tool-use block is selected by position, never by its text.
use crate::model::WireError;
#[cfg(feature = "wire-anthropic-messages")]
use crate::wire::codec::parse_value;
use crate::wire::codec::{invalid, utf16};
use serde_json::{Value, value::RawValue};
use std::collections::VecDeque;

type Target<'a> = (&'a Value, &'a RawValue);

enum Layout {
    #[cfg(feature = "wire-anthropic-messages")]
    Messages,
    #[cfg(feature = "wire-gemini-interactions")]
    Interactions,
}
pub(in crate::wire) struct Replay {
    layout: Layout,
    pub(in crate::wire) emitted: usize,
    inputs: Vec<(usize, Box<RawValue>)>,
}

impl Replay {
    #[cfg(feature = "wire-anthropic-messages")]
    pub(in crate::wire) fn messages() -> Self {
        Self::new(Layout::Messages)
    }
    #[cfg(feature = "wire-gemini-interactions")]
    pub(in crate::wire) fn interactions() -> Self {
        Self::new(Layout::Interactions)
    }
    fn new(layout: Layout) -> Self {
        Self {
            layout,
            emitted: 0,
            inputs: Vec::new(),
        }
    }

    #[cfg(feature = "wire-anthropic-messages")]
    pub(in crate::wire) fn argument(&mut self, text: &str) -> Value {
        parse_value(text).unwrap_or_else(|_| {
            if self.capture(text, false) {
                Value::Null
            } else {
                Value::Object(Default::default())
            }
        })
    }

    /// Keep a validated token at the current block position instead of traversing its tree.
    pub(in crate::wire) fn capture(&mut self, text: &str, object: bool) -> bool {
        let raw = utf16::decode(text.into());
        let Ok(token) = serde_json::from_str::<Box<RawValue>>(&utf16::encode(&raw)) else {
            return false;
        };
        if object && !token.get().starts_with('{') {
            return false;
        }
        self.inputs.push((self.emitted, token));
        true
    }

    pub(in crate::wire) fn plain(&self, body: Value) -> Result<Value, WireError> {
        if self.inputs.is_empty() {
            return Ok(body);
        }
        Err(invalid(format!(
            "{} tool input exceeds the JSON value depth limit. Use serialize_body.",
            self.provider()
        )))
    }

    pub(in crate::wire) fn encode(self, body: Value, envelope: bool, overridden: bool) -> Result<String, WireError> {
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
            return Err(self.omitted());
        }
        if envelope {
            output.push('}');
        }
        Ok(utf16::decode_with(output, envelope))
    }

    fn targets<'a>(&'a self, body: &'a Value) -> Result<VecDeque<Target<'a>>, WireError> {
        let mut slots = self.slots(body)?.enumerate();
        let field = match self.layout {
            #[cfg(feature = "wire-anthropic-messages")]
            Layout::Messages => "input",
            #[cfg(feature = "wire-gemini-interactions")]
            Layout::Interactions => "arguments",
        };
        self.inputs
            .iter()
            .map(|(n, raw)| {
                let (_, block) = slots.find(|(index, _)| index == n).ok_or_else(|| self.omitted())?;
                let input = block.get(field).filter(|v| v.is_null()).ok_or_else(|| self.omitted())?;
                Ok((input, raw.as_ref()))
            })
            .collect()
    }
    fn slots<'a>(&self, body: &'a Value) -> Result<Box<dyn Iterator<Item = &'a Value> + 'a>, WireError> {
        let rows = |key: &str| body.get(key).and_then(Value::as_array).ok_or_else(|| self.omitted());
        match self.layout {
            #[cfg(feature = "wire-anthropic-messages")]
            Layout::Messages => Ok(Box::new(
                rows("messages")?
                    .iter()
                    .filter_map(|m| m.get("content").and_then(Value::as_array))
                    .flatten(),
            )),
            #[cfg(feature = "wire-gemini-interactions")]
            Layout::Interactions => Ok(Box::new(rows("input")?.iter())),
        }
    }

    fn provider(&self) -> &'static str {
        match self.layout {
            #[cfg(feature = "wire-anthropic-messages")]
            Layout::Messages => "Anthropic",
            #[cfg(feature = "wire-gemini-interactions")]
            Layout::Interactions => "Gemini",
        }
    }

    fn omitted(&self) -> WireError {
        invalid(format!("{} request lost a recorded tool argument", self.provider()))
    }
}
