//! Traces recorded through the TypeScript session in upgrade-maintenance.spec.ts.
use ai_agent_sdk::{
    Agent, Cancel, Chunk, Compaction, Error, Event, Finish, ModelRequest, Session, SessionBuilder, tool,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test = Result<(), Box<dyn std::error::Error>>;
type Calls = Arc<Mutex<Vec<&'static str>>>;

#[derive(Deserialize)]
struct Case {
    name: String,
    calls: Vec<String>,
    events: Vec<String>,
    bill: Option<u64>,
    restored: Vec<String>,
    count: usize,
    status: String,
}

fn long() -> String {
    "one two three four five six seven eight nine ten ".repeat(200)
}

fn text(value: &str) -> Vec<Result<Chunk, Error>> {
    vec![
        Ok(Chunk::text_start(0)),
        Ok(Chunk::delta(0, value)),
        Ok(Chunk::text_end(0, value)),
        Ok(Chunk::usage(5, 2)),
        Ok(Chunk::Finish(Finish::Stop)),
    ]
}

fn reply(name: &str, number: usize, summary: bool, cancel: &Cancel) -> Vec<Result<Chunk, Error>> {
    match (name, number, summary) {
        ("cancel", _, true) => {
            cancel.cancel("stop");
            text("brief")
        }
        ("long", _, true) => text(&long().repeat(3)),
        ("failure", _, true) => vec![Ok(Chunk::usage(5, 2)), Err(Error::model("SERVER", "broken"))],
        ("overflow", 2, false) => vec![Err(Error::model("CONTEXT_WINDOW_EXCEEDED", "context full"))],
        ("twice", 3, false) => vec![
            Ok(Chunk::tool_call(0, "a", "t", json!({}))),
            Ok(Chunk::usage(5, 2)),
            Ok(Chunk::Finish(Finish::ToolCalls)),
        ],
        (_, _, true) => text("brief"),
        _ => text("ok"),
    }
}

fn builder(name: String, calls: Calls, cancel: Cancel) -> Result<SessionBuilder, Error> {
    let mut agent = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("x")
        .memory(false);
    if name == "twice" {
        agent = agent.tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async {
            Ok(long())
        }));
    }
    let settings = Compaction {
        max_input_tokens: Some(if name == "overflow" { 100_000 } else { 1_000 }),
        retain_tokens: Some(20),
        ..Default::default()
    };
    Ok(agent
        .compaction(Some(settings))
        .build()?
        .session()
        .model_provider("p", move |req: ModelRequest| {
            let summary = req.max_tokens.is_some();
            let mut calls = calls.lock().unwrap_or_else(|e| e.into_inner());
            calls.push(if summary { "summary" } else { "main" });
            futures_util::stream::iter(reply(&name, calls.len(), summary, &cancel))
        }))
}

fn collect(event: Event, trace: &mut Vec<String>) {
    match event {
        Event::CompactionStart { trigger, .. } => trace.push(trigger.kind().into()),
        Event::CompactionEnd {
            error,
            backoff,
            cooldown_steps,
            ..
        } => {
            trace.push(if error.is_some() { "failed" } else { "completed" }.into());
            trace.push(backoff.map_or("", |v| v.kind()).into());
            trace.push(cooldown_steps.map(|n| n.to_string()).unwrap_or_default());
            trace.push(error.unwrap_or_default());
        }
        _ => {}
    }
}

async fn check(case: Case) -> Test {
    let calls = Calls::default();
    let cancel = Cancel::new();
    let mut session = builder(case.name.clone(), calls.clone(), cancel.clone())?.open()?;
    session.run(long()).await?;
    let input = if case.name == "unreachable" {
        long()
    } else {
        "again".into()
    };
    let mut run = session.stream(input).with_cancel(cancel);
    let mut trace = Vec::new();
    while let Some(Ok(event)) = run.next().await {
        collect(event, &mut trace);
    }
    let result = run.finish().await;
    verify_trace(&case, &session, calls, trace)?;
    if case.status == "aborted" {
        assert!(matches!(result, Err(Error::Cancelled { .. })));
    } else {
        assert_eq!(result?.text, "ok");
    }
    if case.name == "unreachable" {
        check_restore(session, case).await?;
    }
    Ok(())
}

fn verify_trace(case: &Case, session: &Session, calls: Calls, trace: Vec<String>) -> Test {
    let report = session.last_report().ok_or("missing report")?;
    let dispatched = calls.lock().map_err(|_| "lock")?.clone();
    assert_eq!(
        dispatched.into_iter().skip(1).collect::<Vec<_>>(),
        case.calls,
        "{}",
        case.name
    );
    assert_eq!(trace, case.events, "{}", case.name);
    assert_eq!(report.usage.total_tokens, case.bill, "{}", case.name);
    assert_eq!(report.model_calls, case.count, "{}", case.name);
    Ok(())
}

async fn check_restore(mut session: Session, case: Case) -> Test {
    let snapshot = session.snapshot()?;
    assert!(serde_json::to_string(&snapshot)?.contains("unreachable-threshold"));
    let mut saved = builder(case.name, Calls::default(), Cancel::new())?.restore(snapshot)?;
    for (source, expected) in [(&mut session, vec![]), (&mut saved, case.restored)] {
        let mut triggers = Vec::new();
        let mut run = source.stream("after");
        while let Some(event) = run.next().await {
            if let Event::CompactionStart { trigger, .. } = event? {
                triggers.push(trigger.kind().to_owned());
            }
        }
        assert_eq!(triggers, expected);
    }
    Ok(())
}

#[tokio::test]
async fn pressure_overflow_backoff_and_billing_match_the_reference() -> Test {
    for case in serde_json::from_str::<Vec<Case>>(include_str!("maintenance.json"))? {
        check(case).await?;
    }
    Ok(())
}

mod loopback;

#[derive(Deserialize)]
struct Wire {
    protocol: String,
    name: String,
    data: String,
    reported: Value,
}

async fn reject(mut socket: tokio::net::TcpStream) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let error = r#"{"error":{"message":"input exceeds the model context window"}}"#;
    let head = format!(
        "HTTP/1.1 400 Bad Request\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        error.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(error.as_bytes()).await?;
    socket.shutdown().await
}

async fn http_overflow(wire: Wire) -> Test {
    use ai_agent_sdk::runtime::http::{HttpModel, ModelProtocol};
    use tokio::net::TcpListener;
    let protocol = match wire.protocol.as_str() {
        "responses" => ModelProtocol::Responses,
        "chat" => ModelProtocol::ChatCompletions,
        "anthropic" => ModelProtocol::AnthropicMessages,
        "gemini" => ModelProtocol::GeminiInteractions,
        _ => return Err(wire.protocol.into()),
    };
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/call", server.local_addr()?);
    let provider = HttpModel::for_protocol(protocol, &url, || async { Ok("local".into()) })?;
    let mut session = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .memory(false)
        .build()?
        .session()
        .model_provider("p", provider)
        .open()?;
    let peer = tokio::spawn(async move {
        for i in 0..4 {
            let (mut socket, _) = server.accept().await?;
            let body = loopback::request(&mut socket, "/call").await?;
            if i == 1 {
                reject(socket).await?;
                continue;
            }
            if i == 2 {
                assert!(body.to_string().contains("4096"));
            }
            loopback::reply(socket, &wire.data).await?;
        }
        Ok::<_, std::io::Error>(())
    });
    session.run(long()).await?;
    let reply = session.run("again").await?;
    peer.await??;
    assert_eq!(reply.report.model_calls, 3);
    let total = wire
        .reported
        .get("totalTokens")
        .and_then(Value::as_u64)
        .ok_or("no usage")?;
    assert_eq!(reply.report.usage.total_tokens, Some(2 * total));
    Ok(())
}

#[tokio::test]
async fn context_overflow_without_a_declared_window_retries_on_each_protocol() -> Test {
    let cases = serde_json::from_str::<Vec<Wire>>(include_str!("http_usage.json"))?;
    let mut count = 0;
    for row in cases.into_iter().filter(|row| row.name == "cached") {
        tokio::time::timeout(std::time::Duration::from_secs(10), http_overflow(row)).await??;
        count += 1;
    }
    assert_eq!(count, 4);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn pressure_uses_the_window_and_releases_a_timed_out_summary() -> Test {
    use futures_util::{StreamExt, stream};
    use std::time::Duration;
    let summary = Cancel::new();
    let closed = summary.clone();
    let mut session = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .memory(false)
        .compaction(Some(Compaction {
            summary_timeout: Some(Duration::from_millis(12)),
            ..Default::default()
        }))
        .build()?
        .session()
        .context_window(2000)
        .model_provider("p", move |request: ModelRequest| {
            if request.max_tokens.is_some() {
                assert_eq!(request.max_tokens, Some(1999));
                closed.cancel("opened");
                stream::iter([Ok(Chunk::usage(4, 2))])
                    .chain(stream::pending())
                    .left_stream()
            } else {
                stream::iter(text("ok")).right_stream()
            }
        })
        .open()?;
    session.run(long()).await?;
    let mut run = session.stream("again");
    let mut failure = None;
    while let Some(event) = run.next().await {
        if let Event::CompactionEnd { error, .. } = event? {
            failure = error;
        }
    }
    let response = run.finish().await?;
    assert_eq!(failure.as_deref(), Some("compaction model operation exceeded 12ms"));
    assert_eq!(summary.reason(), Some("opened"));
    assert_eq!(response.report.model_calls, 2);
    assert_eq!(response.report.usage.total_tokens, Some(13));
    assert_eq!(response.text, "ok");
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn interrupted_summary_retains_billed_progress_and_releases_its_provider() -> Test {
    for drop_run in [false, true] {
        interrupt_summary(drop_run).await?;
    }
    Ok(())
}

fn blocked_summary(current: Arc<Mutex<Option<Cancel>>>) -> Result<Session, Error> {
    use futures_util::{StreamExt, stream};
    Agent::builder("a")
        .model("p", "gpt-6-luna")
        .memory(false)
        .context_window(2_000)
        .build()?
        .session()
        .model_provider("p", move |request: ModelRequest| {
            if request.max_tokens.is_some() {
                let mut open = current.lock().unwrap_or_else(|e| e.into_inner());
                *open = Some(request.cancel);
                stream::iter([Ok(Chunk::UsageProgress(ai_agent_sdk::Usage::new(6, 1)))])
                    .chain(stream::pending())
                    .left_stream()
            } else {
                stream::iter(text("ok")).right_stream()
            }
        })
        .open()
}

async fn await_summary(run: &mut ai_agent_sdk::Run<'_>, observed: &Mutex<Option<Cancel>>) -> Test {
    use std::time::Duration;
    loop {
        if matches!(run.next().await.ok_or("missing start")??, Event::CompactionStart { .. }) {
            break;
        }
    }
    assert!(observed.lock().map_err(|_| "lock")?.is_none());
    assert!(
        tokio::time::timeout(Duration::from_millis(10), run.next())
            .await
            .is_err()
    );
    Ok(())
}

async fn interrupt_summary(drop_run: bool) -> Test {
    let signal = Cancel::new();
    let observed = Arc::new(Mutex::new(None));
    let mut session = blocked_summary(observed.clone())?;
    session.run(long()).await?;
    let mut run = session.stream("again").with_cancel(signal.clone());
    await_summary(&mut run, &observed).await?;
    let local = observed.lock().map_err(|_| "lock")?.take().ok_or("not opened")?;
    if drop_run {
        drop(run);
    } else {
        signal.cancel("halt");
        let notice = run.next().await;
        assert!(matches!(notice, Some(Ok(Event::CompactionEnd { error: Some(reason), .. })) if reason == "halt"));
        assert!(matches!(run.finish().await, Err(Error::Cancelled { .. })));
    }
    assert!(local.reason().is_some());
    let report = session.last_report().ok_or("missing cancelled report")?;
    assert_eq!(report.model_calls, 1);
    assert_eq!(report.usage.total_tokens, Some(7));
    assert!(!report.authoritative);
    session.snapshot()?;
    Ok(())
}

#[tokio::test]
async fn a_shortened_prefix_does_not_hide_messages_of_the_current_turn() -> Test {
    let mut prior = builder("pressure".into(), Calls::default(), Cancel::new())?
        .compaction(None)
        .open()?;
    for _ in 0..4 {
        prior.run(long()).await?;
    }
    let mut session = builder("pressure".into(), Calls::default(), Cancel::new())?.restore(prior.snapshot()?)?;
    let reply = session.run("again").await?;
    assert_eq!(reply.report.model_calls, 2);
    assert!(session.history().len() < prior.history().len());
    assert_eq!(reply.messages.len(), 2);
    assert!(serde_json::to_string(&reply.messages)?.contains("again"));
    Ok(())
}
