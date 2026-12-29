use super::{Fields, Options, invalid};
use crate::io::bridge::{PolicyEffect, PolicyResult};
use serde_json::{Value, json};

const KEYS: &[&str] = &[
    "id",
    "name",
    "description",
    "model",
    "instructions",
    "effort",
    "maxTokens",
    "mode",
    "contextWindow",
    "inputModalities",
    "tools",
    "nativeTools",
    "toolChoice",
    "outputFormat",
    "toolSources",
    "skills",
    "allowedSkillIds",
    "memory",
    "contextSections",
    "compaction",
    "experimentalCodeMode",
    "lifecycleHooks",
    "maxTurns",
    "maxToolCalls",
    "commentary",
    "providerOptions",
];

const COMPACTION: &[&str] = &[
    "auto",
    "maxInputTokens",
    "thresholdRatio",
    "retainRatio",
    "retainTokens",
    "summarizationProvider",
    "summarizationModel",
    "summarizationEffort",
    "maxSummaryTokens",
    "compactionRetries",
    "maxOverflowRetries",
    "maxSummaryInputChars",
    "maxSummaryRequestChars",
    "maxSummaryRequestBytes",
    "maxSummaryResponseBytes",
    "maxSummaryStreamEvents",
    "summaryTimeoutMs",
    "teardownTimeoutMs",
    "maxToolResultChars",
];

const UNKNOWN: &str = "Runtime agent definition contains unsupported fields";

pub(in crate::composition) fn author(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut options = Options { host };
    options.keys(1, KEYS, UNKNOWN)?;
    let model = options.read(1, "model", true)?;
    let target = options.capture("target", model, 1)?;
    let bound = options.capture("bind", target, 1)?;
    let legacy = options.read(bound, "legacy", true)?;
    let mut fields = options.project(
        legacy,
        &[
            "id",
            "name",
            "description",
            "instructions",
            "contextWindow",
            "inputModalities",
            "mode",
            "tools",
            "nativeTools",
            "toolChoice",
            "outputFormat",
            "skills",
            "maxTurns",
            "maxToolCalls",
            "commentary",
        ],
    )?;
    for key in [
        "experimentalCodeMode",
        "effort",
        "maxTokens",
        "toolSources",
        "memory",
        "lifecycleHooks",
    ] {
        let value = options.read(bound, key, false)?;
        insert(&mut fields, key, value);
    }
    let skill_ids = options.read(legacy, "skillIds", false)?;
    insert(&mut fields, "allowedSkillIds", skill_ids);
    let compaction = options.read(legacy, "compaction", true)?;
    let compaction = if options.value(compaction)? == false && options.kind(compaction)? == "boolean" {
        compaction
    } else {
        let fields = options.project(compaction, COMPACTION)?;
        options.record_slot(fields)?
    };
    insert(&mut fields, "compaction", compaction);
    if let Some(hooks) = fields.get("lifecycleHooks").and_then(Value::as_u64) {
        insert(
            &mut fields,
            "lifecycleHooks",
            options.capture("lifecycleHooks", hooks, bound)?,
        );
    }
    insert(&mut fields, "model", target);
    options.record(fields)
}

pub(in crate::composition) fn clone(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut options = Options { host };
    let source = options.read(1, "source", true)?;
    let overrides = options.read(1, "overrides", true)?;
    options.host("object", json!(source))?;
    options.keys(overrides, KEYS, "Runtime agent overrides contain unsupported fields")?;
    let mut fields = Fields::new();
    for key in KEYS {
        let override_slot = options.read(overrides, key, false)?;
        let slot = if override_slot == 0 {
            options.read(source, key, false)?
        } else {
            override_slot
        };
        insert(&mut fields, key, slot);
    }
    if options.read(overrides, "id", false)? == 0 {
        return Err(invalid("Runtime agent clone requires an id"));
    }
    let merged = options.record_slot(fields)?;
    Ok(json!(options.capture("define", merged, 1)?))
}

const DEFAULT_EFFORT: &str = "medium";
const EFFORT: &str = "Runtime agent effort must be a string";
const LEGACY: &[&str] = &[
    "id",
    "name",
    "description",
    "maxTokens",
    "contextWindow",
    "inputModalities",
    "instructions",
    "mode",
    "tools",
    "nativeTools",
    "skills",
    "toolChoice",
    "contextSections",
    "outputFormat",
    "compaction",
    "maxTurns",
    "maxToolCalls",
    "commentary",
    "providerOptions",
];

fn packet(input: &Value, values: &Value) -> PolicyResult {
    let fields = values.as_object().ok_or_else(|| invalid(UNKNOWN))?;
    if fields.keys().any(|key| !KEYS.contains(&key.as_str())) {
        return Err(invalid(UNKNOWN));
    }
    for &key in KEYS {
        if fields.get(key).and_then(|field| field.get("failed")) == Some(&Value::Bool(true)) {
            return Ok(json!({"failure": key}));
        }
    }
    let present = |key: &str| fields.get(key).is_some_and(|field| !field.is_null());
    let effort =
        present("effort") && fields.get("effort").and_then(|field| field.get("kind")) != Some(&json!("string"));
    let legacy: Vec<_> = LEGACY.iter().filter(|key| present(key)).collect();
    let identity = ["tools", "nativeTools", "skills", "allowedSkillIds"]
        .into_iter()
        .any(present);
    let bind = input.get("context") != Some(&Value::Bool(true))
        && (input.get("provider") == Some(&Value::Bool(true)) || present("experimentalCodeMode"));
    Ok(json!({
        "identity": identity,
        "sources": present("toolSources"),
        "native": present("nativeTools"),
        "legacy": legacy,
        "bind": bind,
        "effortError": effort.then_some(EFFORT),
        "defaultEffort": DEFAULT_EFFORT,
    }))
}

pub(in crate::composition) fn bind(input: &Value, host: &mut PolicyEffect<'_>) -> PolicyResult {
    if let Some(fields) = input.get("fields") {
        return packet(input, fields);
    }
    let mut options = Options { host };
    options.keys(1, KEYS, UNKNOWN)?;
    let mut raw = options.project(1, KEYS)?;
    let model = slot(&raw, "model");
    let target = options.capture("model", model, 1)?;
    let effort = slot(&raw, "effort");
    if effort != 0 && options.kind(effort)? != "string" {
        return Err(invalid(EFFORT));
    }
    let effort = capture_optional(&mut options, "effort", effort)?;
    let captures = capture_binding(&mut options, &mut raw)?;
    let code = options.capture("codeMode", slot(&raw, "experimentalCodeMode"), 1)?;
    let bound_code = if input.get("context") == Some(&Value::Bool(true)) {
        0
    } else {
        options.capture("boundCodeMode", code, 1)?
    };
    let legacy = legacy(&mut options, &raw, [target, effort, bound_code])?;
    let mut fields = Fields::new();
    for (key, value) in [
        ("model", target),
        ("experimentalCodeMode", code),
        ("effort", effort),
        ("maxTokens", slot(&raw, "maxTokens")),
        ("legacy", legacy),
        ("toolSources", captures.0),
        ("memory", captures.1),
    ] {
        insert(&mut fields, key, value);
    }
    let hooks = options.capture("lifecycleHooks", slot(&raw, "lifecycleHooks"), 1)?;
    insert(&mut fields, "lifecycleHooks", hooks);
    options.record(fields)
}

fn capture_binding(options: &mut Options<'_, '_>, raw: &mut Fields) -> Result<(u64, u64), Value> {
    let tools = capture_optional(options, "tools", slot(raw, "tools"))?;
    let sources = options.capture("toolSources", slot(raw, "toolSources"), 1)?;
    let native = options.capture("nativeTools", slot(raw, "nativeTools"), 1)?;
    let choice = options.capture("toolChoice", slot(raw, "toolChoice"), 1)?;
    let memory = capture_optional(options, "memory", slot(raw, "memory"))?;
    let skills = capture_optional(options, "skills", slot(raw, "skills"))?;
    let sections = options.capture("contextSections", slot(raw, "contextSections"), 1)?;
    let provider = options.capture("providerOptions", slot(raw, "providerOptions"), 1)?;
    for (key, value) in [
        ("tools", tools),
        ("nativeTools", native),
        ("skills", skills),
        ("allowedSkillIds", slot(raw, "allowedSkillIds")),
    ] {
        insert(raw, key, value);
    }
    let identity = options.record_slot(
        ["tools", "nativeTools", "skills", "allowedSkillIds"]
            .into_iter()
            .filter_map(|key| raw.get(key).cloned().map(|value| (key.to_owned(), value)))
            .collect(),
    )?;
    options.capture("assertIdentity", identity, 1)?;
    if options.host("length", json!(native))? == 0 {
        raw.remove("nativeTools");
    }
    for (key, value) in [
        ("toolChoice", choice),
        ("contextSections", sections),
        ("providerOptions", provider),
    ] {
        raw.remove(key);
        insert(raw, key, value);
    }
    Ok((sources, memory))
}

fn legacy(options: &mut Options<'_, '_>, raw: &Fields, [target, effort, code]: [u64; 3]) -> Result<u64, Value> {
    let mut fields = Fields::new();
    for &key in LEGACY {
        insert(&mut fields, key, slot(raw, key));
    }
    insert(&mut fields, "experimentalCodeMode", code);
    insert(&mut fields, "skillIds", slot(raw, "allowedSkillIds"));
    for (key, field) in [("provider", "provider"), ("model", "id")] {
        insert(&mut fields, key, options.read(target, field, true)?);
    }
    let effort = if effort == 0 {
        options.slot("literal", json!(DEFAULT_EFFORT))?
    } else {
        effort
    };
    insert(&mut fields, "effort", effort);
    let input = options.record_slot(fields)?;
    options.capture("legacy", input, 1)
}

fn capture_optional(options: &mut Options<'_, '_>, key: &str, slot: u64) -> Result<u64, Value> {
    if slot == 0 {
        Ok(0)
    } else {
        options.capture(key, slot, 1)
    }
}

fn insert(fields: &mut Fields, key: &str, slot: u64) {
    super::put(fields, key, slot);
}

fn slot(fields: &Fields, key: &str) -> u64 {
    fields.get(key).and_then(Value::as_u64).unwrap_or_default()
}

impl Options<'_, '_> {
    pub(super) fn project(&mut self, parent: u64, fields: &[&str]) -> Result<Fields, Value> {
        self.host("readMany", json!([parent, fields]))?
            .as_object()
            .map(|properties| {
                properties
                    .iter()
                    .filter(|(_, value)| *value != &json!(0))
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            })
            .ok_or_else(|| invalid("Invalid composition properties"))
    }

    fn record_slot(&mut self, fields: Fields) -> Result<u64, Value> {
        self.slot("record", Value::Object(fields))
    }
}

pub(in crate::composition) fn provider_options(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut options = Options { host };
    let headers = options.read(1, "headers", false)?;
    let body = options.read(1, "body", false)?;
    let mut fields = Fields::new();
    if headers != 0 {
        let values = options.capture("headerValues", headers, 1)?;
        let types = options.host("elementTypes", json!(values))?;
        if types
            .as_array()
            .is_none_or(|types| types.iter().any(|kind| kind != "string"))
        {
            return Err(invalid("agent providerOptions.headers values must be strings"));
        }
        insert(&mut fields, "headers", options.capture("copy", headers, 1)?);
    }
    if body != 0 {
        insert(&mut fields, "body", options.capture("copy", body, 1)?);
    }
    options.record(fields)
}
