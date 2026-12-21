use crate::{
    agent_mode::answer::marker,
    io::bridge::policy::{Effect, Fault},
    js_json_utf16,
};
use serde_json::{Value, json};

pub(crate) const FINALIZE: &str = concat!(
    "The work budget for this run is spent, and your answer above has no accepted self-check. ",
    "No research or work tool will run now; only submit_result can. ",
    "If the answer is supported by the evidence already gathered, call ",
    "submit_result alone with that self-check, ",
    "stating any gaps honestly, then deliver the answer in its requested format. ",
    "If it is not supported, do not submit; your answer above stands as an unconfirmed result.",
);

pub fn setup(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    for key in ["registry", "config", "history"] {
        host("required", json!(key))?;
    }
    for key in [
        "tools",
        "nativeTools",
        "toolChoice",
        "imagePolicy",
        "imageRetention",
        "documentPolicy",
        "toolErrorRendering",
        "validateOutput",
        "outputFormat",
    ] {
        host("optional", json!(key))?;
    }
    let current = host("system", Value::Null)?;
    let mode = input.get("mode").and_then(Value::as_str).unwrap_or_default();
    let can_ask = input.get("canAsk") == Some(&Value::Bool(true));
    let instructions = super::instructions(mode, can_ask);
    let system = current
        .as_str()
        .filter(|text| !text.is_empty())
        .map_or(instructions.clone(), |text| format!("{text}\n\n{instructions}"));
    host("assignSystem", json!(system))?;
    host("interceptors", Value::Null)?;
    host("optional", json!("approvals"))?;
    let deep = input.get("deep") == Some(&Value::Bool(true));
    host("bounds", json!(if deep { 2 } else { 0 }))?;
    if deep {
        host("finalize", json!(["submit_result"]))?;
    }
    host("optional", json!("hooks"))?;
    host("required", json!("signal"))?;
    host("optional", json!("logger"))?;
    host("default", json!(["commentary", "auto"]))?;
    host("default", json!(["teardownTimeoutMs", 30_000]))?;
    for key in [
        "modelTimeoutMs",
        "modelIdleTimeoutMs",
        "maxModelRequestBytes",
        "maxModelResponseBytes",
        "maxModelStreamEvents",
        "hookTimeoutMs",
        "hookTeardownTimeoutMs",
        "trace",
        "accounting",
        "spillStore",
        "experimentalPrograms",
        "contextSections",
    ] {
        host("optional", json!(key))?;
    }
    Ok(Value::Null)
}

pub fn finalize(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if host("completed", Value::Null)? == true || host("aborted", Value::Null)? == true {
        return Ok(Value::Null);
    }
    let text = host("text", Value::Null)?;
    if !marker::check(&js_json_utf16::units(text.as_str().unwrap_or_default()), 1) {
        host("keepDraft", Value::Null)?;
    }
    Ok(json!(FINALIZE))
}
