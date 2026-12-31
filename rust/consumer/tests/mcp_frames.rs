//! Independent clients sending interleaved, cancelled, malformed and batched requests.
use ai_agent_sdk::{
    Agent, Cancel, Chunk, Finish, ModelRequest, Runtime,
    mcp::{HttpRequest, McpHandler, McpServerOptions, McpSessionAgent, McpStdioServer, McpWebServer},
    tool,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream},
    sync::Notify,
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
const RECORDING: &str = include_str!("mcp_frames.json");

#[derive(Deserialize)]
struct Row {
    body: String,
    headers: BTreeMap<String, String>,
    output: Value,
}

#[derive(Default, Clone)]
struct Trace(Arc<Mutex<Vec<String>>>);
impl Trace {
    fn record(&self, value: impl Into<String>) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(value.into());
    }
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }
}

async fn post(app: &McpWebServer, row: Row, diagnostics: &Trace) -> Result {
    let request = HttpRequest {
        method: "POST".into(),
        url: "https://fixture.example/mcp".into(),
        headers: row.headers.into_iter().collect(),
        body: Some(row.body.clone().into_bytes()),
    };
    let response = app.fetch(request, None, Cancel::new()).await?;
    let mime = response
        .headers
        .iter()
        .find(|(key, _)| key == "content-type")
        .map(|(_, v)| v);
    let body = String::from_utf8(response.body)?;
    let mut replies = Vec::<Value>::new();
    for frame in body.lines().filter_map(|s| s.strip_prefix("data:")) {
        replies.push(serde_json::from_str(frame)?);
    }
    if replies.is_empty() && !body.is_empty() {
        replies.push(serde_json::from_str(&body)?);
    }
    let actual = json!({"status":response.status,"mime":mime,"replies":replies,"errors":diagnostics.take()});
    assert_eq!(actual, row.output, "{}", row.body);
    Ok(())
}

#[tokio::test]
async fn http_batch_version_admission_and_invalid_requests() -> Result {
    let echo = tool("echo", "d", json!({"type":"object"}), |_: Value, _| async {
        Ok(json!("done"))
    });
    let handler = McpHandler::new(McpServerOptions::new("s", "1")).tool(echo)?;
    let log = Trace::default();
    let trace = log.clone();
    let app = McpWebServer::new(handler).on_http_error(move |e| trace.record(e.message));
    let fixture: Value = serde_json::from_str(RECORDING)?;
    let rows: Vec<Row> = serde_json::from_value(fixture.pointer("/http/rows").ok_or("HTTP requests")?.clone())?;
    for row in rows {
        post(&app, row, &log).await?;
    }
    Ok(())
}

#[tokio::test]
async fn fresh_sessions_return_their_continuation_id() -> Result {
    let runtime = Runtime::builder()
        .model_provider("offline", |_: ModelRequest| {
            futures_util::stream::iter([
                Ok(Chunk::text_end(0, "Agent answer over MCP.")),
                Ok(Chunk::Finish(Finish::Stop)),
            ])
        })
        .build()?;
    let assistant = Agent::builder("support").model("offline", "scripted").build()?;
    let agent = McpSessionAgent::new("support", move |_| {
        let session = runtime.session(&assistant).open();
        async move { session }
    });
    let handler = McpHandler::new(McpServerOptions::new("s", "1")).agent("ask", agent)?;
    let params = json!({"name":"ask","arguments":{"input":"hi"}});
    let request = serde_json::from_value(json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":params}))?;
    let response = serde_json::to_value(handler.handle(request, Cancel::new()).await)?;
    let fresh = response
        .pointer("/result/structuredContent/conversationId")
        .and_then(Value::as_str)
        .is_some_and(|id| !id.is_empty());
    let fixture: Value = serde_json::from_str(RECORDING)?;
    assert_eq!(Some(&json!(fresh)), fixture.pointer("/http/fresh"));
    Ok(())
}

#[derive(Clone, Default)]
struct Signals {
    start: Arc<Notify>,
    finish: Arc<Notify>,
    stopped: Arc<Notify>,
    trace: Trace,
}
impl Signals {
    fn handler(&self) -> Result<McpHandler> {
        let signals = self.clone();
        let slow = tool("slow", "d", json!({"type":"object"}), move |_: Value, context| {
            let control = signals.clone();
            async move {
                control.start.notify_one();
                tokio::select! {
                    reason=context.cancel.cancelled()=> {
                        control.trace.record(reason);
                        control.stopped.notify_one();
                    }
                    ()=control.finish.notified()=>{}
                }
                Ok(json!("done"))
            }
        });
        let mut options = McpServerOptions::new("s", "1");
        options.operation_timeout_ms = 200;
        Ok(McpHandler::new(options).tool(slow)?)
    }
}
async fn line(input: &mut DuplexStream, message: Value) -> Result {
    input.write_all(format!("{message}\n").as_bytes()).await?;
    Ok(())
}
async fn dialogue(source: &mut DuplexStream, signals: &Signals, cancel: bool) -> Result {
    let params = json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"c","version":"1"}});
    line(
        source,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":params}),
    )
    .await?;
    line(source, json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await?;
    tokio::time::sleep(Duration::from_millis(260)).await;
    source.write_all(b"\n{\"oops\":\n{\"foo\":1}\n").await?;
    let ping = json!({"jsonrpc":"2.0","id":2,"method":"ping"});
    line(source, json!([ping])).await?;
    line(source, json!({"jsonrpc":"2.0","id":4,"result":{}})).await?;
    line(
        source,
        json!({"jsonrpc":"2.0","id":"pending","method":"tools/call","params":{"name":"slow"}}),
    )
    .await?;
    signals.start.notified().await;
    if cancel {
        let params = json!({"requestId":"pending","reason":"enough"});
        line(
            source,
            json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":params}),
        )
        .await?;
    }
    line(source, ping).await
}
async fn stdio(cancel: bool) -> Result<Value> {
    let signals = Signals::default();
    let (mut source, reader) = tokio::io::duplex(4096);
    let (writer, sink) = tokio::io::duplex(4096);
    let diagnostics = Trace::default();
    let log = diagnostics.clone();
    let server = McpStdioServer::new(signals.handler()?)
        .on_error(move |e| log.record(e.message))
        .serve(BufReader::new(reader), writer);
    dialogue(&mut source, &signals, cancel).await?;
    let mut lines = BufReader::new(sink).lines();
    let mut ids = Vec::new();
    while let Some(data) = lines.next_line().await? {
        let value: Value = serde_json::from_str(&data)?;
        let id = value.get("id").ok_or("missing id")?;
        ids.push(id.clone());
        if id == 2 {
            if cancel {
                signals.stopped.notified().await;
                line(&mut source, json!({"jsonrpc":"2.0","id":"after","method":"ping"})).await?;
            }
            signals.finish.notify_one();
        }
        if id == "after" || id == "pending" {
            break;
        }
    }
    let report = server.close(&Cancel::new()).await;
    assert_eq!(report.unsettled_requests, 0);
    while let Some(data) = lines.next_line().await? {
        ids.push(serde_json::from_str::<Value>(&data)?);
    }
    Ok(json!({"ids":ids,"trace":signals.trace.take(),"reported":!diagnostics.take().is_empty()}))
}
#[tokio::test(start_paused = true)]
async fn idle_peer_interleaving_and_cancel_by_request_id() -> Result {
    let fixture: Value = serde_json::from_str(RECORDING)?;
    for (name, cancel) in [("ping", false), ("cancel", true)] {
        let result = tokio::time::timeout(Duration::from_secs(2), stdio(cancel)).await??;
        assert_eq!(Some(&result), fixture.get(name));
    }
    Ok(())
}

#[test]
fn snapshots_preserve_the_public_conversation_id() -> Result {
    let runtime = Runtime::builder()
        .model_provider("offline", |_: ModelRequest| futures_util::stream::empty())
        .build()?;
    let agent = Agent::builder("support").model("offline", "scripted").build()?;
    let session = runtime.session(&agent).open()?;
    let id = session.conversation_id().ok_or("fresh id")?;
    let saved = serde_json::to_vec(&session.snapshot()?)?;
    let resumed = runtime.session(&agent).restore(serde_json::from_slice(&saved)?)?;
    let observed = json!({"fresh":!id.is_empty(),"restored":resumed.conversation_id()==Some(id)});
    let reference: Value = serde_json::from_str(RECORDING)?;
    assert_eq!(reference.get("session"), Some(&observed));
    Ok(())
}
