//! Model-facing tool result shaping.

use serde_json::{Value, json};

/// Default maximum rendered result size in bytes.
pub(crate) const RESULT_BYTES: u64 = 4 * 1024 * 1024;

pub fn failure(message: &Value, code: &Value) -> Value {
    let text = super::errors::failure_text(message.as_str().unwrap_or_default());
    json!({
        "isError": true,
        "error": { "message": message, "code": code },
        "content": [{ "type": "text", "text": text }],
    })
}

/// The code and message for a tool value that cannot be kept as JSON.
pub(crate) fn not_lossless(tool: &str) -> (&'static str, String) {
    let message = format!(
        "tool \"{tool}\" returned a value that is not lossless JSON; \
         return plain objects, arrays, strings, finite numbers, booleans, or null"
    );
    ("INVALID_TOOL_RESULT", message)
}

/// The host provides its JSON representation for values with user-defined serialization hooks.
pub fn render(input: &Value) -> Value {
    let text = render_text(input);
    json!([{ "type": "text", "text": text }])
}

pub(super) fn render_text(input: &Value) -> &str {
    match field(input, "kind").as_str() {
        Some("string") => field(input, "text")
            .as_str()
            .filter(|text| !text.is_empty())
            .unwrap_or("(empty)"),
        Some("json") => field(input, "text").as_str().unwrap_or_default(),
        _ => "(no output)",
    }
}

pub fn estimate_tokens(utf16_length: u32) -> u32 {
    let units = usize::try_from(utf16_length).unwrap_or(usize::MAX);
    u32::try_from(text_tokens(units)).unwrap_or(u32::MAX)
}

pub(crate) const fn text_tokens(units: usize) -> usize {
    units.div_ceil(4)
}

// JSON cannot carry nonfinite doubles, which remain relevant to the public budget APIs.
fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| match value.as_str()? {
        "Infinity" => Some(f64::INFINITY),
        "-Infinity" => Some(f64::NEG_INFINITY),
        "NaN" => Some(f64::NAN),
        _ => None,
    })
}

fn wire_number(value: f64) -> Value {
    if value.is_finite() {
        json!(value)
    } else if value.is_nan() {
        json!("NaN")
    } else if value.is_sign_positive() {
        json!("Infinity")
    } else {
        json!("-Infinity")
    }
}

pub(crate) fn smaller<T: PartialOrd>(turn: T, tool: T) -> T {
    if tool < turn { tool } else { turn }
}

pub(crate) fn preview_budget(budget: f64) -> f64 {
    if budget.is_nan() {
        budget
    } else {
        (budget * 0.75).floor().max(1.0)
    }
}

pub fn budget(input: &Value) -> Value {
    match (number(field(input, "turn")), number(field(input, "tool"))) {
        (Some(turn), Some(tool)) if turn.is_nan() || tool.is_nan() => json!("NaN"),
        (Some(turn), Some(tool)) => wire_number(smaller(turn, tool)),
        (turn, tool) => turn.or(tool).map_or(Value::Null, wire_number),
    }
}

pub fn overflow(input: &Value) -> Value {
    let Some(budget) = number(field(input, "budget")) else {
        return Value::Null;
    };
    let tokens = field(input, "tokens").as_f64().unwrap_or_default();
    if tokens <= budget {
        return Value::Null;
    }
    let preview = preview_budget(budget);
    let policy = super::errors::ToolOutputOverflowPolicy::resolve(field(input, "policy").as_str());
    json!({
        "spill": policy.uses_store(field(input, "store") == &Value::Bool(true)),
        "previewBudget": wire_number(preview),
    })
}

pub fn omission_marker(omitted: &str) -> String {
    format!("\n\n[... {omitted} estimated tokens omitted from the middle ...]\n\n")
}

pub fn overflow_notice(input: &Value) -> Value {
    let budget = field(input, "budget").as_str().unwrap_or_default();
    if let Some(retrieval) = field(input, "retrieval").as_str() {
        let bytes = field(input, "bytes").as_str().unwrap_or_default();
        return json!(format!(
            "\n\n[Output exceeded this call's budget of {budget} estimated tokens. The full {bytes} bytes \
             are saved. {retrieval}]"
        ));
    }
    let original = field(input, "original").as_str().unwrap_or_default();
    json!(format!(
        "\n\n[Output was {original} estimated tokens, over this call's budget of {budget}. \
         Omitted output does not mean the operation failed. Check an existing receipt or current state; \
         repeat the operation only when the host confirms it is safe.]"
    ))
}

pub fn policy_failure(input: &Value) -> Value {
    let replacement = field(input, "replace") == &Value::Bool(true);
    let fallback = if replacement {
        "the tool result was replaced by policy"
    } else {
        "the result was blocked by policy"
    };
    let text = field(input, "text")
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let message = if text.is_empty() { fallback } else { &text };
    let code = field(input, "code").as_str().unwrap_or("TOOL_DENIED");
    json!({ "isError": true, "error": { "message": message, "code": code } })
}

pub fn text_definition(input: &Value) -> bool {
    let Some(value) = field(input, "text").as_str() else {
        return false;
    };
    let bytes = field(input, "bytes").as_u64().unwrap_or_default();
    let maximum = field(input, "maxBytes").as_u64().unwrap_or_default();
    !value.is_empty() && value == value.trim_matches(super::arguments::is_whitespace) && bytes <= maximum
}

pub fn replacement(input: &Value) -> Value {
    let mut first = true;
    let indices = input
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, text)| {
            if text != &Value::Bool(true) {
                return Some(json!(index));
            }
            std::mem::take(&mut first).then_some(Value::Null)
        });
    Value::Array(indices.collect())
}

pub fn registry_field(input: &Value) -> Value {
    if field(input, "valid") == true {
        return Value::Null;
    }
    let name = field(input, "name").as_str().unwrap_or_default();
    registry_message(field(input, "field").as_str().unwrap_or_default(), name).map_or(Value::Null, Value::String)
}

pub(crate) fn registry_message(field: &str, name: &str) -> Option<String> {
    let name = format!("tool \"{name}\"");
    let message = match field {
        "name" => "a tool must have a non-empty name".into(),
        "description" => {
            format!("{name} must have a non-empty description; it is what the model reads to decide when to call it")
        }
        "parameters" => format!("{name} must declare a JSON Schema object for its parameters"),
        "execute" => format!("{name} must implement execute()"),
        "timeoutMs" => format!("{name} declared a non-positive timeoutMs"),
        _ => return None,
    };
    Some(message)
}

fn field<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}
