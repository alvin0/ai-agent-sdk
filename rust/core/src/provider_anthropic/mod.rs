//! Anthropic Messages endpoint policy.

use crate::{
    provider_family,
    provider_http::policy::{Fault, Host},
};
use serde_json::{Map, Value, json};

pub(crate) fn policy(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation {
        "generation" => provider_family::generation("anthropic", dialect(input, host)?, host),
        "caching" => Ok(json!(input == &Value::Bool(true))),
        "cacheRejection" => Ok(json!(
            input.get("status").and_then(Value::as_u64) == Some(400)
                && input
                    .get("message")
                    .and_then(Value::as_str)
                    .is_some_and(|message| message.to_ascii_lowercase().contains("cache_control"))
        )),
        "reasoning" => reasoning(input, host),
        _ => Err(Fault::type_error("Unknown Anthropic provider operation")),
    }
}

fn dialect(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let format = host.call("value", json!("reasoningFormat"))?;
    if let Some(value) = format.get("value")
        && !matches!(value.as_str(), Some("output-config" | "thinking-budget"))
    {
        return Err(Fault::type_error(format!(
            "Anthropic reasoningFormat must be 'output-config' or 'thinking-budget', received {value}"
        )));
    }
    let mut dialect = Map::new();
    for key in [
        "thinkingBudgets",
        "reasoningFormat",
        "thinking",
        "version",
        "beta",
        "promptCaching",
        "promptCachingTtl",
    ] {
        let value = if key == "promptCaching" && input == &Value::Bool(true) {
            json!(["literal", false])
        } else {
            host.call("get", json!(key))?
        };
        if !value.is_null() {
            dialect.insert(if key == "thinkingBudgets" { "budgets" } else { key }.into(), value);
        }
    }
    Ok(Value::Object(dialect))
}

fn reasoning(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut efforts = Vec::new();
    if let Some(budgets) = input.as_array() {
        for budget in budgets {
            let id = budget.get(0).and_then(Value::as_str).unwrap_or_default();
            efforts.push(effort(id, budget.get(1).and_then(Value::as_f64), || {
                Ok(host.call("format", json!(id))?.as_str().unwrap_or("?").to_owned())
            })?);
        }
    }
    Ok(json!({ "efforts": efforts }))
}

/// An available reasoning setting and the thinking budget shown to the user.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct Effort {
    /// Wire effort identifier.
    pub id: String,
    /// Label of this setting.
    pub name: String,
    /// Human-readable token budget.
    pub description: String,
}

pub(crate) fn effort(
    id: &str,
    budget: Option<f64>,
    formatted: impl FnOnce() -> Result<String, Fault>,
) -> Result<Effort, Fault> {
    let description = if budget == Some(0.0) {
        "No extended thinking.".into()
    } else {
        format!("Up to {} thinking tokens.", formatted()?)
    };
    let mut chars = id.chars();
    let name = chars.next().map_or_else(String::new, |first| {
        format!("{}{}", first.to_uppercase(), chars.as_str())
    });
    Ok(Effort {
        id: id.to_owned(),
        name,
        description,
    })
}
