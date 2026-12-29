use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, Value},
        provider_http::{Request, run},
    },
};
use serde_json::{Map, json};
use std::{cell::RefCell, error::Error, io, rc::Rc};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

type TestResult = Result<(), Box<dyn Error>>;

fn required<'a>(record: &'a Value, name: &str) -> io::Result<&'a Value> {
    record
        .get(name)
        .ok_or_else(|| io::Error::other(format!("missing fixture field {name}")))
}

struct ResponseFixture {
    status: u64,
    headers: Map<String, Value>,
    body: String,
}

async fn serve(
    listener: TcpListener,
    response: ResponseFixture,
    expected_bytes: usize,
) -> io::Result<(String, Vec<u8>)> {
    let ResponseFixture { status, headers, body } = response;
    let (socket, _) = listener.accept().await?;
    let mut socket = BufReader::new(socket);
    let mut request_head = String::new();
    loop {
        let mut line = String::new();
        if socket.read_line(&mut line).await? == 0 || line == "\r\n" {
            break;
        }
        request_head.push_str(&line);
    }
    let mut request_body = vec![0; expected_bytes];
    socket.read_exact(&mut request_body).await?;
    let response_head = format!("HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\n", body.len());
    socket.write_all(response_head.as_bytes()).await?;
    for (name, value) in headers {
        let line = format!("{name}: {}\r\n", value.as_str().unwrap_or_default());
        socket.write_all(line.as_bytes()).await?;
    }
    socket.write_all(b"\r\n").await?;
    socket.write_all(body.as_bytes()).await?;
    Ok((request_head, request_body))
}

fn normalize_log(mut value: Value, expected: &Value) -> Value {
    if let Some(log) = value.as_object_mut() {
        let timestamp = log.remove("timestampMs");
        log.insert(
            "timestamp".into(),
            json!(timestamp.is_some_and(|time| time.as_f64().is_some())),
        );
        log.insert("id".into(), json!("string"));
        if let Some(headers) = log.get_mut("headers").and_then(Value::as_object_mut) {
            headers.retain(|key, _| {
                expected
                    .pointer("/headers")
                    .and_then(|headers| headers.get(key))
                    .is_some()
            });
        }
    }
    value
}

fn translate(input: &Value) -> Value {
    match input.get("event") {
        None => json!({"read": true}),
        Some(Value::Null) => json!({"done": true}),
        Some(event) if event.get("event").and_then(Value::as_str) == Some("end") => {
            json!({"chunk": {"type": "finish", "reason": {"kind": "stop"}}})
        }
        Some(event) => json!({"chunk": {"type": "text-delta", "index": 0, "text": event.get("data")}}),
    }
}

fn assert_error(result: Result<Value, Value>, expected: &Value) -> TestResult {
    if expected.is_null() {
        assert_eq!(result, Ok(Value::Null));
        return Ok(());
    }
    let error = result
        .err()
        .ok_or_else(|| io::Error::other("expected provider failure"))?;
    let failure = required(expected, "failure")?;
    for field in ["code", "message", "status", "requestId"] {
        assert_eq!(error.get(field), failure.get(field), "{field}");
    }
    assert_eq!(
        error.get("providerRetryAfterMs").and_then(Value::as_f64),
        failure.get("providerRetryAfterMs").and_then(Value::as_f64),
    );
    // npm rehydrates the portable error and wraps it in the public ModelError.
    let boundary_cause = json!({"name": "ModelError", "message": error.get("message")});
    assert_eq!(&boundary_cause, required(expected, "cause")?);
    if let Some(cause) = error.get("cause") {
        assert_eq!(cause.get("name"), Some(&json!("Error")));
    }
    Ok(())
}

fn fixture_host(
    endpoint: Value,
    wire: String,
    log: &Rc<RefCell<Vec<Value>>>,
) -> Result<TokioHost, ai_agent_sdk::core::io::HostError> {
    let request_log = Rc::clone(log);
    let response_log = Rc::clone(log);
    Ok(TokioHost::new()?
        .with_callback("endpoint", async move |_, _| Ok(endpoint.clone()))
        .with_callback("body", async move |_, _| Ok(json!({"encoded": wire})))
        .with_callback("requestLog", async move |value, _| {
            request_log.borrow_mut().push(value);
            Ok(Value::Null)
        })
        .with_callback("responseLog", async move |value, _| {
            response_log.borrow_mut().push(value);
            Ok(Value::Null)
        })
        .with_callback("translate", async |input, _| Ok(translate(&input))))
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_provider_http_records_over_tokio_host() -> TestResult {
    let fixtures: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-http/generation.json"
    ))?;
    for fixture in fixtures {
        replay(&fixture).await?;
    }
    Ok(())
}

async fn replay(fixture: &Value) -> TestResult {
    let input = required(fixture, "input")?;
    let output = required(fixture, "output")?;
    let status = required(input, "status")?
        .as_u64()
        .ok_or_else(|| io::Error::other("missing status"))?;
    let headers = serde_json::from_value(required(input, "headers")?.clone())?;
    let body: String = serde_json::from_value(required(input, "body")?.clone())?;
    let sent = output
        .pointer("/requests/0")
        .ok_or_else(|| io::Error::other("missing wire request"))?;
    let bytes: String = serde_json::from_value(required(sent, "body")?.clone())?;
    let sent_headers: Map<String, Value> = serde_json::from_value(required(sent, "headers")?.clone())?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let origin = format!("http://{}", listener.local_addr()?);
    let endpoint = json!({
        "url": format!("{origin}/generate"), "origin": origin,
        "logUrl": required(sent, "url")?,
    });
    let server = tokio::spawn(serve(listener, ResponseFixture { status, headers, body }, bytes.len()));
    let log = Rc::new(RefCell::new(Vec::new()));
    let host = fixture_host(endpoint, bytes.clone(), &log)?;
    let request: Request = serde_json::from_value(json!({
        "displayName": "Fixture", "provider": "fixture", "model": "fixture",
        "headers": sent_headers.iter().collect::<Vec<_>>(),
        "sensitiveHeaderNames": ["authorization", "x-fixture"],
        "logRequest": true, "logResponse": true, "requestLoggerTimeoutMs": 5000,
        "maxRequestBytes": 4096, "maxErrorBodyBytes": 4096,
        "limits": {},
    }))?;
    let mut chunks = Vec::new();
    let result = run(&host, request, &AbortSignal::default(), async |value, _| {
        chunks.push(value);
        Ok(())
    })
    .await;
    assert_error(result, required(output, "error")?)?;
    assert_eq!(json!(chunks), *required(output, "chunks")?);
    let expected = required(output, "logs")?
        .as_array()
        .ok_or_else(|| io::Error::other("missing logs"))?;
    let logs = log.take();
    assert_eq!(logs.len(), expected.len());
    for (log, expected) in logs.into_iter().zip(expected) {
        assert_eq!(&normalize_log(log, expected), expected);
    }
    assert_request(server.await??, sent_headers, bytes)
}

fn assert_request(
    (head, actual_bytes): (String, Vec<u8>),
    sent_headers: Map<String, Value>,
    bytes: String,
) -> TestResult {
    assert_eq!(actual_bytes, bytes.into_bytes());
    assert_eq!(head.lines().next(), Some("POST /generate HTTP/1.1"));
    for (name, value) in sent_headers {
        let value = value
            .as_str()
            .ok_or_else(|| io::Error::other("invalid fixture header"))?;
        assert!(head.lines().any(|line| line == format!("{name}: {value}")), "{name}");
    }
    Ok(())
}

#[cfg(feature = "provider-http-codecs")]
#[tokio::test(flavor = "current_thread")]
async fn built_in_codec_streams_without_a_translation_callback() -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let origin = format!("http://{}", listener.local_addr()?);
    let endpoint = json!({"url": format!("{origin}/generate"), "origin": origin});
    let response = ResponseFixture {
        status: 200,
        headers: Map::from_iter([("content-type".into(), json!("text/event-stream"))]),
        body: "data: {\"type\":\"response.completed\",\"response\":{}}\n\n".into(),
    };
    let server = tokio::spawn(serve(listener, response, 2));
    let host = TokioHost::new()?
        .with_callback("endpoint", async move |_, _| Ok(endpoint.clone()))
        .with_callback("body", async |_, _| Ok(json!({"encoded": "{}"})));
    let request = serde_json::from_value(json!({
        "displayName": "Responses fixture", "provider": "fixture", "model": "fixture",
        "maxRequestBytes": 4096, "maxErrorBodyBytes": 4096, "limits": {},
        "codec": {"id": "openai-responses"},
    }))?;
    let mut chunks = Vec::new();
    let result = run(&host, request, &AbortSignal::default(), async |chunk, _| {
        chunks.push(chunk);
        Ok(())
    })
    .await;
    assert_eq!(result, Ok(Value::Null));
    assert_eq!(chunks, vec![json!({"type": "finish", "reason": {"kind": "stop"}})]);
    assert_eq!(server.await??.1, b"{}");
    Ok(())
}

fn prepared_wire() -> Result<(String, Vec<String>), Box<dyn Error>> {
    use ai_agent_sdk::core::provider_http::policy::dispatch;
    let mut request_keys = vec!["options".to_owned(), "model".to_owned(), "connection".to_owned()];
    let mut body = Map::from_iter([("model".into(), json!("exact"))]);
    let selected = dispatch(
        "adapterRequest",
        &json!({"tokens":[false,true], "agentId":true, "body":true,"limits":{}, "imageTool":false}),
        &mut |_, _| Ok(Value::Null),
    )
    .map_err(|error| io::Error::other(format!("{error:?}")))?;
    let fields = selected.get("fields").ok_or("missing request fields")?;
    write_prepared_fields(fields, &mut request_keys, &mut body);
    Ok((serde_json::to_string(&body)?, request_keys))
}

fn write_prepared_fields(input: &Value, request_keys: &mut Vec<String>, body: &mut Map<String, Value>) {
    let values = [Value::Null, json!(5)];
    for (key, handle) in input.as_object().into_iter().flatten() {
        request_keys.push(key.clone());
        let value = match key.as_str() {
            "agentId" if handle == true => json!("fixture-agent"),
            "providerOptionsBody" if handle == true => json!({"mode":"fixture"}),
            _ => handle
                .as_u64()
                .and_then(|id| usize::try_from(id).ok())
                .and_then(|id| values.get(id))
                .cloned()
                .unwrap_or_default(),
        };
        if key == "providerOptionsBody" {
            body.extend(value.as_object().cloned().unwrap_or_default());
        } else {
            body.insert(key.clone(), value);
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn replays_prepared_adapter_request_and_body_reuse_over_tokio_host() -> TestResult {
    use ai_agent_sdk::core::provider_http::PreparedBody;
    use std::cell::Cell;
    let trace: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-http/prepared-adapter.json"
    ))?;
    let (wire, keys) = prepared_wire()?;
    let captured: Vec<_> = trace
        .iter()
        .filter(|entry| entry.get(0).and_then(Value::as_str) == Some("send"))
        .collect();
    assert!(trace.contains(&json!(["body", keys, true])));
    assert_eq!(captured.len(), 2);
    let builds = Rc::new(Cell::new(0));
    let cache = PreparedBody::default();
    for expected in captured {
        let sent = send_prepared(cache.clone(), Rc::clone(&builds), wire.clone()).await?;
        assert_eq!(Some(&json!(String::from_utf8(sent)?)), expected.get(1));
    }
    assert_eq!(builds.get(), 1);
    Ok(())
}

async fn send_prepared(
    cache: ai_agent_sdk::core::provider_http::PreparedBody,
    builds: Rc<std::cell::Cell<usize>>,
    wire: String,
) -> Result<Vec<u8>, Box<dyn Error>> {
    use ai_agent_sdk::core::provider_http::run_prepared;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let origin = format!("http://{}", listener.local_addr()?);
    let endpoint = json!({"url": format!("{origin}/generate"), "origin": origin});
    let response = ResponseFixture {
        status: 200,
        headers: Map::from_iter([("content-type".into(), json!("text/event-stream"))]),
        body: "event: end\ndata: complete\n\n".into(),
    };
    let server = tokio::spawn(serve(listener, response, wire.len()));
    let host = TokioHost::new()?
        .with_callback("endpoint", async move |_, _| Ok(endpoint.clone()))
        .with_callback("body", async move |_, _| {
            builds.set(builds.get() + 1);
            Ok(json!({"encoded": wire}))
        })
        .with_callback("translate", async |input, _| Ok(translate(&input)));
    let request = serde_json::from_value(json!({
        "displayName": "Prepared parity", "provider": "fixture", "model": "exact",
        "maxRequestBytes": 4096, "maxErrorBodyBytes": 4096, "limits": {},
    }))?;
    let mut chunks = Vec::new();
    let result = run_prepared(
        &host,
        (request, Some(cache)),
        &AbortSignal::default(),
        async |chunk, _| {
            chunks.push(chunk);
            Ok(())
        },
    )
    .await;
    assert_eq!(result, Ok(Value::Null));
    assert_eq!(chunks, vec![json!({"type": "finish", "reason": {"kind": "stop"}})]);
    Ok(server.await??.1)
}

#[path = "provider_http/js_glue.rs"]
mod js_glue;
