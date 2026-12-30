//! A tool result that a callback built. The rest of the engine trusts a
//! `ToolResult`, so this type keeps a value apart that breaks its shape.
use super::super::{Fault, ToolResult, protocol::ToolFailure};
use crate::history::content;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
use serde_json::Value;

#[derive(Clone, Debug)]
pub enum Supplied {
    Valid(Box<ToolResult>),
    /// The first rule that the value breaks, and the parts that a program reads.
    Broken(String, Option<Box<ToolResult>>),
}

impl Supplied {
    pub(in crate::run_engine) fn accept(self) -> Result<Box<ToolResult>, Fault> {
        match self {
            Self::Valid(result) => Ok(result),
            Self::Broken(message, _) => Err(Fault::InvalidHistoryContent { message }),
        }
    }

    pub(in crate::run_engine) fn reviewed(self) -> Result<ToolResult, Fault> {
        match self {
            Self::Valid(result) => Ok(*result),
            Self::Broken(message, Some(mut result)) => {
                result.invalid = Some(message);
                Ok(*result)
            }
            Self::Broken(message, None) => Err(Fault::InvalidHistoryContent { message }),
        }
    }

    /// A program reads the value or the error of a nested call. Its result
    /// never enters the history, so the other fields can have any shape.
    pub(in crate::run_engine) fn nested(self) -> Self {
        match self {
            Self::Broken(_, Some(result)) => Self::Valid(result),
            other => other,
        }
    }
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_f64().is_some_and(|value| value != 0.0),
        Some(Value::String(value)) => !value.is_empty(),
        Some(_) => true,
    }
}

fn readable(value: &Value) -> Option<Box<ToolResult>> {
    let is_error = truthy(value.get("isError"));
    let error = if is_error {
        let [message, code] = ["message", "code"].map(|key| value.get("error")?.get(key)?.as_str());
        Some(ToolFailure {
            extra: Default::default(),
            code: code?.to_owned(),
            message: message?.to_owned(),
        })
    } else {
        None
    };
    Some(Box::new(ToolResult {
        invalid: None,
        undefined_fields: None,
        extra: Default::default(),
        is_error,
        error,
        meta: value.get("meta").cloned(),
        content: value
            .get("content")
            .and_then(|content| Deserialize::deserialize(content).ok())
            .unwrap_or_default(),
        value: value.get("value").filter(|_| !is_error).cloned(),
        additional_context: Vec::new(),
        concludes_turn: (!is_error && truthy(value.get("concludesTurn"))).then_some(true),
    }))
}

pub(super) fn extensions<'de, D: Deserializer<'de>>(
    decoder: D,
) -> Result<Option<Box<crate::model::ExtraFields>>, D::Error> {
    let map = crate::model::ExtraFields::deserialize(decoder)?;
    Ok((!map.is_empty()).then(|| Box::new(map)))
}

fn error_fields(value: &mut Value) -> Option<Box<crate::model::ExtraFields>> {
    let error = value.get_mut("error")?.as_object_mut()?;
    if error.len() <= 2 {
        return None;
    }
    let mut extra = std::mem::take(error);
    for key in ["code", "message"] {
        if let Some(v) = extra.remove(key) {
            error.insert(key.into(), v);
        }
    }
    Some(Box::new(extra))
}

impl<'de> Deserialize<'de> for Supplied {
    fn deserialize<D: Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        let mut value = Value::deserialize(decoder)?;
        if let Err(fault) = content::check_tool_result(&value) {
            return Ok(Self::Broken(fault.message, readable(&value)));
        }
        let extra = error_fields(&mut value);
        serde_json::from_value::<ToolResult>(value)
            .map(|mut result| {
                if let Some(error) = &mut result.error {
                    error.extra = extra;
                }
                Self::Valid(Box::new(result))
            })
            .map_err(D::Error::custom)
    }
}

impl Serialize for Supplied {
    fn serialize<S: Serializer>(&self, encoder: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Valid(result) => result.serialize(encoder),
            Self::Broken(..) => encoder.serialize_none(),
        }
    }
}

impl ToolFailure {
    /// The history takes no error without a text and a code as this `entry`.
    pub(in crate::run_engine) fn check_text(&self, entry: usize) -> Result<(), Fault> {
        let missing = match (&*self.message, &*self.code) {
            ("", _) => "message",
            (_, "") => "code",
            _ => return Ok(()),
        };
        Err(Fault::InvalidHistoryContent {
            message: format!("history entry {entry} tool-result.result.error.{missing} must be a non-empty string"),
        })
    }
}

impl ToolResult {
    /// Check a result after user code wrote a part of it.
    pub(in crate::run_engine) fn checked(self) -> Result<Self, Fault> {
        self.validate()?;
        Ok(self)
    }

    pub(in crate::run_engine) fn validate(&self) -> Result<(), Fault> {
        let value = serde_json::to_value(self).map_err(|_| Fault::HostFailure)?;
        content::check_tool_result(&value).map_err(|fault| Fault::InvalidHistoryContent { message: fault.message })
    }
}

#[cfg(test)]
mod tests {
    use super::Supplied;
    use serde_json::json;

    fn broken(value: serde_json::Value) -> Option<String> {
        match serde_json::from_value(value) {
            Ok(Supplied::Broken(message, _)) => Some(message),
            _ => None,
        }
    }

    #[test]
    fn a_callback_result_keeps_application_fields() -> serde_json::Result<()> {
        let content = json!([{"type":"text","text":"mine","extra":1}]);
        let value: Supplied = serde_json::from_value(json!({
            "isError":true,"error":{"code":"C","message":"m","extra":1},"content":content,"extra":1
        }))?;
        assert_eq!(
            serde_json::to_value(value)?,
            json!({"isError":true,"error":{"code":"C","message":"m","extra":1},"content":content,"extra":1})
        );
        Ok(())
    }

    #[test]
    fn a_program_reads_a_result_that_the_history_refuses() -> serde_json::Result<()> {
        let nested = |value| -> serde_json::Result<serde_json::Value> {
            let supplied: Supplied = serde_json::from_value(value)?;
            serde_json::to_value(supplied.nested())
        };
        assert_eq!(nested(json!({}))?, json!({"isError":false,"content":[]}));
        assert_eq!(
            nested(json!({"value":5,"content":"text","concludesTurn":"yes"}))?,
            json!({"isError":false,"content":[],"value":5,"concludesTurn":true})
        );
        assert_eq!(
            nested(json!({"isError":1,"value":5,"error":{"code":"","message":"m"}}))?,
            json!({"isError":true,"content":[],"error":{"code":"","message":"m"}})
        );
        assert_eq!(nested(json!({"isError":true}))?, serde_json::Value::Null);
        Ok(())
    }

    #[test]
    fn a_callback_result_names_the_first_rule_that_it_breaks() {
        let content = json!([{"type":"text","text":"mine"}]);
        for (value, rule) in [
            (json!({"content":content}), "isError must be a boolean"),
            (
                json!({"isError":false,"content":[{"type":"text","text":5}]}),
                "content[0].text must be a string",
            ),
            (
                json!({"isError":false,"content":content,"meta":5}),
                "meta must be an object",
            ),
            (
                json!({"isError":false,"content":content,"concludesTurn":"yes"}),
                "concludesTurn must be true when present",
            ),
            (
                json!({"isError":true,"content":content,"error":{"code":7,"message":"m"}}),
                "error.code must be a non-empty string",
            ),
        ] {
            assert_eq!(broken(value), Some(format!("tool-result.result.{rule}")));
        }
    }
}
