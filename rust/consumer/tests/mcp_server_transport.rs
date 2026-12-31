//! Check the public HTTP policy against the Node middleware and fetch handler.
use ai_agent_sdk::{
    Cancel, OperationEvidence,
    mcp::{HeaderPolicy, HttpRequest, McpHandler, McpServerOptions, McpWebServer},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[test]
fn host_and_origin_filters_match_the_official_middleware() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("mcp_server_transport.json"))?;
    for group in ["hosts", "origins"] {
        let cases = fixture.get(group).and_then(Value::as_array).ok_or("missing cases")?;
        for case in cases {
            let value = case.get("value").and_then(Value::as_str).ok_or("value")?;
            let local = case.get("local") == Some(&json!(true));
            let policy = if local {
                HeaderPolicy::localhost()
            } else {
                HeaderPolicy::new(["sdk.example"])
            };
            let rejection = if group == "hosts" {
                policy.check_host(value)
            } else {
                policy.check_origin(value)
            };
            let reply = match &rejection {
                Some(response) => json!([response.status, serde_json::from_slice::<Value>(&response.body)?]),
                None => json!([]),
            };
            assert_eq!(
                *case,
                json!({"value":value,"local":local,"accepted":rejection.is_none(),"reply":reply})
            );
        }
    }
    Ok(())
}

#[derive(Default, Clone)]
struct Log(Arc<Mutex<Vec<Value>>>);
impl Log {
    fn record(&self, row: Value) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(row);
    }
    fn evidence(&self, event: OperationEvidence) {
        let row = json!(event);
        if row.get("integrationFamily") == Some(&json!("mcp-web-server")) {
            self.record(json!(
                ["integrationOperation", "kind", "status", "errorCode"].map(|key| row.get(key))
            ));
        }
    }
    fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }
}
fn listen_request(valid: bool) -> Test<HttpRequest> {
    let method = "subscriptions/listen";
    let version = "2026-07-28";
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion":version,
        "io.modelcontextprotocol/clientInfo":{"name":"fixture","version":"1"},
        "io.modelcontextprotocol/clientCapabilities":{},
    });
    let notifications = json!({"toolsListChanged":true,"promptsListChanged":true,"resourcesListChanged":true});
    let params = if valid {
        json!({"_meta":meta,"notifications":notifications})
    } else {
        json!({"_meta":meta})
    };
    let request = json!({"jsonrpc":"2.0","method":method,"id":4,"params":params});
    Ok(HttpRequest {
        method: "POST".into(),
        url: "https://fixture.example/mcp".into(),
        headers: vec![
            ("content-type".into(), "application/json".into()),
            ("accept".into(), "application/json, text/event-stream".into()),
            ("mcp-protocol-version".into(), version.into()),
            ("mcp-method".into(), method.into()),
        ],
        body: Some(serde_json::to_vec(&request)?),
    })
}
async fn listen(limit: u32, valid: bool) -> Test<Value> {
    let mut options = McpServerOptions::new("limited", "1");
    options.max_subscriptions = limit;
    let errors = Log::default();
    let logs = Log::default();
    let observed = errors.clone();
    let evidence = logs.clone();
    let server = McpWebServer::new(McpHandler::new(options))
        .on_http_error(move |e| observed.record(json!(e.message)))
        .on_evidence(move |e| evidence.evidence(e));
    let reply = server.fetch(listen_request(valid)?, None, Cancel::new()).await?;
    server.notifier().tools_changed();
    server.close().await;
    let mime = reply
        .headers
        .iter()
        .find(|(key, _)| key == "content-type")
        .map(|(_, value)| value);
    let text = String::from_utf8(reply.body)?;
    let mut replies = text
        .lines()
        .filter_map(|s| s.strip_prefix("data: "))
        .map(serde_json::from_str)
        .collect::<serde_json::Result<Vec<Value>>>()?;
    if replies.is_empty() {
        replies.push(serde_json::from_str(&text)?);
    }
    Ok(json!({"mime":mime,"status":reply.status,"replies":replies,"errors":errors.take(),"evidence":logs.take()}))
}

#[tokio::test]
async fn subscriptions_advertise_only_available_notifications() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("mcp_server_transport.json"))?;
    for (name, limit, valid) in [("listen", 1, true), ("refused", 0, true), ("invalid", 1, false)] {
        assert_eq!(fixture.get(name), Some(&listen(limit, valid).await?), "{name}");
    }
    Ok(())
}

#[tokio::test]
async fn raw_http_body_limits_apply_before_dispatch() -> Test {
    let mut options = McpServerOptions::new("fixture", "1");
    options.max_request_body_size = 4;
    let server = McpWebServer::new(McpHandler::new(options));
    let mut cases = Vec::new();
    for declared in [true, false] {
        let mut request = listen_request(true)?;
        request.body = None;
        if declared {
            request.headers.push(("content-length".into(), "5".into()));
        }
        let mut bytes = b"12345".as_slice();
        let reply = server.fetch_stream((request, &mut bytes), None, Cancel::new()).await?;
        let response: Value = serde_json::from_slice(&reply.body)?;
        let connection = reply
            .headers
            .iter()
            .find(|(key, _)| key == "connection")
            .map(|(_, v)| v);
        let reads = u8::from(bytes.is_empty());
        cases.push(json!({"status":reply.status,"reads":reads,"connection":connection,"response":response}));
    }
    let fixture: Value = serde_json::from_str(include_str!("mcp_server_transport.json"))?;
    assert_eq!(fixture.get("body"), Some(&json!(cases)));
    Ok(())
}
