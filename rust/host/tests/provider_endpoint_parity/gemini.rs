use super::{AbortSignal, TcpListener, TestResult, Value, dispatch, field, json, policy_error, provider_http, text};
use ai_agent_sdk::core::io::HostError;
use std::{cell::RefCell, io, rc::Rc};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

#[tokio::test(flavor = "current_thread")]
async fn gemini_embedding_round_trip_matches_typescript() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../tests/fixtures/parity/provider-gemini/provider.json"
    ))?;
    let batch = field(&fixture, "/batch")?.clone();
    let wire = dispatch(
        "gemini.embeddingRequest",
        &json!({"batch": batch, "model": fixture.get("embeddingModel")}),
        &mut |_, _| Ok(Value::Null),
    )
    .map_err(policy_error)?;
    let path = text(&wire, "/path")?;
    let encoded = field(&wire, "/body")?.to_string();
    let expected = field(&fixture, "/request")?.to_string();
    assert_eq!(encoded, expected);

    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let response = field(&fixture, "/received/payload")?.to_string();
    let request_id = text(&fixture, "/received/providerRequestId")?.to_owned();
    let result = Rc::new(RefCell::new(Value::Null));
    let output = Rc::clone(&result);
    let profile = field(&fixture, "/profile")?.clone();
    let host = super::request_host(&listener, path, &encoded)?.with_callback("decodeJson", async move |payload, _| {
        let response = gemini_policy(
            "gemini.embeddingResponse",
            json!({"batch": batch, "received": {
                "payload": payload.get("body"), "providerRequestId": payload.get("providerRequestId"),
            }}),
        )?;
        let done = gemini_policy(
            "gemini.embeddingNormalize",
            json!({"profile": profile, "result": response}),
        )?;
        *output.borrow_mut() = done;
        Ok(Value::Null)
    });
    let server = tokio::spawn(serve(listener, encoded.len(), response, request_id));
    let plan = serde_json::from_value(json!({
        "displayName": "Gemini", "provider": "gemini", "model": field(&fixture, "/batch/model")?,
        "headers": [["content-type", "application/json"], ["accept", "application/json"]],
        "json": true, "requestTimeoutMs": 5000, "maxRequestBytes": 4096, "maxErrorBodyBytes": 4096, "limits": {},
    }))?;
    provider_http::run(&host, plan, &AbortSignal::default(), async |_, _| Ok(()))
        .await
        .map_err(super::value_error)?;
    let (head, body) = server.await??;
    assert_eq!(head, format!("POST {path} HTTP/1.1"));
    assert_eq!(body, expected.as_bytes());
    assert_eq!(&*result.borrow(), field(&fixture, "/response")?);
    Ok(())
}

fn gemini_policy(operation: &str, input: Value) -> Result<Value, HostError> {
    dispatch(operation, &input, &mut |_, _| Ok(Value::Null)).map_err(|error| HostError::Other(format!("{error:?}")))
}

async fn serve(
    listener: TcpListener,
    size: usize,
    response: String,
    request_id: String,
) -> io::Result<(String, Vec<u8>)> {
    let (socket, _) = listener.accept().await?;
    let mut socket = BufReader::new(socket);
    let mut head = String::new();
    socket.read_line(&mut head).await?;
    super::read_headers(&mut socket).await?;
    let mut body = vec![0; size];
    socket.read_exact(&mut body).await?;
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nX-Request-Id: {}\r\n\r\n{}",
        response.len(),
        request_id,
        response,
    );
    socket.write_all(reply.as_bytes()).await?;
    Ok((head.trim_end().to_owned(), body))
}
