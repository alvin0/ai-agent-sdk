//! A trusted HTTP adapter can hand unary JSON-RPC to Rust after authentication.
use ai_agent_sdk::{
    Agent, Chunk, Finish, ModelRequest, Runtime,
    a2a::{AgentCard, AgentServer, InMemoryTaskStore, ServerCallContext},
};
use serde_json::{Value, json};
use std::time::Duration;

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Peer = AgentServer<InMemoryTaskStore>;

async fn request(server: &Peer, owner: &ServerCallContext, method: &str, params: Value) -> Test<Value> {
    let body = serde_json::to_vec(&json!({"jsonrpc":"2.0","id":9,"method":method,"params":params}))?;
    Ok(serde_json::from_slice(&server.handle_json_rpc(owner, &body).await?)?)
}

fn normalize(body: &mut Value) {
    if let Some(fields) = body.as_object_mut() {
        for (name, value) in fields {
            match name.as_str() {
                "timestamp" => *value = json!("at"),
                "messageId" if value != "m1" => *value = json!("REPLY"),
                "id" | "artifactId" | "taskId" if value.is_string() => *value = json!("ID"),
                _ => normalize(value),
            }
        }
    } else if let Some(items) = body.as_array_mut() {
        for value in items {
            normalize(value);
        }
    }
}

#[tokio::test]
async fn sends_unary_tasks_handles_card_discovery_and_scopes_lookup() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("a2a_handler.json"))?;
    let runtime = Runtime::builder()
        .model_provider("offline", |_: ModelRequest| {
            futures_util::stream::iter([Ok(Chunk::text_end(0, "echo 1")), Ok(Chunk::Finish(Finish::Stop))])
        })
        .build()?;
    let agent = Agent::builder("peer").model("offline", "test").build()?;
    let card = AgentCard::new("peer", "https://peer.example/rpc")?;
    let server = AgentServer::new(card, runtime.clone(), agent, InMemoryTaskStore::default());
    let owner = ServerCallContext::authenticated("org", "worker");
    let views = [
        request(&server, &owner, "Unknown", json!({})).await?,
        request(&server, &owner, "GetTask", json!({"id":"absent"})).await?,
        request(&server, &owner, "CancelTask", json!({"id":"absent"})).await?,
    ];
    assert_eq!(fixture.pointer("/rpc/views"), Some(&json!(views)));
    let message = fixture.pointer("/rpc/message").ok_or("missing message")?;
    let mut response = request(&server, &owner, "SendMessage", json!({"message":message})).await?;
    let task = response.pointer("/result/task").ok_or("no task")?;
    let id = task.get("id").and_then(Value::as_str).ok_or("no ID")?;
    let lookup = request(&server, &owner, "GetTask", json!({"id":id})).await?;
    assert_eq!(lookup.get("result"), Some(task));
    let other = ServerCallContext::authenticated("org", "other");
    let hidden = request(&server, &other, "GetTask", json!({"id":id})).await?;
    assert_eq!(
        hidden.pointer("/error/code"),
        fixture.pointer("/rpc/views/1/error/code")
    );
    assert_eq!(server.agent_card().endpoint()?, "https://peer.example/rpc");
    normalize(&mut response);
    assert_eq!(fixture.pointer("/rpc/normalized"), Some(&response));
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

#[tokio::test]
async fn deep_request_is_a_protocol_error_without_starting_the_agent() -> Test {
    let runtime = Runtime::builder().build()?;
    let agent = Agent::builder("peer").model("offline", "gpt-6-luna").build()?;
    let card = AgentCard::new("peer", "https://peer.example/rpc")?;
    let server = AgentServer::new(card, runtime.clone(), agent, InMemoryTaskStore::default());
    let owner = ServerCallContext::authenticated("org", "worker");
    for depth in [200, 100_000] {
        let start = r#"{"jsonrpc":"2.0","id":9,"method":"SendMessage","params":{"message":{"parts":[{"data":{"key":"#;
        let end = r#"}}]}}}"#;
        let body = format!("{start}{}7{}{end}", "[".repeat(depth), "]".repeat(depth));
        let reply = server.handle_json_rpc(&owner, body.as_bytes()).await?;
        let error: Value = serde_json::from_slice(&reply)?;
        assert_eq!(error.pointer("/error/code"), Some(&json!(-32602)));
        let text = error
            .pointer("/error/message")
            .and_then(Value::as_str)
            .ok_or("missing cause")?;
        assert!(text.contains("recursion limit exceeded"), "{text}");
    }
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}
