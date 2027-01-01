mod yaml;

use crate::core::io::{HostError, Value};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    rc::Rc,
};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt},
    sync::Mutex,
};

#[derive(Default)]
pub(crate) struct Files {
    next: Cell<u64>,
    files: RefCell<HashMap<u64, Rc<Mutex<File>>>>,
}

fn io_error(error: &io::Error) -> HostError {
    let code = match error.kind() {
        io::ErrorKind::NotFound => "ENOENT",
        io::ErrorKind::PermissionDenied => "EACCES",
        io::ErrorKind::NotADirectory => "ENOTDIR",
        _ => "IO_ERROR",
    };
    HostError::Callback(json!({ "code": code, "message": error.to_string() }))
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn number(value: &Value, key: &str) -> u64 {
    field(value, key).as_u64().unwrap_or_default()
}

impl Files {
    async fn open(&self, path: &Path) -> Result<Value, HostError> {
        let file = File::open(path).await.map_err(|error| io_error(&error))?;
        let id = self.next.get();
        self.next.set(id + 1);
        self.files.borrow_mut().insert(id, Rc::new(Mutex::new(file)));
        Ok(json!(id))
    }

    async fn chunk(&self, input: &Value) -> Result<Value, HostError> {
        let id = number(input, "handle");
        let file = self
            .files
            .borrow()
            .get(&id)
            .cloned()
            .ok_or_else(|| HostError::Other("Missing file handle".into()))?;
        let size = usize::try_from(number(input, "size")).unwrap_or_default();
        let mut buf = vec![0; size.min(8192)];
        let mut file = file.lock().await;
        file.seek(io::SeekFrom::Start(number(input, "offset")))
            .await
            .map_err(|error| io_error(&error))?;
        let count = file.read(&mut buf).await.map_err(|error| io_error(&error))?;
        buf.truncate(count);
        Ok(json!(STANDARD.encode(buf)))
    }

    pub async fn call(&self, name: &str, input: &Value) -> Result<Value, HostError> {
        let path = super::path(input);
        match name {
            "open" => self.open(path).await,
            "chunk" => self.chunk(input).await,
            "yaml" => yaml::decode(
                input.get("path").and_then(Value::as_str).unwrap_or_default(),
                input.get("text").and_then(Value::as_str).unwrap_or_default(),
            ),
            "close" => {
                self.files.borrow_mut().remove(&input.as_u64().unwrap_or_default());
                Ok(Value::Null)
            }
            _ => paths(name, input).await,
        }
    }
}

async fn entries(input: &Value) -> io::Result<Value> {
    let mut reader = tokio::fs::read_dir(super::path(field(input, "path"))).await?;
    let mut rows = Vec::new();
    let limit = number(input, "limit");
    while (rows.len() as u64) < limit {
        let Some(row) = reader.next_entry().await? else { break };
        let kind = row.file_type().await?;
        rows.push(json!({ "name": row.file_name().to_string_lossy(),
            "directory": kind.is_dir(), "file": kind.is_file() }));
    }
    Ok(json!(rows))
}

async fn paths(name: &str, input: &Value) -> Result<Value, HostError> {
    let path = super::path(input);
    let result = match name {
        "dirname" => Ok(json!(path.parent().unwrap_or(path).to_string_lossy())),
        "basename" => Ok(json!(path.file_name().unwrap_or_default().to_string_lossy())),
        "home" => Ok(json!(home().unwrap_or_default().to_string_lossy())),
        "realpath" => tokio::fs::canonicalize(path)
            .await
            .map(|path| json!(path.to_string_lossy())),
        "access" => Ok(json!(tokio::fs::metadata(path).await.is_ok())),
        "entries" => entries(input).await,
        "stat" => tokio::fs::metadata(path).await.map(|info| {
            json!({ "file": info.is_file(), "directory": info.is_dir(), "size": info.len(),
                "mtimeMs": super::modified(&info) })
        }),
        "inside" => Ok(json!(inside(input))),
        "order" => Ok(json!(ordered(input))),
        "io" => Ok(Value::Null),
        "validate_candidate" => {
            let row = serde_json::from_value::<crate::skills::SkillSummary>(input.clone())
                .map_err(|e| HostError::Other(e.to_string()))?;
            row.validate_candidate()
                .map_err(|error| HostError::Callback(json!({"message":error.0})))?;
            Ok(Value::Null)
        }
        _ => {
            return Err(HostError::Callback(json!(format!(
                "unknown callback: node.skill.{name}"
            ))));
        }
    };
    result.map_err(|error| io_error(&error))
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

fn inside(input: &Value) -> bool {
    let Some(values) = input.as_array() else { return false };
    let mut paths = values.iter().map(super::path);
    let (Some(base), Some(target)) = (paths.next(), paths.next()) else {
        return false;
    };
    target
        .strip_prefix(base)
        .is_ok_and(|relative| !relative.to_string_lossy().starts_with(".."))
}

fn ordered(input: &Value) -> Vec<usize> {
    let mut rows: Vec<_> = field(input, "labels")
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .enumerate()
        .collect();
    let reverse = field(input, "reverse") == true;
    rows.sort_by(|(_, left), (_, right)| {
        let order = left
            .to_lowercase()
            .cmp(&right.to_lowercase())
            .then_with(|| right.cmp(left));
        if reverse { order.reverse() } else { order }
    });
    rows.into_iter().map(|(index, _)| index).collect()
}
