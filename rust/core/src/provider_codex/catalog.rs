use crate::provider_http::policy::Fault;
use serde_json::{Map, Value, json};

pub(super) fn modalities(source: &Value) -> Vec<Value> {
    source
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|value| match value.as_str()? {
            "text" | "image" | "document" => Some(value.clone()),
            "file" | "pdf" => Some(json!("document")),
            _ => None,
        })
        .collect()
}

pub(super) fn decode(input: &Value) -> Result<Value, Fault> {
    let models = input
        .pointer("/0/models")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let max = input.get(1).and_then(Value::as_u64).unwrap_or_default();
    if u64::try_from(models.len()).is_ok_and(|count| count > max) {
        return Err(Fault::range(format!(
            "Codex model catalog exceeds the {max}-model limit"
        )));
    }
    let models = models.iter().map(model).collect::<Result<Vec<_>, _>>()?;
    Ok(Value::Array(models.into_iter().flatten().collect()))
}

fn model(entry: &Value) -> Result<Option<Value>, Fault> {
    if entry.is_null() {
        return Err(Fault::type_error("Cannot read properties of null (reading 'slug')"));
    }
    let Some(id) = nonempty(entry.get("slug")) else {
        return Ok(None);
    };
    let mut output = Map::new();
    output.insert("id".into(), json!(id));
    copy(entry, &mut output, "display_name", "name");
    copy(entry, &mut output, "description", "description");
    for (wire, key) in [
        ("input_modalities", "inputModalities"),
        ("output_modalities", "outputModalities"),
    ] {
        if let Some(value) = entry.get(wire) {
            if !value.is_null() && !value.is_array() {
                return Err(Fault::type_error("(values ?? []).flatMap is not a function"));
            }
            let values = modalities(value);
            if !values.is_empty() {
                output.insert(key.into(), Value::Array(values));
            }
        }
    }
    let context = entry.get("context_window");
    if let Some(window) = context.and_then(safe_integer).filter(|value| *value > 0) {
        output.insert("defaultContextWindow".into(), json!(window));
    }
    let minimum = context.and_then(Value::as_f64).unwrap_or(1.0);
    if let Some(maximum) = entry.get("max_context_window").and_then(safe_integer)
        && maximum as f64 >= minimum
    {
        output.insert("maxContextWindow".into(), json!(maximum));
    }
    let efforts = efforts(entry)?;
    if !efforts.is_empty() {
        output.insert("reasoning".into(), json!({ "efforts": efforts }));
    }
    Ok(Some(Value::Object(output)))
}

fn efforts(entry: &Value) -> Result<Vec<Value>, Fault> {
    let Some(levels) = entry.get("supported_reasoning_levels").filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let entries = levels
        .as_array()
        .ok_or_else(|| Fault::type_error("(entry.supported_reasoning_levels ?? []).flatMap is not a function"))?;
    let mut output = Vec::new();
    for candidate in entries {
        if candidate.is_null() {
            return Err(Fault::type_error("Cannot read properties of null (reading 'effort')"));
        }
        if let Some(id) = nonempty(candidate.get("effort")) {
            let mut effort = Map::from_iter([("id".into(), json!(id)), ("name".into(), json!(id))]);
            copy(candidate, &mut effort, "description", "description");
            output.push(Value::Object(effort));
        }
    }
    Ok(output)
}

fn safe_integer(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .filter(|value| (-9_007_199_254_740_991..=9_007_199_254_740_991).contains(value))
}

fn nonempty(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|value| !value.is_empty())
}

fn copy(entry: &Value, output: &mut Map<String, Value>, wire: &str, name: &str) {
    if let Some(value) = entry.get(wire) {
        output.insert(name.into(), value.clone());
    }
}
