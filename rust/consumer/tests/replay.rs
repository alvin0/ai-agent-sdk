//! Compare real outbound request bodies with the 0.1.19 HTTP serializers.
mod loopback;
use ai_agent_sdk::{
    Agent, Runtime, SessionSnapshot,
    runtime::http::{HttpModel, ModelProtocol},
    tool,
};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;
use tokio::{net::TcpListener, time::timeout};
type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Fixture {
    first: String,
    done: String,
    inputs: Vec<Value>,
    text: String,
}

#[tokio::test]
async fn gemini_replays_signed_thought_before_tool_and_after_restore() -> Test {
    run(ModelProtocol::GeminiInteractions, "gemini", include_str!("replay.json")).await
}

#[tokio::test]
async fn chat_replays_reasoning_only_in_the_current_turn() -> Test {
    run(
        ModelProtocol::ChatCompletions,
        "openai",
        include_str!("chat-replay.json"),
    )
    .await
}

fn project(mut body: Value) -> std::io::Result<Value> {
    if let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) {
        messages.retain(|m| m.get("role").and_then(Value::as_str) == Some("assistant"));
        return Ok(Value::Array(std::mem::take(messages)));
    }
    body.get_mut("input")
        .map(Value::take)
        .ok_or_else(|| std::io::Error::other("input"))
}

async fn run(protocol: ModelProtocol, route: &str, raw: &str) -> Test {
    let Fixture {
        first,
        done,
        inputs,
        text,
    } = serde_json::from_str(raw)?;
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/reply", server.local_addr()?);
    let provider = HttpModel::for_protocol(protocol, &url, || async { Ok("local".into()) })?;
    let runtime = Runtime::builder().model_provider(route, provider).build()?;
    let agent = Agent::builder("a")
        .instructions("Check")
        .model(route, "gpt-6-luna")
        .tool(tool(
            "t",
            "t",
            serde_json::json!({"type":"object"}),
            |_: Value, _| async { Ok(Value::from(1)) },
        ))
        .build()?;
    let mut session = runtime.session(&agent).open()?;
    let peer = tokio::spawn(async move {
        let mut sent = Vec::new();
        for data in [&first, &done, &done] {
            let (mut socket, _) = server.accept().await?;
            let body = loopback::request(&mut socket, "/reply").await?;
            sent.push(project(body)?);
            loopback::reply(socket, data).await?;
        }
        Ok::<_, std::io::Error>(sent)
    });
    let wait = Duration::from_secs(8);
    let reply = timeout(wait, session.run("lookup")).await??;
    assert_eq!(reply.text, text);
    let snapshot: SessionSnapshot = serde_json::from_slice(&serde_json::to_vec(&session.snapshot()?)?)?;
    drop(session);
    let mut resumed = runtime.session(&agent).restore(snapshot)?;
    timeout(wait, resumed.run("again")).await??;
    let actual = timeout(wait, peer).await???;
    runtime.close(Duration::from_secs(1)).await;
    assert_eq!(actual, inputs);
    Ok(())
}
