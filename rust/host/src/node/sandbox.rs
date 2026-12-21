use crate::core::io::{HostError, Value};
use serde_json::json;
use std::path::{Path, PathBuf};
use tokio::fs;

pub(super) async fn call(effect: &str, input: &Value) -> Result<Value, HostError> {
    let path = super::path(input);
    Ok(match effect {
        "join" => super::joined(input, false).map_err(|error| HostError::Other(error.to_string()))?,
        "canonical" => fs::canonicalize(path)
            .await
            .ok()
            .map_or(Value::Null, |path| json!(path.to_string_lossy())),
        "readdir" => list(path).await.unwrap_or(Value::Null),
        "lstat" => info(path).await.unwrap_or(Value::Null),
        "realpath" => json!(realpath(path).await.to_string_lossy()),
        "dirname" => json!(dirname(path).to_string_lossy()),
        "exists" => json!(fs::symlink_metadata(path).await.is_ok()),
        "isDirectory" => json!(fs::metadata(path).await.is_ok_and(|meta| meta.is_dir())),
        "isReadableDirectory" => json!(fs::read_dir(path).await.is_ok()),
        _ => return Err(HostError::Other(format!("Unknown sandbox profile effect: {effect}"))),
    })
}

fn dirname(path: &Path) -> &Path {
    path.parent()
        .filter(|part| !part.as_os_str().is_empty())
        .unwrap_or_else(|| if path.has_root() { path } else { Path::new(".") })
}

async fn realpath(path: &Path) -> PathBuf {
    let mut current = path;
    let mut missing = Vec::new();
    loop {
        if let Ok(existing) = fs::canonicalize(current).await {
            return missing.into_iter().rev().fold(existing, |path, part| path.join(part));
        }
        let parent = dirname(current);
        if parent == current {
            return super::normalize(path);
        }
        if let Some(name) = current.file_name() {
            missing.push(name);
        }
        current = parent;
    }
}

async fn list(path: &Path) -> std::io::Result<Value> {
    let mut entries = fs::read_dir(path).await?;
    let mut names = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    Ok(json!(names))
}

async fn info(path: &Path) -> std::io::Result<Value> {
    let meta = fs::symlink_metadata(path).await?;
    #[cfg(unix)]
    let nlink = std::os::unix::fs::MetadataExt::nlink(&meta);
    #[cfg(not(unix))]
    let nlink = {
        if meta.is_file() {
            return Err(std::io::Error::other("Hard-link count is unavailable on this host"));
        }
        1
    };
    Ok(json!({
        "directory": meta.is_dir(), "file": meta.is_file(), "link": meta.is_symlink(), "nlink": nlink,
    }))
}
