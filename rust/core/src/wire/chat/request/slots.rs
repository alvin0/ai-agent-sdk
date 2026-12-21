//! Borrow opaque JS payloads by position. Rust projects the envelope and chooses
//! how to materialize each slot. Unsupported block groups use the general codec.
use super::super::{binding::parse, input::Input, stringify};
use super::{WireError, invalid, project_input, projection};
use serde_json::Value;
use serde_json::value::RawValue;

#[derive(Clone, Copy)]
enum Shape {
    User,
    Continuation,
    Assistant,
    Call,
    ThoughtCall,
    Result,
}

impl TryFrom<u8> for Shape {
    type Error = WireError;

    fn try_from(byte: u8) -> Result<Self, Self::Error> {
        match byte {
            1 => Ok(Self::User),
            2 => Ok(Self::Continuation),
            3 => Ok(Self::Assistant),
            4 => Ok(Self::Call),
            5 => Ok(Self::ThoughtCall),
            6 => Ok(Self::Result),
            _ => Err(invalid("Unknown Chat Completions request shape")),
        }
    }
}

fn plan(shapes: &[u8], dialect: &Value) -> Result<Option<String>, WireError> {
    operations(shapes, dialect.get("reasoningReplay") == Some(&Value::Bool(false)))
}

fn operations(shapes: &[u8], omit_replay: bool) -> Result<Option<String>, WireError> {
    let mut operations = String::with_capacity(shapes.len());
    let mut pending = false;
    for &byte in shapes {
        let operation = match Shape::try_from(byte)? {
            Shape::User => {
                pending = false;
                'u'
            }
            Shape::Continuation => 'u',
            Shape::Assistant => 'a',
            Shape::Call => 'c',
            Shape::ThoughtCall => {
                pending = true;
                'c'
            }
            Shape::Result => 't',
        };
        operations.push(operation);
    }
    // Only the active turn can need provider replay state.
    Ok((!pending || omit_replay).then_some(operations))
}

/// A reusable envelope. Its lifetime belongs to the configuration owner,
/// and no history or tool results are retained between calls.
pub struct SlotPlan(Result<Envelope, WireError>);

struct Envelope {
    dialect: Value,
    prefix: String,
    suffix: String,
}

impl SlotPlan {
    pub fn new(header: &str, dialect: &str) -> Self {
        Self(Envelope::compile(header, dialect))
    }

    /// One call returns the replay flag, one ASCII operation per message and
    /// the projected envelope. Repeated requests can send back just the flag
    /// plus new message shapes. Literal newlines cannot occur inside JSON.
    pub fn packet(header: &str, settings: &str, shapes: &str, output: u32) -> String {
        Self::project(header, settings, shapes, output).unwrap_or_else(|error| failure(&error))
    }

    fn project(header: &str, settings: &str, shapes: &str, output: u32) -> Result<String, WireError> {
        let envelope = if header.is_empty() {
            None
        } else {
            Some(Envelope::compile(header, settings)?)
        };
        let omit = match &envelope {
            Some(data) => data.dialect.get("reasoningReplay") == Some(&Value::Bool(false)),
            None => settings == "1",
        };
        let Some(ops) = operations(shapes.as_bytes(), omit)? else {
            return Ok(String::new());
        };
        let Some(data) = envelope else { return Ok(ops) };
        let flag = if omit { '1' } else { '0' };
        let Envelope { prefix, suffix, .. } = data;
        if output == 2 {
            Ok(format!("{flag}{ops}{prefix}\n{suffix}\n{}", Self::fragments()))
        } else if output == 1 {
            Ok(format!("{flag}{ops}{prefix}\n{suffix}"))
        } else {
            let lead = prefix.strip_suffix(',').unwrap_or(&prefix);
            Ok(format!("{flag}{ops}{lead}{suffix}"))
        }
    }

    fn fragments() -> Value {
        serde_json::json!([",", {
            "u":fragments(b'u'),"a":fragments(b'a'),"c":fragments(b'c'),"t":fragments(b't')
        }])
    }

    pub fn literals(&self) -> String {
        let Ok(data) = &self.0 else { return String::new() };
        serde_json::json!([data.prefix,data.suffix,",",{
            "u":fragments(b'u'),"a":fragments(b'a'),"c":fragments(b'c'),"t":fragments(b't')
        }])
        .to_string()
    }

    pub fn envelope(&self) -> String {
        let Ok(data) = &self.0 else { return String::new() };
        let lead = data.prefix.strip_suffix(',').unwrap_or(&data.prefix);
        format!("{lead}{}", data.suffix)
    }

    pub fn apply(&self, shapes: &str, payload: &[u8]) -> String {
        match &self.0 {
            Ok(data) => data
                .apply(shapes.as_bytes(), payload)
                .unwrap_or_else(|error| failure(&error)),
            Err(error) => failure(error),
        }
    }
}

fn failure(error: &WireError) -> String {
    format!("!{}", stringify(&serde_json::json!(error)))
}

impl Envelope {
    fn compile(header: &str, settings: &str) -> Result<Self, WireError> {
        let dialect = parse(settings)?;
        let input = parse::<Input>(header)?
            .decode(true)
            .map_err(|error| invalid(error.to_string()))?;
        let projection = project_input(&input, &dialect)?;
        let (prefix, suffix) = projection::envelope(&projection, header.len())?;
        Ok(Self {
            dialect,
            prefix,
            suffix,
        })
    }

    fn apply(&self, shapes: &[u8], payload: &[u8]) -> Result<String, WireError> {
        if shapes.is_empty() {
            return Ok(String::new());
        }
        let Some(ops) = plan(shapes, &self.dialect)? else {
            return Ok(String::new());
        };
        if payload.is_empty() {
            return Ok(ops);
        }
        let strings: Vec<&RawValue> = serde_json::from_slice(payload).map_err(|error| invalid(error.to_string()))?;
        let capacity = self.prefix.len() + self.suffix.len() + payload.len() + shapes.len() * 48;
        let mut output = String::with_capacity(capacity);
        output.push_str(&self.prefix);
        write_slots(&mut output, &ops, &strings)?;
        output.push_str(&self.suffix);
        Ok(output)
    }
}

#[path = "slot_layout.rs"]
mod slot_layout;
use slot_layout::fragments;

fn write_slots(out: &mut String, operations: &str, strings: &[&RawValue]) -> Result<(), WireError> {
    let mut values = strings.iter();
    let mut next = || {
        values
            .next()
            .map(|value| value.get())
            .filter(|s| s.starts_with('"'))
            .ok_or_else(|| invalid("Expected a Chat Completions string slot"))
    };
    for (index, op) in operations.bytes().enumerate() {
        if index != 0 {
            out.push(',');
        }
        let fragments = fragments(op);
        let Some((first, rest)) = fragments.split_first() else {
            return Err(invalid("Unknown message operation"));
        };
        out.push_str(first);
        for fragment in rest {
            out.push_str(next()?);
            out.push_str(fragment);
        }
    }
    if values.next().is_some() {
        return Err(invalid("Unexpected extra message slots"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn shapes_are_closed_and_replay_cannot_cross_a_user_turn() {
        for byte in 0..=255 {
            assert_eq!(Shape::try_from(byte).is_ok(), (1..=6).contains(&byte));
        }
        for length in 0..64 {
            let mut shapes = vec![5];
            shapes.extend(std::iter::repeat_n(2, length));
            assert!(matches!(plan(&shapes, &Value::Null), Ok(None)));
            assert!(matches!(plan(&shapes, &json!({"reasoningReplay":false})), Ok(Some(_))));
            shapes.push(1);
            assert!(matches!(plan(&shapes, &Value::Null), Ok(Some(s)) if s.len() == shapes.len()));
        }
    }
}
