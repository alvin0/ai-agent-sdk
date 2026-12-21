use super::{
    effects::{Fs, Read, missing},
    text,
};
use crate::io::{
    Host, Value,
    bridge::{PolicyResult, policy_fault},
};
use crate::node::field;
use serde_json::json;

const MAX_ENTRIES: usize = 4_096;
const MAX_DEPTH: usize = 16;
const MAX_RESOURCES: usize = 256;

fn text_resource(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    name.rsplit_once('.').is_some_and(|(stem, ext)| {
        !stem.is_empty()
            && matches!(
                ext.to_ascii_lowercase().as_str(),
                "md" | "txt"
                    | "json"
                    | "csv"
                    | "yaml"
                    | "yml"
                    | "ts"
                    | "tsx"
                    | "js"
                    | "mjs"
                    | "cjs"
                    | "py"
                    | "sh"
                    | "ps1"
            )
    })
}

pub(super) async fn manifest(fs: &Fs<'_, impl Host>, locator: &Value, id: &str) -> PolicyResult {
    let directory = text(locator, "directory");
    let base = fs.call("node.skill.basename", json!(directory)).await?;
    let name = base.as_str().unwrap_or_default();
    let mut scanned = 0;
    let result = walk(fs, directory, name, &mut scanned).await;
    fs.io(
        json!({ "phase": "activation", "operation": "scan", "path": directory, "skillId": id,
        "bytesRead": 0, "entriesScanned": scanned }),
    )
    .await;
    Ok(json!(fs.ordered(result?, "path", false).await?))
}

async fn walk(fs: &Fs<'_, impl Host>, root: &str, name: &str, scanned: &mut usize) -> Result<Vec<Value>, Value> {
    let mut resources = Vec::new();
    let mut pending = vec![(root.to_owned(), String::new(), 0)];
    while let Some((directory, prefix, depth)) = pending.pop() {
        let label = format!("skill '{name}' resource tree");
        let entries = fs
            .entries(&directory, MAX_ENTRIES.saturating_sub(*scanned), &label)
            .await?;
        for entry in fs.ordered(entries, "name", true).await? {
            *scanned += 1;
            let child = text(&entry, "name");
            let key = format!("{prefix}{child}");
            let facts = (field(&entry, "directory") == true, field(&entry, "file") == true);
            if !admit(facts, (child, &key), (depth, resources.len()), name)? {
                continue;
            }
            let path = fs.path("node.path.join", json!([directory, child])).await?;
            if facts.0 {
                pending.push((
                    path.as_str().unwrap_or_default().to_owned(),
                    format!("{key}/"),
                    depth + 1,
                ));
            } else {
                let info = fs.call("node.skill.stat", path).await?;
                resources.push(json!({ "path": key, "sizeBytes": field(&info, "size") }));
            }
        }
    }
    Ok(resources)
}

fn admit(
    (directory, file): (bool, bool),
    (child, key): (&str, &str),
    (depth, count): (usize, usize),
    name: &str,
) -> Result<bool, Value> {
    if directory {
        if matches!(child, ".git" | "node_modules") {
            return Ok(false);
        }
        if depth >= MAX_DEPTH {
            return Err(policy_fault(
                "RangeError",
                format!("skill '{name}' resource tree exceeds depth {MAX_DEPTH}"),
            ));
        }
        return Ok(true);
    }
    if !file || !text_resource(key) || matches!(key, "SKILL.md" | "agents/openai.yaml") {
        return Ok(false);
    }
    if count >= MAX_RESOURCES {
        return Err(policy_fault(
            "RangeError",
            format!("skill '{name}' has more than {MAX_RESOURCES} text resources"),
        ));
    }
    Ok(true)
}

pub(super) async fn read(fs: &Fs<'_, impl Host>, input: &Value) -> PolicyResult {
    let locator = super::locator(input)?;
    let id = text(input, "id");
    let name = text(input, "resource");
    crate::skill::dispatch(
        "path",
        &json!({ "path": name, "length": name.encode_utf16().count(),
        "label": format!("skill '{id}'") }),
        &mut |_, _| Ok(Value::Null),
    )?;
    if !text_resource(name) {
        return Ok(Value::Null);
    }
    let directory = field(locator, "directory");
    let requested = fs.path("node.path.resolve", json!([directory, name])).await?;
    if fs.call("node.skill.inside", json!([directory, requested])).await? != true {
        return Ok(Value::Null);
    }
    let path = match fs.call("node.skill.realpath", requested).await {
        Ok(value) => value,
        Err(error) if missing(&error) => return Ok(Value::Null),
        Err(error) => return Err(error),
    };
    if fs.call("node.skill.inside", json!([directory, path])).await? != true {
        return Ok(Value::Null);
    }
    let info = fs.call("node.skill.stat", path.clone()).await?;
    if field(&info, "file") != true {
        return Ok(Value::Null);
    }
    let label = format!("skill resource '{name}'");
    let request = Read {
        phase: "resource",
        skill: Some(id),
        label: &label,
        limit: 160_000,
        front: false,
    };
    let content = fs.read(path.as_str().unwrap_or_default(), request).await?;
    Ok(json!(content.as_str().unwrap_or_default().trim_matches(super::space)))
}
