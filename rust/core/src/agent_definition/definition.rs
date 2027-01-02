mod output;
pub(crate) mod skill_names;
use super::instruction_constants::RUN_ADDITIONAL_INSTRUCTIONS_INVALID;
use crate::{
    agent_mode,
    io::bridge::policy::{Effect, Fault},
    js_json_utf16::units,
};
pub(crate) use output::output_name;
use serde_json::{Value, json};
use std::collections::HashSet;

pub(crate) const MAX_TOKENS_ERROR: &str = "agent maxTokens must be a positive safe integer";

pub(crate) const MODALITIES_ERROR: &str = "agent inputModalities must be non-empty and unique";

pub(crate) const MAX_TURNS_ERROR: &str = "agent maxTurns must be a positive safe integer or 'auto'";
pub(crate) const CONTEXT_ERROR: &str = "agent contextWindow must be a positive safe integer";
pub(crate) const MAX_CALLS_ERROR: &str = "agent maxToolCalls must be a positive integer or 'auto'";
const LIMIT_ERRORS: [&str; 5] = [
    MAX_TURNS_ERROR,
    MAX_TOKENS_ERROR,
    CONTEXT_ERROR,
    MODALITIES_ERROR,
    MAX_CALLS_ERROR,
];

const MERGE_FIRST: &[&str] = &[
    "description",
    "toolChoice",
    "outputFormat",
    "skillIds",
    "maxTokens",
    "contextWindow",
    "inputModalities",
    "providerOptions",
];

pub(super) const COMPACTION_FIELDS: &[&str] = &[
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

pub fn dispatch(operation: &str, input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "define" => build(host),
        "definitionMerge" => merge(host),
        "outputFormat" => output_format(host),
        "additionalInstructions" => additional_instructions(input),
        "appendInstructions" | "composeInstructions" => {
            let mut system = input.get(0).and_then(Value::as_str).unwrap_or_default().to_owned();
            let last = if operation == "composeInstructions" { 2 } else { 1 };
            for index in 1..=last {
                if let Some(section) = input.get(index).and_then(Value::as_str) {
                    system.push_str("\n\n");
                    system.push_str(section);
                }
            }
            Ok(Value::String(system))
        }
        _ => Err(invalid("Unknown Core agent policy operation")),
    }
}

fn invalid(message: impl Into<String>) -> Fault {
    Fault::new("TypeError", message)
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn yes(value: &Value) -> bool {
    value.as_bool() == Some(true)
}

fn nonempty(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|value| agent_mode::definition::valid_text(&units(value), false))
}

fn additional_instructions(input: &Value) -> Result<Value, Fault> {
    if input.get("missing").is_some_and(yes) {
        return Ok(Value::Null);
    }
    let value = input.get("text").unwrap_or(&Value::Null);
    if !super::section::valid_overlay(text(value)) {
        return Err(Fault::new(
            RUN_ADDITIONAL_INSTRUCTIONS_INVALID,
            "Run additional instructions are invalid",
        ));
    }
    Ok(value.clone())
}

fn read(host: &mut Effect<'_>, field: &str) -> Result<Value, Fault> {
    host("read", json!(field))
}

fn input_ref(host: &mut Effect<'_>, name: &str) -> Result<Value, Fault> {
    host("ref", json!(name))
}

fn optional_field(value: &Value, field: &str) -> Value {
    value.get(field).cloned().unwrap_or_default()
}

pub(crate) fn invalid_label(key: &str) -> String {
    format!("agent {key} must be a non-empty string")
}

pub(crate) const INVALID_ID: &str = "agent id must start with a letter and contain only letters, numbers, _ or -";

pub(crate) fn duplicate_tool(label: &str, name: &str) -> String {
    format!("agent has duplicate {label} '{name}'")
}

fn validate_identity(host: &mut Effect<'_>) -> Result<(), Fault> {
    let id = read(host, "id")?;
    if !yes(&id) && !agent_mode::definition::valid_text(&units(text(&id)), true) {
        return Err(invalid(INVALID_ID));
    }
    let fields = host("identity", Value::Null)?;
    for (index, name) in ["name", "description", "provider", "model", "effort"]
        .iter()
        .enumerate()
    {
        if fields.get(index).is_some_and(yes) {
            let field = host("identityRead", json!(index))?;
            if !yes(&field) && !nonempty(&field) {
                return Err(invalid(invalid_label(name)));
            }
        }
    }
    let instructions = read(host, "instructions")?;
    if !yes(&instructions) && !nonempty(&instructions) {
        return Err(invalid(invalid_label("instructions")));
    }
    Ok(())
}

fn validate_tools(host: &mut Effect<'_>) -> Result<(), Fault> {
    let mut names = HashSet::new();
    for (field, kind, label) in [("tools", "host", "host tool"), ("nativeTools", "native", "tool")] {
        host("iterator", json!(field))?;
        while yes(&host("next", Value::Null)?) {
            let name = host("toolName", Value::Null)?;
            if !yes(&name) && !nonempty(&name) {
                return Err(invalid(format!("agent {kind} tools must have a non-empty name")));
            }
            if kind == "host" {
                validate_host_tool(host)?;
            }
            let name = host("member", json!("name"))?;
            if !names.insert(text(&name).to_owned()) {
                return Err(invalid(duplicate_tool(label, text(&name))));
            }
        }
    }
    if yes(&host("hasSkills", Value::Null)?) {
        skill_names::reserved(|name| names.contains(name)).map_err(invalid)?;
    }
    Ok(())
}

fn validate_host_tool(host: &mut Effect<'_>) -> Result<(), Fault> {
    let description = host("toolDescription", Value::Null)?;
    if !yes(&description) && !nonempty(&description) {
        let name = host("member", json!("name"))?;
        let name = text(&name);
        return Err(invalid(format!(
            "agent host tool '{name}' must have a non-empty description"
        )));
    }
    if !yes(&host("hasParameters", Value::Null)?) {
        let name = host("member", json!("name"))?;
        let name = text(&name);
        return Err(invalid(format!(
            "agent host tool '{name}' must declare JSON Schema parameters"
        )));
    }
    if !yes(&host("canExecute", Value::Null)?) {
        let name = host("member", json!("name"))?;
        let name = text(&name);
        return Err(invalid(format!("agent host tool '{name}' must implement execute()")));
    }
    if !yes(&host("validToolTimeout", Value::Null)?) {
        let name = host("member", json!("name"))?;
        let name = text(&name);
        return Err(Fault::new(
            "RangeError",
            format!("agent host tool '{name}' must have a positive timeoutMs"),
        ));
    }
    Ok(())
}

fn validate_skills(host: &mut Effect<'_>) -> Result<(), Fault> {
    let mut claims = skill_names::Claims::default();
    host("iterator", json!("skillIds"))?;
    while yes(&host("next", Value::Null)?) {
        let id = host("validateSkillId", Value::Null)?;
        claims.allowed(text(&id)).map_err(invalid)?;
    }
    host("iterator", json!("skills"))?;
    while yes(&host("next", Value::Null)?) {
        let source = host("validateSkillSource", Value::Null)?;
        let direct = source.get("inline").is_some_and(yes);
        let id = text(source.get("id").unwrap_or_default());
        claims.source(direct, id).map_err(invalid)?;
    }
    Ok(())
}

fn validate(host: &mut Effect<'_>) -> Result<(), Fault> {
    validate_identity(host)?;
    let bound = host("limits", Value::Null)?.as_u64().unwrap_or_default();
    if let Some(message) = bound
        .checked_sub(1)
        .and_then(|index| usize::try_from(index).ok())
        .and_then(|index| LIMIT_ERRORS.get(index))
    {
        return Err(Fault::new("RangeError", *message));
    }
    validate_tools(host)?;
    validate_skills(host)?;
    Ok(())
}

pub(crate) const FIELDS: &[(&str, &str, Option<&str>)] = &[
    ("id", "", None),
    ("name", "", Some("id")),
    ("description", "", None),
    ("provider", "", Some("codex")),
    ("model", "", Some("gpt-5.6-luna")),
    ("effort", "effort", None),
    ("maxTokens", "", None),
    ("contextWindow", "", None),
    ("inputModalities", "optionalList", None),
    ("instructions", "", None),
    ("mode", "", Some("basic")),
    ("tools", "list", None),
    ("nativeTools", "native", None),
    ("skills", "list", None),
    ("skillIds", "optionalList", None),
    ("skillOptions", "skillOptions", None),
    ("contextSections", "context", None),
    ("toolChoice", "", None),
    ("outputFormat", "output", None),
    ("maxTurns", "", Some("auto")),
    ("maxToolCalls", "", Some("auto")),
    ("commentary", "", Some("auto")),
    ("memory", "memory", None),
    ("compaction", "compaction", None),
    ("providerOptions", "provider", None),
];

fn build(host: &mut Effect<'_>) -> Result<Value, Fault> {
    validate(host)?;
    let code = host("captureValue", json!(["experimentalCodeMode", "code"]))?;
    let mut fields = Vec::new();
    if !code.is_null() {
        fields.push(("experimentalCodeMode", code));
    }
    for &(name, capture, default) in FIELDS {
        let handle = if capture.is_empty() {
            input_ref(host, name)?
        } else {
            host("captureValue", json!([name, capture]))?
        };
        let handle = if let Some(default) = default
            && optional_field(&handle, "nullish").as_bool() == Some(true)
        {
            if name == "name" {
                optional_field(&input_ref(host, default)?, "id")
            } else {
                host("literal", json!(default))?
            }
        } else {
            optional_field(&handle, "id")
        };
        fields.push((name, handle));
    }
    host("object", json!(fields))
}

fn merge(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut captured = Vec::new();
    for field in MERGE_FIRST {
        captured.push((*field, host("inherited", json!(field))?));
    }
    let mut fields = Vec::new();
    for field in [
        "experimentalCodeMode",
        "id",
        "name",
        "description",
        "provider",
        "model",
        "effort",
        "maxTokens",
        "contextWindow",
        "inputModalities",
        "instructions",
        "mode",
        "tools",
        "nativeTools",
        "skills",
        "skillIds",
        "skillOptions",
        "contextSections",
        "toolChoice",
        "outputFormat",
        "maxTurns",
        "maxToolCalls",
        "commentary",
        "memory",
        "compaction",
        "providerOptions",
    ] {
        let handle = if let Some((_, handle)) = captured.iter().find(|(name, _)| *name == field) {
            handle.clone()
        } else if field == "compaction" {
            host("mergeCompaction", json!(COMPACTION_FIELDS))?
        } else {
            let first = host("inherited", json!(field))?;
            if field == "effort" && !yes(&optional_field(&first, "missing")) {
                host("inherited", json!(field))?
            } else {
                first
            }
        };
        let optional = MERGE_FIRST.contains(&field) || matches!(field, "effort" | "experimentalCodeMode");
        if !optional || !yes(&optional_field(&handle, "missing")) {
            fields.push((field, optional_field(&handle, "id")));
        }
    }
    host("object", json!(fields))
}

fn output_format(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let error = || invalid(output::INVALID);
    match text(&host("kind", Value::Null)?) {
        "missing" => return Ok(Value::Null),
        "object" => {}
        _ => return Err(error()),
    }
    let kind = host("descriptor", json!("type"))?;
    let allowed: &[&str] = match text(&optional_field(&kind, "text")) {
        "text" => &["type"],
        "json_schema" => &["type", "name", "schema"],
        _ => return Err(error()),
    };
    let keys = host("keys", Value::Null)?;
    if !keys
        .as_array()
        .is_some_and(|keys| keys.iter().all(|key| allowed.contains(&text(key))))
    {
        return Err(error());
    }
    let mut fields = vec![("type", optional_field(&kind, "id"))];
    if allowed.len() > 1 {
        let name = host("descriptor", json!("name"))?;
        let value = optional_field(&name, "text");
        let name_text = text(&value);
        output_name(name_text).map_err(invalid)?;
        let descriptor = host("descriptor", json!("schema"))?;
        let schema = optional_field(&descriptor, "id");
        if schema.is_null() {
            return Err(error());
        }
        fields.push(("name", optional_field(&name, "id")));
        fields.push(("schema", host("schema", schema)?));
    }
    host("object", json!(fields))
}
