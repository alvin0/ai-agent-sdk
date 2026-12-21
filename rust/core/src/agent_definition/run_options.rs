use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

type Fields = Vec<(&'static str, Value)>;

const TOOLS: &[(&str, &str)] = &[
    ("maxParallel", "maxParallelToolCalls"),
    ("maxConsecutiveToolErrors", "maxConsecutiveToolErrors"),
    ("consecutiveToolErrorWarningAt", "consecutiveToolErrorWarningAt"),
    ("repeatToolWarningAt", "repeatToolWarningAt"),
    ("repeatToolLimit", "repeatToolLimit"),
    ("toolCycleWarningAt", "toolCycleWarningAt"),
    ("toolCycleLimit", "toolCycleLimit"),
    ("onExhausted", "onExhausted"),
    ("maxToolResultTokens", "maxToolResultTokens"),
    ("toolResultOverflow", "toolResultOverflow"),
    ("maxToolCycleLength", "maxToolCycleLength"),
    ("finalReportReserveTokens", "finalReportReserveTokens"),
    ("finalizeSteps", "finalizeSteps"),
    ("maxTurnDurationMs", "maxTurnDurationMs"),
    ("maxTotalTokens", "maxTotalTokens"),
    ("maxToolResultBytes", "maxToolResultBytes"),
    ("maxToolDurationMs", "maxToolDurationMs"),
    ("toolTeardownTimeoutMs", "toolTeardownTimeoutMs"),
];

fn read(host: &mut Effect<'_>, source: &str, field: &str) -> Result<Value, Fault> {
    host("read", json!([source, field]))
}

fn capture(
    fields: &mut Fields,
    host: &mut Effect<'_>,
    name: &'static str,
    (source, key): (&str, &str),
) -> Result<(), Fault> {
    optional(fields, name, read(host, source, key)?);
    Ok(())
}

fn optional(fields: &mut Fields, key: &'static str, value: Value) {
    if !value.is_null() {
        fields.push((key, value));
    }
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn plan(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let tools = host("catalog", Value::Null)?;
    let mut output = host("invocationFormat", Value::Null)?;
    if output.is_null() {
        output = read(host, "definition", "outputFormat")?;
    }
    let mut fields = vec![
        ("registry", read(host, "options", "registry")?),
        ("config", host("configuration", Value::Null)?),
        ("history", read(host, "session", "history")?),
    ];
    optional(&mut fields, "tools", tools);
    if host("hasNativeTools", Value::Null)? == Value::Bool(true) {
        capture(&mut fields, host, "nativeTools", ("definition", "nativeTools"))?;
    }
    for (name, source) in [
        ("toolChoice", "definition"),
        ("imagePolicy", "invocation"),
        ("imageRetention", "options"),
        ("toolErrorRendering", "options"),
        ("documentPolicy", "invocation"),
    ] {
        capture(&mut fields, host, name, (source, name))?;
    }
    optional(&mut fields, "outputFormat", output);
    capture(&mut fields, host, "validateOutput", ("invocation", "validateOutput"))?;
    fields.push(("system", host("instructions", Value::Null)?));
    fields.push(("maxTurns", read(host, "definition", "maxTurns")?));
    fields.push(("bounds", bounds(host)?));
    fields.push(("commentary", read(host, "definition", "commentary")?));
    limits(&mut fields, host)?;
    resources(&mut fields, host)?;
    let mode = host("mode", Value::Null)?;
    let mode = match mode.as_str() {
        Some("deep-human-in-loop") => {
            fields.push(("userInput", read(host, "options", "userInput")?));
            "deep-human-in-loop"
        }
        Some("deep") => {
            capture(&mut fields, host, "userInput", ("options", "userInput"))?;
            "deep"
        }
        _ => "basic",
    };
    if mode != "basic" {
        capture(
            &mut fields,
            host,
            "userInputTimeoutMs",
            ("limits", "userInputTimeoutMs"),
        )?;
    }
    let mode_handle = host("literal", json!(mode))?;
    fields.push(("mode", mode_handle));
    host("object", json!(fields))
}

fn bounds(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut bounds = vec![("maxToolCalls", read(host, "definition", "maxToolCalls")?)];
    for (name, key) in TOOLS {
        capture(&mut bounds, host, name, ("limits", key))?;
    }
    host("object", json!(bounds))
}

fn limits(fields: &mut Fields, host: &mut Effect<'_>) -> Result<(), Fault> {
    for name in [
        "teardownTimeoutMs",
        "modelTimeoutMs",
        "modelIdleTimeoutMs",
        "maxModelRequestBytes",
        "maxModelResponseBytes",
        "maxModelStreamEvents",
        "hookTimeoutMs",
        "hookTeardownTimeoutMs",
    ] {
        capture(fields, host, name, ("limits", name))?;
    }
    Ok(())
}

fn resources(fields: &mut Fields, host: &mut Effect<'_>) -> Result<(), Fault> {
    capture(fields, host, "approvals", ("options", "approvals"))?;
    optional(fields, "spillStore", host("spillStore", Value::Null)?);
    for (name, source) in [
        ("experimentalPrograms", "options"),
        ("interceptors", "options"),
        ("contextSections", "session"),
        ("lifecycleScope", "session"),
    ] {
        capture(fields, host, name, (source, name))?;
    }
    optional(fields, "hooks", host("hooks", Value::Null)?);
    capture(fields, host, "signal", ("invocation", "signal"))?;
    optional(fields, "accounting", host("accounting", Value::Null)?);
    optional(fields, "logger", host("logger", Value::Null)?);
    let base = host("traceBase", Value::Null)?;
    let trace = [
        ("conversationId", read(host, "session", "currentConversationId")?),
        ("agentId", read(host, "definition", "id")?),
        ("agentName", read(host, "definition", "name")?),
    ];
    fields.push(("trace", host("trace", json!([base, trace]))?));
    Ok(())
}
