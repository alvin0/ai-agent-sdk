use crate::io::{Host, Value, bridge::PolicyResult};
use serde_json::json;

use super::{
    effects::{Fs, Read, missing},
    front, implicit, resources, shape, text,
};
use crate::node::{field, put};

async fn front_matter(fs: &Fs<'_, impl Host>, path: &str, id: Option<&str>) -> PolicyResult {
    let label = format!("skill '{path}'");
    let request = Read {
        phase: if id.is_some() { "activation" } else { "discovery" },
        skill: id,
        label: &label,
        limit: if id.is_some() { 65_536 + 160_000 } else { 65_536 },
        front: id.is_none(),
    };
    fs.read(path, request).await
}

async fn read_policy(fs: &Fs<'_, impl Host>, directory: &str, phase: &str, id: &str) -> PolicyResult {
    let path = fs
        .path("node.path.join", json!([directory, "agents", "openai.yaml"]))
        .await?;
    let path = path.as_str().unwrap_or_default();
    let label = format!("skill metadata '{path}'");
    let request = Read {
        phase,
        skill: Some(id),
        label: &label,
        limit: 65_536,
        front: false,
    };
    let value = match fs.read(path, request).await {
        Ok(value) => value,
        Err(error) if missing(&error) => return Ok(Value::Null),
        Err(error) => return Err(error),
    };
    let decoded = fs
        .call("node.skill.yaml", json!({ "path": path, "text": value }))
        .await?;
    implicit(&decoded, path)
}

fn sourced(parsed: &Value, implicit: Value, locator: &Value, (source, provider): (&str, &str)) -> PolicyResult {
    let mut result = shape(&json!({ "fields": field(parsed, "metadata"), "implicit": implicit }))?;
    put(&mut result, "source", json!(source));
    put(&mut result, "provider", json!(provider));
    put(
        &mut result,
        "resourceBase",
        json!({ "kind": "directory", "value": field(locator, "directory") }),
    );
    put(&mut result, "path", field(locator, "skillFile").clone());
    Ok(result)
}

pub(super) async fn candidate(fs: &Fs<'_, impl Host>, mut locator: Value, origin: (&str, &str)) -> PolicyResult {
    let path = text(&locator, "skillFile");
    let data = front_matter(fs, path, None).await?;
    let stats = fs.call("node.skill.stat", json!(path)).await?;
    let parsed = front(data.as_str().unwrap_or_default(), path)?;
    let id = text(field(&parsed, "metadata"), "name");
    let implicit = read_policy(fs, text(&locator, "directory"), "discovery", id).await?;
    let mut result = sourced(&parsed, implicit, &locator, origin)?;
    put(
        &mut locator,
        "revision",
        json!({ "sizeBytes": field(&stats, "size"), "modifiedMs": field(&stats, "mtimeMs") }),
    );
    put(&mut result, "locator", locator);
    fs.call("node.skill.validate_candidate", result.clone()).await?;
    Ok(result)
}

pub(super) async fn load(fs: &Fs<'_, impl Host>, input: &Value) -> PolicyResult {
    let locator = super::locator(input)?;
    let id = text(input, "id");
    let path = text(locator, "skillFile");
    let data = front_matter(fs, path, Some(id)).await?;
    let parsed = front(data.as_str().unwrap_or_default(), path)?;
    let implicit = read_policy(fs, text(locator, "directory"), "activation", id).await?;
    let mut result = sourced(
        &parsed,
        implicit,
        locator,
        (text(input, "source"), text(input, "provider")),
    )?;
    let manifest = resources::manifest(fs, locator, id).await?;
    put(&mut result, "resourceManifest", manifest);
    put(&mut result, "instructions", field(&parsed, "body").clone());
    put(&mut result, "metadata", field(&parsed, "metadata").clone());
    Ok(result)
}
