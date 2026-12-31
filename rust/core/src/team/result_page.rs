use super::{
    board::field,
    surface_model::reports::{prefix, truncate},
};
use crate::{
    io::bridge::policy::{Effect, Fault},
    js_json_utf16::{self, units},
};
use serde_json::{Value, json};

pub(super) fn parse(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let keys = host("keys", Value::Null)?;
    if keys.as_array().is_some_and(|keys| {
        keys.iter()
            .any(|key| !matches!(key.as_str(), Some("target" | "field" | "offset" | "maxBytes")))
    }) {
        return Err(Fault::new("TypeError", "unknown result argument"));
    }
    let field = host("field", Value::Null)?;
    let field = if field.is_null() {
        "text"
    } else {
        field.as_str().unwrap_or_default()
    };
    if !matches!(field, "text" | "structured" | "error") {
        return Err(Fault::new("TypeError", "invalid result field"));
    }
    let target = super::validation::validate(&json!({
        "kind": "name", "label": "A2A member name", "value": host("target", Value::Null)?,
    }))?;
    let offset = page_integer(host, "offset", 0, (0, 9_007_199_254_740_991))?;
    let max_bytes = page_integer(host, "maxBytes", 6144, (256, 16384))?;
    Ok(json!({ "target": target, "field": field, "offset": offset, "maxBytes": max_bytes }))
}

pub(crate) fn parse_value(raw: &Value) -> Result<Value, Fault> {
    let fields = raw
        .as_object()
        .ok_or_else(|| Fault::new("TypeError", "get_agent_result arguments must be an object"))?;
    parse(&mut |key, _| {
        if key == "keys" {
            return Ok(json!(fields.keys().collect::<Vec<_>>()));
        }
        let Some(value) = fields.get(key) else {
            return Ok(Value::Null);
        };
        if value.is_string() || value.is_number() || (key == "field" && value.is_null()) {
            Ok(value.clone())
        } else {
            Ok(Value::Bool(false))
        }
    })
}

pub(crate) fn render_value(
    args: &Value,
    outcome: &Value,
    metadata: Value,
    structured: Option<&Value>,
) -> Result<Value, Fault> {
    let serialized = structured.map_or(Value::Null, |value| {
        let mut output = String::new();
        crate::js_json::write_value(value, &mut output, crate::js_json::js_number);
        Value::String(output)
    });
    let mut page = fields(args, outcome, &serialized, &metadata)?;
    if let Some(result) = page.get_mut("result").and_then(Value::as_object_mut)
        && result.shift_remove("retainStructured") == Some(Value::Bool(true))
        && let Some(value) = structured
    {
        result.insert("structured".into(), value.clone());
    }
    let Value::Object(mut output) = metadata else {
        return Err(Fault::new("Error", "Result member metadata is missing"));
    };
    output.extend(page);
    Ok(Value::Object(output))
}

fn page_integer(host: &mut Effect<'_>, key: &str, default: u64, (min, max): (u64, u64)) -> Result<u64, Fault> {
    let value = host(key, Value::Null)?;
    if value.is_null() {
        return Ok(default);
    }
    value
        .as_u64()
        .filter(|value| (min..=max).contains(value))
        .ok_or_else(|| {
            Fault::new(
                "TypeError",
                format!("result page argument must be an integer between {min} and {max}"),
            )
        })
}

pub(super) fn project(input: &Value) -> Result<Value, Fault> {
    let mut member = field(input, "member")
        .as_object()
        .cloned()
        .ok_or_else(|| Fault::new("Error", "Result member metadata is missing"))?;
    let page = fields(
        field(input, "args"),
        field(input, "outcome"),
        field(input, "serialized"),
        field(input, "member"),
    );
    member.extend(page?);
    Ok(Value::Object(member))
}

pub(super) fn fields(
    args: &Value,
    outcome: &Value,
    serialized: &Value,
    member: &Value,
) -> Result<serde_json::Map<String, Value>, Fault> {
    let mut page = serde_json::Map::new();
    if outcome.is_null() {
        page.insert("result".into(), Value::Null);
        return Ok(page);
    }
    let key = field(args, "field").as_str().unwrap_or_default();
    let offset = field(args, "offset").as_u64().unwrap_or_default();
    let budget = field(args, "maxBytes")
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(6144);
    let bounded_error = |text: &str| truncate(text, budget);
    let structured = serialized.as_str();
    let kind = field(outcome, "kind");
    let status = outcome.get("status").filter(|status| !status.is_null()).unwrap_or(kind);
    let error = field(outcome, "message").as_str().unwrap_or_default();
    let raw = match key {
        "structured" => structured.unwrap_or_default(),
        "error" if kind == "failed" => error,
        "error" => "",
        _ => field(outcome, "text").as_str().unwrap_or_default(),
    };
    let units = units(raw);
    let offset_in_range = usize::try_from(offset)
        .ok()
        .filter(|offset| *offset <= units.len())
        .filter(|offset| !units.get(*offset).is_some_and(|unit| (0xdc00..=0xdfff).contains(unit)));
    let offset = offset_in_range.ok_or_else(|| Fault::new("TypeError", "invalid result page offset"))?;
    let decoded = String::from_utf16_lossy(units.get(offset..).unwrap_or_default());
    let text = prefix(&decoded, budget);
    let next = offset + text.encode_utf16().count();
    if let Some(error) = member.get("error").and_then(Value::as_str) {
        page.insert("error".into(), json!(bounded_error(error)));
    }
    let mut result =
        serde_json::Map::from_iter([("kind".to_owned(), kind.clone()), ("status".to_owned(), status.clone())]);
    if kind == "failed" {
        result.insert("message".into(), json!(bounded_error(error)));
    }
    result.insert("text".into(), json!(if key == "text" { text } else { "" }));
    if let Some(serialized) = structured {
        result.extend(structured_page(key, serialized, (text, offset), budget));
    }
    if key == "error" {
        result.insert("message".into(), json!(text));
    }
    page.insert("result".into(), json!(result));
    page.insert("page".into(), json!({
        "field": key, "offset": offset, "nextOffset": (next < units.len()).then_some(next), "totalChars": units.len(),
    }));
    Ok(page)
}

fn structured_page(
    key: &str,
    serialized: &str,
    (text, offset): (&str, usize),
    budget: usize,
) -> serde_json::Map<String, Value> {
    let size = js_json_utf16::text_size(serialized);
    let fields = if key == "structured" {
        json!({ "structuredTruncated": offset > 0 || text.encode_utf16().count() < size.0, "structuredPreview": text })
    } else if let Some(preview) = super::compact_results::preview(serialized, budget) {
        json!({ "structuredTruncated": true, "structuredPreview": preview })
    } else {
        json!({ "retainStructured": true })
    };
    match fields {
        Value::Object(fields) => fields,
        _ => serde_json::Map::new(),
    }
}
