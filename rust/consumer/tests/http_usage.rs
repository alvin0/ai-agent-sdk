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
