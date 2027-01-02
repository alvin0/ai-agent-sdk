use super::{array, compare, dedupe, render, text, trim};
use crate::io::{
    AbortSignal, Host, Value,
    bridge::{PolicyEffect, PolicyResult, callback_error, policy_fault},
};
use crate::node::{field, put};
use serde_json::json;
use std::collections::HashSet;

fn parent<'a>(path: &'a str, sep: &str) -> Option<&'a str> {
    if sep.is_empty() {
        return None;
    }
    let (prefix, tail) = path.rsplit_once(sep)?;
    if prefix.is_empty() && path != sep {
        return path.get(..sep.len());
    }
    if prefix.ends_with(':') && sep == "\\" && prefix.len() == 2 {
        return (!tail.is_empty()).then(|| path.get(..prefix.len() + 1)).flatten();
    }
    if let Some(unc) = path.strip_prefix("\\\\").filter(|_| sep == "\\")
        && unc.trim_end_matches(sep).split(sep).count() <= 2
    {
        return None;
    }
    (prefix != path && !prefix.is_empty()).then_some(prefix)
}

pub(super) fn chain<'a>(root: &str, cwd: &'a str, sep: &str) -> Option<Vec<&'a str>> {
    let mut paths = vec![cwd];
    let mut current = cwd;
    while current != root {
        current = parent(current, sep)?;
        paths.push(current);
    }
    paths.reverse();
    Some(paths)
}

fn resolve(effect: &mut PolicyEffect<'_>, args: Value) -> Result<String, Value> {
    effect("resolve", args).map(|value| value.as_str().unwrap_or_default().to_owned())
}

pub(super) fn descendants(base: &str, target: &str, sep: &str) -> Vec<String> {
    let Some(dir) = parent(target, sep) else {
        return Vec::new();
    };
    let prefix = if base.ends_with(sep) {
        base.to_owned()
    } else {
        format!("{base}{sep}")
    };
    if !dir
        .strip_prefix(&prefix)
        .is_some_and(|suffix| !suffix.starts_with(".."))
    {
        return Vec::new();
    }
    chain(base, dir, sep)
        .into_iter()
        .flatten()
        .skip(1)
        .map(str::to_owned)
        .collect()
}

pub(super) fn path_policy(operation: &str, input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let base = resolve(effect, json!([field(input, "base")]))?;
    let sep = text(input, "sep");
    if operation == "ancestors" {
        let cwd = resolve(effect, json!([field(input, "path")]))?;
        Ok(json!(super::project::ancestors(&base, &cwd, sep)))
    } else {
        let target = resolve(effect, json!([base, field(input, "path")]))?;
        Ok(json!(descendants(&base, &target, sep)))
    }
}

pub(super) fn nested(config: &Value) -> bool {
    field(config, "nested").as_bool() == Some(true)
}

pub(super) fn track(input: &Value, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    let config = field(input, "config");
    let mut entry = field(input, "entry").clone();
    let mut dirs = array(&entry, "dirs").to_vec();
    if !nested(config) {
        return Ok(entry);
    }
    let max = field(config, "maxNestedDirs").as_u64().unwrap_or_default();
    for touch in array(input, "touches") {
        let path = if field(input, "custom").as_bool() == Some(true) {
            effect("touch", touch.clone())?
        } else {
            super::touch(touch)
        };
        let Some(path) = path.as_str() else { continue };
        let discovered = below(config, path, text(input, "sep"), effect)?;
        if include(&mut entry, &mut dirs, discovered, max) {
            effect("limit", json!(max))?;
        }
    }
    put(&mut entry, "dirs", Value::Array(dirs));
    Ok(entry)
}

pub(super) fn below(
    config: &Value,
    path: &str,
    sep: &str,
    effect: &mut PolicyEffect<'_>,
) -> Result<Vec<String>, Value> {
    let base = resolve(effect, json!([field(config, "cwd")]))?;
    let target = resolve(effect, json!([base, path]))?;
    Ok(descendants(&base, &target, sep))
}

pub(super) fn include(entry: &mut Value, dirs: &mut Vec<Value>, paths: Vec<String>, max: u64) -> bool {
    for path in paths {
        if u64::try_from(dirs.len()).unwrap_or(u64::MAX) >= max {
            if field(entry, "reported") == false {
                put(entry, "reported", Value::Bool(true));
                return true;
            }
            break;
        }
        let dir = Value::String(path);
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    false
}

pub async fn run(host: &impl Host, operation: &str, input: &Value, signal: &AbortSignal) -> PolicyResult {
    dispatch(
        &|name, data| async move { host.call(name, data, signal).await.map_err(callback_error) },
        operation,
        input,
    )
    .await
}

pub(super) async fn root<F: Future<Output = PolicyResult>>(
    io: &impl Fn(&'static str, Value) -> F,
    cwd: &str,
    search: (&[Value], &str),
) -> PolicyResult {
    let mut current = cwd;
    let (markers, sep) = search;
    if markers.is_empty() {
        return Ok(json!(cwd));
    }
    loop {
        for marker in markers {
            let path = io("node.path.join", json!([current, marker])).await?;
            if !io("node.fs.stat", path).await?.is_null() {
                return Ok(json!(current));
            }
        }
        let Some(next) = parent(current, sep) else {
            break;
        };
        current = next;
    }
    Ok(json!(cwd))
}

async fn read<F: Future<Output = PolicyResult>>(
    io: &impl Fn(&'static str, Value) -> F,
    path: Value,
    context: (&str, &str, u64, Option<&Value>),
) -> PolicyResult {
    let (root, sep, ceiling, info) = context;
    let info = if let Some(info) = info {
        json!({ "file": true, "size": field(info, "size"), "mtimeMs": field(info, "mtimeMs") })
    } else {
        io("node.fs.stat", path.clone()).await?
    };
    if field(&info, "file").as_bool() != Some(true) || field(&info, "size").as_u64().is_none_or(|size| size > ceiling) {
        return Ok(Value::Null);
    }
    let content = io("node.fs.read_text", json!({ "path": path, "limit": ceiling })).await?;
    let Some(content) = content
        .as_str()
        .filter(|content| !trim(content).is_empty() && content.len() as u64 <= ceiling)
    else {
        return Ok(Value::Null);
    };
    let absolute = path.as_str().unwrap_or_default();
    let prefix = format!("{root}{sep}");
    let display = absolute.strip_prefix(&prefix).unwrap_or(absolute);
    Ok(json!({ "absolutePath": path, "displayPath": display,
        "content": content, "mtimeMs": field(&info, "mtimeMs"), "size": field(&info, "size") }))
}

fn ceiling(config: &Value) -> u64 {
    field(config, "maxBytes")
        .as_u64()
        .unwrap_or_default()
        .min(field(config, "maxFileBytes").as_u64().unwrap_or_default())
}

async fn dispatch<F: Future<Output = PolicyResult>>(
    io: &impl Fn(&'static str, Value) -> F,
    operation: &str,
    input: &Value,
) -> PolicyResult {
    let sep = text(input, "sep");
    if operation == "root" {
        let cwd = io("node.path.resolve", json!([field(input, "cwd")])).await?;
        return root(io, cwd.as_str().unwrap_or_default(), (array(input, "markers"), sep)).await;
    }
    if operation == "read" {
        let root = io("node.path.resolve", json!([field(input, "root")])).await?;
        let context = (
            root.as_str().unwrap_or_default(),
            sep,
            ceiling(field(input, "config")),
            input.get("info"),
        );
        return read(io, field(input, "path").clone(), context).await;
    }
    resolve_scope(io, operation, input).await
}

pub(super) async fn resolve_scope<F: Future<Output = PolicyResult>>(
    io: &impl Fn(&'static str, Value) -> F,
    operation: &str,
    input: &Value,
) -> PolicyResult {
    let sep = text(input, "sep");
    if operation != "resolve" {
        return Err(policy_fault("Error", format!("Unknown instruction task: {operation}")));
    }
    let config = field(input, "config");
    let cwd = io("node.path.resolve", json!([field(config, "cwd")])).await?;
    let cwd = cwd.as_str().unwrap_or_default();
    let root = root(io, cwd, (array(config, "projectRootMarkers"), sep)).await?;
    let root = root.as_str().unwrap_or_default();
    let ceiling = ceiling(config);
    let mut files = Vec::new();
    if let Some(global) = config.get("globalFile") {
        let path = io("node.path.resolve", json!([global])).await?;
        let global_root = path
            .as_str()
            .and_then(|path| parent(path, sep))
            .unwrap_or_default()
            .to_owned();
        let file = read(io, path, (&global_root, sep, ceiling, None)).await?;
        if !file.is_null() {
            files.push(file);
        }
    }
    let mut dirs = chain(root, cwd, sep).unwrap_or_else(|| vec![root]);
    let mut extra = array(input, "dirs")
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    extra.sort_by(|left, right| compare(left, right, sep));
    dirs.extend(extra);
    let mut seen = HashSet::new();
    for dir in dirs.into_iter().filter(|dir| seen.insert(*dir)) {
        for name in array(config, "fileNames") {
            let path = io("node.path.join", json!([dir, name])).await?;
            let file = read(io, path, (root, sep, ceiling, None)).await?;
            if file.is_null() {
                continue;
            }
            files.push(file);
            if text(config, "perDirectory") == "first" {
                break;
            }
        }
    }
    Ok(render_discovered(&files, config))
}

fn render_discovered(files: &[Value], config: &Value) -> Value {
    let files: Vec<_> = dedupe(files)
        .into_iter()
        .filter_map(|index| files.get(index).cloned())
        .collect();
    let rendered = render(&files, config);
    if rendered.is_null() {
        return json!({ "state": null, "loaded": [] });
    }
    let loaded: Vec<_> = array(&rendered, "included")
        .iter()
        .filter_map(Value::as_u64)
        .filter_map(|index| usize::try_from(index).ok())
        .filter_map(|index| files.get(index))
        .map(|file| field(file, "absolutePath"))
        .collect();
    json!({
        "state": { "revision": field(&rendered, "revision"), "text": field(&rendered, "text") },
        "loaded": loaded,
    })
}
