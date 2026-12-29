use super::{Fields, Options, absent, invalid, positive, put};
use crate::io::bridge::{PolicyEffect, PolicyResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

// Projection order is also the order of host operations. A later invalid member cannot hide an
// earlier exception from a capture (for example a structured output parser).
const SESSION: &[&str] = &[
    "conversationId",
    "skillCwd",
    "historyLimits",
    "ledgerLimits",
    "eventBufferLimits",
    "runtimeLimits",
    "compaction",
    "tools",
    "toolSources",
    "approvals",
    "spillStore",
    "experimentalPrograms",
    "userInput",
    "interceptors",
    "contextSections",
    "hooks",
    "usagePolicy",
    "imageRetention",
    "toolErrorRendering",
    "strictSkillCandidates",
    "onSkillDiagnostic",
    "memory",
    "skills",
    "experimentalCodeMode",
    "lifecycleHooks",
];
const INVOCATION: &[&str] = &[
    "structuredOutput",
    "imagePolicy",
    "documentPolicy",
    "signal",
    "additionalInstructions",
    "onEvent",
    "includeTraceEvents",
    "model",
    "maxTokens",
];

#[derive(Clone, Copy)]
enum Scope {
    Session,
    Invocation(bool),
}

#[derive(Default, Deserialize)]
struct Field {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    failed: bool,
    #[serde(default)]
    value: Value,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Action {
    Copy,
    Capture,
}

impl Scope {
    fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Session => SESSION,
            Self::Invocation(_) => INVOCATION,
        }
    }

    fn unsupported(self) -> &'static str {
        match self {
            Self::Session => "Runtime session options contain unsupported fields",
            Self::Invocation(_) => "Runtime invocation options contain unsupported fields",
        }
    }

    fn action(self, key: &str, field: &Field) -> Result<Action, Value> {
        match self {
            Self::Session => session_action(key, field),
            Self::Invocation(selection) => invocation_action(key, field, selection),
        }
    }
}

fn session_action(key: &str, field: &Field) -> Result<Action, Value> {
    match key {
        "strictSkillCandidates" if field.kind != "boolean" => Err(invalid("strictSkillCandidates must be a boolean")),
        "onSkillDiagnostic" if field.kind != "function" => Err(invalid("onSkillDiagnostic must be a function")),
        "memory" if field.value == false => Ok(Action::Copy),
        "conversationId"
        | "skillCwd"
        | "historyLimits"
        | "ledgerLimits"
        | "eventBufferLimits"
        | "runtimeLimits"
        | "compaction"
        | "strictSkillCandidates"
        | "onSkillDiagnostic" => Ok(Action::Copy),
        _ => Ok(Action::Capture),
    }
}

fn invocation_action(key: &str, field: &Field, selection: bool) -> Result<Action, Value> {
    let error = match key {
        "model" if !selection => "Runtime invocation model override is unavailable on this session".into(),
        "model" | "structuredOutput" | "signal" | "additionalInstructions" => return Ok(Action::Capture),
        "imagePolicy" | "documentPolicy" if !matches!(field.value.as_str(), Some("strict" | "project")) => {
            format!("{key} must be strict or project")
        }
        "onEvent" if field.kind != "function" => "Runtime event observer must be callable".into(),
        "includeTraceEvents" if field.kind != "boolean" => "includeTraceEvents must be boolean".into(),
        "maxTokens" if !positive(&field.value, 9_007_199_254_740_991.0) => {
            "Runtime invocation maxTokens must be a positive safe integer".into()
        }
        _ => return Ok(Action::Copy),
    };
    Err(invalid(error))
}

fn packet(scope: Scope, fields: &Value) -> PolicyResult {
    let fields = HashMap::<String, Option<Field>>::deserialize(fields).map_err(|_| invalid(scope.unsupported()))?;
    if fields.keys().any(|name| !scope.fields().contains(&name.as_str())) {
        return Err(invalid(scope.unsupported()));
    }
    if matches!(scope, Scope::Session) {
        for &name in scope.fields() {
            if fields
                .get(name)
                .is_some_and(|field| field.as_ref().is_some_and(|field| field.failed))
            {
                return Ok(json!({"actions": [], "failure": name}));
            }
        }
    }
    let mut actions = Vec::new();
    for &name in scope.fields() {
        let Some(Some(field)) = fields.get(name) else { continue };
        if field.failed {
            return Ok(json!({"actions": actions, "failure": name}));
        }
        match scope.action(name, field) {
            Ok(action) => actions.push((name, action)),
            Err(error) => return Ok(json!({"actions": actions, "error": error})),
        }
    }
    Ok(json!({"actions": actions}))
}

pub(in crate::composition) fn session(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    options(Scope::Session, input, host)
}

pub(in crate::composition) fn invocation(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    options(
        Scope::Invocation(input.get("context") == Some(&Value::Bool(true))),
        input,
        host,
    )
}

// Keep the sequential SDK port. It uses the same field admission and order as the packet carrier.
fn options(scope: Scope, input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    if let Some(fields) = input.get("fields") {
        return packet(scope, fields);
    }
    let mut port = Options { host };
    let mut output = Fields::new();
    if absent(input) {
        return port.record(output);
    }
    port.keys(1, scope.fields(), scope.unsupported())?;
    let slots = if matches!(scope, Scope::Session) {
        Some(port.project(1, SESSION)?)
    } else {
        None
    };
    for &key in scope.fields() {
        let slot = match &slots {
            Some(slots) => slots.get(key).and_then(Value::as_u64).unwrap_or_default(),
            None => port.read(1, key, false)?,
        };
        if slot == 0 {
            continue;
        }
        let field = metadata(&mut port, key, slot)?;
        let captured = match scope.action(key, &field)? {
            Action::Capture => port.capture(key, slot, 1)?,
            Action::Copy => slot,
        };
        put(&mut output, key, captured);
    }
    port.record(output)
}

fn metadata(port: &mut Options<'_, '_>, key: &str, slot: u64) -> Result<Field, Value> {
    let mut field = Field::default();
    match key {
        "memory" | "strictSkillCandidates" | "onSkillDiagnostic" | "onEvent" | "includeTraceEvents" => {
            field.kind = port.kind(slot)?.as_str().unwrap_or_default().to_owned();
            if key == "memory" && field.kind == "boolean" {
                field.value = port.value(slot)?;
            }
        }
        "imagePolicy" | "documentPolicy" | "maxTokens" => field.value = port.value(slot)?,
        _ => {}
    }
    Ok(field)
}
