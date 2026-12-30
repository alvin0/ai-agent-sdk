mod auth;
pub(crate) mod journal;
pub(crate) mod journal_runtime;
#[cfg(feature = "companion-sandbox")]
mod sandbox;
pub(crate) mod skill;

use crate::core::io::{HostError, Value};
use serde_json::json;
use std::{
    io::Error,
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};
use tokio::io::AsyncReadExt;

fn path(value: &Value) -> &Path {
    Path::new(value.as_str().unwrap_or_default())
}

pub(crate) fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                normalized.pop();
            }
            Component::CurDir => {}
            part => normalized.push(part),
        }
    }
    normalized
}

pub(crate) fn joined(args: &Value, resolve: bool) -> Result<Value, Error> {
    let mut target = if resolve {
        std::env::current_dir()?
    } else {
        PathBuf::new()
    };
    for arg in args.as_array().into_iter().flatten().filter_map(Value::as_str) {
        if arg.is_empty() {
            continue;
        }
        if resolve || target.as_os_str().is_empty() {
            target.push(arg);
        } else {
            target = PathBuf::from(format!(
                "{}{sep}{arg}",
                target.display(),
                sep = std::path::MAIN_SEPARATOR
            ));
        }
    }
    let result = normalize(&target);
    Ok(json!(result.to_string_lossy()))
}

/// Built-in effects also implemented by the npm host facades.
pub(crate) async fn call(name: &str, payload: Value) -> Result<Value, HostError> {
    if let Some(name) = name.strip_prefix("node.auth.") {
        return auth::call(name, &payload);
    }
    #[cfg(feature = "companion-sandbox")]
    if let Some(name) = name.strip_prefix("sandbox.profile.") {
        return sandbox::call(name, &payload).await;
    }
    let result = match name {
        "node.path.join" => joined(&payload, false),
        "node.path.resolve" => joined(&payload, true),
        "node.fs.stat" => {
            let Ok(metadata) = tokio::fs::metadata(path(&payload)).await else {
                return Ok(Value::Null);
            };
            Ok(json!({ "file": metadata.is_file(), "size": metadata.len(), "mtimeMs": modified(&metadata) }))
        }
        "node.fs.read_text" => {
            let limit = payload.get("limit").and_then(Value::as_u64).unwrap_or_default();
            let Ok(file) = tokio::fs::File::open(path(payload.get("path").unwrap_or(&Value::Null))).await else {
                return Ok(Value::Null);
            };
            let mut bytes = Vec::new();
            if file
                .take(limit.saturating_add(1))
                .read_to_end(&mut bytes)
                .await
                .is_err()
            {
                return Ok(Value::Null);
            }
            Ok(json!(String::from_utf8_lossy(&bytes)))
        }
        _ => return Err(HostError::Callback(json!(format!("unknown callback: {name}")))),
    };
    result.map_err(|error| HostError::Other(error.to_string()))
}

fn modified(metadata: &std::fs::Metadata) -> f64 {
    metadata
        .modified()
        .ok()
        .map_or(0.0, |time| match time.duration_since(UNIX_EPOCH) {
            Ok(duration) => duration.as_secs_f64() * 1_000.0,
            Err(error) => -error.duration().as_secs_f64() * 1_000.0,
        })
}
