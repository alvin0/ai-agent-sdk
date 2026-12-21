use super::{field, no_effect, rows, text, units};
use ai_agent_sdk::core::{
    io::bridge::{PolicyResult, policy_fault},
    skill,
};
use serde_json::{Value, json};

pub(super) fn define(input: &Value) -> PolicyResult {
    let id = text(input, "id");
    let data = |key| field(input, key);
    skill::dispatch("identity", &json!({ "label":"skill", "id": id }), &mut no_effect)?;
    if !data("name").is_null() {
        skill_field(input, "name", 256)?;
    }
    skill_field(input, "description", 2048)?;
    skill_field(input, "instructions", 40000)?;
    let invocation = data("invocation");
    if let Some(fields) = invocation.as_object() {
        for (field, value) in fields {
            skill::dispatch(
                "invocationField",
                &json!({
                    "label": format!("skill '{id}' invocation.{field}"), "valid": value.is_boolean(),
                }),
                &mut no_effect,
            )?;
        }
    }
    let resources = data("resources").as_object().cloned().unwrap_or_default();
    let paths: Vec<_> = resources.keys().cloned().collect();
    let manifest = rows(input, "resourceManifest");
    let order = manifest_order(id, &paths, manifest)?;
    let manifest: Vec<Value> = order
        .iter()
        .filter_map(|item| {
            let index = usize::try_from(item.get(1)?.as_u64()?).ok()?;
            if item.get(0)?.as_bool()? {
                let path = paths.get(index)?;
                let size = resources.get(path)?.as_str()?.encode_utf16().count();
                Some(json!({"path": path, "sizeChars": size}))
            } else {
                manifest.get(index).cloned()
            }
        })
        .collect();
    Ok(json!({
        "kind": "skill", "id": id, "name": input.get("name").cloned().unwrap_or(json!(id)),
        "description": data("description"), "instructions": data("instructions"), "resources": resources,
        "resourceManifest": manifest, "source": "runtime", "provider": "inline",
        "invocation": {"userInvocable": field(invocation, "userInvocable").as_bool().unwrap_or(true),
        "modelInvocable": field(invocation, "modelInvocable").as_bool().unwrap_or(true)},
    }))
}

fn skill_field(input: &Value, key: &str, max: u32) -> PolicyResult {
    let name = text(input, "id");
    let value = text(input, key);
    skill::dispatch(
        "text",
        &json!({
            "label": format!("skill '{name}' {key}"), "nonEmpty": !value.trim_matches([' ', '\u{feff}']).is_empty(),
            "length": value.encode_utf16().count(), "max": max,
        }),
        &mut no_effect,
    )
}

fn manifest_order(id: &str, paths: &[String], declarations: &[Value]) -> Result<Vec<Value>, Value> {
    let mut reading = declarations.iter();
    let result = skill::dispatch("manifest", &json!(paths), &mut |effect, input| match effect {
        "nextDeclared" => reading.next().map_or(Ok(Value::Null), |row| {
            let path = text(row, "path");
            let label = format!("skill '{id}'");
            skill::dispatch(
                "path",
                &json!({"label": label, "path": path, "length": path.encode_utf16().count()}),
                &mut no_effect,
            )?;
            if let Some(value) = row.get("sizeBytes") {
                skill::dispatch(
                    "size",
                    &json!({"label": format!("{label} resource '{path}' sizeBytes"), "value": value}),
                    &mut no_effect,
                )?;
            }
            Ok(json!(path))
        }),
        "skillId" => Ok(json!(id)),
        "sort" => Ok(order_manifest(paths, declarations, &input)),
        _ => no_effect(effect, input),
    })?;
    result
        .as_array()
        .cloned()
        .ok_or_else(|| policy_fault("Error", "missing sorted rows"))
}

fn order_manifest(paths: &[String], declarations: &[Value], input: &Value) -> Value {
    let mut order: Vec<_> = input
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(row, item)| {
            let index = usize::try_from(item.get(1)?.as_u64()?).ok()?;
            let path = if item.get(0)?.as_bool()? {
                paths.get(index)?.as_str()
            } else {
                text(declarations.get(index)?, "path")
            };
            Some((row, path))
        })
        .collect();
    order.sort_by_key(|(_, path)| *path);
    json!(order.into_iter().map(|(row, _)| row).collect::<Vec<_>>())
}

pub(super) fn render_skill(input: &Value) -> PolicyResult {
    let skill = field(input, "skill");
    let resources: Vec<_> = rows(skill, "resourceManifest")
        .iter()
        .map(|row| {
            json!({
                "path": units(text(row, "path")),
                "sizeChars": row.get("sizeChars").map(Value::to_string),
                "sizeBytes": row.get("sizeBytes").map(Value::to_string),
            })
        })
        .collect();
    skill_text(
        "render",
        &json!({
            "id": units(text(skill, "id")), "instructions": units(text(skill, "instructions")),
            "resources": resources, "maxChars": field(input, "maxChars"),
        }),
    )
}

pub(super) fn skill_text(operation: &str, input: &Value) -> PolicyResult {
    let output = skill::dispatch(operation, input, &mut no_effect)?;
    let output: Vec<u16> = serde_json::from_value(output).map_err(|error| policy_fault("Error", error.to_string()))?;
    let output = String::from_utf16(&output).map_err(|error| policy_fault("Error", error.to_string()))?;
    Ok(json!(output))
}

pub(super) fn render_catalog(input: &Value) -> PolicyResult {
    let available: Vec<_> = rows(input, "summaries")
        .iter()
        .filter(|row| field(field(row, "invocation"), "modelInvocable").as_bool() == Some(true))
        .collect();
    let result = skill::dispatch(
        "catalog",
        &json!({
            "count": available.len(), "maxChars": field(field(input,"options"), "maxCatalogChars"),
        }),
        &mut |_, index| {
            let row = index
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| available.get(index))
                .ok_or_else(|| policy_fault("Error", "missing skill"))?;
            Ok(json!({"id": units(text(row, "id")), "name": units(text(row, "name")),
            "description": units(text(row, "description"))}))
        },
    )?;
    let instructions = text(input, "instructions");
    if result.is_null() {
        return Ok(json!(instructions));
    }
    let words: Vec<u16> = serde_json::from_value(result).map_err(|error| policy_fault("Error", error.to_string()))?;
    let catalog = String::from_utf16(&words).map_err(|error| policy_fault("Error", error.to_string()))?;
    Ok(json!(format!("{instructions}\n\n{catalog}")))
}
