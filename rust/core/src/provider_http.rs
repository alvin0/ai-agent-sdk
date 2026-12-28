//! Provider HTTP request lifecycle shared by the SDK bindings and Cargo hosts.

mod auxiliary;
#[cfg(any(test, feature = "js-glue"))]
pub(crate) mod bounded_body;
mod configured;
#[cfg(feature = "js-glue")]
pub(crate) mod copilot;

pub use auxiliary::run_operation;
mod decode;
pub(crate) mod failure;
mod idle;
mod logs;
mod plan;
pub mod policy;
mod session;
#[cfg(any(feature = "js-glue", all(test, feature = "wire-responses")))]
pub(crate) mod stream;
#[cfg(any(feature = "js-glue", all(test, feature = "wire-responses")))]
pub use stream::Feed;
pub(crate) mod taxonomy;

use crate::{
    http::SseLimits,
    io::{
        AbortSignal, Host, HostError,
        bridge::{BridgeHost, BridgeTask, SyncEffects},
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    future::{Future, poll_fn},
    rc::Rc,
    task::Poll,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    display_name: String,
    provider: String,
    model: String,
    #[serde(default)]
    headers: Vec<(String, String)>,
    #[serde(default)]
    sensitive_header_names: Vec<String>,
    #[serde(default)]
    log_request: bool,
    #[serde(default)]
    log_response: bool,
    #[serde(default)]
    admission: bool,
    #[serde(default)]
    batch_emits: bool,
    #[serde(default)]
    host_request_log_body: bool,
    #[serde(default)]
    error_code: bool,
    request_timeout_ms: Option<u64>,
    request_logger_timeout_ms: Option<u64>,
    max_request_bytes: usize,
    max_error_body_bytes: usize,
    limits: SseLimits,
    #[serde(default)]
    json: bool,
    #[serde(default)]
    raw: bool,
    codec: Option<decode::Codec>,
}

enum Emission {
    Chunk(Value),
    Batch(Vec<Value>),
}

/// Exact encoded body shared by the attempts of one prepared call.
#[derive(Clone, Default)]
pub struct PreparedBody(Rc<RefCell<Option<session::WireBody>>>);

async fn run_bridge(
    host: &BridgeHost,
    request: impl Into<Rc<Request>>,
    signal: &AbortSignal,
    body: Option<PreparedBody>,
) -> Result<Value, Value> {
    session::Session::new(host, request, body)
        .run(signal, async |emission, signal| match emission {
            Emission::Chunk(value) => host.emit(value, signal).await,
            Emission::Batch(values) => host.emit_batch(values, signal).await,
        })
        .await
}

/// Run one POST through the host, waiting on each chunk consumer before continuing.
/// The host supplies `body`, `endpoint` and optional observation/admission effects.
/// A custom streaming protocol also supplies `translate`, a pull channel.
pub async fn run(
    host: &impl Host,
    request: Request,
    signal: &AbortSignal,
    emit: impl AsyncFnMut(Value, &AbortSignal) -> Result<(), HostError>,
) -> Result<Value, Value> {
    run_prepared(host, (request, None), signal, emit).await
}

/// Dispatch an attempt with the optional encoded body of a prepared call.
pub async fn run_prepared(
    host: &impl Host,
    (request, body): (Request, Option<PreparedBody>),
    signal: &AbortSignal,
    mut emit: impl AsyncFnMut(Value, &AbortSignal) -> Result<(), HostError>,
) -> Result<Value, Value> {
    session::Session::new(host, request, body)
        .run(signal, async |emission, signal| {
            match emission {
                Emission::Chunk(value) => emit(value, signal).await?,
                Emission::Batch(values) => {
                    for value in values {
                        emit(value, signal).await?;
                    }
                }
            }
            Ok(())
        })
        .await
}

pub fn task(input: &str, sync: SyncEffects) -> serde_json::Result<BridgeTask> {
    task_with_body(input, sync, None)
}

pub fn task_with_body(input: &str, sync: SyncEffects, body: Option<PreparedBody>) -> serde_json::Result<BridgeTask> {
    let input: Value = crate::js_json_utf16::from_host(input)?;
    if let Some(operation) = input.get("auxiliary").cloned() {
        return Ok(BridgeTask::new(sync, |host, signal| {
            auxiliary::run(host, signal, operation)
        }));
    }
    if input.get("setup") == Some(&Value::Bool(true)) {
        return Ok(BridgeTask::new(sync, |host, signal| async move {
            let plan = signal
                .race(host.call("setup", Value::Null, &signal))
                .await
                .map_err(setup_error)?;
            let request = plan::decode(plan).map_err(|error| failure::error("INVALID_REQUEST", error.to_string()))?;
            run_bridge(&host, request, &signal, body).await
        }));
    }
    let request = plan::decode(input)?;
    Ok(BridgeTask::new(sync, |host, signal| async move {
        run_bridge(&host, request, &signal, body).await
    }))
}

pub(crate) fn setup_error(error: HostError) -> Value {
    match error {
        HostError::Callback(cause) | HostError::Aborted(cause) => cause,
        error => json!({ "message": error.to_string() }),
    }
}

pub(crate) async fn race<A, B>(first: impl Future<Output = A>, second: impl Future<Output = B>) -> Result<A, B> {
    let mut first = std::pin::pin!(first);
    let mut second = std::pin::pin!(second);
    poll_fn(|cx| {
        if let Poll::Ready(value) = first.as_mut().poll(cx) {
            return Poll::Ready(Ok(value));
        }
        second.as_mut().poll(cx).map(Err)
    })
    .await
}

fn limit_error(name: &str, limit: usize, unit: &str) -> Value {
    failure::error("TRANSPORT", format!("{name} response exceeds the {limit}-{unit} limit"))
}

pub(crate) fn put(value: &mut Value, key: &str, field: Value) {
    if let Some(object) = value.as_object_mut() {
        object.insert(key.to_owned(), field);
    }
}
