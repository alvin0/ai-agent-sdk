//! An HTTP application using a real SDK session and approval broker without the JS transport.
use ai_agent_sdk::{
    Agent, ApprovalBroker, ApprovalDecision, Cancel, Chunk, Finish, ModelRequest, Runtime, ToolDecision,
    mcp::{
        HttpRequest, McpConversation, McpHandler, McpRequestAuthInfo, McpServerOptions, McpSessionAgent, McpWebServer,
    },
    tool,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
#[derive(Default, Clone)]
struct Log(Arc<Mutex<Vec<Value>>>);

impl Log {
    fn push(&self, value: Value) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(value);
    }
    fn items(&self) -> Vec<Value> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

fn catalog(trace: Log) -> Result<McpHandler> {
    let runtime = Runtime::builder()
        .model_provider("offline", |_: ModelRequest| {
            futures_util::stream::iter([
                Ok(Chunk::text_end(0, "Agent answer over MCP.")),
                Ok(Chunk::Finish(Finish::Stop)),
            ])
        })
        .build()?;
    let assistant = Agent::builder("support").model("offline", "scripted").build()?;
    let review = trace.clone();
    let asks = trace.clone();
    let calls = trace.clone();
    let agent = McpSessionAgent::new("support", move |context| {
        trace.push(json!([
            context.conversation_id,
            context.era,
            context.auth.as_ref().map(|info| &info.client_id)
        ]));
        let session = runtime.session(&assistant).open();
        async move {
            let current = McpConversation::from(session?);
            Ok(match context.conversation_id {
                None => current,
                Some(id) => current.id(id),
            })
        }
    });
    let echo = tool("echo", "Repeat a word", json!({"type":"object"}), move |_: Value, _| {
        calls.push(json!("execute"));
        async { Ok(json!("done")) }
    });
    let handler = McpHandler::new(McpServerOptions::new("agents", "1.0"))
        .tool(echo)?
        .agent("ask", agent)?
        .before(move |_| {
            review.push(json!("review"));
            async { ToolDecision::Ask("test".into()) }
        })
        .approvals(ApprovalBroker::new(move |_| {
            asks.push(json!("ask"));
            async { Ok(ApprovalDecision::Deny) }
        }));
    Ok(handler)
}

async fn invoke(server: &McpWebServer, message: Value) -> Result<Value> {
    http(
        server,
        message,
        ("POST", "application/json, text/event-stream", "application/json"),
    )
    .await
}
async fn http(server: &McpWebServer, message: Value, (method, accept, mime): (&str, &str, &str)) -> Result<Value> {
    let request = HttpRequest {
        method: method.into(),
        url: "https://fixture.example/mcp".into(),
        headers: vec![("accept".into(), accept.into()), ("content-type".into(), mime.into())],
        body: Some(serde_json::to_vec(&message)?),
    };
    let auth = McpRequestAuthInfo::new("fake", "reader", ["read".into()]);
    let response = server.fetch(request, Some(auth), Cancel::new()).await?;
    let mime = response
        .headers
        .iter()
        .find(|(name, _)| name == "content-type")
        .map(|(_, value)| value);
    let text = String::from_utf8(response.body)?;
    let mut reply = match text.lines().find_map(|line| line.strip_prefix("data:")) {
        Some(data) => serde_json::from_str(data)?,
        None if text.is_empty() => Value::Null,
        None => serde_json::from_str(&text)?,
    };
    if let Some(trace) = reply.pointer_mut("/result/structuredContent/outcome/traceId") {
        assert!(trace.as_str().is_some_and(|v| !v.is_empty()));
        *trace = json!("observed");
    }
    Ok(json!({"status":response.status,"type":mime,"reply":reply}))
}

#[tokio::test]
async fn http_agents_approvals_and_notifications_match_typescript() -> Result {
    let trace = Log::default();
    let events = Log::default();
    let sink = events.clone();
    let server = McpWebServer::new(catalog(trace.clone())?).on_event(move |event| sink.push(json!(event)));
    let mut replies = Vec::new();
    replies.push(invoke(&server, json!({"jsonrpc":"2.0","id":"one","method":"tools/list"})).await?);
    for params in [
        json!({"name":"ask","arguments":{"input":"help","conversationId":"previous"}}),
        json!({"name":"echo","arguments":{}}),
        json!({"name":"ask","arguments":{}}),
    ] {
        let message = json!({"jsonrpc":"2.0","id":"one","method":"tools/call","params":params});
        replies.push(invoke(&server, message).await?);
    }
    replies.push(invoke(&server, json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await?);
    let accept = "application/json, text/event-stream";
    for headers in [
        ("POST", "application/json", "application/json"),
        ("POST", accept, "text/plain"),
        ("PUT", accept, "application/json"),
    ] {
        replies.push(
            http(
                &server,
                json!({"jsonrpc":"2.0","id":"one","method":"tools/list"}),
                headers,
            )
            .await?,
        );
    }
    let notify = server.notifier();
    notify.tools_changed();
    notify.prompts_changed();
    notify.resources_changed();
    notify.resource_updated("data:,test");
    server.close().await;
    let report = json!({"replies":replies,"trace":trace.items(),"events":events.items()});
    let expected: Value = serde_json::from_str(include_str!("mcp_web.json"))?;
    assert_eq!(report, expected);
    Ok(())
}

#[tokio::test]
async fn stdio_frames_share_the_recorded_tool_listing_and_skip_notifications() -> Result {
    let handler = catalog(Log::default())?;
    let expected: Value = serde_json::from_str(include_str!("mcp_web.json"))?;
    let ack = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    let list = json!({"jsonrpc":"2.0","id":"one","method":"tools/list"});
    let bytes = format!("{ack}\n{list}\n");
    let mut output = Vec::new();
    ai_agent_sdk::mcp::serve_stdio(handler, bytes.as_bytes(), &mut output, Cancel::new()).await?;
    let reply: Value = serde_json::from_slice(&output)?;
    assert_eq!(Some(&reply), expected.pointer("/replies/0/reply"));
    assert_eq!(output.last(), Some(&b'\n'));
    Ok(())
}
