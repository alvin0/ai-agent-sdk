//! Compare signed Cloud Code requests through a live session and JSON snapshot restore.
mod login_home;
mod provider_peer;
use ai_agent_sdk::{
    Agent, Event, Runtime, SessionSnapshot,
    login::{AntigravityFile, AntigravityLogin, AntigravityOptions, LoginFile},
    runtime::http::{Antigravity, CatalogModel, HttpModel},
    tool,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpListener, time::timeout};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
const MODEL: &str = "gemini-account-model";

#[derive(Deserialize)]
struct Fixture {
    login: AntigravityFile,
    first: String,
    done: String,
    inputs: Vec<Value>,
    events: Vec<Value>,
    calls: Vec<String>,
    text: Vec<String>,
}

async fn peer(listener: TcpListener, case: &Fixture) -> Test<(Vec<Value>, Vec<String>)> {
    let mut ids = BTreeSet::new();
    let mut sessions = Vec::new();
    let mut inputs = Vec::new();
    for data in [&case.first, &case.done, &case.done] {
        let (mut socket, _) = listener.accept().await?;
        let request = provider_peer::request(&mut socket).await?;
        assert_eq!(request.path, "/v1internal:streamGenerateContent?alt=sse");
        assert_eq!(
            request.headers.get("authorization").map(String::as_str),
            Some("Bearer fixture-token")
        );
        let body = request.body;
        let text = |key: &str| {
            body.pointer(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or("missing field")
        };
        ids.insert(text("/requestId")?);
        sessions.push(text("/request/sessionId")?);
        inputs.push(body.pointer("/request/contents").ok_or("missing contents")?.clone());
        provider_peer::reply(socket, 200, data).await?;
    }
    assert_eq!(ids.len(), 3);
    Ok((inputs, sessions))
}

async fn exercise(runtime: &Runtime, case: &Fixture) -> Test<String> {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = calls.clone();
    let agent = Agent::builder("a")
        .instructions("Check")
        .model("antigravity", MODEL)
        .tool(tool("t", "t", json!({"type":"object"}), move |_: Value, ctx| {
            log.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(ctx.call_id);
            async { Ok(Value::from(1)) }
        }))
        .build()?;
    let mut session = runtime.session(&agent).open()?;
    let mut events = Vec::new();
    let mut run = session.stream("lookup");
    while let Some(event) = run.next().await {
        let event = event?;
        if let Event::ReasoningDelta { text, kind, .. } | Event::AssistantReasoning { text, kind } = &event {
            events.push(json!([event.kind(), text, kind]));
        }
    }
    let first = run.finish().await?;
    let saved = serde_json::to_vec(&session.snapshot()?)?;
    drop(session);
    let snapshot: SessionSnapshot = serde_json::from_slice(&saved)?;
    let mut restored = runtime.session(&agent).restore(snapshot)?;
    let next = restored.run("again").await?;
    assert_eq!([first.text, next.text].as_slice(), case.text.as_slice());
    assert_eq!(events, case.events);
    assert_eq!(*calls.lock().map_err(|_| "tool trace")?, case.calls);
    let data: Value = serde_json::from_slice(&saved)?;
    Ok(data
        .get("sessionId")
        .and_then(Value::as_str)
        .ok_or("missing session")?
        .to_owned())
}

async fn scenario() -> Test {
    let case: Fixture = serde_json::from_str(include_str!("antigravity_replay.json"))?;
    let home = login_home::Home::create()?;
    let file = LoginFile::at(home.0.join("fixture.json"));
    file.commit(&case.login, None).await?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let root = format!("http://{}", listener.local_addr()?);
    let options = AntigravityOptions {
        base_url: Some(root.clone()),
        token_url: Some(format!("{root}/token")),
        allow_insecure_http: true,
        ..Default::default()
    };
    let login = AntigravityLogin::new(file, options);
    let config = Antigravity {
        models: vec![CatalogModel::new(MODEL)],
        ..Default::default()
    };
    let model = HttpModel::antigravity(config, Arc::new(login))?;
    let runtime = Runtime::builder().model_provider("antigravity", model).build()?;
    let ((sent, ids), session) = tokio::try_join!(peer(listener, &case), exercise(&runtime, &case))?;
    runtime.close(Duration::from_secs(1)).await;
    assert_eq!(sent, case.inputs);
    assert!(!session.is_empty());
    assert_eq!(ids, vec![session; 3]);
    Ok(())
}

#[tokio::test]
async fn signed_replay_and_session_match_typescript() -> Test {
    timeout(Duration::from_secs(10), scenario()).await?
}
