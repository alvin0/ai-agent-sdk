//! Host-independent tool admission, argument syntax and result policy.

pub mod approval;
pub mod arguments;
pub mod definition;
pub mod errors;
pub mod grant;
pub(crate) mod host;
pub mod limits;
pub mod parallel;
mod preparation;
pub mod program_results;
pub mod registry;
pub mod result;
pub mod single;
pub mod timer;
pub mod waits;

use crate::io::{AbortSignal, Host, HostError, bridge};
use serde_json::{Value, json};

/// Host callbacks keep language-specific argument and result objects in their own registries.
#[derive(Clone, Copy, Debug)]
pub enum Callback {
    Execute,
    Approve,
    Spill,
}

impl Callback {
    fn name(self) -> &'static str {
        match self {
            Self::Execute => "execute",
            Self::Approve => "approve",
            Self::Spill => "spill",
        }
    }
}

/// Run the selected tool effect using the application's host.
pub async fn call<H: Host>(
    host: &H,
    signal: &AbortSignal,
    callback: Callback,
    input: Value,
) -> Result<Value, HostError> {
    host.call(callback.name(), input, signal).await
}

/// Start a tool callback on the native or WASM host bridge.
pub fn task(callback: &str, sync: bridge::SyncEffects) -> Option<bridge::BridgeTask> {
    let callback = match callback {
        "execute" => Callback::Execute,
        "approve" => Callback::Approve,
        "spill" => Callback::Spill,
        _ => return None,
    };
    Some(
        bridge::BridgeTask::new(sync, move |host, signal| async move {
            call(&host, &signal, callback, Value::Null)
                .await
                .map_err(bridge::callback_error)
        })
        .with_js_utf16(false),
    )
}

/// Stateless policy operations shared by the JS bindings.
pub fn policy(operation: &str, input: &Value) -> Value {
    match operation {
        "hostContract" | "broker" => host::packet(operation, input),
        "hookInterrupted" => crate::run_engine::hook_port::interrupted(input),
        "spanFields" => crate::run_engine::hook_port::span_fields(input),
        "readHook" => crate::run_engine::hook_port::read(input),
        "pipeline" => crate::run_engine::hook_port::pipeline(input),
        "hookDeadline" => crate::run_engine::hook_port::deadline(input),
        "hookRetry" => crate::run_engine::hook_port::retry(input),
        "hookLaunch" => crate::run_engine::hook_port::launch(input),
        "detachedBefore" => crate::run_engine::hook_port::detached(input),
        "definitionError" => json!({"message":definition::INVALID_TOOL_MESSAGE,"code":limits::INVALID_TOOL}),
        "expiryReason" => {
            if field(input, "body") == true {
                let ms = field(input, "ms").as_str().unwrap_or_default();
                json!({"kind":"Error","message":format!("tool timed out after {ms}ms")})
            } else {
                json!({"kind":"TimeoutError","message":"The operation was aborted due to timeout"})
            }
        }
        "executionFailure" => {
            if field(input, "fatal") == true {
                json!({"kind":"throw"})
            } else if field(input, "cancelled") == true && field(input, "tool") != true {
                json!({"kind":"cancel","code":"TOOL_ABORTED","message":"the call was cancelled"})
            } else {
                let code = if field(input, "tool") == true {
                    field(input, "code").clone()
                } else {
                    json!("TOOL_FAILED")
                };
                json!({"kind":"meta","code":code})
            }
        }
        "preparationPlan" => preparation::packet(),
        "failure" => result::failure(field(input, "message"), field(input, "code")),
        "render" => result::render(input),
        "timeout" => json!(input.as_f64().and_then(definition::timeout)),
        "positiveSafeInteger" => json!(input.as_f64().is_some_and(definition::positive_safe_integer)),
        "parallel" => json!(input == &Value::Bool(true)),
        "waitActivity" => json!(waits::activity_transition(
            field(input, "direct") == true,
            field(input, "current") == true,
            field(input, "waiting") == true,
        )),
        "budget" => result::budget(input),
        "overflow" => result::overflow(input),
        "overflowNotice" => result::overflow_notice(input),
        "omissionMarker" => json!(result::omission_marker(input.as_str().unwrap_or_default())),
        "policyFailure" => result::policy_failure(input),
        "registryField" => result::registry_field(input),
        "textDefinition" => json!(result::text_definition(input)),
        "catalogExposure" => json!(registry::exposed(
            field(input, "denied") == true,
            field(input, "allowed").as_bool()
        )),
        "replacement" => result::replacement(input),
        _ => Value::Null,
    }
}

/// Preserve unpaired UTF-16 code units at string-valued result boundaries.
pub fn binding(operation: &str, input: &str) -> serde_json::Result<String> {
    let input = serde_json::from_str(&crate::js_json_utf16::encode(input))?;
    serde_json::to_string(&policy(operation, &input)).map(|json| crate::js_json_utf16::decode_with(json, false))
}

fn field<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}
