use crate::io::{
    Host, Value,
    bridge::{PolicyResult, policy_fault},
};
use serde_json::json;
use std::collections::HashSet;

use super::{
    effects::{Fs, missing},
    metadata, text,
};
use crate::node::field;

async fn ancestors(fs: &Fs<'_, impl Host>, cwd: &str, windows: bool) -> Result<Vec<String>, Value> {
    let mut paths = vec![cwd.to_owned()];
    let mut current = cwd.to_owned();
    loop {
        let marker = fs.path("node.path.join", json!([current, ".git"])).await?;
        if fs.call("node.skill.access", marker).await? == true {
            break;
        }
        let parent = fs.path("node.skill.dirname", json!(current)).await?;
        let next = parent.as_str().unwrap_or_default();
        if next == current || (windows && next.eq_ignore_ascii_case(&current)) {
            paths.truncate(1);
            break;
        }
        current = next.to_owned();
        paths.push(current.clone());
    }
    Ok(paths)
}

async fn roots(fs: &Fs<'_, impl Host>, input: &Value) -> PolicyResult {
    let options = field(input, "options");
    let mut results = Vec::new();
    if let Some(roots) = field(options, "roots").as_array() {
        for (index, root) in roots.iter().enumerate() {
            let path = if root.is_string() { root } else { field(root, "path") };
            let path = fs.path("node.path.resolve", json!([path])).await?;
            let fallback = format!("custom-{}", index + 1);
            let source = field(root, "source").as_str().unwrap_or(&fallback);
            results.push(json!({ "path": path, "source": source }));
        }
        return Ok(json!(results));
    }
    let cwd = fs.path("node.path.resolve", json!([field(input, "cwd")])).await?;
    let chain = ancestors(fs, cwd.as_str().unwrap_or_default(), field(input, "windows") == true).await?;
    let rules = [
        ("includeProjectAgents", ".agents/skills", "project-agents", true),
        ("includeProjectDsh", ".dsh/skills", "project-dsh", false),
    ];
    for (flag, suffix, source, default) in rules {
        if !field(options, flag).as_bool().unwrap_or(default) {
            continue;
        }
        for dir in &chain {
            let path = fs.path("node.path.join", json!([dir, suffix])).await?;
            results.push(json!({ "path": path, "source": source }));
        }
    }
    if field(options, "includeUserAgents") == true {
        let home = fs.call("node.skill.home", Value::Null).await?;
        let path = fs.path("node.path.join", json!([home, ".agents", "skills"])).await?;
        results.push(json!({ "path": path, "source": "user-agents" }));
    }
    Ok(json!(results))
}

async fn discover(fs: &Fs<'_, impl Host>, root: &str, limit: usize) -> Result<Vec<Value>, Value> {
    let root = match fs.call("node.skill.realpath", json!(root)).await {
        Ok(value) => value,
        Err(error) if missing(&error) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let path = root.as_str().unwrap_or_default();
    let entries = fs.entries(path, limit, "skill discovery root").await?;
    fs.io(json!({ "phase": "discovery", "operation": "scan", "path": root,
        "bytesRead": 0, "entriesScanned": entries.len() }))
        .await;
    let mut results = Vec::new();
    for entry in fs.ordered(entries, "name", false).await? {
        let path = fs.path("node.path.join", json!([root, field(&entry, "name")])).await?;
        match locate(fs, path, field(&entry, "directory") == true).await {
            Ok(Some(locator)) => results.push(locator),
            Ok(None) => {}
            Err(error) if missing(&error) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(results)
}

async fn locate(fs: &Fs<'_, impl Host>, path: Value, listed_directory: bool) -> Result<Option<Value>, Value> {
    if !listed_directory {
        let info = fs.call("node.skill.stat", path.clone()).await?;
        if field(&info, "directory") != true {
            return Ok(None);
        }
    }
    let directory = fs.call("node.skill.realpath", path).await?;
    let skill_file = fs.path("node.path.join", json!([directory, "SKILL.md"])).await?;
    let exists = fs.call("node.skill.access", skill_file.clone()).await?;
    Ok((exists == true).then(|| json!({ "skillFile": skill_file, "directory": directory })))
}

pub(super) async fn list(fs: &Fs<'_, impl Host>, input: &Value) -> PolicyResult {
    let allowed = field(input, "allowed").as_array();
    if allowed.is_some_and(Vec::is_empty) {
        return Ok(json!([]));
    }
    let config = field(input, "config");
    let id = text(config, "id");
    let limit = count(config, "maxCandidates");
    let root_limit = count(config, "maxRootEntries");
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    let roots = roots(fs, input).await?;
    for root in roots.as_array().into_iter().flatten() {
        let origin = (text(root, "source"), id);
        for locator in discover(fs, text(root, "path"), root_limit).await? {
            let candidate = metadata::candidate(fs, locator, origin).await?;
            let name = field(&candidate, "id");
            if allowed.is_some_and(|allowed| !allowed.contains(name)) || !seen.insert(name.clone()) {
                continue;
            }
            if results.len() >= limit {
                return Err(policy_fault(
                    "RangeError",
                    format!("skill provider '{id}' discovered more than {limit} candidates"),
                ));
            }
            results.push(candidate);
        }
    }
    Ok(json!(results))
}

fn count(input: &Value, key: &str) -> usize {
    field(input, key)
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or_default()
}
