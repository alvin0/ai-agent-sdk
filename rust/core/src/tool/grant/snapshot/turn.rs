//! Admission of direct turns and inline runs from detached input facts.
use super::{Input, Node, Purpose};
use crate::{agent_loop::config, io::bridge::policy::Fault, run_engine::JsonSession};
use serde_json::{Value, json};

#[cfg(feature = "js-glue")]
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
pub(crate) fn positive(value: &Value) -> bool {
    value.as_u64().is_some_and(|v| (1..=9_007_199_254_740_991).contains(&v))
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

/// A given value has to follow its rule. An application can keep its own fields
/// next to the options, so only the names of the public options are read.
fn number(value: Option<&Value>, (name, rule): (&str, &str)) -> Result<(), Fault> {
    value.map_or(Ok(()), |v| config::check(v.as_f64().unwrap_or(f64::NAN), name, rule))
}

fn optional<'a>(root: &'a Node, name: &str) -> Option<&'a Value> {
    root.get(name).filter(|v| !v.is_null())
}

fn limited<'a>(root: &'a Node, name: &str) -> Option<&'a Value> {
    root.get(name).filter(|v| *v != "auto")
}

fn bounds(input: &Input, limits: &Node, agent: bool) -> Result<(), Fault> {
    let reminders = limits.get("toolBudgetRemindAt").is_none_or(|v| {
        input
            .resolve(Some(v))
            .is_some_and(|n| n.length().is_some() && n.items().all(|x| x.is_none_or(positive)))
    });
    // An agent run has its own count of turns, and its mode sets the final steps.
    let own = |key: &str| key == "maxSteps" || key == "finalizeSteps" && limits.get(key).is_none_or(Value::is_null);
    let known = limits.own_keys().filter(|key| !(agent && own(key)));
    let fields = known.map(|key| (key.to_owned(), limits.get(key).cloned().unwrap_or_default()));
    config::admit(fields.collect(), reminders)
}

/// The mode of an agent run, and the wait for an answer of its person.
fn agent_mode<'a>(root: &'a Node, limits: Option<&Node>) -> Result<(&'a str, Option<Value>), Fault> {
    let mode = optional(root, "mode").map_or(Some("basic"), Value::as_str);
    let mode = mode.filter(|mode| matches!(*mode, "basic" | "deep" | "deep-human-in-loop"));
    let Some(mode) = mode else {
        let given = root.get("mode").map(shown).unwrap_or_default();
        return Err(Fault::new("RangeError", format!("unsupported agent mode \"{given}\"")));
    };
    let broker = optional(root, "userInput").is_some();
    if mode == "deep-human-in-loop" && !broker {
        let message = "deep-human-in-loop mode requires a UserInputBroker";
        return Err(Fault::new("TypeError", message));
    }
    if optional(root, "maxTurns").is_some_and(|v| v != "auto" && !positive(v)) {
        let message = "maxTurns must be a positive safe integer or 'auto'";
        return Err(Fault::new("RangeError", message));
    }
    if mode == "basic" || !broker {
        return Ok((mode, None));
    }
    let tools = limits
        .and_then(|n| n.get("maxToolDurationMs"))
        .filter(|v| v.is_number());
    let wait = optional(root, "userInputTimeoutMs").or(tools);
    number(wait, ("userInputTimeoutMs", "timer"))?;
    Ok((mode, Some(wait.map_or(Value::Null, whole))))
}

fn shown(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(_) | Value::Number(_) => value.to_string(),
        _ => "[object Object]".into(),
    }
}

/// A timer counts whole milliseconds, and at least one.
fn whole(value: &Value) -> Value {
    if value.is_u64() {
        return value.clone();
    }
    let seconds = value.as_f64().unwrap_or_default() / 1000.0;
    let time = std::time::Duration::try_from_secs_f64(seconds).unwrap_or_default();
    u64::try_from(time.as_millis().max(1)).map_or(Value::Null, Value::from)
}

/// The limits of a request. The error names the first option that breaks its rule.
fn request_limits(root: &Node) -> Result<(), Fault> {
    if ["hooks", "contextSections", "lifecycleHooks"]
        .iter()
        .any(|key| root.get(key).is_some())
    {
        number(limited(root, "hookTimeoutMs"), ("hookTimeoutMs", "hook"))?;
        number(
            optional(root, "hookTeardownTimeoutMs"),
            ("hookTeardownTimeoutMs", "integer"),
        )?;
    }
    number(limited(root, "modelTimeoutMs"), ("modelTimeoutMs", "timer"))?;
    number(optional(root, "modelIdleTimeoutMs"), ("modelIdleTimeoutMs", "timer"))?;
    for name in ["maxModelRequestBytes", "maxModelResponseBytes"] {
        number(optional(root, name), (name, "integer"))?;
    }
    number(root.get("maxModelStreamEvents"), ("maxModelStreamEvents", "integer"))
}

/// Mode checks precede agent-start. Other admission errors follow it.
#[cfg(feature = "js-glue")]
pub(crate) fn refusal(packet: &str) -> Option<Value> {
    let input: Input = serde_json::from_str(&crate::js_json_utf16::encode(packet)).ok()?;
    if input.purpose != Purpose::Agent {
        return None;
    }
    let root = input.root()?;
    number(optional(root, "teardownTimeoutMs"), ("teardownTimeoutMs", "finite")).ok()?;
    let Ok((mode, _)) = agent_mode(root, input.resolve(root.get("bounds"))) else {
        return Some(Value::Null);
    };
    let turns = optional(root, "maxTurns").cloned().unwrap_or_else(|| json!("auto"));
    Some(json!({"type":"agent-start", "mode":mode, "maxTurns":turns}))
}

pub(super) fn admit(input: &Input, root: &Node) -> Result<Value, Fault> {
    let agent = input.purpose == Purpose::Agent;
    let limits = input.resolve(root.get("bounds"));
    number(optional(root, "teardownTimeoutMs"), ("teardownTimeoutMs", "finite"))?;
    let (mode, ask) = if agent {
        agent_mode(root, limits)?
    } else {
        ("basic", None)
    };
    if let Some(limits) = limits {
        bounds(input, limits, agent)?;
    }
    request_limits(root)?;
    let structured = input
        .resolve(root.get("outputFormat"))
        .and_then(|n| n.get("type"))
        .is_some_and(|v| v == "json_schema");
    let turns = if agent {
        optional(root, "maxTurns")
    } else {
        limits.and_then(|n| n.get("maxSteps"))
    };
    let forced = turns
        .into_iter()
        .chain(limits.and_then(|n| n.get("maxToolCalls")))
        .any(|v| v != "auto");
    let mut plan = json!({"mode":mode,"ask":ask.is_some(),"askTimeoutMs":ask,"forced":forced,"structured":structured,
        "execution":execution(root, limits, (mode, agent, turns))});
    if optional(root, "lifecycleScope").is_some()
        && let Some(fields) = plan.as_object_mut()
    {
        use crate::run_engine::agent::{DirectEntry, HookEvent};
        let entry = if agent { DirectEntry::Agent } else { DirectEntry::Turn };
        let events = HookEvent::all()
            .iter()
            .filter(|e| e.attached(entry))
            .map(|e| e.name())
            .collect::<Vec<_>>();
        fields.insert("attachedEvents".into(), json!(events));
    }
    Ok(plan)
}

/// The direct run has no persistent session profile. Return the resolved
/// scalar settings with its grant receipt. The host adds capability handles
/// and captured arrays, never a second bounds packet.
fn execution(root: &Node, limits: Option<&Node>, (mode, agent, turns): (&str, bool, Option<&Value>)) -> Value {
    let bound = |name: &str| limits.and_then(|n| n.get(name));
    let number = |v: Option<&Value>, default| v.filter(|v| !v.is_null()).cloned().unwrap_or(Value::from(default));
    let mut config = serde_json::Map::new();
    config.insert("maxParallel".into(), number(bound("maxParallel"), 8_u64));
    config.insert(
        "maxToolResultBytes".into(),
        number(bound("maxToolResultBytes"), crate::tool::result::RESULT_BYTES),
    );
    config.insert("useToolScheduler".into(), Value::Bool(true));
    // A turn without a mode confirms an answer only when its caller asks for that.
    let confirms = if mode == "basic" { 0_u64 } else { 2 };
    if !agent || confirms > 0 {
        config.insert("finalizeSteps".into(), number(bound("finalizeSteps"), confirms));
    }
    let timed = bound("maxTurnDurationMs").filter(|v| *v != "auto");
    let tokens = bound("maxTotalTokens").filter(|v| *v != "auto");
    for (key, value) in [
        ("maxTurns", turns),
        ("maxToolCalls", bound("maxToolCalls")),
        ("maxTurnDurationMs", timed),
        ("maxTotalTokens", tokens),
        ("maxToolDuration", bound("maxToolDurationMs")),
    ] {
        if let Some(value) = value.filter(|v| *v != "auto") {
            config.insert(key.into(), value.clone());
        }
    }
    let spills = optional(root, "spillStore").is_some();
    let overflow =
        crate::tool::errors::ToolOutputOverflowPolicy::resolve(bound("toolResultOverflow").and_then(Value::as_str));
    if overflow.uses_store(spills) {
        config.insert("spillToolOutput".into(), Value::Bool(true));
    }
    if root.get("accounting").is_some() {
        config.insert("externalAccounting".into(), Value::Bool(true));
    }
    let mut deadlines = serde_json::Map::new();
    if let Some(total) = limited(root, "modelTimeoutMs") {
        deadlines.insert("totalMs".into(), whole(total));
    }
    if let Some(idle) = optional(root, "modelIdleTimeoutMs") {
        deadlines.insert("idleMs".into(), whole(idle));
    }
    json!({
        "config":Value::Object(config),
        "inline":agent,
        "invalid":if agent { "Invalid agent run configuration" } else { "Invalid turn configuration" },
        "deadlines":Value::Object(deadlines),
        "requestBytes":number(root.get("maxModelRequestBytes"), 33_554_432),
        "measure":timed.is_some(),
        "report":tokens.is_some(),
        "exact":root.get("maxModelStreamEvents").is_some() || optional(root, "maxModelResponseBytes").is_some(),
        "selfCheck":mode != "basic",
        "interactive":mode == "deep-human-in-loop",
        "commentary":root.get("commentary").is_some_and(|v| v == "concise" || v == "off"),
    })
}
