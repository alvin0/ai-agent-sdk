use crate::core::io::{HostError, Value};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

fn file_error(error: &io::Error) -> HostError {
    let code = match error.kind() {
        io::ErrorKind::AlreadyExists => "EEXIST",
        io::ErrorKind::NotFound => "ENOENT",
        io::ErrorKind::PermissionDenied if error.raw_os_error() == Some(1) => "EPERM",
        io::ErrorKind::PermissionDenied => "EACCES",
        _ => "IO_ERROR",
    };
    HostError::Callback(json!({ "name": "Error", "code": code, "message": error.to_string() }))
}

fn open_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW).mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(OPEN_REPARSE_POINT);
    }
    options
}

#[cfg(unix)]
fn same_file(opened: &Metadata, linked: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    opened.dev() == linked.dev() && opened.ino() == linked.ino()
}

#[cfg(not(unix))]
fn same_file(opened: &Metadata, linked: &Metadata) -> bool {
    opened.created().ok() == linked.created().ok()
}

fn read(location: &Path, limit: u64) -> io::Result<Value> {
    let file = open_options().read(true).open(location)?;
    let opened = file.metadata()?;
    let linked = fs::symlink_metadata(location)?;
    if !opened.is_file() || linked.is_symlink() || !same_file(&opened, &linked) {
        return Ok(json!({ "invalid": "Codex credential path must be a stable regular file" }));
    }
    if opened.len() > limit {
        return Ok(json!({ "invalid": "Codex credential file exceeds the 1 MiB limit" }));
    }
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Ok(json!({ "invalid": "Codex credential file exceeds the 1 MiB limit" }));
    }
    Ok(json!({ "data": STANDARD.encode(bytes) }))
}

fn sidecar(location: &Path) -> PathBuf {
    let mut path = location.as_os_str().to_owned();
    path.push(".lock");
    PathBuf::from(path)
}

fn directory(location: &Path) -> &Path {
    location
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

fn prepare(location: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(directory(location))
}

fn symlink(location: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(location) {
        Ok(metadata) => Ok(metadata.is_symlink()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn reject_symlink(location: &Path) -> Result<(), HostError> {
    if symlink(location).map_err(|error| file_error(&error))? {
        return Err(HostError::Callback(
            json!({ "name": "AgentSdkError", "code": "INVALID_CREDENTIAL",
            "message": "Codex credential path must not be a symbolic link" }),
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn sync_directory(location: &Path) -> io::Result<()> {
    File::open(location)?.sync_all()
}

#[cfg(not(unix))]
fn sync_directory(_: &Path) -> io::Result<()> {
    Ok(())
}

fn replace(location: &Path, payload: &str) -> Result<Value, HostError> {
    prepare(location).map_err(|error| file_error(&error))?;
    reject_symlink(location)?;
    let mut entropy = [0; 16];
    getrandom::fill(&mut entropy).map_err(|error| HostError::Other(error.to_string()))?;
    let suffix: String = entropy.iter().fold(String::new(), |mut out, byte| {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
        out
    });
    let temporary = directory(location).join(format!(".auth-{}-{suffix}.tmp", std::process::id()));
    let mut file = open_options()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| file_error(&error))?;
    let result = (|| {
        file.write_all(payload.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|error| file_error(&error))?;
        drop(file);
        reject_symlink(location)?;
        fs::rename(&temporary, location).map_err(|error| file_error(&error))?;
        sync_directory(directory(location)).map_err(|error| file_error(&error))
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result.map(|()| Value::Null)
}

pub(super) fn call(name: &str, input: &Value) -> Result<Value, HostError> {
    let location = super::path(input.get("location").unwrap_or(input));
    let result = match name {
        "read" => {
            let limit = input.get("limit").and_then(Value::as_u64).unwrap_or_default();
            match read(location, limit) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Value::Null),
                result => result,
            }
        }
        "wait_writer" => Ok(Value::Null),
        "prepare" => prepare(location).map(|()| Value::Null),
        "lock" => open_options()
            .write(true)
            .create_new(true)
            .open(sidecar(location))
            .map(|_| input.clone()),
        "lock_symlink" => symlink(&sidecar(location)).map(Value::from),
        "unlock" => {
            let _ = fs::remove_file(sidecar(location));
            Ok(Value::Null)
        }
        "replace" => {
            return replace(
                location,
                input.get("payload").and_then(Value::as_str).unwrap_or_default(),
            );
        }
        _ => {
            return Err(HostError::Callback(json!(format!(
                "unknown callback: node.auth.{name}"
            ))));
        }
    };
    result.map_err(|error| file_error(&error))
}
