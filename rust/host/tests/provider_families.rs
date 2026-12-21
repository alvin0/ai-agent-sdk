use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, Value},
        provider_antigravity, provider_http,
    },
};
use serde_json::json;
use std::{collections::VecDeque, error::Error, io};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

type TestResult = Result<(), Box<dyn Error>>;

fn field<'a>(value: &'a Value, pointer: &str) -> io::Result<&'a Value> {
    value
        .pointer(pointer)
        .ok_or_else(|| io::Error::other(format!("missing fixture field {pointer}")))
}

fn text<'a>(value: &'a Value, pointer: &str) -> io::Result<&'a str> {
    field(value, pointer)?
        .as_str()
        .ok_or_else(|| io::Error::other(format!("invalid fixture text {pointer}")))
}

fn normalize_json_numbers(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(normalize_json_numbers),
        Value::Object(fields) => fields.values_mut().for_each(normalize_json_numbers),
        Value::Number(number) => {
            if let Some(normalized) = number.as_f64().and_then(serde_json::Number::from_f64) {
                *number = normalized;
            }
        }
        _ => {}
    }
}

fn compare_chunks(chunks: Vec<Value>, expected: &Value) {
    // JavaScript has one number type for both integral and fractional JSON tokens.
    let mut actual = Value::Array(chunks);
    let mut expected = expected.clone();
    normalize_json_numbers(&mut actual);
    normalize_json_numbers(&mut expected);
    assert_eq!(actual, expected);
}

fn policy(operation: &str, input: &Value) -> io::Result<Value> {
    provider_http::policy::dispatch(operation, input, &mut |_, payload| {
        let id = payload.as_str().unwrap_or_default();
        Ok(input
            .as_array()
            .into_iter()
            .flatten()
            .find(|entry| entry.get(0).and_then(Value::as_str) == Some(id))
            .and_then(|entry| entry.get(1))
            .and_then(Value::as_u64)
            .map_or(Value::Null, |budget| {
                let digits = budget.to_string();
                if let Some((left, right)) = digits.split_at_checked(digits.len().saturating_sub(3))
                    && !left.is_empty()
                {
                    return json!(format!("{left},{right}"));
                }
                json!(digits)
            }))
    })
    .map_err(|error| io::Error::other(format!("{error:?}")))
}

#[test]
fn replays_anthropic_reasoning_policy() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-anthropic/provider.json"
    ))?;
    let budgets = field(&fixture, "/budgets")?
        .as_object()
        .ok_or_else(|| io::Error::other("missing budgets"))?;
    let budgets: Vec<_> = budgets.iter().map(|(key, value)| json!([key, value])).collect();
    assert_eq!(
        policy("anthropic.reasoning", &json!(budgets))?,
        *field(&fixture, "/reasoning")?
    );
    Ok(())
}

#[test]
fn replays_gemini_embedding_request_and_response() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-gemini/provider.json"
    ))?;
    let batch = field(&fixture, "/batch")?;
    let request = policy(
        "gemini.embeddingRequest",
        &json!({ "batch": batch, "model": fixture.get("embeddingModel") }),
    )?;
    assert_eq!(field(&request, "/body")?, field(&fixture, "/request")?);
    let result = policy(
        "gemini.embeddingResponse",
        &json!({ "batch": batch, "received": fixture.get("received") }),
    )?;
    let normalized = policy(
        "gemini.embeddingNormalize",
        &json!({ "profile": fixture.get("profile"), "result": result }),
    )?;
    assert_eq!(normalized, *field(&fixture, "/response")?);
    Ok(())
}

fn antigravity() -> serde_json::Result<Value> {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-antigravity/provider.json"
    ))
}

#[tokio::test(flavor = "current_thread")]
async fn replays_antigravity_wire_request_and_stream() -> TestResult {
    let fixture = antigravity()?;
    assert_eq!(
        policy("antigravity.serialize", field(&fixture, "/request")?)?,
        *field(&fixture, "/body")?
    );
    let mut events: VecDeque<Value> = serde_json::from_value(field(&fixture, "/events")?.clone())?;
    let mut translator = provider_antigravity::Translator::default();
    let host = TokioHost::new()?;
    let mut chunks = Vec::new();
    while let Some(event) = events.pop_front() {
        translator
            .event(&event.to_string(), &host, &mut chunks)
            .map_err(|error| io::Error::other(format!("{error:?}")))?;
    }
    translator
        .finish(&mut chunks)
        .map_err(|error| io::Error::other(format!("{error:?}")))?;
    compare_chunks(chunks, field(&fixture, "/chunks")?);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_antigravity_project_discovery_over_http() -> TestResult {
    let fixture = antigravity()?;
    let body = field(&fixture, "/project/requests/0/body")?.to_string();
    let response = field(&fixture, "/project/response")?.to_string();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base_url = format!("http://{}", listener.local_addr()?);
    let server = tokio::spawn(serve(listener, response, "application/json"));
    let host = TokioHost::new()?;
    let result = provider_antigravity::run(&host, &AbortSignal::default(), &json!({
        "operation": "antigravity.project", "accessToken": "fixture",
        "options": { "baseUrl": base_url, "allowInsecureHttp": true, "projectId": "hint", "requestTimeoutMs": 5000 },
    })).await.map_err(|error| io::Error::other(error.to_string()))?;
    assert_eq!(result, *field(&fixture, "/project/value")?);
    let (line, headers, actual) = server.await??;
    assert_eq!(
        line.split_ascii_whitespace().nth(1),
        Some(text(&fixture, "/project/requests/0/url")?)
    );
    assert!(headers.contains(text(&fixture, "/project/requests/0/authorization")?));
    assert_eq!(actual, body.as_bytes());
    Ok(())
}

async fn serve(listener: TcpListener, response: String, media_type: &str) -> io::Result<(String, String, Vec<u8>)> {
    let (socket, _) = listener.accept().await?;
    let mut socket = BufReader::new(socket);
    let mut line = String::new();
    socket.read_line(&mut line).await?;
    let mut headers = String::new();
    loop {
        let mut header = String::new();
        if socket.read_line(&mut header).await? == 0 || header == "\r\n" {
            break;
        }
        headers.push_str(&header);
    }
    let size: usize = headers
        .lines()
        .filter_map(|header| header.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, size)| size.trim().parse().ok())
        .unwrap_or_default();
    let mut bytes = vec![0; size];
    socket.read_exact(&mut bytes).await?;
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {media_type}\r\nContent-Length: {}\r\n\r\n{response}",
        response.len()
    );
    socket.write_all(reply.as_bytes()).await?;
    Ok((line, headers, bytes))
}

#[cfg(feature = "provider-http-codecs")]
#[tokio::test(flavor = "current_thread")]
async fn replays_generation_adapters_over_http() -> TestResult {
    let anthropic: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-anthropic/provider.json"
    ))?;
    let gemini: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/provider-gemini/provider.json"
    ))?;
    replay_generation(&anthropic, "anthropic", "uncatalogued", "anthropic-messages").await?;
    replay_generation(&gemini, "gemini", "gemini-2.5-pro", "gemini-interactions").await
}

#[cfg(feature = "provider-http-codecs")]
async fn replay_generation(fixture: &Value, family: &str, model: &str, codec: &str) -> TestResult {
    let expected = field(fixture, "/generation/request/body")?;
    let options = json!({ "apiKey": "fixture", "authHeader": "bearer", "store": true });
    let settings = provider_http::policy::dispatch(&format!("{family}.generation"), &Value::Null, &mut |_, key| {
        Ok(key
            .as_str()
            .and_then(|key| options.get(key))
            .cloned()
            .unwrap_or_default())
    })
    .map_err(|fault| io::Error::other(format!("{fault:?}")))?;
    let (wire, path) = generation_wire(family, model, expected, field(&settings, "/dialect")?)?;
    assert_eq!(&wire, expected);
    let base = text(&settings, "/baseUrl")?;
    assert_eq!(format!("{base}{path}"), text(fixture, "/generation/request/url")?);
    let auth = policy(
        "authScheme",
        &json!([settings.get("auth"), settings.get("displayName")]),
    )?;
    let auth = text(&auth, "/headers/authorization")?.to_owned();
    assert_eq!(auth, text(fixture, "/generation/request/header")?);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let origin = format!("http://{}", listener.local_addr()?);
    let url = format!("{origin}{path}");
    let response = text(fixture, "/generation/request/response")?.to_owned();
    let server = tokio::spawn(serve(listener, response, "text/event-stream"));
    let encoded = wire.to_string();
    let request_body = encoded.clone();
    let host = TokioHost::new()?
        .with_callback("body", async move |_, _| Ok(json!({ "encoded": request_body })))
        .with_callback("endpoint", async move |_, _| {
            Ok(json!({ "url": url, "origin": origin }))
        });
    let request = serde_json::from_value(json!({ "provider": family, "model": model,
        "displayName": settings.get("displayName"), "headers": [["authorization", auth]],
        "codec": { "id": codec }, "maxRequestBytes": 16384, "maxErrorBodyBytes": 4096, "limits": {},
        "requestTimeoutMs": 5000 }))?;
    let mut chunks = Vec::new();
    provider_http::run(&host, request, &AbortSignal::default(), async |item, _| {
        chunks.push(item);
        Ok(())
    })
    .await
    .map_err(|error| io::Error::other(error.to_string()))?;
    compare_chunks(chunks, field(fixture, "/generation/chunks")?);
    let (line, headers, bytes) = server.await??;
    assert_eq!(line.split_ascii_whitespace().nth(1), Some(path));
    assert!(headers.contains(&auth));
    assert_eq!(bytes, encoded.as_bytes());
    Ok(())
}

#[cfg(feature = "provider-http-codecs")]
fn generation_wire(family: &str, model: &str, expected: &Value, overrides: &Value) -> TestResultWire {
    use ai_agent_sdk::core::wire::{anthropic, gemini};
    let cap = if family == "anthropic" {
        expected.get("max_tokens")
    } else {
        expected.pointer("/generation_config/max_output_tokens")
    };
    let mut request = json!({ "options": { "model": model, "messages": [] } });
    if let Some(cap) = cap
        && let Some(request) = request.as_object_mut()
    {
        request.insert("maxTokens".into(), cap.clone());
    }
    let request = serde_json::from_value(request)?;
    let (mut dialect, path) = if family == "anthropic" {
        (anthropic::default_dialect(), anthropic::ENDPOINT_PATH)
    } else {
        (gemini::default_dialect(), gemini::ENDPOINT_PATH)
    };
    if let (Some(dialect), Some(overrides)) = (dialect.as_object_mut(), overrides.as_object()) {
        dialect.extend(overrides.clone());
    }
    let wire = if family == "anthropic" {
        anthropic::serialize(&request, &dialect)
    } else {
        gemini::serialize(&request, &dialect)
    };
    let wire = wire.map_err(|fault| io::Error::other(format!("{fault:?}")))?;
    Ok((wire, path))
}
#[cfg(feature = "provider-http-codecs")]
type TestResultWire = Result<(Value, &'static str), Box<dyn Error>>;
