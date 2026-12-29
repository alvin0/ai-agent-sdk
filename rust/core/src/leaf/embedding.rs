use crate::{
    embedding::{
        errors::{self, FactKind},
        request,
    },
    io::bridge::policy::{Effect, Fault},
};
use serde_json::Value;

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        errors::VALIDATION_OPERATION => error_options(input, host),
        _ => Err(Fault::new("TypeError", "Unknown Core embedding operation")),
    }
}

fn effect(host: &mut Effect<'_>, name: &str) -> Result<Value, Fault> {
    host(name, Value::Null)
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap_or(f64::NAN)
}

fn error_options(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    for field in ["message", "code"] {
        if !input
            .get(field)
            .and_then(Value::as_str)
            .is_some_and(|text| !text.is_empty())
        {
            return Err(Fault::new(
                "Error",
                format!("{} {field} must be a non-empty string", errors::NAME),
            ));
        }
    }
    for &(field, kind, _) in errors::FACTS {
        let value = effect(host, field)?;
        if value.is_null() {
            continue;
        }
        let (valid, requirement) = match kind {
            FactKind::Indexes => (
                value.as_array().is_some_and(|values| {
                    values.iter().all(|value| {
                        let value = number(value);
                        value >= 0.0 && value.fract() == 0.0
                    })
                }),
                "an array of non-negative integers",
            ),
            FactKind::Limit => (request::token_limit_applies(number(&value)), "a positive finite number"),
            FactKind::Text => (
                value.as_str().is_some_and(|text| !text.is_empty()),
                "a non-empty string",
            ),
        };
        if !valid {
            return Err(Fault::new(
                "Error",
                format!("{} {field} must be {requirement}", errors::NAME),
            ));
        }
    }
    Ok(Value::Null)
}
