use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, Value},
        provider_http::{self, policy::dispatch},
        provider_openai::embedding,
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, io, rc::Rc};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

type TestResult = Result<(), Box<dyn Error>>;

#[path = "provider_endpoint_parity/auth_glue.rs"]
mod auth_glue;
#[path = "provider_endpoint_parity/embedding_catalog.rs"]
mod embedding_catalog;
#[path = "provider_endpoint_parity/gemini.rs"]
mod gemini;
#[path = "provider_endpoint_parity/raw.rs"]
mod raw;

fn field<'a>(value: &'a Value, pointer: &str) -> io::Result<&'a Value> {
    value
        .pointer(pointer)
        .ok_or_else(|| io::Error::other(format!("missing fixture field {pointer}")))
}

fn text<'a>(value: &'a Value, pointer: &str) -> io::Result<&'a str> {
    field(value, pointer)?
        .as_str()
        .ok_or_else(|| io::Error::other(format!("expected string at {pointer}")))
}

fn value_error(error: Value) -> io::Error {
    io::Error::other(error.to_string())
}

fn policy_error(error: ai_agent_sdk::core::provider_http::policy::Fault) -> io::Error {
    io::Error::other(format!("{error:?}"))
}

#[tokio::test(flavor = "current_thread")]
async fn openai_embedding_bytes_and_result_match_typescript() -> TestResult {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/provider-openai/wire.json"))?;
    let batch = field(&fixture, "/batch")?;
    let mut input = batch.clone();
    if let Some(input) = input.as_object_mut() {
        input.insert("supportsDimensions".into(), json!(true));
    }
    let wire = embedding::body(&input).map_err(policy_error)?;
    let path = text(&wire, "/path")?;
    let response = field(&fixture, "/response")?.to_string();
    let expected_body = text(&fixture, "/requests/0/body")?;
    let encoded = text(&wire, "/encoded")?;
    assert_eq!(encoded, expected_body);
    assert!(text(&fixture, "/requests/0/url")?.ends_with(path));
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let host = request_host(&listener, "/v1/embeddings", encoded)?;
    let batch = batch.clone();
    let result = Rc::new(RefCell::new(Value::Null));
    let output = Rc::clone(&result);
    let host = host.with_callback("decodeJson", async move |payload, _| {
        *output.borrow_mut() = embedding::batch_response(&batch, &payload)
            .map_err(|error| ai_agent_sdk::core::io::HostError::Other(format!("{error:?}")))?;
        Ok(Value::Null)
    });
    let server = tokio::spawn(serve(listener, response, "application/json", encoded.len()));
    let request = serde_json::from_value(json!({
        "displayName": "OpenAI", "provider": "openai", "model": "text-embedding-3-small",
        "headers": [["content-type", "application/json"], ["accept", "application/json"]],
        "json": true, "requestTimeoutMs": 5000, "maxRequestBytes": 4096, "maxErrorBodyBytes": 4096, "limits": {}
    }))?;
    provider_http::run(&host, request, &AbortSignal::default(), async |_, _| Ok(()))
        .await
        .map_err(value_error)?;
    let (line, body) = server.await??;
    assert_eq!(line, "POST /v1/embeddings HTTP/1.1");
    assert_eq!(body, expected_body.as_bytes());
    assert_eq!(&*result.borrow(), field(&fixture, "/result")?);
    Ok(())
}

#[cfg(feature = "provider-http-codecs")]
#[tokio::test(flavor = "current_thread")]
async fn codex_stream_and_tool_rounds_match_typescript() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/provider-codex/wire.json"))?;
    let plan = dispatch("codex.adapter", &Value::Null, &mut |effect, field| {
        assert_eq!(effect, "option");
        Ok(if field == "promptCacheKey" {
            json!("p3-codex-parity")
        } else {
            Value::Null
        })
    })
    .map_err(policy_error)?;
    let dialect = ai_agent_sdk::core::provider_codex::response_dialect(field(&plan, "/dialect")?);
    for (index, request) in codex_requests()?.into_iter().enumerate() {
        let response = text(&fixture, &format!("/responses/{index}"))?;
        let expected = text(&fixture, &format!("/requests/{index}/body"))?;
        let wire = ai_agent_sdk::core::wire::responses::serialize(&request, &dialect)?;
        let encoded = ai_agent_sdk::core::wire::responses::stringify(&wire);
        assert_eq!(encoded, expected, "Codex round {index}");
        let chunks = codex_round(
            response,
            &encoded,
            request.options.tools.as_ref().map(|tools| json!(tools)),
        )
        .await?;
        if index == 0 {
            let stringify = ai_agent_sdk::core::wire::responses::stringify;
            assert_eq!(stringify(&json!(chunks)), stringify(field(&fixture, "/chunks")?));
        } else if index == 1 {
            let arguments = chunks
                .iter()
                .find_map(|chunk| chunk.pointer("/block/arguments"))
                .and_then(Value::as_str)
                .ok_or_else(|| io::Error::other("missing tool arguments"))?;
            assert_eq!(serde_json::from_str::<Value>(arguments)?, *field(&fixture, "/calls/0")?);
        } else {
            assert!(chunks.iter().any(|chunk| chunk.get("text") == fixture.get("text")));
        }
    }
    Ok(())
}

#[cfg(feature = "provider-http-codecs")]
fn codex_requests() -> io::Result<Vec<ai_agent_sdk::core::model::ProtocolRequest>> {
    // Protocol inputs reconstructed from the three archived requests.
    let values: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-codex/round-inputs.json"
    ))
    .map_err(io::Error::other)?;
    values
        .into_iter()
        .map(|options| serde_json::from_value(json!({ "options": options })).map_err(io::Error::other))
        .collect()
}

#[cfg(feature = "provider-http-codecs")]
async fn codex_round(sse: &str, encoded: &str, tools: Option<Value>) -> Result<Vec<Value>, Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let path = "/backend-api/codex/responses";
    let host = request_host(&listener, path, encoded)?;
    let server = tokio::spawn(serve(listener, sse.to_owned(), "text/event-stream", encoded.len()));
    let request = serde_json::from_value(json!({
        "displayName": "Codex", "provider": "codex", "model": "gpt-6-luna",
        "headers": [["accept", "text/event-stream"]], "maxRequestBytes": 32768,
        "maxErrorBodyBytes": 4096, "requestTimeoutMs": 5000, "limits": {},
        "codec": { "id": "openai-responses", "options": { "tools": tools } }
    }))?;
    let mut chunks = Vec::new();
    provider_http::run(&host, request, &AbortSignal::default(), async |chunk, _| {
        chunks.push(chunk);
        Ok(())
    })
    .await
    .map_err(value_error)?;
    let (line, body) = server.await??;
    assert_eq!(line, format!("POST {path} HTTP/1.1"));
    assert_eq!(body, encoded.as_bytes());
    Ok(chunks)
}

#[tokio::test(flavor = "current_thread")]
async fn codex_catalog_rejects_redirects_over_tokio() -> TestResult {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/models?client_version=1.0.0", listener.local_addr()?);
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await?;
        let mut socket = BufReader::new(socket);
        read_headers(&mut socket).await?;
        socket
            .write_all(b"HTTP/1.1 302 Found\r\nLocation: /elsewhere\r\nContent-Length: 0\r\n\r\n")
            .await
    });
    let exchange: ai_agent_sdk::core::provider_codex::http::Exchange = serde_json::from_value(json!({
        "url": url, "mode": "catalog", "what": "model catalog", "timeoutMs": 5000,
    }))?;
    let outcome = exchange.run(&TokioHost::new()?, &AbortSignal::default()).await;
    assert_eq!(
        outcome.as_ref().err().and_then(|error| error.get("message")),
        Some(&json!("Codex model catalog rejected a redirect before following it")),
    );
    server.await??;
    Ok(())
}

fn request_host(listener: &TcpListener, path: &str, encoded: &str) -> Result<TokioHost, Box<dyn Error>> {
    let origin = format!("http://{}", listener.local_addr()?);
    let endpoint = json!({ "url": format!("{origin}{path}"), "origin": origin });
    let body = json!({ "encoded": encoded });
    Ok(TokioHost::new()?
        .with_callback("endpoint", async move |_, _| Ok(endpoint.clone()))
        .with_callback("body", async move |_, _| Ok(body.clone())))
}

async fn serve(
    listener: TcpListener,
    response: String,
    media: &'static str,
    size: usize,
) -> io::Result<(String, Vec<u8>)> {
    let (socket, _) = listener.accept().await?;
    let mut socket = BufReader::new(socket);
    let mut head = String::new();
    socket.read_line(&mut head).await?;
    read_headers(&mut socket).await?;
    let mut body = vec![0; size];
    socket.read_exact(&mut body).await?;
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: {media}\r\n\
         X-Request-Id: embedding-parity\r\n\r\n{response}",
        response.len()
    );
    socket.write_all(reply.as_bytes()).await?;
    Ok((head.trim_end().to_owned(), body))
}

async fn read_headers(socket: &mut BufReader<TcpStream>) -> io::Result<()> {
    loop {
        let mut header = String::new();
        if socket.read_line(&mut header).await? == 0 || header == "\r\n" {
            break;
        }
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn codex_standalone_outcomes_and_requests_match_typescript() -> TestResult {
    use ai_agent_sdk::core::provider_codex::Endpoint;

    let records: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-codex/standalone.json"
    ))?;
    for record in records {
        let path = text(&record, "/requests/0/url")?
            .strip_prefix("https://fixture.invalid")
            .ok_or_else(|| io::Error::other("standalone fixture URL"))?;
        let expected = field(&record, "/result")?;
        let image = field(&record, "/image")? == true;
        let body = if image {
            dispatch(
                "codex.imageBody",
                &json!(["Draw a circle.", "fixture-image-model", [], [], []]),
                &mut |_, _| Ok(Value::Null),
            )
            .map_err(policy_error)?
        } else {
            Value::Null
        };
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let response = text(&record, "/response")?.to_owned();
        let status = field(&record, "/status")?
            .as_u64()
            .ok_or_else(|| io::Error::other("status"))?;
        let bytes = body.as_str().map_or(0, str::len);
        let url = format!("http://{}{}", listener.local_addr()?, path);
        let server = tokio::spawn(serve_standalone(listener, response, status, bytes));
        let host = TokioHost::new()?
            .with_callback("auth", async |_, _| Ok(json!([["authorization", "Bearer fixture"]])))
            .with_callback("responseMeta", async |_, _| Ok(json!({})))
            .with_callback("cancel", async |_, _| Ok(Value::Null));
        let endpoint: Endpoint = serde_json::from_value(json!({
            "image": image, "url": url, "body": body,
            "timeoutMs": 1000, "maxBytes": 4096, "maxChunks": 128,
        }))?;
        let actual = standalone_outcome(endpoint.run(&host, &AbortSignal::default()).await, image)?;
        assert_eq!(&actual, expected);
        let (head, bytes) = server.await??;
        assert_eq!(
            head,
            format!("{} {} HTTP/1.1", text(&record, "/requests/0/method")?, path)
        );
        let expected_bytes = field(&record, "/requests/0/body")?
            .as_str()
            .unwrap_or_default()
            .as_bytes();
        assert_eq!(bytes, expected_bytes);
    }
    Ok(())
}

fn standalone_outcome(result: Result<Value, Value>, image: bool) -> Result<Value, Box<dyn Error>> {
    match result {
        Ok(value) if image => Ok(value),
        Ok(value) => {
            let mut usage = dispatch("codex.usageBody", &value, &mut |_, _| Ok(json!("2026-01-01T00:00:00Z")))
                .map_err(policy_error)?;
            if let Some(fields) = usage.as_object_mut() {
                fields.remove("observedAt");
            }
            Ok(usage)
        }
        Err(error) => Ok(json!({
            "name": error.get("type"), "code": error.get("code"),
            "message": error.get("message"), "status": error.get("status"),
        })),
    }
}

async fn serve_standalone(
    listener: TcpListener,
    response: String,
    status: u64,
    size: usize,
) -> io::Result<(String, Vec<u8>)> {
    let (socket, _) = listener.accept().await?;
    let mut socket = BufReader::new(socket);
    let mut head = String::new();
    socket.read_line(&mut head).await?;
    read_headers(&mut socket).await?;
    let mut body = vec![0; size];
    socket.read_exact(&mut body).await?;
    let reply = format!(
        "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n{response}",
        response.len()
    );
    socket.write_all(reply.as_bytes()).await?;
    Ok((head.trim_end().to_owned(), body))
}

#[cfg(feature = "provider-http-codecs")]
#[tokio::test(flavor = "current_thread")]
async fn configured_generation_wire_matches_typescript() -> TestResult {
    use ai_agent_sdk::core::{model::ProtocolRequest, wire::responses};

    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-http/connection.json"
    ))?;
    let request: ProtocolRequest = serde_json::from_value(json!({
        "options": { "provider": "fixture", "model": "gpt-6-luna", "messages": [] },
        "maxTokens": field(&fixture, "/models/0/defaultMaxTokens")?,
    }))?;
    let encoded = responses::stringify(&responses::serialize(&request, &responses::default_dialect())?);
    let mut chunks = Vec::new();
    let prepared = provider_http::PreparedBody::default();
    let serializations = Rc::new(std::cell::Cell::new(0));
    for (attempt, wire) in field(&fixture, "/wire")?
        .as_array()
        .ok_or_else(|| io::Error::other("wire recording"))?
        .iter()
        .enumerate()
    {
        let path = text(wire, "/0")?
            .strip_prefix("https://fixture.invalid")
            .ok_or_else(|| io::Error::other("fixture URL"))?;
        assert_eq!(encoded, text(wire, "/3")?);
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let body = json!({ "encoded": encoded });
        let count = Rc::clone(&serializations);
        let host = request_host(&listener, path, &encoded)?.with_callback("body", async move |_, _| {
            count.set(count.get() + 1);
            Ok(body.clone())
        });
        let sse = "data: {\"type\":\"response.completed\",\"response\":{}}\n\n";
        let server = tokio::spawn(serve(listener, sse.into(), "text/event-stream", encoded.len()));
        let plan = serde_json::from_value(json!({
            "displayName": "Fixture", "provider": "fixture", "model": "gpt-6-luna",
            "headers": [["authorization", text(wire, "/1")?], ["x-layer", text(wire, "/2")?]],
            "limits": {}, "maxRequestBytes": 4096, "maxErrorBodyBytes": 4096,
            "codec": { "id": "openai-responses" },
        }))?;
        let body = if attempt < 2 {
            prepared.clone()
        } else {
            provider_http::PreparedBody::default()
        };
        provider_http::run_prepared(&host, (plan, Some(body)), &AbortSignal::default(), async |chunk, _| {
            chunks.push(chunk);
            Ok(())
        })
        .await
        .map_err(value_error)?;
        let (head, body) = server.await??;
        assert_eq!(head, format!("POST {path} HTTP/1.1"));
        assert_eq!(body, encoded.as_bytes());
    }
    assert_eq!(&json!(chunks), field(&fixture, "/chunks")?);
    let trace = field(&fixture, "/trace")?.as_array().into_iter().flatten();
    assert_eq!(
        serializations.get(),
        trace.filter(|event| *event == "serialize").count()
    );
    Ok(())
}
