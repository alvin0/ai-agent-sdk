use crate::provider_http::policy::{Fault, js_trim};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

pub fn body(input: &Value) -> Result<Value, Fault> {
    if input.get("truncation").and_then(Value::as_str) == Some("allow") {
        return Err(fault(
            "TRUNCATION_UNSUPPORTED",
            "OpenAI embeddings exposes no truncation parameter",
        ));
    }
    let Some(items) = input.get("items").and_then(Value::as_array) else {
        return Err(Fault::type_error("OpenAI embedding items must be an array"));
    };
    let texts: Vec<String> = items
        .iter()
        .map(|item| {
            let units = item
                .get("contentParts")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                .flat_map(|part| units(part.get("text")));
            quote(units)
        })
        .collect();
    let model = quote(units(input.get("model")));
    let mut body = format!(
        r#"{{"model":{model},"input":[{}],"encoding_format":"float""#,
        texts.join(",")
    );
    if input.get("supportsDimensions").and_then(Value::as_bool) == Some(true)
        && let Some(value) = input.get("dimensions")
    {
        body.push_str(&format!(r#","dimensions":{value}"#));
    }
    body.push('}');
    Ok(json!({ "path": "/embeddings", "accept": "application/json", "encoded": body }))
}

fn units(value: Option<&Value>) -> Box<dyn Iterator<Item = u16> + '_> {
    if let Some(text) = value.and_then(Value::as_str) {
        Box::new(text.encode_utf16())
    } else {
        Box::new(
            value
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|unit| u16::try_from(unit.as_u64()?).ok()),
        )
    }
}

fn quote(units: impl Iterator<Item = u16>) -> String {
    use std::fmt::Write as _;
    let mut output = String::from("\"");
    for ch in char::decode_utf16(units) {
        match ch {
            Ok('"') => output.push_str(r#"\""#),
            Ok('\\') => output.push_str(r"\\"),
            Ok('\x08') => output.push_str(r"\b"),
            Ok('\x0c') => output.push_str(r"\f"),
            Ok('\n') => output.push_str(r"\n"),
            Ok('\r') => output.push_str(r"\r"),
            Ok('\t') => output.push_str(r"\t"),
            Ok(ch) if ch < '\x20' => {
                let _ = write!(output, "\\u{:04x}", u32::from(ch));
            }
            Ok(ch) => output.push(ch),
            Err(error) => {
                let _ = write!(output, "\\u{:04x}", error.unpaired_surrogate());
            }
        }
    }
    output.push('"');
    output
}

pub fn decode(input: &Value) -> Result<Value, Fault> {
    let payload = input.get("payload").unwrap_or(&Value::Null);
    let entries = payload
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| malformed("response carries no `data` array"))?;
    if entries.iter().any(|entry| !entry.is_object()) {
        return Err(malformed("response `data` entry is not an object"));
    }
    let count = input.get("count").and_then(Value::as_u64).unwrap_or_default();
    if u64::try_from(entries.len()).ok() != Some(count) {
        return Err(fault(
            "VECTOR_COUNT_MISMATCH",
            format!("OpenAI returned {} vectors for {count} inputs", entries.len()),
        ));
    }
    let mut seen = HashSet::new();
    let mut positions = Vec::with_capacity(entries.len());
    for entry in entries {
        let position = entry
            .get("index")
            .and_then(Value::as_u64)
            .filter(|position| *position < count)
            .filter(|position| seen.insert(*position))
            .ok_or_else(|| {
                fault(
                    "VECTOR_INDEX_INVALID",
                    "OpenAI returned a duplicate, missing or out-of-range vector index",
                )
            })?;
        positions.push(position);
    }
    if entries
        .iter()
        .any(|entry| !entry.get("embedding").is_some_and(Value::is_array))
    {
        return Err(malformed("response vector is not an array"));
    }
    let mut usage = Map::new();
    for (wire, name) in [("prompt_tokens", "inputTokens"), ("total_tokens", "totalTokens")] {
        if payload
            .get("usage")
            .and_then(|usage| usage.get(wire))
            .is_some_and(Value::is_number)
        {
            usage.insert(name.into(), json!(wire));
        }
    }
    Ok(json!({ "positions": positions, "usage": usage }))
}

pub(crate) fn credential(input: &Value) -> Result<Value, Fault> {
    let key = input.as_str().filter(|key| !js_trim(key).is_empty()).ok_or_else(|| {
        fault(
            "CONFIGURATION_INVALID",
            "OpenAI embeddings requires a non-empty `apiKey`",
        )
    })?;
    Ok(json!(format!("Bearer {key}")))
}

fn malformed(detail: &str) -> Fault {
    fault("RESPONSE_MALFORMED", format!("OpenAI embeddings {detail}"))
}

fn fault(code: &'static str, message: impl Into<String>) -> Fault {
    Fault::coded("EmbeddingError", code, message)
}

/// Map an HTTP result to the logical indexes of a detached Rust embedding batch.
pub fn batch_response(batch: &Value, response: &Value) -> Result<Value, Fault> {
    let items = batch
        .get("items")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let payload = response.get("body").unwrap_or(&Value::Null);
    let plan = decode(&json!({ "payload": payload, "count": items.len() }))?;
    let entries = payload
        .get("data")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut vectors = Vec::with_capacity(items.len());
    let positions = plan
        .get("positions")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    for (entry, position) in entries.iter().zip(positions) {
        let index = position
            .as_u64()
            .and_then(|position| usize::try_from(position).ok())
            .and_then(|position| items.get(position))
            .and_then(|item| item.get("index"));
        let values = entry
            .get("embedding")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        if !values.iter().all(|value| value.as_f64().is_some_and(f64::is_finite)) {
            return Err(fault(
                "VECTOR_VALUE_INVALID",
                "Embedding vector contains a non-finite value",
            ));
        }
        vectors.push(json!({ "index": index, "values": values }));
    }
    validate_width(batch, &vectors)?;
    let mut result = json!({ "vectors": vectors });
    if let Some(fields) = plan
        .get("usage")
        .and_then(Value::as_object)
        .filter(|fields| !fields.is_empty())
    {
        let usage = fields
            .iter()
            .filter_map(|(key, field)| {
                let value = payload.get("usage")?.get(field.as_str()?)?;
                Some((key.clone(), value.clone()))
            })
            .collect::<Map<_, _>>();
        crate::provider_http::put(&mut result, "usage", json!(usage));
    }
    if let Some(request_id) = response.get("providerRequestId").filter(|id| id.is_string()) {
        crate::provider_http::put(&mut result, "providerRequestId", request_id.clone());
    }
    Ok(result)
}

fn validate_width(batch: &Value, vectors: &[Value]) -> Result<(), Fault> {
    if let Some(width) = batch.get("dimensions").and_then(Value::as_u64)
        && vectors.iter().any(|vector| {
            vector
                .get("values")
                .and_then(Value::as_array)
                .and_then(|values| u64::try_from(values.len()).ok())
                != Some(width)
        })
    {
        return Err(fault(
            "VECTOR_DIMENSIONS_MISMATCH",
            "Embedding vector does not have the requested dimensions",
        ));
    }
    Ok(())
}
