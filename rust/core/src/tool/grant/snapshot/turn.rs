//! Admission of direct turns and inline runs from detached input facts.
use super::{Input, Node, Purpose};
use crate::{io::bridge::policy::Fault, run_engine::JsonSession};
use serde_json::{Value, json};
const TURN: &[&str] = &[
    "registry",
    "config",
    "history",
    "tools",
    "nativeTools",
    "toolChoice",
    "outputFormat",
    "system",
    "interceptors",
    "approvals",
    "bounds",
    "hooks",
    "signal",
    "trace",
    "validateOutput",
    "experimentalPrograms",
    "commentary",
    "teardownTimeoutMs",
    "imagePolicy",
    "documentPolicy",
    "toolErrorRendering",
    "spillStore",
    "maxModelRequestBytes",
    "maxModelResponseBytes",
    "maxModelStreamEvents",
    "modelTimeoutMs",
    "modelIdleTimeoutMs",
    "contextSections",
    "hookTimeoutMs",
    "hookTeardownTimeoutMs",
    "logger",
    "accounting",
];
const BOUNDS: &[&str] = &[
    "maxTurnDurationMs",
    "maxTotalTokens",
    "finalReportReserveTokens",
    "maxSteps",
    "maxToolCalls",
    "toolBudgetRemindAt",
    "maxParallel",
    "finalizeSteps",
    "maxToolDurationMs",
    "maxToolResultBytes",
    "maxToolResultTokens",
    "toolResultOverflow",
    "onExhausted",
    "toolTeardownTimeoutMs",
];
pub(crate) const HOOKS: &[&str] = &[
    "beforeStep",
    "onRequestError",
    "checkpoint",
    "afterToolBatch",
    "onTurnEnd",
    "beforeCompletion",
    "onTerminalRecovery",
];
pub(crate) const LIFECYCLE: &[&str] = &[
    "TaskCreated",
    "TaskCompleted",
    "SubagentStart",
    "SubagentStop",
    "StopFailure",
    "Notification",
    "PreCompact",
    "PostCompact",
    "PostToolUse",
    "PostToolUseFailure",
    "PostToolBatch",
    "PreToolUse",
    "PermissionRequest",
    "PermissionDenied",
    "SessionStart",
    "SessionEnd",
    "Stop",
    "InstructionsLoaded",
    "UserPromptSubmit",
    "PreModelSwitch",
    "PostModelSwitch",
];
const INLINE: &[&str] = &[
    "mode",
    "maxTurns",
    "userInput",
    "userInputTimeoutMs",
    "lifecycleHooks",
    "lifecycleScope",
];

fn positive(value: &Value) -> bool {
    value.as_u64().is_some_and(|v| (1..=9_007_199_254_740_991).contains(&v))
}
fn timer(value: &Value) -> bool {
    value.as_u64().is_some_and(|v| (1..=2_147_483_647).contains(&v))
}
pub(crate) fn valid_guards(b: &Node) -> bool {
    let mut guards = serde_json::Map::new();
    for (key, field, auto) in [
        ("consecutiveToolErrorWarningAt", "errorWarning", false),
        ("repeatToolWarningAt", "repeatWarning", false),
        ("toolCycleWarningAt", "cycleWarning", false),
        ("maxToolCycleLength", "maximumCycleLength", false),
        ("maxConsecutiveToolErrors", "errors", true),
        ("repeatToolLimit", "repeats", true),
        ("toolCycleLimit", "cycles", true),
    ] {
        if let Some(v) = b.get(key)
            && !(auto && v == "auto")
        {
            if !v.is_number() {
                return false;
            }
            guards.insert(field.into(), v.clone());
        }
    }
    guards.is_empty() || JsonSession::admit_run_guards(&Value::Object(guards).to_string())
}
fn bounds(input: &Input, b: &Node) -> bool {
    if !valid_guards(b) {
        return false;
    }
    b.keys().all(|key| {
        let Some(v) = b.get(key) else { return false };
        match key {
            "toolBudgetRemindAt" => input
                .resolve(Some(v))
                .is_some_and(|n| n.length().is_some() && n.items().all(|x| x.is_none_or(positive))),
            "maxToolDurationMs" => v == "auto" || timer(v),
            "finalizeSteps" => v.as_u64().is_some_and(|n| n <= 8),
            "maxToolResultTokens" => positive(v),
            "toolResultOverflow" => matches!(v.as_str(), Some("truncate" | "spill" | "auto")),
            "maxTurnDurationMs" | "maxTotalTokens" => v == "auto" || positive(v),
            "finalReportReserveTokens" => v.as_u64().is_some_and(|n| {
                n <= 9_007_199_254_740_991
                    && b.get("maxTotalTokens")
                        .and_then(Value::as_u64)
                        .is_none_or(|total| n < total)
            }),
            _ => {
                BOUNDS.contains(&key)
                    || matches!(
                        key,
                        "consecutiveToolErrorWarningAt"
                            | "repeatToolWarningAt"
                            | "toolCycleWarningAt"
                            | "maxToolCycleLength"
                            | "maxConsecutiveToolErrors"
                            | "repeatToolLimit"
                            | "toolCycleLimit"
                    )
            }
        }
    })
}
fn lifecycle(input: &Input, source: &Node) -> bool {
    let valid = |s: &Node| {
        s.keys()
            .all(|k| LIFECYCLE.contains(&k) && input.resolve(s.get(k)).is_some_and(|v| v.length().is_some()))
    };
    if source.length().is_some() {
        source.items().all(|v| input.resolve(v).is_some_and(valid))
    } else {
        valid(source)
    }
}
pub(super) fn admit(input: &Input, root: &Node) -> Result<Value, Fault> {
    let agent = input.purpose == Purpose::Agent;
    let invalid = || {
        Fault::new(
            "TypeError",
            if agent {
                "Invalid agent run configuration"
            } else {
                "Invalid turn configuration"
            },
        )
    };
    let limits = input.resolve(root.get("bounds"));
    if root
        .keys()
        .any(|k| !(TURN.contains(&k) || agent && INLINE.contains(&k)))
        || limits.is_some_and(|n| !bounds(input, n))
        || input
            .resolve(root.get("hooks"))
            .is_some_and(|n| n.keys().any(|k| !HOOKS.contains(&k)))
        || root.get("hookTimeoutMs").is_some_and(|v| v != "auto" && !timer(v))
        || root.get("hookTeardownTimeoutMs").is_some_and(|v| !positive(v))
        || root.get("maxModelRequestBytes").is_some_and(|v| !positive(v))
    {
        return Err(invalid());
    }
    let mode = match root.get("mode") {
        Some(value) => value.as_str().ok_or_else(invalid)?,
        None => "basic",
    };
    let ask = mode != "basic" && root.get("userInput").is_some();
    let structured = input
        .resolve(root.get("outputFormat"))
        .and_then(|n| n.get("type"))
        .is_some_and(|v| v == "json_schema");
    if !JsonSession::admits_mode(
        [mode == "deep", mode == "deep-human-in-loop", mode == "basic"],
        [ask, true, structured],
    ) || root.get("lifecycleScope").is_some()
        || root
            .get("lifecycleHooks")
            .is_some_and(|v| mode != "basic" || !input.resolve(Some(v)).is_some_and(|n| lifecycle(input, n)))
        || (ask && root.get("userInputTimeoutMs").is_some_and(|v| !timer(v)))
    {
        return Err(invalid());
    }
    deadlines(root)?;
    let steps = root.get("maxTurns").or_else(|| limits.and_then(|n| n.get("maxSteps")));
    let forced = steps
        .into_iter()
        .chain(limits.and_then(|n| n.get("maxToolCalls")))
        .any(|v| v != "auto");
    let mut result = json!({"mode":mode,"ask":ask,"forced":forced,"structured":structured,
        "execution":execution(root,limits,mode,agent)});
    if let (Some(object), Some(max)) = (result.as_object_mut(), root.get("maxTurns")) {
        object.insert("overrideBounds".into(), json!({"maxSteps":max}));
    }
    Ok(result)
}

/// The direct run has no persistent session profile. Return the resolved
/// scalar settings with its grant receipt. The host adds capability handles
/// and captured arrays, never a second bounds packet.
fn execution(root: &Node, limits: Option<&Node>, mode: &str, agent: bool) -> Value {
    let bound = |name: &str| limits.and_then(|n| n.get(name));
    let number = |v: Option<&Value>, default| v.filter(|v| !v.is_null()).cloned().unwrap_or(Value::from(default));
    let mut config = serde_json::Map::new();
    config.insert("maxParallel".into(), number(bound("maxParallel"), 8_u64));
    config.insert(
        "maxToolResultBytes".into(),
        number(bound("maxToolResultBytes"), 4_194_304),
    );
    config.insert("useToolScheduler".into(), Value::Bool(true));
    if mode != "basic" {
        config.insert("finalizeSteps".into(), number(bound("finalizeSteps"), 2));
    }
    let timed = bound("maxTurnDurationMs").filter(|v| *v != "auto");
    let tokens = bound("maxTotalTokens").filter(|v| *v != "auto");
    for (key, value) in [
        ("maxTurns", root.get("maxTurns").or_else(|| bound("maxSteps"))),
        ("maxToolCalls", bound("maxToolCalls")),
        ("maxTurnDurationMs", timed),
        ("maxTotalTokens", tokens),
        ("maxToolDuration", bound("maxToolDurationMs")),
    ] {
        if let Some(value) = value.filter(|v| *v != "auto") {
            config.insert(key.into(), value.clone());
        }
    }
    if root.get("spillStore").is_some() && bound("toolResultOverflow").is_none_or(|v| v != "truncate") {
        config.insert("spillToolOutput".into(), Value::Bool(true));
    }
    if root.get("accounting").is_some() {
        config.insert("externalAccounting".into(), Value::Bool(true));
    }
    let mut deadlines = serde_json::Map::new();
    if let Some(total) = root.get("modelTimeoutMs").filter(|v| *v != "auto") {
        deadlines.insert("totalMs".into(), total.clone());
    }
    if let Some(idle) = root.get("modelIdleTimeoutMs") {
        deadlines.insert("idleMs".into(), idle.clone());
    }
    json!({
        "config":Value::Object(config),
        "inline":agent,
        "invalid":if agent { "Invalid agent run configuration" } else { "Invalid turn configuration" },
        "deadlines":Value::Object(deadlines),
        "requestBytes":number(root.get("maxModelRequestBytes"), 33_554_432),
        "measure":timed.is_some(),
        "report":tokens.is_some(),
        "exact":root.get("maxModelStreamEvents").is_some() || root.get("maxModelResponseBytes").is_some(),
        "selfCheck":mode != "basic",
        "interactive":mode == "deep-human-in-loop",
        "commentary":root.get("commentary").is_some_and(|v| v != "auto"),
    })
}

fn deadlines(root: &Node) -> Result<(), Fault> {
    for key in ["modelTimeoutMs", "modelIdleTimeoutMs"] {
        if let Some(v) = root.get(key)
            && !(key == "modelTimeoutMs" && v == "auto")
        {
            crate::agent_loop::config::check(v.as_f64().unwrap_or(f64::NAN), key, "timer")?;
        }
    }
    Ok(())
}
