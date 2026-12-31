//! Session failures, reporting and HTTP revision policy from the public web server.
use ai_agent_sdk::{
    Cancel, Error, Session,
    mcp::{HttpRequest, McpHandler, McpServerOptions, McpSessionAgent, McpWebServer, ResponseMode},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<Value>>>);
impl Log {
    fn record(&self, row: Value) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(row);
    }
    fn take(self) -> Vec<Value> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }
    fn app(&self, mode: &str) -> Result<McpWebServer> {
        let calls = self.clone();
        let hang = mode == "timeout";
        let agent = McpSessionAgent::new("fixture", move |ctx| {
            calls.record(json!(ctx.era));
            unavailable(hang)
        });
        let mut options = McpServerOptions::new("limited", "1");
        options.operation_timeout_ms = if hang { 50 } else { 10000 };
        options.teardown_timeout_ms = 20;
        options.observer_timeout_ms = 20;
        options.expose_internal_errors = mode == "expose";
        options.reject_legacy = mode == "reject";
        options.response_mode = match mode {
            "sse" => ResponseMode::Sse,
            "json" => ResponseMode::Json,
            _ => ResponseMode::Auto,
        };
        let errors = self.clone();
        let rejected = self.clone();
        let handler = McpHandler::new(options).agent("ask", agent)?;
        Ok(McpWebServer::new(handler)
            .on_http_error(move |error| rejected.record(json!(["rejected", error.message])))
            .on_error(move |failure, context| {
                errors.record(json!([context, failure.name()]));
                std::future::pending()
            }))
    }
}

fn request(mode: &str) -> serde_json::Result<HttpRequest> {
    let mut params = json!({"name":"ask","arguments":{"input":"ask"}});
    let mut headers = vec![
        ("content-type".into(), "application/json".into()),
        ("accept".into(), "application/json, text/event-stream".into()),
    ];
    if matches!(mode, "modern" | "invalid" | "json" | "sse") {
        let version = "2026-07-28";
        headers.extend([
            ("mcp-protocol-version".into(), version.into()),
            ("mcp-method".into(), "tools/call".into()),
            ("mcp-name".into(), "ask".into()),
        ]);
        let mut meta = json!({"io.modelcontextprotocol/protocolVersion":version});
        if mode != "invalid"
            && let Some(map) = meta.as_object_mut()
        {
            map.insert("io.modelcontextprotocol/clientCapabilities".into(), json!({}));
            map.insert(
                "io.modelcontextprotocol/clientInfo".into(),
                json!({"name":"fixture","version":"1"}),
            );
        }
        if let Some(map) = params.as_object_mut() {
            map.insert("_meta".into(), meta);
        }
    }
    let rpc = json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":params});
    Ok(HttpRequest {
        method: "POST".into(),
        url: "https://fixture.example/mcp".into(),
        headers,
        body: Some(serde_json::to_vec(&rpc)?),
    })
}

#[tokio::test]
async fn failures_deadlines_and_http_versions_are_observable() -> Result {
    let fixture: Value = serde_json::from_str(include_str!("mcp_server_options.json"))?;
    for mode in [
        "private", "expose", "timeout", "reject", "invalid", "modern", "json", "sse",
    ] {
        let log = Log::default();
        let server = log.app(mode)?;
        let fetch = server.fetch(request(mode)?, None, Cancel::new());
        let response = tokio::time::timeout(std::time::Duration::from_secs(2), fetch).await??;
        server.close().await;
        let mime = response
            .headers
            .iter()
            .find(|(name, _)| name == "content-type")
            .map(|(_, value)| value);
        let body = String::from_utf8(response.body)?;
        let source = body
            .lines()
            .find_map(|line| line.strip_prefix("data:"))
            .unwrap_or(&body);
        let reply: Value = serde_json::from_str(source)?;
        let actual = json!({"status":response.status,"mime":mime,"reply":reply,"events":log.take()});
        assert_eq!(fixture.get(mode), Some(&actual), "{mode}");
    }
    Ok(())
}

#[tokio::test]
async fn raw_handler_and_stalled_read_respect_deadlines() -> Result {
    use std::time::Duration;
    use tokio::time::timeout;
    let mut options = McpServerOptions::new("limited", "1");
    options.operation_timeout_ms = 20;
    options.teardown_timeout_ms = 20;
    let agent = McpSessionAgent::new("fixture", |_| {
        std::future::pending::<std::result::Result<Session, Error>>()
    });
    let handler = McpHandler::new(options).agent("ask", agent)?;
    let mut input = request("timeout")?;
    let call = serde_json::from_slice(&input.body.take().ok_or("request")?)?;
    let reply = timeout(Duration::from_secs(1), handler.handle(call, Cancel::new()))
        .await?
        .ok_or("missing timeout result")?;
    let packet = serde_json::to_value(reply)?;
    assert_eq!(packet.pointer("/result/isError"), Some(&json!(true)));
    let (reader, _writer) = tokio::io::duplex(64);
    let server = McpWebServer::new(handler);
    let result = timeout(
        Duration::from_secs(1),
        server.fetch_stream((input, reader), None, Cancel::new()),
    )
    .await?;
    assert_eq!(
        result.err().ok_or("expected timeout")?.message,
        "MCP request body timed out"
    );
    Ok(())
}

async fn unavailable(hang: bool) -> std::result::Result<Session, Error> {
    if hang {
        std::future::pending::<()>().await;
    }
    Err(Error::host("fictional host failure"))
}
