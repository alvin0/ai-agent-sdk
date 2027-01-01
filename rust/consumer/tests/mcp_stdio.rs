//! Spawn a Rust MCP peer without Node, with a minimal test environment.
mod login_home;
use ai_agent_sdk::mcp::{ClientOptions, StdioOptions, connect_stdio};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Duration, timeout};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
const COMMAND: &str = env!("CARGO_BIN_EXE_mcp-fixture");

#[derive(Deserialize)]
struct Fixture {
    errors: Vec<String>,
    failed: Value,
    success: Value,
}

fn options() -> ClientOptions {
    let mut client = ClientOptions::new("math");
    client.client_name = "demo".into();
    client.client_version = "1.0".into();
    client
}

async fn scenario() -> Test<Value> {
    let home = login_home::Home::create()?;
    let mut stdio = StdioOptions::new(COMMAND)?;
    stdio.env.insert("HOME".into(), home.0.to_string_lossy().into_owned());
    stdio.env.insert("MCP_FIXTURE".into(), "🍎".into());
    let mut client = connect_stdio(options(), stdio).await?;
    let first = client.revision();
    client.refresh().await?;
    let names = client.tools().iter().map(|tool| tool.name.clone()).collect::<Vec<_>>();
    let name = names.first().ok_or("missing tool")?;
    let result = client.call(name, json!({"a":2,"b":40})).await?;
    let report = json!({"first":first,"catalogRevision":client.revision(),"names":names,
        "status":client.status(),"result":result});
    client.close().await?;
    client.close().await?;
    assert_eq!(client.status(), "closed");
    Ok(report)
}

#[tokio::test]
async fn stdio_matches_typescript() -> Test {
    #[derive(Deserialize)]
    struct Report {
        stdio: Fixture,
    }
    let Report { stdio: fixture } = serde_json::from_str(include_str!("mcp_peers.json"))?;
    let mut errors = Vec::new();
    for command in ["", "  ", "\u{feff}\t"] {
        errors.push(StdioOptions::new(command).err().ok_or("expected rejection")?.message);
    }
    assert_eq!(errors, fixture.errors);
    let missing = StdioOptions::new("/missing/PRIVATE_MCP_COMMAND")?;
    let error = connect_stdio(options(), missing)
        .await
        .err()
        .ok_or("expected startup failure")?;
    assert_eq!(
        json!({"code":error.code,"stage":error.stage,"failure":error.failure}),
        fixture.failed
    );
    assert!(!error.to_string().contains("PRIVATE_MCP_COMMAND"));
    assert_eq!(timeout(Duration::from_secs(10), scenario()).await??, fixture.success);
    Ok(())
}

#[tokio::test]
async fn oversized_reply_and_cancelled_start_reap_the_peer() -> Test {
    let home = login_home::Home::create()?;
    let mut limit = StdioOptions::new(COMMAND)?;
    limit.env.insert("HOME".into(), home.0.to_string_lossy().into_owned());
    limit.max_buffer_size = 16;
    let failure = timeout(Duration::from_secs(5), connect_stdio(options(), limit)).await?;
    assert!(failure.is_err());
    let mut slow = StdioOptions::new(COMMAND)?;
    slow.env.insert("HOME".into(), home.0.to_string_lossy().into_owned());
    slow.args.push("--stall".into());
    let pending = connect_stdio(options(), slow);
    assert!(timeout(Duration::from_millis(80), pending).await.is_err());
    Ok(())
}

async fn exchange(mode: &str) -> Test<Value> {
    let home = login_home::Home::create()?;
    let mut child = StdioOptions::new(COMMAND)?;
    child.env.insert("HOME".into(), home.0.to_string_lossy().into_owned());
    child.args.push(mode.into());
    let mut client = options();
    client.protocol = ai_agent_sdk::mcp::Protocol::Legacy;
    let mut client = connect_stdio(client, child).await?;
    client.refresh().await?;
    let name = client.tools().first().ok_or("missing tool")?.name.clone();
    if mode == "cancel" {
        let early = ai_agent_sdk::Cancel::new();
        early.cancel("early");
        let skipped = client.call_cancellable(&name, json!({}), &early).await;
        assert_eq!(skipped.err().ok_or("not skipped")?.message, "early");
        let signal = ai_agent_sdk::Cancel::new();
        let stop = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            signal.cancel("stop");
        };
        let (call, ()) = tokio::join!(client.call_cancellable(&name, json!({}), &signal), stop);
        let error = call.err().ok_or("not cancelled")?;
        assert_eq!(error.message, "stop");
    }
    let reply = client.call(&name, json!({})).await?;
    client.close().await?;
    Ok(serde_json::to_value(reply)?)
}

#[tokio::test]
async fn server_requests_and_late_responses_do_not_consume_the_next_reply() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("mcp_interleaving.json"))?;
    for mode in ["ping", "stray", "cancel"] {
        let result = timeout(Duration::from_secs(5), exchange(mode)).await??;
        assert_eq!(fixture.get(mode), Some(&result));
    }
    Ok(())
}

#[tokio::test]
async fn stdio_reports_the_json_depth_limit_in_the_connection_source() -> Test {
    use std::error::Error;
    let home = login_home::Home::create()?;
    for depth in [200, 100_000] {
        let mut peer = StdioOptions::new(COMMAND)?;
        peer.env.insert("HOME".into(), home.0.to_string_lossy().into_owned());
        peer.args.push(format!("depth-{depth}"));
        let mut config = options();
        config.protocol = ai_agent_sdk::mcp::Protocol::Legacy;
        let startup = timeout(Duration::from_secs(5), connect_stdio(config, peer)).await?;
        let error = startup.err().ok_or("unexpected connection")?;
        let cause = error
            .source()
            .and_then(|e| e.downcast_ref::<ai_agent_sdk::mcp::McpError>())
            .ok_or("missing MCP cause")?;
        assert!(cause.message.contains("recursion limit exceeded"), "{cause}");
    }
    Ok(())
}
