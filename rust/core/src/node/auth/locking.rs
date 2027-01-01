//! The writer deadline interrupts queueing and retry delays. An outstanding exclusive
//! open can still create a sidecar, so its result has to be drained before returning.
use super::{
    AbortController, AbortSignal, Host, LOCK_TIMEOUT, PolicyResult, Value, call, callback_error, fault, field, invalid,
};
use futures_util::future::{Either, select};
use std::pin::pin;

async fn before_open(host: &impl Host, location: &Value, signal: &AbortSignal) -> PolicyResult {
    call(host, "node.auth.wait_writer", location.clone(), signal).await?;
    call(host, "node.auth.prepare", location.clone(), signal).await
}

async fn retry(host: &impl Host, location: &Value, signal: &AbortSignal) -> PolicyResult {
    if call(host, "node.auth.lock_symlink", location.clone(), signal).await? == true {
        return Err(invalid("Codex credential path must not be a symbolic link"));
    }
    host.sleep(10, signal).await.map_err(callback_error)?;
    Ok(Value::Null)
}

async fn release(host: &impl Host, lease: Value) {
    let cleanup = AbortController::new();
    let _ = call(host, "node.auth.unlock", lease, &cleanup.signal()).await;
}

async fn deadline(host: &impl Host, signal: &AbortSignal) -> Value {
    match host.sleep(LOCK_TIMEOUT, signal).await {
        Ok(()) => fault(
            "CODEX_CREDENTIAL_LOCK_TIMEOUT",
            "Codex credential writer lock did not become available",
        ),
        Err(error) => callback_error(error),
    }
}

async fn acquire(host: &impl Host, input: &Value, signal: &AbortSignal) -> PolicyResult {
    let location = field(input, "location");
    let windows = field(input, "windows") == true;
    let mut timer = pin!(deadline(host, signal));
    match select(pin!(before_open(host, location, signal)), timer.as_mut()).await {
        Either::Right((error, _)) => return Err(error),
        Either::Left((result, _)) => {
            result?;
        }
    }
    let mut pending = 0;
    loop {
        let open = pin!(call(host, "node.auth.lock", location.clone(), signal));
        let result = match select(open, timer.as_mut()).await {
            Either::Left((result, _)) => result,
            Either::Right((error, opening)) => {
                if let Ok(lease) = opening.await {
                    release(host, lease).await;
                }
                return Err(error);
            }
        };
        match result {
            Ok(lease) => return Ok(lease),
            Err(error) if field(&error, "code") == "EEXIST" => {}
            Err(error) if field(&error, "code") == "EPERM" && windows && pending < 3 => pending += 1,
            Err(error) => return Err(error),
        }
        match select(pin!(retry(host, location, signal)), timer.as_mut()).await {
            Either::Right((error, _)) => return Err(error),
            Either::Left((result, _)) => {
                result?;
            }
        }
    }
}

pub(super) async fn with_lock(
    host: &impl Host,
    input: &Value,
    signal: &AbortSignal,
    transaction: impl AsyncFnOnce() -> PolicyResult,
) -> PolicyResult {
    let lease = acquire(host, input, signal).await?;
    let result = transaction().await;
    release(host, lease).await;
    result
}
