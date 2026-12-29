//! Local HTTP consumer. Only the mock server handles protocol JSON.
#![cfg(feature = "wire-responses")]

use ai_agent_sdk::{
    Agent, Cancel, Error, Event, Runtime,
    runtime::responses::{ResponsesModel, Retry},
};
use serde_json::json;
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::Notify,
};

type Test = Result<(), Box<dyn std::error::Error>>;

fn response() -> String {
    let item = json!({"id":"i","type":"message","role":"assistant","status":"completed",
        "content":[{"type":"output_text","text":"AB","annotations":[]}]});
    let events = [
        json!({"type":"response.output_item.added","item":{"type":"message","id":"i"}}),
        json!({"type":"response.output_text.delta","output_index":0,"content_index":0,"item_id":"i","delta":"A"}),
        json!({"type":"response.output_text.delta","output_index":0,"content_index":0,"item_id":"i","delta":"B"}),
        json!({"type":"response.output_item.done","item":item}),
        json!({"type":"response.completed","response":{"id":"r","status":"completed","output":[item],
            "usage":{"input_tokens":3,"output_tokens":2,"total_tokens":5}}}),
    ];
    events.iter().map(|event| format!("data: {event}\n\n")).collect()
}

async fn request(socket: &mut TcpStream, key: &str) -> io::Result<Vec<u8>> {
    let mut reader = BufReader::new(socket);
    let mut len = 0;
    let mut auth = false;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).await? == 0 || line == "\r\n" {
            break;
        }
        if let Some((header, value)) = line.split_once(':') {
            if header.eq_ignore_ascii_case("authorization") {
                auth = value.trim() == format!("Bearer {key}");
            }
            if header.eq_ignore_ascii_case("content-length") {
                len = value.trim().parse().map_err(io::Error::other)?;
            }
        }
    }
    assert!(auth);
    let mut body = vec![0; len];
    reader.read_exact(&mut body).await?;
    let parsed: serde_json::Value = serde_json::from_slice(&body)?;
    assert_eq!(parsed.get("model"), Some(&json!("gpt-6-luna")));
    assert_eq!(parsed.get("stream"), Some(&json!(true)));
    assert!(!String::from_utf8_lossy(&body).contains(key));
    Ok(body)
}

async fn server(listener: TcpListener, pending: Arc<Notify>) -> io::Result<()> {
    let mut first = None;
    for status in [429, 200, 200, 401, 0] {
        let (mut socket, _) = listener.accept().await?;
        let key = if status == 401 { "wrong-token" } else { "local-token" };
        let body = request(&mut socket, key).await?;
        if let Some(previous) = first.take() {
            assert_eq!(previous, body);
        }
        if status == 429 {
            first = Some(body);
        }
        if status == 0 {
            pending.notify_one();
            assert_eq!(socket.read(&mut [0; 1]).await?, 0);
            return Ok(());
        }
        let text = if status == 200 { response() } else { String::new() };
        let headers = format!("HTTP/1.1 {status} Reply\r\nConnection: close\r\nContent-Type: text/event-stream\r\n");
        let head = format!("{headers}Content-Length: {}\r\n\r\n", text.len());
        socket.write_all(head.as_bytes()).await?;
        socket.write_all(text.as_bytes()).await?;
    }
    Err(io::Error::other("missing cancellation"))
}

async fn scenario() -> Test {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let endpoint = format!("http://{}/v1/responses", listener.local_addr()?);
    let pending = Arc::new(Notify::new());
    let serving = tokio::spawn(server(listener, pending.clone()));
    let calls = Arc::new(AtomicUsize::new(0));
    let runtime = provider(&endpoint, calls.clone())?;
    stream(&runtime).await?;
    reuse(&runtime, pending).await?;
    serving.await??;
    assert_eq!(calls.load(Ordering::Relaxed), 4);
    assert_eq!(runtime.close(Duration::ZERO).await.active_at_close, 0);
    Ok(())
}

async fn reuse(runtime: &Runtime, pending: Arc<Notify>) -> Test {
    let second = Agent::builder("second").model("service", "gpt-6-luna").build()?;
    let mut session = runtime.session(&second).open()?;
    assert_eq!(session.run("two").await?.text, "AB");
    assert_eq!(runtime.usage().total_tokens, 10);
    let error = session.run("wrong key").await.err().ok_or("expected auth error")?;
    assert!(
        matches!(&error, Error::Model { code, status: Some(401), .. } if code == "AUTH"),
        "{error:?}"
    );
    assert!(!error.to_string().contains("wrong-token"));
    cancel(&mut session, pending).await
}

async fn cancel(session: &mut ai_agent_sdk::Session, pending: Arc<Notify>) -> Test {
    let caller = Cancel::new();
    let result = session.run_with_cancel("cancel", caller.clone());
    let cancellation = tokio::spawn(async move {
        pending.notified().await;
        caller.cancel("stop");
    });
    let answer = result.await;
    cancellation.await?;
    assert!(matches!(answer, Err(Error::Cancelled { reason }) if reason == "stop"));
    Ok(())
}

fn provider(endpoint: &str, calls: Arc<AtomicUsize>) -> Result<Runtime, Error> {
    let model = ResponsesModel::new(endpoint, move || {
        let call = calls.fetch_add(1, Ordering::Relaxed);
        async move {
            tokio::task::yield_now().await;
            Ok(if call == 2 {
                "wrong-token".into()
            } else {
                "local-token".into()
            })
        }
    })?
    .with_retry(Retry {
        codes: vec!["RATE_LIMIT".into()],
        max_retries: 1,
        initial_delay_ms: 1,
        max_delay_ms: 100,
    });
    Runtime::builder().model_provider("service", model).build()
}

async fn stream(runtime: &Runtime) -> Test {
    let agent = Agent::builder("first").model("service", "gpt-6-luna").build()?;
    let mut session = runtime.session(&agent).open()?;
    let mut run = session.stream("one");
    let mut deltas = Vec::new();
    while let Some(event) = run.next().await {
        if let Event::TextDelta { text, .. } = event? {
            deltas.push(text);
        }
    }
    assert_eq!(deltas, ["A", "B"]);
    assert_eq!(run.finish().await?.text, "AB");
    Ok(())
}

#[tokio::test]
async fn shares_one_http_provider_with_retry_authentication_and_cancellation() -> Test {
    tokio::time::timeout(Duration::from_secs(15), scenario()).await?
}
