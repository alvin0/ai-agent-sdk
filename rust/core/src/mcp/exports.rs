//! Export admission is independent of the web server and the schema validator.
use serde_json::{Value, json};

pub(crate) enum Limit {
    Definitions,
    Count,
}
impl Limit {
    pub(crate) fn exceeded<T: PartialOrd>(&self, amount: T, max: T) -> bool {
        amount > max
    }
    pub(crate) fn message(&self, max: impl std::fmt::Display) -> String {
        match self {
            Self::Definitions => format!("MCP server definitions exceed the {max}-byte limit"),
            Self::Count => format!("MCP server exceeds the {max}-export limit"),
        }
    }
}

pub(crate) fn duplicate(name: &str) -> String {
    format!("duplicate MCP export '{name}'")
}

pub(crate) fn description(label: &str, session: bool) -> String {
    if session {
        format!("Run the {label} agent for one conversational turn.")
    } else {
        format!("Run the {label} agent for one turn.")
    }
}

pub(crate) fn parameters(session: bool) -> Value {
    let required = json!({"type":"string","minLength":1});
    let mut properties = json!({"input":required});
    if session && let Some(map) = properties.as_object_mut() {
        map.insert("conversationId".into(), required);
    }
    json!({"type":"object","properties":properties,"required":["input"],"additionalProperties":false})
}

pub(super) fn arguments(args: &Value, session: bool) -> Result<(String, Option<String>), String> {
    let map = args.as_object().ok_or("data must be object")?;
    let input = map.get("input").ok_or("data must have required property 'input'")?;
    if map
        .keys()
        .any(|key| key != "input" && (!session || key != "conversationId"))
    {
        return Err("data must NOT have additional properties".into());
    }
    let text = |name: &str, raw: &Value| -> Result<String, String> {
        let value = raw.as_str().ok_or_else(|| format!("data/{name} must be string"))?;
        if value.is_empty() {
            return Err(format!("data/{name} must NOT have fewer than 1 characters"));
        }
        Ok(value.to_owned())
    };
    let input = text("input", input)?;
    let id = map
        .get("conversationId")
        .map(|id| text("conversationId", id))
        .transpose()?;
    Ok((input, id))
}

pub(crate) fn wrong_session(name: &str, actual: &str, expected: &str) -> String {
    format!("session factory for '{name}' returned agent '{actual}', expected '{expected}'")
}
