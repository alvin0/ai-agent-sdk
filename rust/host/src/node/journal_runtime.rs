pub(crate) mod recovery;

use super::{journal::io_error, modified, path};
use crate::{
    TokioHost,
    core::{
        io::{AbortSignal, Host, HostError, Value},
        observability::companion::filesystem,
    },
};
use serde_json::json;
use std::{
    io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::fs;

const DIRECTORY: &str = "runtime-delivery";
const CURSOR: &str = "cursor.json";

pub(crate) async fn call(
    host: &TokioHost,
    operation: &str,
    input: &Value,
    signal: &AbortSignal,
) -> Result<Value, HostError> {
    match operation {
        "root" => filesystem::run("journal.fs.root", host, input, signal).await,
        "directory" => filesystem::run("journal.fs.root", host, &json!(path(input).join(DIRECTORY)), signal).await,
        "open" => {
            let input = json!({"root": input.get("root"), "name": input.get("name"), "positioned": true});
            filesystem::run("journal.fs.open", host, &input, signal).await
        }
        "persist" => {
            let input = json!({
                "root": input.get("root"), "name": CURSOR, "content": input.get("cursor"), "windows": cfg!(windows)
            });
            filesystem::run("journal.fs.atomic", host, &input, signal).await
        }
        "close" | "append" | "schedule" | "takeTimer" => host.journal_files.call(operation, input).await,
        "sync" => host.journal_files.call("datasync", input).await,
        "read" => recovery::read(host, path(input), signal).await,
        "checkAbort" => Ok(Value::Null),
        "clock" => clock(host, input),
        "identity" => identity(host),
        "dropReceipts" => Ok(Value::Null),
        _ => paths(operation, input).await.map_err(|error| io_error(&error)),
    }
}

async fn paths(operation: &str, input: &Value) -> io::Result<Value> {
    match operation {
        "list" => list(path(input)).await,
        "stat" => fs::metadata(address(input)).await.map(|info| stat(&info)),
        "stats" => Ok(stats(input).await),
        "unlink" => fs::remove_file(address(input)).await.map(|()| Value::Null),
        "cursorInfo" => fs::symlink_metadata(path(input).join(CURSOR))
            .await
            .map(|info| json!({"file": info.is_file(), "symlink": info.is_symlink(), "size": info.len()})),
        "cursorJson" => {
            let contents = fs::read_to_string(path(input).join(CURSOR)).await?;
            serde_json::from_str(&contents).map_err(io::Error::other)
        }
        _ => Err(io::Error::other(format!("unknown runtime journal effect {operation}"))),
    }
}

async fn list(path: &Path) -> io::Result<Value> {
    let mut names = Vec::new();
    let mut entries = fs::read_dir(path).await?;
    while let Some(entry) = entries.next_entry().await? {
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    Ok(json!(names))
}

async fn stats(input: &Value) -> Value {
    let root = path(input.get("root").unwrap_or(&Value::Null));
    let mut values = Vec::new();
    for name in input
        .get("names")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        values.push(
            fs::metadata(root.join(name))
                .await
                .map_or(Value::Null, |info| stat(&info)),
        );
    }
    json!(values)
}

fn stat(info: &std::fs::Metadata) -> Value {
    json!({"size": info.len(), "mtimeMs": modified(info)})
}

fn address(input: &Value) -> PathBuf {
    path(input.get("root").unwrap_or(&Value::Null)).join(path(input.get("name").unwrap_or(&Value::Null)))
}

fn clock(host: &TokioHost, input: &Value) -> Result<Value, HostError> {
    if input != "day" {
        return Ok(json!(host.now_ms()));
    }
    let days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| HostError::Other(error.to_string()))?
        .as_secs()
        / 86_400;
    Ok(json!(date(days)))
}

pub(crate) fn date(days: u64) -> String {
    let mut year = 1970 + days / 146_097 * 400;
    let mut days = days % 146_097;
    while days >= days_in_year(year) {
        days -= days_in_year(year);
        year += 1;
    }
    let february = days_in_year(year) - 337;
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    format!("{year:04}-{month:02}-{:02}", days + 1)
}

fn days_in_year(year: u64) -> u64 {
    365 + u64::from(year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)))
}

fn identity(host: &TokioHost) -> Result<Value, HostError> {
    use std::fmt::Write as _;
    let mut random = [0_u8; 16];
    host.random_bytes(&mut random)?;
    let encode = |bytes: &[u8]| {
        let mut output = String::with_capacity(bytes.len() * 2);
        for byte in bytes {
            let _ = write!(output, "{byte:02x}");
        }
        output
    };
    let (id, nonce) = random.split_at_checked(12).unwrap_or_default();
    Ok(json!({"pid": std::process::id(), "id": encode(id), "nonce": encode(nonce)}))
}
