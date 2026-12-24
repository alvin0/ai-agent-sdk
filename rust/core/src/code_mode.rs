use serde_json::{Value, json};

use crate::js_json_utf16;

mod declarations;
mod default_limits;
mod output;
mod program;

#[cfg(feature = "companion-a2a")]
pub(crate) use program::js_space;
pub use program::{run, task};

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

pub fn integer(value: &Value, minimum: f64) -> Option<f64> {
    value
        .as_f64()
        .filter(|number| *number >= minimum && *number <= MAX_SAFE_INTEGER && number.fract() == 0.0)
}

pub fn call_json(operation: &str, args: &str) -> Result<String, String> {
    if matches!(operation, "normalize" | "sourceFits" | "quickJsPlan" | "output") {
        let args: Vec<Value> = serde_json::from_str(&js_json_utf16::encode(args)).map_err(|error| error.to_string())?;
        let output = dispatch(operation, &args, true)?.to_string();
        return Ok(if operation == "output" {
            js_json_utf16::decode_with(output, true)
        } else {
            output
        });
    }
    let args: Vec<Value> = serde_json::from_str(args).map_err(|error| error.to_string())?;
    call(operation, &args).map(|value| value.to_string())
}

pub fn call(operation: &str, args: &[Value]) -> Result<Value, String> {
    dispatch(operation, args, false)
}

fn dispatch(operation: &str, args: &[Value], encoded: bool) -> Result<Value, String> {
    let arg = |index| args.get(index).unwrap_or(&Value::Null);
    match operation {
        "defaults" => Ok(defaults()),
        "quickJsOptions" => quickjs_options(arg(0), arg(1), arg(2)),
        "quickJsPlan" => Ok(quickjs_plan(arg(0), arg(1), arg(2), encoded)),
        "limits" => limits(arg(0)),
        "normalize" => Ok(json!(program::normalize(
            arg(0).as_str().unwrap_or_default(),
            arg(1) == "sync",
            encoded,
        ))),
        "sourceFits" => Ok(json!(fits(arg(0), arg(1), encoded))),
        "mcpDescriptionBudget" => Ok(json!(16_384i64 - arg(0).as_i64().unwrap_or_default())),
        "render" => declarations::render(arg(0), arg(1)).map(Value::String),
        // The host builds the error of the kind this reply names.
        "renderTypes" => Ok(match declarations::render(arg(0), arg(1)) {
            Ok(text) => json!({ "text": text }),
            Err(message) => json!({ "rangeError": message }),
        }),
        "surface" => Ok(program::surface(arg(0) == "direct")),
        "output" => Ok(output::shape(arg(0), arg(1), arg(2), encoded)),
        "usage" => Ok(output::usage(arg(0), arg(1))),
        _ => Err(format!("Unknown code mode operation '{operation}'")),
    }
}

fn fits(source: &Value, limit: &Value, encoded_source: bool) -> bool {
    source.as_str().is_some_and(|text| {
        let bytes = if encoded_source {
            js_json_utf16::text_size(text).1
        } else {
            text.len()
        };
        bytes as f64 <= limit.as_f64().unwrap_or_default()
    })
}

fn defaults() -> Value {
    Value::Object(
        default_limits::DEFAULT_LIMITS
            .into_iter()
            .map(|(key, value)| (key.into(), json!(value)))
            .collect(),
    )
}

fn limits(input: &Value) -> Result<Value, String> {
    let mut resolved = defaults();
    if let (Some(resolved), Some(input)) = (resolved.as_object_mut(), input.as_object()) {
        resolved.extend(input.clone());
        for (key, value) in resolved.iter() {
            if matches!(key.as_str(), "wallMs" | "cpuMs") && value.as_f64().is_some_and(|n| n > 2_147_483_647.0) {
                return Err(format!("code mode limit {key} must be at most 2147483647 ms"));
            }
            if integer(value, 1.0).is_none() {
                return Err(format!("code mode limit {key} must be a positive safe integer"));
            }
        }
    }
    Ok(resolved)
}

fn quickjs_options(mode: &Value, heap: &Value, reply: &Value) -> Result<Value, String> {
    let mode = if mode.is_null() {
        "async"
    } else {
        mode.as_str().unwrap_or_default()
    };
    if !matches!(mode, "async" | "sync") {
        return Err("mode must be \"async\" or \"sync\"".into());
    }
    let positive = |value: &Value, label: &str, default: f64| {
        if value.is_null() {
            return Ok(default);
        }
        integer(value, 1.0).ok_or_else(|| format!("{label} must be a positive safe integer"))
    };
    Ok(json!({
        "mode": mode, "workerHeapMb": positive(heap, "workerHeapMb", 64.0)?,
        "maxReplyBytes": positive(reply, "maxReplyBytes", 262_144.0)?
    }))
}

fn quickjs_plan(source: &Value, limits: &Value, mode: &Value, encoded_source: bool) -> Value {
    let limit = limits.get("maxSourceBytes").unwrap_or(&Value::Null);
    if !fits(source, limit, encoded_source) {
        return Value::Null;
    }
    let code = program::normalize(source.as_str().unwrap_or_default(), mode == "sync", encoded_source);
    json!({
        "code": code, "maxSourceBytes": code.len(), "maxLogBytes": limits.get("maxLogBytes"),
        "cpuMs": limits.get("cpuMs"), "heapBytes": limits.get("memoryBytes"),
        "maxProjectionBytes": limits.get("maxResultBytes")
    })
}
