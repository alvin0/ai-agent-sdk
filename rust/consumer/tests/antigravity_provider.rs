//! Compare all Cloud Code HTTP requests and SSE output, including replay metadata.
mod login_home;
mod provider_peer;
use ai_agent_sdk::{
    Agent, Error, Model, ModelRequest, ModelStream, Runtime,
    login::{AntigravityFile, AntigravityLogin, AntigravityOptions, LoginFile},
    runtime::http::{Antigravity, CatalogModel, HttpModel, ModelProtocol},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::net::TcpListener;
type Test = Result<(), Box<dyn std::error::Error>>;
const MODEL: &str = "gemini-account-model";

#[derive(Deserialize)]
struct Fixture {
    login: AntigravityFile,
    data: String,
    catalog: Value,
    resolved: Value,
    sends: Vec<Value>,
    failures: Vec<Value>,
    unique: usize,
    success: Vec<Value>,
}

struct FixtureModel(HttpModel);

impl Model for FixtureModel {
    fn stream(&self, mut request: ModelRequest) -> ModelStream {
        // The reference calls the adapter directly without a session. The
        // companion replay test covers the full runtime correlation path.
        request.session_id = None;
        request.system = "Test".into();
        self.0.stream(request)
    }
}

fn collect_id(body: &mut Value, ids: &mut BTreeSet<String>, path: &str, marker: &str) -> std::io::Result<()> {
    let Some(Value::String(value)) = body.pointer_mut(path) else {
        return Err(std::io::Error::other("missing id"));
    };
    assert_eq!(value.strip_prefix("agent-").unwrap_or(value).len(), 36);
    ids.insert(std::mem::replace(value, marker.to_owned()));
    Ok(())
}

async fn serve(listener: TcpListener, fixture: &Fixture) -> Test {
    let mut sends = Vec::new();
    let mut ids = BTreeSet::new();
    for status in [401, 401, 200] {
        let (mut socket, _) = listener.accept().await?;
        let request = provider_peer::request(&mut socket).await?;
        let mut headers = request.headers;
        headers.remove("host");
        headers.remove("content-length");
        let mut body = request.body;
        collect_id(&mut body, &mut ids, "/requestId", "<request>")?;
        collect_id(&mut body, &mut ids, "/request/sessionId", "<session>")?;
        sends.push(json!({
            "url":format!("https://daily-cloudcode-pa.googleapis.com{}",request.path),
            "headers":headers,"body":body,
        }));
        provider_peer::reply(socket, status, if status == 200 { &fixture.data } else { "{}" }).await?;
    }
    assert_eq!(ids.len(), fixture.unique);
    assert_eq!(sends, fixture.sends);
    Ok(())
}

async fn scenario(extended: bool) -> Test {
    let mut fixture: Fixture = serde_json::from_str(include_str!("antigravity_provider.json"))?;
    if extended {
        let unused = format!("{}0{}", "[".repeat(200), "]".repeat(200));
        fixture.data = fixture
            .data
            .replacen("data: {", &format!(r#"data: {{"unused":{unused},"#), 1);
    }
    let home = login_home::Home::create()?;
    let file = LoginFile::at(home.0.join("offline.json"));
    let revision = file.commit(&fixture.login, None).await?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let root = format!("http://{}", listener.local_addr()?);
    let settings = AntigravityOptions {
        base_url: Some(root.clone()),
        token_url: Some(format!("{root}/token")),
        allow_insecure_http: true,
        ..AntigravityOptions::default()
    };
    let login = AntigravityLogin::new(LoginFile::at(file.path()), settings);
    let mut entry = CatalogModel::new(MODEL);
    entry.name = Some("Example".into());
    let config = Antigravity {
        models: vec![entry],
        ..Antigravity::default()
    };
    let events = Arc::new(Mutex::new(Vec::new()));
    let log = events.clone();
    let model = HttpModel::antigravity(config, Arc::new(login))?.on_protocol_chunk(move |chunk| {
        log.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(json!(chunk));
    });
    assert_eq!(serde_json::to_value(model.catalog())?, fixture.catalog);
    assert_eq!(serde_json::to_value(model.resolve_model(MODEL)?)?, fixture.resolved);
    let runtime = Runtime::builder()
        .model_provider("antigravity", FixtureModel(model))
        .build()?;
    let (requests, result) = tokio::join!(serve(listener, &fixture), run(&runtime, &fixture.failures));
    result?;
    requests?;
    runtime.close(Duration::from_secs(1)).await;
    assert_eq!(file.revision().await?, Some(revision));
    assert_eq!(*events.lock().map_err(|_| "capture failed")?, fixture.success);
    Ok(())
}
async fn run(runtime: &Runtime, failures: &[Value]) -> Test {
    let agent = Agent::builder("caller")
        .model("antigravity", MODEL)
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
async fn cloud_code_matches_typescript() -> Test {
    tokio::time::timeout(Duration::from_secs(10), scenario(false)).await?
}

#[test]
fn cloud_code_image_limits_are_model_specific() {
    let protocol = ModelProtocol::Antigravity;
    let text = protocol.stream_defaults(MODEL);
    let image = protocol.stream_defaults("gemini-image-fixture");
    assert_eq!(text.max_event_chars, 1_048_576);
    assert_eq!(image.max_event_chars, 12 * text.max_event_chars);
    assert_eq!(image.idle_timeout_ms, text.idle_timeout_ms);
}

#[derive(Deserialize)]
struct Arguments {
    data: String,
    texts: Vec<String>,
}

async fn arguments() -> Test {
    let case: Arguments = serde_json::from_str(include_str!("antigravity_arguments.json"))?;
    let fixture: Fixture = serde_json::from_str(include_str!("antigravity_provider.json"))?;
    let home = login_home::Home::create()?;
    let file = LoginFile::at(home.0.join("offline.json"));
    file.commit(&fixture.login, None).await?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let root = format!("http://{}", listener.local_addr()?);
    let settings = AntigravityOptions {
        base_url: Some(root.clone()),
        token_url: Some(format!("{root}/token")),
        allow_insecure_http: true,
        ..AntigravityOptions::default()
    };
    let login = AntigravityLogin::new(file, settings);
    let config = Antigravity {
        models: vec![CatalogModel::new(MODEL)],
        ..Antigravity::default()
    };
    let events = Arc::new(Mutex::new(Vec::new()));
    let log = events.clone();
    let model = HttpModel::antigravity(config, Arc::new(login))?.on_protocol_chunk(move |chunk| {
        let event = json!(chunk);
        if let Some(text) = event
            .get("argumentsDelta")
            .or_else(|| event.pointer("/block/arguments"))
            .and_then(Value::as_str)
        {
            log.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(text.to_owned());
        }
    });
    let peer = async {
        let (mut socket, _) = listener.accept().await?;
        provider_peer::request(&mut socket).await?;
        provider_peer::reply(socket, 200, &case.data).await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    let stream = async {
        let mut events = model.stream(ModelRequest::new("antigravity", MODEL));
        while let Some(chunk) = events.next().await {
            chunk?;
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    tokio::try_join!(peer, stream)?;
    assert_eq!(*events.lock().map_err(|_| "capture failed")?, case.texts);
    Ok(())
}

#[tokio::test]
async fn argument_text_matches_typescript() -> Test {
    tokio::time::timeout(Duration::from_secs(10), arguments()).await?
}

#[tokio::test]
async fn cloud_stream_accepts_extensions_without_losing_events() -> Test {
    tokio::time::timeout(Duration::from_secs(10), scenario(true)).await?
}
