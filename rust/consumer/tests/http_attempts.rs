//! Shared with upgrade-http-attempts.spec.ts. The first send never finishes normally.
mod loopback;
use ai_agent_sdk::{
    Agent, Event, Runtime,
    runtime::http::{HttpModel, ModelProtocol, Retry},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::timeout,
};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Case {
    name: String,
    tape: Vec<String>,
    reported: Value,
    authoritative: bool,
    attempts: Vec<Value>,
    progress: Vec<Value>,
}

async fn serve(server: TcpListener, tape: Vec<String>, hang: bool) -> std::io::Result<()> {
    for data in tape {
        let (mut socket, _) = server.accept().await?;
        loopback::request(&mut socket, "/messages").await?;
        if hang {
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            socket.write_all(head.as_bytes()).await?;
            socket.write_all(data.as_bytes()).await?;
            assert_eq!(socket.read(&mut [0]).await?, 0);
        } else {
            loopback::reply(socket, &data).await?;
        }
    }
    Ok(())
}

fn runtime_for(url: &str, name: &str, failover: bool) -> Result<Runtime, ai_agent_sdk::Error> {
    let protocol = ModelProtocol::AnthropicMessages;
    let mut provider = HttpModel::for_protocol(protocol, url, || async { Ok("local".into()) })?;
    if name == "timeout" {
        provider = provider.with_attempt_timeout(Duration::from_millis(500));
    } else if name == "retried" && !failover {
        provider = provider.with_retry(Retry {
            max_retries: 1,
            initial_delay_ms: 1,
            max_delay_ms: 1,
            codes: vec!["SERVER".into()],
        });
    }
    if failover {
        Runtime::builder()
            .model_provider("physical", provider)
            .failover("local", [("physical", "first"), ("physical", "second")])
            .build()
    } else {
        Runtime::builder().model_provider("local", provider).build()
    }
}

async fn verify(row: Case, failover: bool) -> Test {
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/messages", server.local_addr()?);
    let runtime = runtime_for(&url, &row.name, failover)?;
    let hang = row.name == "timeout";
    let agent = Agent::builder("client").model("local", "test").build()?;
    let mut session = runtime.session(&agent).open()?;
    let peer = tokio::spawn(serve(server, row.tape, hang));
    let mut reader = session.stream("hello");
    let mut progress = Vec::new();
    while let Some(Ok(event)) = reader.next().await {
        if let Event::UsageProgress(usage) = event {
            progress.push(serde_json::to_value(usage)?);
        }
    }
    let result = reader.finish().await;
    assert_eq!(result.is_ok(), row.name == "retried", "{result:?}");
    peer.await??;
    let report = session.last_report().ok_or("missing report")?;
    assert_eq!(serde_json::to_value(report.usage)?, row.reported, "{}", row.name);
    assert_eq!(progress, row.progress);
    assert_eq!(report.authoritative, row.authoritative);
    assert_eq!(runtime.usage().tokens, report.usage);
    assert_eq!(runtime.usage().incomplete_runs, 1);
    let attempts = report
        .attempts
        .iter()
        .map(|item| json!({"coverage":item.coverage, "reported":item.usage}))
        .collect::<Vec<_>>();
    assert_eq!(attempts, row.attempts);
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

#[tokio::test]
async fn broken_retried_and_timed_out_bills() -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("http_attempts.json"))?;
    assert_eq!(cases.len(), 3);
    for row in cases {
        timeout(Duration::from_secs(10), verify(row, false)).await??;
    }
    Ok(())
}

#[tokio::test]
async fn progress_does_not_commit_a_failing_route() -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("http_attempts.json"))?;
    let row = cases
        .into_iter()
        .find(|row| row.name == "retried")
        .ok_or("missing retry")?;
    timeout(Duration::from_secs(10), verify(row, true)).await??;
    Ok(())
}
