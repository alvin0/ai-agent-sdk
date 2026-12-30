//! Portable planning, validation and execution for decision adapters.

pub mod client;
mod execution;
mod gates;
pub(crate) mod hooks;
mod input;
mod llm;
pub mod types;
#[cfg(feature = "js-glue")]
pub(crate) use llm::JsStream;
mod plugin;
pub use plugin::default_plugin_target;
pub mod policy;
mod providers;
mod question;
pub use question::QuestionKind;
mod result;
mod transport;

use crate::io::{
    AbortSignal, Host, HostError,
    bridge::{BridgeTask, SyncEffects},
};
use serde_json::{Value, json};

mod text;

use text::TextMode;

pub type Outcome = Result<Value, Value>;

fn fault(code: &str, message: impl Into<String>) -> Value {
    json!({ "decisionError": true, "code": code, "message": message.into() })
}

fn invalid(message: impl Into<String>) -> Value {
    fault("INVALID_REQUEST", message)
}

fn malformed(message: impl Into<String>) -> Value {
    fault("MALFORMED_RESPONSE", message)
}

fn host_failure(error: HostError) -> Value {
    match error {
        HostError::Aborted(value) | HostError::Callback(value) | HostError::Network(value) => value,
        other => fault("TRANSPORT", other.to_string()),
    }
}

fn get(value: &Value, key: impl serde_json::value::Index) -> &Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn put(value: &mut Value, key: &str, child: Value) {
    if let Some(object) = value.as_object_mut() {
        object.insert(key.into(), child);
    }
}

fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(|c| {
        matches!(c, '\t'..='\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
    })
}

pub fn policy(op: &str, value: &Value) -> Outcome {
    policy_in(op, value, TextMode::Unicode)
}

fn policy_in(op: &str, value: &Value, text: TextMode) -> Outcome {
    match op {
        "identifier" => input::identifier(get(value, 0), string(get(value, 1)), get(value, 2) == true, text)
            .map(|()| get(value, 0).clone()),
        "input" => input::validate(value, text),
        "json" => input::validate_json(get(value, 0), get(value, 1).as_u64().unwrap_or(2_097_152), text),
        "metadata" => input::metadata(value, text),
        "result" => result::validate(get(value, 0), get(value, 1), get(value, 2) == true, text),
        "llmOptions" | "llmPlan" => llm::policy(op, value, text),
        "providerPlan" | "providerConfig" | "providerHeaders" | "providerCatalog" | "providerUsage"
        | "providerDecode" | "providerTarget" => providers::policy(op, value, text),
        "choiceGate" | "booleanGate" => gates::gate(op, get(value, 0), get(value, 1)),
        _ => execution::policy(op, value, text),
    }
}

pub fn binding(op: &str, text: &str) -> serde_json::Result<String> {
    let mode = TextMode::Utf16;
    let value = mode.parse(text)?;
    let result = serde_json::to_string(&policy_in(op, &value, mode))?;
    Ok(mode.restore(result, false))
}

pub async fn run(host: &impl Host, plan: Value, signal: &AbortSignal) -> Outcome {
    run_in(host, &plan, signal, TextMode::Unicode).await
}

async fn run_in(host: &impl Host, plan: &Value, signal: &AbortSignal, text: TextMode) -> Outcome {
    match string(get(plan, "op")) {
        "http" => transport::run(host, plan, signal, text).await,
        "llm" => llm::run(host, plan, signal, (text, false)).await,
        #[cfg(feature = "js-glue")]
        "llmBatched" => llm::run(host, plan, signal, (text, true)).await,
        "evaluate" => execution::evaluate(host, plan, signal, text).await,
        "batch" => execution::batch(host, plan, signal).await,
        "prepare" => execution::prepare(host, plan, signal).await,
        _ => Err(invalid("Unknown decision task")),
    }
}

pub fn task(input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    let text = TextMode::Utf16;
    let plan = text.parse(input)?;
    Ok(BridgeTask::new(sync, move |host, signal| async move {
        run_in(&host, &plan, &signal, text).await
    })
    .with_js_utf16(false))
}
