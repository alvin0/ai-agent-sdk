use serde_json::{Value, json};

use crate::js_json_utf16;

pub(crate) mod contract;
pub use crate::run_engine::program::sdk::*;
pub use contract::*;
/// Default name of the model-facing program tool.
pub const DEFAULT_TOOL_NAME: &str = "run_code";

mod declarations;
mod default_limits;
pub(crate) mod mcp;
mod output;
pub(crate) mod program;
pub mod quickjs;

pub(crate) use program::js_space;
pub use program::{run, task};

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

pub fn integer(value: &Value, minimum: f64) -> Option<f64> {
    value
        .as_f64()
        .filter(|number| *number >= minimum && *number <= MAX_SAFE_INTEGER && number.fract() == 0.0)
}

pub fn call_json(operation: &str, args: &str) -> Result<String, String> {
    let args: Vec<Value> = js_json_utf16::from_host(args).map_err(|error| error.to_string())?;
    let output = dispatch(operation, &args, true)?.to_string();
    // The runner decodes the plan of a program itself.
    Ok(if matches!(operation, "normalize" | "quickJsPlan") {
        output
    } else {
        js_json_utf16::decode_with(output, true)
    })
}

pub fn call(operation: &str, args: &[Value]) -> Result<Value, String> {
    dispatch(operation, args, false)
}

fn dispatch(operation: &str, args: &[Value], encoded: bool) -> Result<Value, String> {
    let arg = |index| args.get(index).unwrap_or(&Value::Null);
    let text = if encoded {
        declarations::Text::JavaScript
    } else {
        declarations::Text::Unicode
    };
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
        "mcpDescriptionBudget" => Ok(json!(mcp::remaining(arg(0).as_i64().unwrap_or_default()))),
        "render" => declarations::render(arg(0), arg(1), text).map(Value::String),
        // The host builds the error of the kind this reply names.
        "renderTypes" => Ok(match declarations::render(arg(0), arg(1), text) {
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
            if crate::tool::grant::access::limit(value.as_f64()).is_err() {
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
        "maxReplyBytes": positive(reply, "maxReplyBytes", f64::from(quickjs::REPLY_BYTES))?
    }))
}

fn quickjs_plan(source: &Value, limits: &Value, mode: &Value, encoded_source: bool) -> Value {
    let limit = limits.get("maxSourceBytes").unwrap_or(&Value::Null);
    if !fits(source, limit, encoded_source) {
        return Value::Null;
    }
    let api = if mode == "sync" {
        quickjs::QuickJsMode::Sync
    } else {
        quickjs::QuickJsMode::Async
    };
    let code = program::normalize(source.as_str().unwrap_or_default(), mode == "sync", encoded_source);
    json!({
        "guestApi":api.prelude(), "replyLimitError":api.oversized_reply(), "code":code,
        "maxSourceBytes": code.len(), "maxLogBytes": limits.get("maxLogBytes"),
        "cpuMs": limits.get("cpuMs"), "heapBytes": limits.get("memoryBytes"),
        "stackBytes": quickjs::STACK_BYTES, "maxProjectionBytes": limits.get("maxResultBytes")
    })
}
