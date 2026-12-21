#![cfg(feature = "companion-mcp")]

use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, Host, HostError, Value},
        mcp::{RequestChunk, dispatch, read_request_body, request_size_fits},
    },
};
use serde_json::json;
use std::{cell::Cell, error::Error, io, rc::Rc};

#[tokio::test]
async fn preferred_body_matches_typescript_admission_and_failure_over_tokio_host() -> Result<(), Box<dyn Error>> {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp/preferred-body.json"))?;
    for case in cases {
        replay(case).await?;
    }
    Ok(())
}

async fn replay(case: Value) -> Result<(), Box<dyn Error>> {
    let chunks = case
        .get("chunks")
        .and_then(Value::as_array)
        .cloned()
        .ok_or("missing chunks")?;
    let limit = case.get("limit").and_then(Value::as_f64).ok_or("missing limit")?;
    let reads = Rc::new(Cell::new(0));
    let counter = Rc::clone(&reads);
    let host = TokioHost::new()?.with_callback("read-request-body", async move |_, _| {
        let index = counter.get();
        counter.set(index + 1);
        Ok(chunks.get(index).cloned().unwrap_or_default())
    });
    let signal = AbortController::new().signal();
    let declared = case
        .get("declared")
        .and_then(Value::as_str)
        .map(str::parse::<f64>)
        .transpose()?;
    let mut captured = String::new();
    let fits = if declared.is_none_or(|bytes| request_size_fits(bytes, limit)) {
        read_request_body(
            limit,
            async || {
                let chunk = host.call("read-request-body", Value::Null, &signal).await?;
                request_chunk(chunk)
            },
            |chunk, _| {
                captured.push_str(chunk.as_str().unwrap_or_default());
                Ok::<(), HostError>(())
            },
        )
        .await?
        .is_some()
    } else {
        false
    };
    let expected = case.get("expected").ok_or("missing TypeScript result")?;
    assert_eq!(expected.get("reads"), Some(&json!(reads.get())));
    assert_eq!(expected.get("status"), Some(&json!(if fits { 200 } else { 413 })));
    if fits {
        let request: Value = serde_json::from_str(&captured)?;
        assert_eq!(request.get("method"), Some(&json!("tools/list")));
    } else {
        let error =
            dispatch("serverHttpFailure", json!({ "response": false })).map_err(|e| io::Error::other(e.to_string()))?;
        let body = expected.get("body").and_then(Value::as_str).ok_or("missing body")?;
        assert_eq!(error, serde_json::from_str::<Value>(body)?);
    }
    Ok(())
}

fn request_chunk(chunk: Value) -> Result<RequestChunk<Value>, HostError> {
    let Some(text) = chunk.as_str() else {
        return Ok(RequestChunk::Done);
    };
    let length = u32::try_from(text.len()).map_err(|error| HostError::Other(error.to_string()))?;
    Ok(RequestChunk::Bytes {
        length: f64::from(length),
        chunk,
    })
}
