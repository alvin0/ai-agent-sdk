use super::{Fields, Options, absent, invalid, positive, put};
use crate::io::bridge::{PolicyEffect, PolicyResult};
use serde_json::{Value, json};
use std::collections::HashMap;

const SESSION: &[&str] = &[
    "conversationId",
    "tools",
    "toolSources",
    "skills",
    "memory",
    "skillCwd",
    "userInput",
    "approvals",
    "spillStore",
    "experimentalCodeMode",
    "experimentalPrograms",
    "interceptors",
    "contextSections",
    "hooks",
    "lifecycleHooks",
    "usagePolicy",
    "historyLimits",
    "imageRetention",
    "toolErrorRendering",
    "strictSkillCandidates",
    "onSkillDiagnostic",
    "ledgerLimits",
    "eventBufferLimits",
    "runtimeLimits",
    "compaction",
];

const INVOCATION: &[&str] = &[
    "signal",
    "additionalInstructions",
    "onEvent",
    "imagePolicy",
    "documentPolicy",
    "structuredOutput",
    "includeTraceEvents",
    "model",
    "maxTokens",
];

pub(in crate::composition) fn session(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut port = Options { host };
    let mut output = Fields::new();
    if absent(input) {
        return port.record(output);
    }
    port.keys(1, SESSION, "Runtime session options contain unsupported fields")?;
    let read = SESSION
        .iter()
        .map(|&key| port.read(1, key, false).map(|slot| (key, slot)));
    let slots: HashMap<_, _> = read.collect::<Result<_, _>>()?;
    for key in [
        "conversationId",
        "skillCwd",
        "historyLimits",
        "ledgerLimits",
        "eventBufferLimits",
        "runtimeLimits",
        "compaction",
    ] {
        put(&mut output, key, slot(&slots, key));
    }
    for key in [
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
    ] {
        put(&mut output, key, port.capture(key, slot(&slots, key), 1)?);
    }
    session_callbacks(&mut port, &slots, &mut output)?;
    let memory = slot(&slots, "memory");
    let memory = if memory == 0 || (port.kind(memory)? == "boolean" && port.value(memory)? == false) {
        memory
    } else {
        port.capture("memory", memory, 1)?
    };
    put(&mut output, "memory", memory);
    for key in ["skills", "experimentalCodeMode", "lifecycleHooks"] {
        put(&mut output, key, port.capture(key, slot(&slots, key), 1)?);
    }
    port.record(output)
}

fn session_callbacks(port: &mut Options<'_, '_>, slots: &HashMap<&str, u64>, output: &mut Fields) -> Result<(), Value> {
    for (key, kind, message) in [
        (
            "strictSkillCandidates",
            "boolean",
            "strictSkillCandidates must be a boolean",
        ),
        ("onSkillDiagnostic", "function", "onSkillDiagnostic must be a function"),
    ] {
        let slot = slot(slots, key);
        if slot != 0 && port.kind(slot)? != kind {
            return Err(invalid(message));
        }
        put(output, key, slot);
    }
    Ok(())
}

fn slot(slots: &HashMap<&str, u64>, key: &str) -> u64 {
    slots.get(key).copied().unwrap_or_default()
}

pub(in crate::composition) fn invocation(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut port = Options { host };
    let mut output = Fields::new();
    if absent(input) {
        return port.record(output);
    }
    port.keys(1, INVOCATION, "Runtime invocation options contain unsupported fields")?;
    for key in [
        "structuredOutput",
        "imagePolicy",
        "documentPolicy",
        "signal",
        "additionalInstructions",
        "onEvent",
        "includeTraceEvents",
        "model",
        "maxTokens",
    ] {
        let slot = port.read(1, key, false)?;
        if slot == 0 {
            continue;
        }
        let captured = match key {
            "structuredOutput" | "signal" | "additionalInstructions" => port.capture(key, slot, 1)?,
            "model" => invocation_model(input, &mut port, slot)?,
            _ => {
                valid_invocation(&mut port, key, slot)?;
                slot
            }
        };
        put(&mut output, key, captured);
    }
    port.record(output)
}

fn invocation_model(input: &Value, port: &mut Options<'_, '_>, slot: u64) -> Result<u64, Value> {
    if input.get("context") != Some(&json!(true)) {
        return Err(invalid(
            "Runtime invocation model override is unavailable on this session",
        ));
    }
    port.capture("model", slot, 1)
}

fn valid_invocation(port: &mut Options<'_, '_>, key: &str, slot: u64) -> Result<(), Value> {
    let error = match key {
        "imagePolicy" | "documentPolicy" if !matches!(port.value(slot)?.as_str(), Some("strict" | "project")) => {
            format!("{key} must be strict or project")
        }
        "onEvent" if port.kind(slot)? != "function" => "Runtime event observer must be callable".into(),
        "includeTraceEvents" if port.kind(slot)? != "boolean" => "includeTraceEvents must be boolean".into(),
        "maxTokens" if !positive(&port.value(slot)?, 9_007_199_254_740_991.0) => {
            "Runtime invocation maxTokens must be a positive safe integer".into()
        }
        _ => return Ok(()),
    };
    Err(invalid(error))
}
