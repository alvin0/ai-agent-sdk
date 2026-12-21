use crate::io::{AbortSignal, Host, Value, bridge::callback_error};
use serde_json::json;

/// Open the model stream, let the host drain committed output, then settle accounting.
/// The pump keeps provider-owned chunks in their original representation.
pub async fn run_call(
    host: &impl Host,
    signal: &AbortSignal,
    pipe: impl AsyncFn(Value) -> Result<(), Value>,
) -> Result<(), Value> {
    let mut outcome = host.call("begin", Value::Null, signal).await.map_err(callback_error);
    if outcome.is_ok() {
        outcome = async {
            pipe(json!({ "kind": "pipe" })).await?;
            host.call("pipeResult", Value::Null, signal)
                .await
                .map_err(callback_error)
        }
        .await;
    }
    // Terminal accounting runs even after middleware failure or consumer return.
    let cleanup = AbortSignal::default();
    host.call("complete", json!({ "failed": outcome.is_err() }), &cleanup)
        .await
        .map_err(callback_error)?;
    outcome.map(|_| ())
}
