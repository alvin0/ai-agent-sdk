use crate::core::io::{HostError, Value};
use serde_json::json;
use std::{
    cell::RefCell,
    collections::HashMap,
    fmt::Write as _,
    io,
    path::{Path, PathBuf},
    rc::Rc,
};
use tokio::{
    fs::{self, File, OpenOptions},
    io::{AsyncSeekExt, AsyncWriteExt},
    sync::Mutex,
};

#[derive(Default)]
pub(crate) struct Files {
    handles: RefCell<HashMap<PathBuf, Rc<Mutex<File>>>>,
    syncs: RefCell<HashMap<PathBuf, tokio::task::JoinHandle<io::Result<()>>>>,
}

impl Files {
    pub(crate) fn take(&self, path: &Path) -> Option<File> {
        let file = self.handles.borrow_mut().remove(path)?;
        Rc::try_unwrap(file).ok().map(Mutex::into_inner)
    }

    pub(crate) async fn call(&self, operation: &str, input: &Value) -> Result<Value, HostError> {
        let result = match operation {
            "openExclusive" => self.open(input).await,
            "close" => {
                let path = super::path(input);
                if let Some(timer) = self.syncs.borrow_mut().remove(path) {
                    timer.abort();
                }
                self.handles.borrow_mut().remove(path);
                Ok(Value::Null)
            }
            "schedule" => self.schedule(input).await,
            "takeTimer" => self
                .poll_timer(super::path(input))
                .await
                .map(|complete| json!(complete)),
            "fstat" | "writeJson" | "sync" | "datasync" | "append" => self.access(operation, input).await,
            _ => paths(operation, input).await,
        };
        result.map_err(|error| io_error(&error))
    }

    async fn open(&self, input: &Value) -> io::Result<Value> {
        let path = at_path(input, 0);
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        if input.get(1).and_then(Value::as_bool) == Some(false) {
            options.append(true);
        }
        #[cfg(unix)]
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        let file = options.open(path).await?;
        self.handles.borrow_mut().insert(path.into(), Rc::new(Mutex::new(file)));
        Ok(Value::Null)
    }

    async fn schedule(&self, input: &Value) -> io::Result<Value> {
        let path = super::path(input.get("path").unwrap_or(&Value::Null));
        self.poll_timer(path).await?;
        let Some(file) = self.handles.borrow().get(path).cloned() else {
            return Err(io::Error::other("missing journal file"));
        };
        let file = file.lock().await.try_clone().await?;
        let interval = if input.get("action").and_then(Value::as_str) == Some("timer") {
            input.get("interval").and_then(Value::as_u64).unwrap_or_default()
        } else {
            0
        };
        let timer = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(interval)).await;
            file.sync_data().await
        });
        if let Some(previous) = self.syncs.borrow_mut().insert(path.to_owned(), timer) {
            previous.abort();
        }
        Ok(Value::Null)
    }

    async fn poll_timer(&self, path: &Path) -> io::Result<bool> {
        let completed = {
            let mut syncs = self.syncs.borrow_mut();
            if syncs.get(path).is_some_and(tokio::task::JoinHandle::is_finished) {
                syncs.remove(path)
            } else {
                None
            }
        };
        let Some(completed) = completed else {
            return Ok(false);
        };
        completed.await.map_err(io::Error::other)??;
        Ok(true)
    }

    async fn access(&self, operation: &str, input: &Value) -> io::Result<Value> {
        let path = match operation {
            "append" => super::path(input.get("path").unwrap_or(&Value::Null)),
            "writeJson" => at_path(input, 0),
            _ => super::path(input),
        };
        if operation == "datasync" {
            self.poll_timer(path).await?;
        }
        let file = self
            .handles
            .borrow()
            .get(path)
            .cloned()
            .ok_or_else(|| io::Error::other("missing journal file"))?;
        let mut file = file.lock().await;
        match operation {
            "fstat" => Ok(metadata(&file.metadata().await?)),
            "writeJson" => {
                let content = input
                    .get(1)
                    .and_then(Value::as_str)
                    .ok_or_else(|| io::Error::other("missing serialized journal cursor"))?;
                write(&mut file, content.as_bytes()).await?;
                Ok(Value::Null)
            }
            "append" => append(&mut file, input).await,
            "datasync" => file.sync_data().await.map(|()| Value::Null),
            _ => file.sync_all().await.map(|()| Value::Null),
        }
    }
}

// Tokio can return from write_all while the blocking write is still pending.
// Observe its result here, independently of the journal's durability policy.
async fn write(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes).await?;
    file.flush().await
}

async fn append(file: &mut File, input: &Value) -> io::Result<Value> {
    let offset = input.get("offset").and_then(Value::as_u64).unwrap_or_default();
    let line = input.get("line").and_then(Value::as_str).unwrap_or_default();
    file.seek(io::SeekFrom::Start(offset)).await?;
    if let Err(error) = write(file, line.as_bytes()).await {
        file.set_len(offset).await?;
        file.sync_data().await?;
        return Err(error);
    }
    Ok(Value::Null)
}

async fn paths(operation: &str, input: &Value) -> io::Result<Value> {
    let path = super::path(input);
    match operation {
        "resolve" => super::joined(&json!([input]), true),
        "join" => super::joined(input, false),
        "basename" => Ok(json!(basename(input.as_str().unwrap_or_default()))),
        "dirname" => Ok(json!(path.parent().unwrap_or(path).to_string_lossy())),
        "realpath" => fs::canonicalize(path).await.map(|real| json!(real.to_string_lossy())),
        "lstat" => fs::symlink_metadata(path).await.map(|info| metadata(&info)),
        "mkdir" => mkdir(path).await,
        "chmod" => chmod(input).await,
        "uuid" => uuid(),
        "unlink" => fs::remove_file(path).await.map(|()| Value::Null),
        "rename" => fs::rename(at_path(input, 0), at_path(input, 1))
            .await
            .map(|()| Value::Null),
        "syncDirectory" => File::open(path).await?.sync_all().await.map(|()| Value::Null),
        _ => Err(io::Error::other(format!(
            "unknown journal filesystem effect {operation}"
        ))),
    }
}

async fn mkdir(path: &Path) -> io::Result<Value> {
    let mut options = fs::DirBuilder::new();
    options.recursive(true);
    #[cfg(unix)]
    options.mode(0o700);
    options.create(path).await?;
    Ok(Value::Null)
}

async fn chmod(input: &Value) -> io::Result<Value> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = input
            .get(1)
            .and_then(Value::as_u64)
            .and_then(|mode| u32::try_from(mode).ok())
            .unwrap_or_default();
        fs::set_permissions(at_path(input, 0), std::fs::Permissions::from_mode(mode)).await?;
    }
    #[cfg(not(unix))]
    let _ = input;
    Ok(Value::Null)
}

fn metadata(info: &std::fs::Metadata) -> Value {
    #[cfg(unix)]
    let (device, inode) = {
        use std::os::unix::fs::MetadataExt as _;
        (info.dev(), info.ino())
    };
    #[cfg(not(unix))]
    let (device, inode) = (0, 0);
    json!({
        "directory": info.is_dir(),
        "file": info.is_file(),
        "symlink": info.is_symlink(),
        "device": device,
        "inode": inode
    })
}

fn uuid() -> io::Result<Value> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    let mut name = String::with_capacity(32);
    for byte in bytes {
        write!(name, "{byte:02x}").map_err(io::Error::other)?;
    }
    Ok(json!(name))
}

fn basename(text: &str) -> &str {
    let separator = |character| character == '/' || (cfg!(windows) && character == '\\');
    text.trim_end_matches(separator)
        .rsplit(separator)
        .next()
        .unwrap_or_default()
}

fn at_path(value: &Value, index: usize) -> &Path {
    super::path(value.get(index).unwrap_or(&Value::Null))
}

pub(super) fn io_error(error: &io::Error) -> HostError {
    let code = match error.kind() {
        io::ErrorKind::AlreadyExists => "EEXIST",
        io::ErrorKind::NotFound => "ENOENT",
        io::ErrorKind::PermissionDenied => "EACCES",
        io::ErrorKind::ResourceBusy => "EBUSY",
        io::ErrorKind::IsADirectory => "EISDIR",
        io::ErrorKind::InvalidInput => "EINVAL",
        _ => "IO_ERROR",
    };
    HostError::Callback(json!({ "code": code, "message": error.to_string() }))
}
