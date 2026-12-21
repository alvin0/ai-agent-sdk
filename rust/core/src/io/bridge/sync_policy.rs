//! Synchronous named effects for APIs whose host property reads cannot be deferred.

use super::PolicyReply;
use crate::js_json_utf16;
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Serialize)]
pub struct Fault {
    #[serde(rename = "type")]
    kind: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) handle: Option<u64>,
}

impl Fault {
    pub fn new(kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            handle: None,
        }
    }

    #[cfg(feature = "js-glue")]
    pub(crate) fn kind(&self) -> &'static str {
        self.kind
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("TypeError", message)
    }
}

pub type Host<'a> = dyn FnMut(&str, Value) -> Result<Value, Fault> + 'a;

pub(crate) fn binding(
    input: &str,
    mut effect: impl FnMut(&str, String) -> Result<String, String>,
    run: impl FnOnce(&Value, &mut Host<'_>) -> Result<Value, Fault>,
) -> serde_json::Result<String> {
    let result = run(&parse(input)?, &mut |kind, input| {
        let reply = effect(kind, stringify(&input)?).map_err(|message| Fault::new("Error", message))?;
        let mut reply = parse(&reply).map_err(|error| Fault::new("Error", error.to_string()))?;
        if let Some(handle) = reply.get("throw").and_then(Value::as_u64) {
            return Err(Fault {
                handle: Some(handle),
                ..Fault::new("Error", "")
            });
        }
        Ok(reply.get_mut("value").map_or(Value::Null, Value::take))
    });
    let reply = PolicyReply::from(result);
    serde_json::to_string(&reply).map(|json| js_json_utf16::decode_with(json, true))
}

fn parse(input: &str) -> serde_json::Result<Value> {
    serde_json::from_str(&js_json_utf16::encode(input))
}

fn stringify(value: &Value) -> Result<String, Fault> {
    serde_json::to_string(value)
        .map(|json| js_json_utf16::decode_with(json, true))
        .map_err(|error| Fault::new("Error", error.to_string()))
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl std::error::Error for Fault {}
