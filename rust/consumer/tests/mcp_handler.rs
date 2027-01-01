//! The same typed tool can be used in an agent and served over MCP.
use ai_agent_sdk::{
    Cancel, Tool,
    mcp::{McpHandler, McpRequest, McpServerOptions},
    tool,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test = Result<(), Box<dyn std::error::Error>>;
#[derive(Deserialize)]
struct Fixture {
    servers: Vec<Server>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Server {
    max_output_bytes: u32,
    trace: Vec<String>,
    calls: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    request: McpRequest,
    reply: Value,
}

#[derive(Deserialize)]
struct Echo {
    word: String,
}

#[derive(Default, Clone)]
struct Trace(Arc<Mutex<Vec<String>>>);
impl Trace {
    fn values(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn echo(&self) -> impl Tool + 'static {
        let trace = self.clone();
        let schema = json!({
            "type":"object","properties":{"word":{"type":"string"}},"required":["word"],
            "additionalProperties":false
        });
        tool("echo", "Repeat a word", schema, move |arg: Echo, _| {
            let trace = trace.clone();
            async move {
                trace.values().push(arg.word.clone());
                Ok(json!({"echo":arg.word}))
            }
        })
    }
}

#[tokio::test]
async fn catalog_arguments_and_result_limits_match_typescript() -> Test {
    let fixture: Fixture = serde_json::from_str(include_str!("mcp_peers.json"))?;
    assert_eq!(fixture.servers.len(), 2);
    for case in fixture.servers {
        let trace = Trace::default();
        let mut options = McpServerOptions::new("test", "1.0");
        options.max_input_bytes = 30;
        options.max_output_bytes = case.max_output_bytes;
        let handler = McpHandler::new(options).tool(trace.echo())?;
        for call in case.calls {
            let reply = handler
                .handle(call.request, Cancel::new())
                .await
                .ok_or("missing reply")?;
            assert_eq!(serde_json::to_value(reply)?, call.reply);
        }
        assert_eq!(*trace.values(), case.trace);
    }
    Ok(())
}

use ai_agent_sdk::mcp::{Client, ClientOptions, McpError, Protocol, Rpc, Transport};
struct Direct(McpHandler);

impl Transport for Direct {
    async fn exchange(&mut self, rpc: Rpc) -> Result<Option<Value>, McpError> {
        let invalid = |error: serde_json::Error| McpError::new(error.to_string());
        let request = serde_json::from_value(rpc.message).map_err(invalid)?;
        self.0
            .handle(request, Cancel::new())
            .await
            .map(serde_json::to_value)
            .transpose()
            .map_err(invalid)
    }

    async fn close(&mut self) -> Result<(), McpError> {
        Ok(())
    }
}

#[tokio::test]
async fn both_protocols_round_trip_without_an_http_or_node_host() -> Test {
    let trace = Trace::default();
    for protocol in [Protocol::Legacy, Protocol::Auto] {
        let mut options = ClientOptions::new("local");
        options.protocol = protocol;
        let transport = Direct(McpHandler::new(McpServerOptions::new("test", "1.0")).tool(trace.echo())?);
        let mut client = Client::connect(options, transport).await?;
        let result = client.call("mcp__local__echo", json!({"word":"hi"})).await?;
        assert_eq!(result.structured_content, Some(json!({"echo":"hi"})));
        client.close().await?;
    }
    assert_eq!(*trace.values(), ["hi", "hi"]);
    Ok(())
}

#[tokio::test]
async fn remote_structured_content_keeps_numeric_values() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("companion_numbers.json"))?;
    let data = fixture.get("data").ok_or("missing data")?;
    let output = data.clone();
    let read = tool(
        "read",
        "Read a measurement",
        json!({"type":"object"}),
        move |_: Value, _| {
            let measured = output.clone();
            async move { Ok(measured) }
        },
    );
    let transport = Direct(McpHandler::new(McpServerOptions::new("test", "1.0")).tool(read)?);
    let mut client = Client::connect(ClientOptions::new("local"), transport).await?;
    let result = client.call("mcp__local__read", json!({})).await?;
    assert_eq!(result.structured_content.as_ref(), Some(data));
    client.close().await?;
    Ok(())
}

#[derive(Deserialize)]
struct Depth {
    depth: usize,
    value: String,
}

struct DeepPeer {
    direct: Direct,
    data: Value,
}

impl Transport for DeepPeer {
    async fn exchange(&mut self, rpc: Rpc) -> Result<Option<Value>, McpError> {
        if rpc.message.get("method").and_then(Value::as_str) != Some("tools/call") {
            return self.direct.exchange(rpc).await;
        }
        let id = rpc.message.get("id").ok_or_else(|| McpError::new("missing ID"))?;
        let mut result = json!({"content":[{"type":"text","text":"ok"}]});
        let fields = result.as_object_mut().ok_or_else(|| McpError::new("invalid fixture"))?;
        fields.insert("structuredContent".into(), std::mem::take(&mut self.data));
        let mut reply = json!({"jsonrpc":"2.0","id":id});
        let fields = reply.as_object_mut().ok_or_else(|| McpError::new("invalid reply"))?;
        fields.insert("result".into(), result);
        Ok(Some(reply))
    }

    async fn close(&mut self) -> Result<(), McpError> {
        self.direct.close().await
    }
}

#[tokio::test]
async fn a_remote_tool_can_return_deep_structured_content() -> Test {
    let rows: Vec<Depth> = serde_json::from_str(include_str!("mcp_result_depth.json"))?;
    for row in rows {
        let nested = (0..row.depth).fold(json!(7), |value, _| Value::Array(vec![value]));
        let data = Value::Object([("data".to_owned(), nested)].into_iter().collect());
        let server = McpHandler::new(McpServerOptions::new("test", "1.0")).tool(Trace::default().echo())?;
        let mut options = ClientOptions::new("local");
        options.protocol = Protocol::Legacy;
        let mut client = Client::connect(
            options,
            DeepPeer {
                direct: Direct(server),
                data,
            },
        )
        .await?;
        let result = client.call("mcp__local__echo", json!({"word":"hi"})).await?;
        assert_eq!(serde_json::to_string(&result)?, row.value);
        client.close().await?;
    }
    Ok(())
}
