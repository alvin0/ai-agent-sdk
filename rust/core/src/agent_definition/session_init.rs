use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};
use std::collections::HashMap;

pub fn policy(operation: &str, host: &mut Effect<'_>) -> Result<Value, Fault> {
    match operation {
        "sessionContext" => context_sections(host),
        "sessionSkills" => skills(host),
        "sessionCatalog" => catalog(host),
        "sessionTeamAttachment" => team_attachment(host),
        "sessionCodeMode" => code_mode(host),
        _ => Err(Fault::new("TypeError", "Unknown session initialization operation")),
    }
}

fn list_values(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn context_sections(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let overrides = host("overrides", Value::Null)?;
    let base = host("base", Value::Null)?;
    let mut positions: HashMap<_, _> = list_values(&overrides)
        .filter_map(|row| Some((row.get("id")?.as_str()?, row.get("handle")?.as_u64()?)))
        .collect();
    let mut handles = Vec::new();
    for row in list_values(&base) {
        let id = row.get("id").and_then(Value::as_str).unwrap_or_default();
        let fallback = row.get("handle").and_then(Value::as_u64).unwrap_or_default();
        handles.push(positions.remove(id).unwrap_or(fallback));
    }
    for row in list_values(&overrides) {
        let id = row.get("id").and_then(Value::as_str).unwrap_or_default();
        if let Some(handle) = positions.remove(id) {
            handles.push(handle);
        }
    }
    Ok(if handles.is_empty() {
        Value::Null
    } else {
        json!(handles)
    })
}

fn skills(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let count = host("sourceCount", Value::Null)?.as_u64().unwrap_or_default();
    let ids = host("allowedCount", Value::Null)?.as_u64();
    if ids == Some(0) || (count == 0 && ids.is_none()) {
        return Ok(Value::Null);
    }
    host(
        "build",
        json!([
            ["allowedSkillIds", "skillIds"],
            ["maxSkills", "maxSkills"],
            ["maxCatalogBytes", "maxDiscoveryBytes"],
            ["strictCandidates", "strictSkillCandidates"],
            ["onDiagnostic", "onSkillDiagnostic"],
        ]),
    )
}

fn catalog(host: &mut Effect<'_>) -> Result<Value, Fault> {
    host("skillTools", Value::Null)?;
    let access = if host("teamAccess", Value::Null)?.as_str() == Some("reporting") {
        "reporting"
    } else {
        "full"
    };
    if host("teamEnabled", Value::Null)? != Value::Bool(false) {
        host("teamTools", json!(access))?;
    }
    host("catalog", Value::Null)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn team_attachment(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut fields = Vec::new();
    if host("hasTeam", Value::Null)? == Value::Bool(true) {
        for name in ["name", "description", "instructions", "role", "tools"] {
            if !host("field", json!(name))?.is_null() {
                let value = host("field", json!(name))?;
                fields.push((name, value));
            }
        }
    }
    host("object", json!(fields))
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn code_mode(host: &mut Effect<'_>) -> Result<Value, Fault> {
    if host("enabled", Value::Null)? != Value::Bool(true) {
        return host("ordinary", Value::Null);
    }
    if host("hasBaseGrants", Value::Null)? == Value::Bool(true) {
        host("validateBase", Value::Null)?;
    }
    if host("resolve", Value::Null)? != Value::Bool(true) {
        return host("ordinary", Value::Null);
    }
    host("ensureRegistry", Value::Null)?;
    if host("duplicate", Value::Null)? == Value::Bool(true) {
        let name = host("toolName", Value::Null)?;
        let name = name.as_str().unwrap_or_default();
        return Err(Fault::new(
            "TypeError",
            format!("Code mode tool name already exists: {name}"),
        ));
    }
    host("programs", Value::Null)?;
    host("register", Value::Null)
}
