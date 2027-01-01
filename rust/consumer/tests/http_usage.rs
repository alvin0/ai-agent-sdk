//! The same wire data and reference reports run in upgrade-http-usage.spec.ts.
mod loopback;
use ai_agent_sdk::{
    Agent, Limits, Runtime,
    runtime::http::{HttpModel, ModelProtocol},
    tool,
};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;
use tokio::{net::TcpListener, time::timeout};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Case {
    protocol: String,
    name: String,
    data: String,
    reported: Value,
    authoritative: bool,
}

async fn verify(row: Case) -> Test {
    let protocol = match row.protocol.as_str() {
        "responses" => ModelProtocol::Responses,
        "chat" => ModelProtocol::ChatCompletions,
        "anthropic" => ModelProtocol::AnthropicMessages,
        "gemini" => ModelProtocol::GeminiInteractions,
        _ => return Err(row.protocol.into()),
    };
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/usage", server.local_addr()?);
    let provider = HttpModel::for_protocol(protocol, &url, || async { Ok("local".into()) })?;
    let runtime = Runtime::builder().model_provider("local", provider).build()?;
    let mut builder = Agent::builder("client").model("local", "gpt-6-luna");
    let budget = row.name == "budget";
    let executions = std::sync::Arc::new(std::sync::atomic::AtomicU32::default());
    let count = executions.clone();
    if budget {
        let limits = Limits {
            total_tokens: Some(20),
            ..Limits::default()
        };
        let schema = serde_json::json!({"type":"object"});
        builder = builder.limits(limits).tool(tool("t", "t", schema, move |_: Value, _| {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async { Ok(Value::Null) }
        }));
    }
    let agent = builder.build()?;
    let mut session = runtime.session(&agent).open()?;
    let peer = tokio::spawn(async move {
        let (mut socket, _) = server.accept().await?;
        loopback::request(&mut socket, "/usage").await?;
        loopback::reply(socket, &row.data).await
    });
    let answer = session.run("hello").await?;
    peer.await??;
    let label = format!("{} {}", row.protocol, row.name);
    assert_eq!(answer.steps, 1);
    assert_eq!(answer.report.model_calls, 1);
    assert_eq!(executions.load(std::sync::atomic::Ordering::SeqCst), 0);
    if budget {
        assert_eq!(answer.reason.kind(), "budget-exhausted");
    }
    assert_eq!(serde_json::to_value(answer.usage)?, row.reported, "{label}");
    assert_eq!(answer.report.authoritative, row.authoritative, "{label}");
    assert_eq!(runtime.usage().tokens, answer.usage, "{label}");
    assert_eq!(runtime.usage().incomplete_runs, u64::from(!row.authoritative));
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

#[tokio::test]
async fn http_usage_matches_typescript() -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("http_usage.json"))?;
    assert_eq!(cases.len(), 25);
    for row in cases {
        timeout(Duration::from_secs(10), verify(row)).await??;
    }
    Ok(())
}

#[derive(Deserialize)]
struct Frames {
    protocol: String,
    data: String,
}

async fn logged(row: Frames, expected: &Value) -> Test {
    use ai_agent_sdk::runtime::http::ProviderResponseLogRecord;
    use tokio::io::AsyncWriteExt;
    let protocol = match row.protocol.as_str() {
        "responses" => ModelProtocol::Responses,
        "chat" => ModelProtocol::ChatCompletions,
        "anthropic" => ModelProtocol::AnthropicMessages,
        "gemini" => ModelProtocol::GeminiInteractions,
        _ => return Err(row.protocol.into()),
    };
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/usage", server.local_addr()?);
    let (send, mut records) = tokio::sync::mpsc::unbounded_channel();
    let provider = HttpModel::for_protocol(protocol, &url, || async { Ok("fixture".into()) })?.with_response_logger(
        move |record: ProviderResponseLogRecord| {
            let send = send.clone();
            async move {
                tokio::task::yield_now().await;
                let _ = send.send(record);
            }
        },
    );
    let runtime = Runtime::builder().model_provider("fixture", provider).build()?;
    let agent = Agent::builder("headers").model("fixture", "gpt-6-luna").build()?;
    let mut session = runtime.session(&agent).open()?;
    let peer = tokio::spawn(async move {
        let (mut socket, _) = server.accept().await?;
        loopback::request(&mut socket, "/usage").await?;
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\n")
            .await?;
        socket
            .write_all(b"X-Request-ID: req\r\nOpenAI-Organization: example\r\nX-RateLimit-Remaining-Tokens: 5\r\n")
            .await?;
        socket
            .write_all(b"Set-Cookie: session=fixture\r\nAuthorization: Bearer fixture\r\nX-API-Key: fixture\r\n")
            .await?;
        socket.write_all(b"X-Regions: us\r\nX-Regions: eu\r\n\r\n").await?;
        socket.write_all(row.data.as_bytes()).await?;
        socket.shutdown().await
    });
    session.run("hello").await?;
    peer.await??;
    let record = records.try_recv()?;
    assert_eq!(record.provider, "fixture");
    assert_eq!(record.model, "gpt-6-luna");
    assert_eq!(record.provider_request_id.as_deref(), Some("req"));
    assert_eq!(record.status, 200);
    assert!(!record.id.is_empty() && record.timestamp_ms > 0.);
    assert!(!record.frames.is_empty());
    assert_eq!(&serde_json::to_value(record.headers)?, expected);
    assert!(records.try_recv().is_err());
    Ok(())
}

#[tokio::test]
async fn response_logging_redacts_the_full_header_set() -> Test {
    let rows: Vec<Frames> = serde_json::from_str(include_str!("wire_dialects.json"))?;
    let logs: Vec<(String, Vec<Value>)> = serde_json::from_str(include_str!("response_headers.json"))?;
    assert_eq!(rows.len(), logs.len());
    for (case, (name, headers)) in rows.into_iter().zip(logs) {
        assert_eq!(case.protocol, name);
        timeout(Duration::from_secs(5), logged(case, headers.first().ok_or("record")?)).await??;
    }
    Ok(())
}

#[tokio::test]
async fn overlapping_loggers_keep_attempt_ids_and_frames_separate() -> Test {
    timeout(Duration::from_secs(5), overlap()).await?
}

async fn overlap() -> Test {
    use std::sync::Arc;
    let rows: Vec<Frames> = serde_json::from_str(include_str!("wire_dialects.json"))?;
    let row = rows.into_iter().find(|r| r.protocol == "chat").ok_or("missing chat")?;
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/log", server.local_addr()?);
    let (send, mut records) = tokio::sync::mpsc::unbounded_channel();
    let both = Arc::new(tokio::sync::Barrier::new(2));
    let provider = HttpModel::for_protocol(ModelProtocol::ChatCompletions, &url, || async { Ok("demo".into()) })?
        .with_response_logger(move |record| {
            let (send, both) = (send.clone(), both.clone());
            async move {
                both.wait().await;
                let _ = send.send(record);
            }
        });
    let runtime = Runtime::builder().model_provider("fixture", provider).build()?;
    let agent = Agent::builder("headers").model("fixture", "gpt-6-luna").build()?;
    let mut left = runtime.session(&agent).open()?;
    let mut right = runtime.session(&agent).open()?;
    let peer = async {
        for _ in 0..2 {
            let (mut socket, _) = server.accept().await?;
            loopback::request(&mut socket, "/log").await?;
            loopback::reply(socket, &row.data).await?;
        }
        Ok::<_, std::io::Error>(())
    };
    let (a, b, done) = tokio::join!(left.run("first"), right.run("second"), peer);
    done?;
    assert_eq!(a?.text, b?.text);
    let (first, second) = (records.try_recv()?, records.try_recv()?);
    assert_ne!(first.id, second.id);
    assert!(!first.frames.is_empty());
    assert_eq!(first.frames, second.frames);
    assert!(records.try_recv().is_err());
    Ok(())
}

#[tokio::test]
async fn dropping_a_reader_logs_the_frames_seen_so_far() -> Test {
    use ai_agent_sdk::{Chunk, Model, ModelRequest};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/partial", server.local_addr()?);
    let (send, mut records) = tokio::sync::mpsc::unbounded_channel();
    let provider = HttpModel::for_protocol(ModelProtocol::ChatCompletions, &url, || async { Ok("demo".into()) })?
        .with_response_logger(move |record| {
            let _ = send.send(record);
            std::future::ready(())
        });
    let peer = tokio::spawn(async move {
        let (mut socket, _) = server.accept().await?;
        loopback::request(&mut socket, "/partial").await?;
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nX-Partial: yes\r\n\r\n";
        let event = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"A\"}}]}\n\n";
        socket.write_all(head.as_bytes()).await?;
        socket.write_all(event.as_bytes()).await?;
        socket.read(&mut [0; 1]).await
    });
    let bound = Duration::from_secs(5);
    let mut stream = provider.stream(ModelRequest::new("fixture", "gpt-6-luna"));
    let chunk = timeout(bound, stream.next()).await?.ok_or("missing frame")??;
    assert!(matches!(chunk, Chunk::TextStart(0)));
    drop(stream);
    drop(provider);
    let record = timeout(bound, records.recv()).await?.ok_or("missing partial log")?;
    assert_eq!(record.headers.get("x-partial").map(String::as_str), Some("yes"));
    assert_eq!(record.frames.len(), 1);
    assert!(timeout(bound, records.recv()).await?.is_none());
    assert_eq!(timeout(bound, peer).await???, 0);
    Ok(())
}

#[path = "http_usage/attempt_errors.rs"]
mod attempt_errors;
