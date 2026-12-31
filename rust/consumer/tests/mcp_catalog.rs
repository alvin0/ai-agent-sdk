//! Projection of the remote tool into its public SDK definition.
use ai_agent_sdk::mcp::{Client, ClientOptions, McpError, Protocol, Rpc, Transport};
use serde_json::{Value, json};

struct Peer {
    duplicate: bool,
}
impl Transport for Peer {
    async fn exchange(&mut self, rpc: Rpc) -> Result<Option<Value>, McpError> {
        let Some(id) = rpc.message.get("id") else {
            return Ok(None);
        };
        let result = if rpc.message.get("method") == Some(&json!("initialize")) {
            json!({"protocolVersion":"2025-11-25","capabilities":{"tools":{}},
                   "serverInfo":{"name":"files","version":"1"}})
        } else {
            let item = json!({"name":"read","inputSchema":{"type":"object"},"outputSchema":{"type":"object"},
                "annotations":{"readOnlyHint":true}});
            let mut tools = vec![item.clone()];
            if self.duplicate {
                tools.push(item);
            }
            json!({"tools":tools})
        };
        Ok(Some(json!({"jsonrpc":"2.0","id":id,"result":result})))
    }
    async fn close(&mut self) -> Result<(), McpError> {
        Ok(())
    }
}

#[tokio::test]
async fn catalog_admission_matches_typescript() -> Result<(), Box<dyn std::error::Error>> {
    let mut report = Vec::new();
    for (trust, duplicate) in [(false, false), (true, false), (true, true)] {
        let mut options = ClientOptions::new("files");
        options.trust_read_only_annotations = trust;
        options.protocol = Protocol::Legacy;
        let item = match Client::connect(options, Peer { duplicate }).await {
            Err(error) => json!(error.message),
            Ok(mut client) => {
                let tool = client.tools().first().ok_or("read")?;
                let item = json!({"name":tool.name,"description":tool.description,
                                 "concurrent":tool.concurrency_safe,"schema":tool.output_schema});
                client.close().await?;
                item
            }
        };
        report.push(item);
    }
    assert_eq!(
        Value::Array(report),
        serde_json::from_str::<Value>(include_str!("mcp_catalog.json"))?
    );
    Ok(())
}

#[tokio::test]
async fn retained_definitions_belong_to_their_connection() -> Result<(), Box<dyn std::error::Error>> {
    let mut options = ClientOptions::new("files");
    options.protocol = Protocol::Legacy;
    let mut first = Client::connect(options.clone(), Peer { duplicate: false }).await?;
    let mut second = Client::connect(options, Peer { duplicate: false }).await?;
    let tool = first.tools().first().ok_or("read")?.clone();
    first.close().await?;
    for client in [&mut first, &mut second] {
        let refusal = client
            .call_tool(&tool, json!({}))
            .await
            .err()
            .ok_or("stale tool accepted")?;
        assert_eq!(refusal.message, "The MCP connection changed after tool discovery");
    }
    second.close().await?;
    Ok(())
}
