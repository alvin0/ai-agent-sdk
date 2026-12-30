//! A named Codex provider authenticates each prepared call from the user's login.
mod capture;
mod login_home;
mod provider_peer;
use ai_agent_sdk::{
    Agent, Error, Runtime,
    login::{CodexFile, CodexLogin, CodexTokens, LoginField, LoginFile},
    runtime::http::{CatalogModel, Codex, HttpModel, ProviderConfig},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::net::TcpListener;

type Test = Result<(), Box<dyn std::error::Error>>;
const MODEL: &str = "gpt-6-luna";

#[derive(Deserialize)]
struct Fixture {
    calls: Vec<Call>,
    data: String,
}

#[derive(Deserialize)]
struct Call {
    scoped: bool,
    tokens: CodexTokens,
    catalog: Value,
    resolved: Value,
    sends: Vec<Value>,
    failures: Vec<Value>,
    rotations: u32,
    success: Vec<Value>,
}

async fn serve(listener: TcpListener, data: &str) -> std::io::Result<Vec<Value>> {
    let mut sends = Vec::new();
    for status in [401, 401, 200] {
        let (mut socket, _) = listener.accept().await?;
        let request = provider_peer::request(&mut socket).await?;
        let mut headers = request.headers;
        headers.remove("host");
        headers.remove("content-length");
        sends.push(json!({
            "url":format!("https://chatgpt.com{}",request.path),
            "headers":headers,"body":request.body,
        }));
        provider_peer::reply(socket, status, if status == 200 { data } else { "{}" }).await?;
    }
    Ok(sends)
}

fn provider(scoped: bool, login: CodexLogin, listener: &TcpListener) -> Result<HttpModel, Box<dyn std::error::Error>> {
    let mut config = ProviderConfig::new(Codex {
        originator: scoped.then(|| "custom".into()),
        prompt_cache_key: "fixture-key".to_owned(),
    });
    let mut entry = CatalogModel::new(MODEL);
    entry.name = Some("Example".into());
    config.models.push(entry);
    assert_eq!(config.endpoint(), "https://chatgpt.com/backend-api/codex/responses");
    config.base_url = Some(format!("http://{}/backend-api/codex", listener.local_addr()?));
    Ok(HttpModel::codex(config, Arc::new(login))?)
}

async fn scenario(case: Call, data: &str) -> Test {
    let home = login_home::Home::create()?;
    let path = home.0.join("offline.json");
    let file = CodexFile {
        tokens: LoginField::Value(case.tokens),
        login_id: Some("offline-login".into()),
        ..CodexFile::default()
    };
    let store = LoginFile::at(&path);
    let revision = store.commit(&file, None).await?;
    let issuer = TcpListener::bind("127.0.0.1:0").await?;
    let login = CodexLogin::new(store).issuer(&format!("http://{}", issuer.local_addr()?))?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let model = provider(case.scoped, login, &listener)?;
    assert_eq!(serde_json::to_value(model.catalog())?, case.catalog);
    assert_eq!(serde_json::to_value(model.resolve_model(MODEL)?)?, case.resolved);
    let events = Arc::new(Mutex::new(Vec::new()));
    let runtime = Runtime::builder()
        .model_provider("codex", capture::Capture(model, events.clone()))
        .build()?;
    let calls = run(&runtime, &case.failures);
    let (requests, result) = tokio::select! {
        _=issuer.accept()=>return Err("unexpected token exchange".into()),
        pair=async {tokio::join!(serve(listener,data),calls)}=>pair
    };
    result?;
    runtime.close(Duration::from_secs(1)).await;
    assert_eq!(requests?, case.sends);
    assert_eq!(case.rotations, 0);
    assert_eq!(LoginFile::<CodexFile>::at(path).revision().await?, Some(revision));
    assert_eq!(*events.lock().map_err(|_| "capture failed")?, case.success);
    Ok(())
}

async fn run(runtime: &Runtime, failures: &[Value]) -> Test {
    let agent = Agent::builder("caller")
        .model("codex", MODEL)
        .instructions("Test")
        .memory(false)
        .build()?;
    let invoke = || async { runtime.session(&agent).open()?.run("hello").await };
    let (left, right) = tokio::join!(invoke(), invoke());
    let mut denied = Vec::new();
    for result in [left, right] {
        let Err(Error::Model { code, status, .. }) = result else {
            return Err("expected refusal".into());
        };
        denied.push(json!({"code":code,"status":status}));
    }
    assert_eq!(denied, failures);
    let response = invoke().await?;
    assert_eq!(response.report.model_calls, 1);
    assert_eq!(response.text, "Aé🦋");
    assert_eq!(response.usage.total_tokens, Some(5));
    Ok(())
}

#[tokio::test]
async fn codex_provider_matches_typescript() -> Test {
    let fixture: Fixture = serde_json::from_str(include_str!("codex_provider.json"))?;
    assert_eq!(fixture.calls.len(), 2);
    for call in fixture.calls {
        tokio::time::timeout(Duration::from_secs(10), scenario(call, &fixture.data)).await??;
    }
    Ok(())
}
