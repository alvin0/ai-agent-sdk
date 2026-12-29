use super::{input::Retry, invalid, output::fault};
use crate::embedding::engine::{Cancellation, EmbeddingError, ProviderError, Recovery, RetryPolicy};
use crate::js_json_utf16;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Packet {
    batch: String,
    succeeded: bool,
    cancelled: bool,
    failure: Option<Failure>,
    interrupted: bool,
}

#[derive(Deserialize)]
struct Failure {
    policy: Retry,
    code: String,
    attempt: u32,
    requested: Option<f64>,
    draw: Option<f64>,
}

pub(super) fn recover(text: &str) -> String {
    let value = decode(text).unwrap_or_else(|error| json!({"fault":fault(&error)}));
    js_json_utf16::decode(value.to_string())
}

fn decode(text: &str) -> Result<Value, EmbeddingError> {
    let p: Packet = js_json_utf16::from_host(text).map_err(|_| invalid())?;
    if p.interrupted {
        return Err(EmbeddingError::Cancelled(Cancellation::Wait(Vec::new())));
    }
    let Some(f) = p.failure else {
        RetryPolicy::admit(&p.batch, p.succeeded, p.cancelled)?;
        return Ok(json!({"send":true}));
    };
    let policy = RetryPolicy::from(f.policy);
    let mut failure = ProviderError::new(f.code, "");
    failure.retry_after_ms = f.requested;
    let output = match policy.recover(&mut failure, f.attempt, p.cancelled) {
        Recovery::Stop => json!({"retryable":failure.retryable}),
        Recovery::Wait(delay) => json!({"delay":delay}),
        Recovery::Sample => match f.draw {
            None => json!({"draw":true}),
            Some(draw) => {
                let delay = policy
                    .backoff
                    .delay(f64::from(f.attempt), draw)
                    .map_err(|_| invalid())?;
                json!({"delay":delay})
            }
        },
    };
    Ok(output)
}
