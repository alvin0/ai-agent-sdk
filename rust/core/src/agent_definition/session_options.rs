use crate::{
    agent_mode::definition::valid_text,
    io::bridge::policy::{Effect, Fault},
    js_json_utf16::{text_size, units},
    session::limits::session_limit_error,
};
use serde_json::{Value, json};
use std::collections::HashSet;

/// Reject access to a closed conversation before checking availability or reading input.
pub(crate) fn require_open(closed: bool) -> Result<(), Fault> {
    if closed {
        Err(Fault::new("Error", "agent session is closed"))
    } else {
        Ok(())
    }
}

/// An open session cannot accept input while its binding is unavailable.
pub(crate) fn unavailable() -> Fault {
    Fault::new("TypeError", "Invalid agent session configuration")
}

const NUMERIC: [&str; 22] = [
    "teardownTimeoutMs",
    "modelTimeoutMs",
    "modelIdleTimeoutMs",
    "maxModelRequestBytes",
    "maxModelResponseBytes",
    "maxModelStreamEvents",
    "maxToolResultBytes",
    "maxToolDurationMs",
    "toolTeardownTimeoutMs",
    "maxParallelToolCalls",
    "maxConsecutiveToolErrors",
    "consecutiveToolErrorWarningAt",
    "repeatToolWarningAt",
    "repeatToolLimit",
    "toolCycleWarningAt",
    "toolCycleLimit",
    "maxToolCycleLength",
    "maxToolResultTokens",
    "hookTimeoutMs",
    "hookTeardownTimeoutMs",
    "memoryOperationTimeoutMs",
    "observerTimeoutMs",
];

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn policy(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "sessionLimits" => limits(host),
        "sessionInputAdmission" => crate::session::input_admission(input),
        "sessionOptions" => options(host),
        "sessionSnapshot" => snapshot(input, host),
        "sessionConversationId" => conversation_id(input, host),
        _ => Err(Fault::new("TypeError", "Unknown session option operation")),
    }
}

const LEADING_LIMITS: [&str; 5] = [
    "maxTotalTokens",
    "finalReportReserveTokens",
    "finalizeSteps",
    "maxTurnDurationMs",
    "userInputTimeoutMs",
];
const OVERFLOW: &str = "toolResultOverflow";
const EXHAUSTED: &str = "onExhausted";

pub(crate) fn admit_limits(node: &crate::entry_snapshot::Node) -> Result<Value, Fault> {
    limits(&mut |kind, field| {
        let value = node.get(field.as_str().unwrap_or_default());
        Ok(match (kind, value) {
            ("hasInherited", _) => Value::Bool(false),
            ("mode", None) => Value::Null,
            ("mode", Some(v)) if v.is_string() => v.clone(),
            ("mode", _) => Value::Bool(false),
            (_, None) => json!("missing"),
            (_, Some(v)) if v.is_number() || v == "auto" => v.clone(),
            _ => Value::Null,
        })
    })
}

fn limits(host: &mut Effect<'_>) -> Result<Value, Fault> {
    validate_inherited_budget(host)?;
    let mut facts = Vec::with_capacity(LEADING_LIMITS.len() + NUMERIC.len());
    for field in LEADING_LIMITS.into_iter().chain(NUMERIC) {
        let value = host("fact", json!(field))?;
        let fact = match value.as_str() {
            Some("missing") => f64::NEG_INFINITY,
            Some("auto") => f64::INFINITY,
            _ => value.as_f64().unwrap_or(f64::NAN),
        };
        facts.push(fact);
    }
    let overflow = host("mode", json!(OVERFLOW))?;
    let exhausted = host("mode", json!(EXHAUSTED))?;
    let mode = |value: Value| match value.as_str() {
        Some(value) => format!(":{value}"),
        None if value.is_null() => String::new(),
        None => ":".to_owned(),
    };
    let error = session_limit_error(&facts, &mode(overflow), &mode(exhausted))
        .map_err(|error| Fault::new("RangeError", error.to_string()))?;
    if error == 0 {
        return Ok(Value::Null);
    }
    let message = match error {
        1 => "agent runtimeLimits.maxTotalTokens must be a positive safe integer or 'auto'".into(),
        2 => "agent runtimeLimits.finalReportReserveTokens must be a non-negative safe integer below maxTotalTokens"
            .into(),
        3 => "agent runtimeLimits.finalizeSteps must be a safe integer from 0 to 8".into(),
        4 => "agent runtimeLimits.maxTurnDurationMs must be a positive safe integer or 'auto'".into(),
        5 => "agent runtimeLimits.userInputTimeoutMs must be a positive safe integer up to 2147483647".into(),
        28 => "Timeout must be a bounded integer number of milliseconds".into(),
        29 => "agent runtimeLimits.toolResultOverflow must be 'auto', 'truncate', or 'spill'".into(),
        30 => "agent runtimeLimits.onExhausted must be 'force-final-answer', 'stop', or 'continue'".into(),
        31 => "agent runtimeLimits.repeatToolLimit must be >= repeatToolWarningAt".into(),
        32 => "agent runtimeLimits.toolCycleLimit must be >= toolCycleWarningAt".into(),
        index => {
            let field = usize::try_from(index.saturating_sub(6))
                .ok()
                .and_then(|index| NUMERIC.get(index));
            format!(
                "agent runtimeLimits.{} must be a positive safe integer",
                field.copied().unwrap_or_default()
            )
        }
    };
    Err(Fault::new("RangeError", message))
}

fn validate_inherited_budget(host: &mut Effect<'_>) -> Result<(), Fault> {
    let field = "maxTotalTokens";
    if host("hasInherited", json!(field))? != Value::Bool(true) {
        return Ok(());
    }
    let mut read = |fact| host("tokenFact", json!([field, fact])).map(|value| value == Value::Bool(true));
    if read("absent")? || read("auto")? || (read("integer")? && !read("belowMinimum")?) {
        return Ok(());
    }
    Err(Fault::new(
        "RangeError",
        "agent runtimeLimits.maxTotalTokens must be a positive safe integer or 'auto'",
    ))
}

fn options(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let history = host("capture", json!(["historyLimits", "object"]))?;
    host("checkHistory", history.clone())?;
    let mut fields = Vec::new();
    let mut capture = |field, kind| host("capture", json!([field, kind]));
    let image = capture("imageRetention", "image")?;
    let rendering = capture("toolErrorRendering", "rendering")?;
    let compaction = capture("compaction", "compaction")?;
    let trace = capture("trace", "object")?;
    let team = capture("team", "object")?;
    let ledger = capture("ledgerLimits", "object")?;
    let event = capture("eventBufferLimits", "object")?;
    let base = host("copy", Value::Null)?;
    for (name, value) in [
        ("historyLimits", history),
        ("compaction", compaction),
        ("imageRetention", image),
        ("toolErrorRendering", rendering),
        ("trace", trace),
        ("team", team),
        ("ledgerLimits", ledger),
        ("eventBufferLimits", event),
    ] {
        if !value.is_null() {
            fields.push((name, value));
        }
    }
    for (field, kind) in [("skills", "list"), ("tools", "array"), ("interceptors", "list")] {
        let value = host("capture", json!([field, kind]))?;
        if !value.is_null() {
            fields.push((field, value));
        }
    }
    host("finish", json!([base, fields]))
}

pub(crate) const INVALID_CONVERSATION: &str =
    "agent conversationId must be a non-empty string of at most 256 characters";

fn conversation_id(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if input.get("missing").and_then(Value::as_bool) == Some(true) {
        return host("randomId", Value::Null);
    }
    let valid = host("validConversation", Value::Null)?.as_bool() == Some(true);
    if !valid {
        return Err(Fault::new("TypeError", INVALID_CONVERSATION));
    }
    Ok(Value::Null)
}

fn snapshot(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    if host("version", Value::Null)?.as_u64() != Some(1) {
        return Err(Fault::new("TypeError", "unsupported agent session snapshot"));
    }
    snapshot_string(&host("readSnapshot", json!("conversationId"))?, "conversationId", 256)?;
    snapshot_string(&host("readSnapshot", json!("agentId"))?, "agentId", 256)?;
    let agent = host("readSnapshot", json!("agentId"))?;
    let expected = input.get("expectedAgentId").unwrap_or(&Value::Null);
    if &agent != expected {
        let agent = host("displayAgent", Value::Null)?;
        let agent = agent.as_str().unwrap_or_default();
        let expected = expected.as_str().unwrap_or_default();
        return Err(Fault::new(
            "TypeError",
            format!("cannot resume conversation for agent '{agent}' with agent '{expected}'"),
        ));
    }
    if host("hasSkills", Value::Null)?.as_bool() == Some(true) {
        let max = input
            .get("maxActivatedSkills")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        snapshot_skills(max, host)?;
    }
    Ok(Value::Null)
}

fn snapshot_string<'a>(value: &'a Value, path: &str, max: usize) -> Result<&'a str, Fault> {
    value
        .as_str()
        .filter(|text| text_size(text).0 <= max && valid_text(&units(text), false))
        .ok_or_else(|| {
            Fault::new(
                "TypeError",
                format!("agent session snapshot {path} must be a non-empty string of at most {max} characters"),
            )
        })
}

fn snapshot_skills(max: u64, host: &mut Effect<'_>) -> Result<(), Fault> {
    let count = host("skillCount", Value::Null)?;
    let Some(count) = count.as_u64() else {
        return Err(Fault::new(
            "TypeError",
            "agent session snapshot skills.activated must be an array",
        ));
    };
    if count > max {
        return Err(Fault::new(
            "RangeError",
            format!("agent session snapshot exceeds the {max}-activated-skill limit"),
        ));
    }
    let mut ids = HashSet::new();
    for index in 0..count {
        let path = format!("skills.activated[{index}]");
        let kind = host("activation", json!(index))?;
        if kind.as_str() == Some("invalid") {
            return Err(Fault::new(
                "TypeError",
                format!("agent session snapshot {path} must be an object"),
            ));
        }
        if kind.as_str() == Some("reference") {
            host("checkReference", Value::Null)?;
        }
        let id = host("activationRead", json!("id"))?;
        let id = snapshot_string(&id, &format!("{path}.id"), 256)?;
        if kind.as_str() != Some("reference") {
            snapshot_string(
                &host("activationRead", json!("provider"))?,
                &format!("{path}.provider"),
                256,
            )?;
            snapshot_string(
                &host("activationRead", json!("source"))?,
                &format!("{path}.source"),
                8192,
            )?;
            snapshot_resource(host, &path)?;
        }
        if !ids.insert(id.to_owned()) {
            return Err(Fault::new(
                "TypeError",
                format!("duplicate activated skill '{id}' in agent session snapshot"),
            ));
        }
    }
    Ok(())
}

fn snapshot_resource(host: &mut Effect<'_>, path: &str) -> Result<(), Fault> {
    let resource = host("resourceKind", Value::Null)?;
    if resource.is_null() {
        return Ok(());
    }
    if !matches!(resource.as_str(), Some("directory" | "url" | "opaque")) {
        return Err(Fault::new(
            "TypeError",
            format!("agent session snapshot {path}.resourceBase is invalid"),
        ));
    }
    snapshot_string(
        &host("resourceValue", Value::Null)?,
        &format!("{path}.resourceBase.value"),
        8192,
    )?;
    Ok(())
}
