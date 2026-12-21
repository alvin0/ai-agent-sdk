use std::collections::HashSet;

use serde_json::{Value, json};

use crate::io::bridge::policy::{Effect, Fault};

pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "modeCatalogRegister" => register(input == true, host),
        "modeCatalogOrder" => Ok(order(input)),
        _ => Err(Fault::new("Error", "Unknown mode catalog operation")),
    }
}

fn register(has_base: bool, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut registered = HashSet::new();
    while host("advance", Value::Null)? == true {
        let in_base = if has_base {
            let name = host("name", Value::Null)?;
            host("baseHas", name)? == true
        } else {
            false
        };
        if in_base || registered.contains(&host("name", Value::Null)?.to_string()) {
            let name = host("name", Value::Null)?;
            let name = name.as_str().unwrap_or_default();
            return Err(Fault::new(
                "Error",
                format!("tool name \"{name}\" is reserved by the selected agent mode"),
            ));
        }
        let name = host("name", Value::Null)?;
        registered.insert(name.to_string());
        host("register", name)?;
    }
    Ok(Value::Null)
}

fn order(input: &Value) -> Value {
    let existing = input.get("base").and_then(Value::as_array).into_iter().flatten();
    let controls = input
        .get("controls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(Value::to_string)
        .collect::<HashSet<_>>();
    json!(
        existing
            .enumerate()
            .filter_map(|(index, name)| (!controls.contains(&name.to_string())).then_some(index))
            .collect::<Vec<_>>()
    )
}
