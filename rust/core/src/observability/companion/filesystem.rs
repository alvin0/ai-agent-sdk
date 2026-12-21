use crate::io::{AbortSignal, Host, HostError};
use serde_json::{Value, json};

const RETRY_DELAYS: [u64; 6] = [10, 25, 50, 100, 200, 400];

pub async fn run(operation: &str, host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, HostError> {
    match operation {
        "journal.fs.root" => root(host, input, signal).await,
        "journal.fs.runtimeRoot" => {
            let parent = root(host, input, signal).await?;
            let path = host
                .call("journal.fs.join", json!([parent, "runtime-delivery"]), signal)
                .await?;
            root(host, &path, signal).await
        }
        "journal.fs.open" => open(host, input, signal).await,
        "journal.fs.atomic" => atomic(host, input, signal).await,
        _ => Err(HostError::Other("unknown journal filesystem operation".into())),
    }
}

async fn root(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, HostError> {
    let text = input.as_str().unwrap_or_default();
    if crate::provider_http::policy::js_trim(text).is_empty() {
        return Err(type_error("observation journal rootDir must be explicit and non-empty"));
    }
    let path = host.call("journal.fs.resolve", input.clone(), signal).await?;
    prepare_root(host, path, signal)
        .await
        .map_err(|error| wrap("observation journal root validation failed", error))
}

async fn prepare_root(host: &impl Host, path: Value, signal: &AbortSignal) -> Result<Value, HostError> {
    host.call("journal.fs.mkdir", path.clone(), signal).await?;
    check_directory(host, &path, "observation journal root must be a real directory", signal).await?;
    let canonical = host.call("journal.fs.realpath", path, signal).await?;
    let message = "observation journal root must resolve to a real directory";
    check_directory(host, &canonical, message, signal).await?;
    host.call("journal.fs.chmod", json!([canonical, 0o700]), signal).await?;
    Ok(canonical)
}

async fn check_directory(host: &impl Host, path: &Value, message: &str, signal: &AbortSignal) -> Result<(), HostError> {
    let info = host.call("journal.fs.lstat", path.clone(), signal).await?;
    if flag(&info, "directory") && !flag(&info, "symlink") {
        Ok(())
    } else {
        Err(io_error(message, None))
    }
}

async fn open(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, HostError> {
    let name = field(input, "name");
    let basename = host.call("journal.fs.basename", name.clone(), signal).await?;
    if name != &basename || !name.as_str().is_some_and(safe_name) {
        return Err(type_error("observation journal segment name is unsafe"));
    }
    let path = host
        .call("journal.fs.join", json!([input.get("root"), name]), signal)
        .await?;
    exclusive(host, &path, flag(input, "positioned"), signal)
        .await
        .map_err(|error| wrap("observation journal segment open failed", error))?;
    Ok(path)
}

async fn exclusive(host: &impl Host, path: &Value, positioned: bool, signal: &AbortSignal) -> Result<(), HostError> {
    host.call("journal.fs.openExclusive", json!([path, positioned]), signal)
        .await?;
    let result = validate_open_file(host, path, signal).await;
    if result.is_err() {
        let _ = host.call("journal.fs.close", path.clone(), signal).await;
        let _ = host.call("journal.fs.unlink", path.clone(), signal).await;
    }
    result
}

async fn validate_open_file(host: &impl Host, path: &Value, signal: &AbortSignal) -> Result<(), HostError> {
    let (opened, linked) = futures_util::future::try_join(
        host.call("journal.fs.fstat", path.clone(), signal),
        host.call("journal.fs.lstat", path.clone(), signal),
    )
    .await?;
    if !flag(&opened, "file")
        || flag(&linked, "symlink")
        || opened.get("device") != linked.get("device")
        || opened.get("inode") != linked.get("inode")
    {
        return Err(io_error(
            "observation journal segment identity changed during open",
            None,
        ));
    }
    host.call("journal.fs.chmod", json!([path, 0o600]), signal).await?;
    Ok(())
}

async fn atomic(host: &impl Host, input: &Value, signal: &AbortSignal) -> Result<Value, HostError> {
    let name = field(input, "name");
    if name != &host.call("journal.fs.basename", name.clone(), signal).await? {
        return Err(type_error("atomic target name is unsafe"));
    }
    let nonce = host.call("journal.fs.uuid", Value::Null, signal).await?;
    let temporary = format!("{}.tmp-{}", string(name), string(&nonce));
    let root = input.get("root");
    let target = host.call("journal.fs.join", json!([root, name]), signal).await?;
    let source = open(host, &json!({"root": root, "name": temporary}), signal).await?;
    let written = write_sync(host, &source, input.get("content"), signal).await;
    host.call("journal.fs.close", source.clone(), signal).await?;
    written?;
    let result = commit(host, [&source, &target], flag(input, "windows"), signal).await;
    if let Err(error) = result {
        let _ = host.call("journal.fs.unlink", source, signal).await;
        return Err(wrap("observation journal cursor commit failed", error));
    }
    Ok(Value::Null)
}

async fn write_sync(
    host: &impl Host,
    source: &Value,
    content: Option<&Value>,
    signal: &AbortSignal,
) -> Result<(), HostError> {
    host.call("journal.fs.writeJson", json!([source, content]), signal)
        .await?;
    host.call("journal.fs.sync", source.clone(), signal).await?;
    Ok(())
}

async fn commit(
    host: &impl Host,
    [source, target]: [&Value; 2],
    windows: bool,
    signal: &AbortSignal,
) -> Result<(), HostError> {
    let args = json!([source, target]);
    let mut delays = RETRY_DELAYS.into_iter();
    loop {
        match host.call("journal.fs.rename", args.clone(), signal).await {
            Ok(_) => break,
            Err(error) => match delays.next() {
                Some(delay) if windows && matches!(code(&error), "EPERM" | "EACCES" | "EBUSY") => {
                    host.sleep(delay, signal).await?;
                }
                _ => return Err(error),
            },
        }
    }
    let directory = host.call("journal.fs.dirname", target.clone(), signal).await?;
    match host.call("journal.fs.syncDirectory", directory, signal).await {
        Err(error) if !windows || !matches!(code(&error), "EISDIR" | "EPERM" | "EINVAL") => Err(error),
        _ => Ok(()),
    }
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn code(error: &HostError) -> &str {
    match error {
        HostError::Callback(value) => string(field(value, "code")),
        _ => "",
    }
}

fn wrap(message: &str, error: HostError) -> HostError {
    if matches!(&error, HostError::Callback(value)
        if value.get("nodeFault").is_some() || value.get("name") == Some(&json!("NodeObservationError")))
    {
        return error;
    }
    io_error(message, Some(crate::io::bridge::callback_error(error)))
}

fn type_error(message: &str) -> HostError {
    HostError::Callback(json!({"nodeFault": "type", "message": message}))
}

fn io_error(message: &str, cause: Option<Value>) -> HostError {
    let mut fault = json!({"nodeFault": "io", "message": message});
    if let (Some(fault), Some(cause)) = (fault.as_object_mut(), cause) {
        fault.insert("cause".into(), cause);
    }
    HostError::Callback(fault)
}

fn field<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}

fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or_default()
}

fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}
