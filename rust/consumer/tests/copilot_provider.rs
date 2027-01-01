//! Exercise GitHub exchange and both Copilot protocols with invented credentials.
mod capture;
mod login_home;
mod oauth_peer;
mod provider_peer;
use ai_agent_sdk::{
    Agent, Error, Runtime,
    login::{CopilotFile, CopilotTokens, LoginFile},
    runtime::http::{CatalogModel, Copilot, CopilotEndpoint, CopilotModel},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::net::TcpListener;
type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Fixture {
    login: CopilotFile,
    token: Value,
    data: Streams,
    calls: Vec<Call>,
}

#[derive(Deserialize)]
struct Streams {
    responses: String,
    chat: String,
}

#[derive(Deserialize)]
struct Call {
    id: String,
    #[serde(rename = "override")]
    forced: bool,
    catalog: Value,
    resolved: Value,
    decisions: Vec<Value>,
    sends: Vec<Value>,
    failures: Vec<Value>,
    exchanges: usize,
    success: Vec<Value>,
}

fn normalize(value: &mut String, ids: &mut Vec<String>) {
    assert_eq!(value.len(), 36);
    assert_eq!(value.get(14..15), Some("4"));
    let position = ids.iter().position(|id| id == value).unwrap_or_else(|| {
        let index = ids.len();
        ids.push(value.clone());
        index
    });
    *value = format!("uuid-{position}");
}

async fn serve(listener: TcpListener, data: &Streams) -> std::io::Result<Vec<Value>> {
    let mut sends = Vec::new();
    let mut ids = Vec::new();
    for status in [401, 401, 200] {
        let (mut socket, _) = listener.accept().await?;
        let request = provider_peer::request(&mut socket).await?;
        let mut headers = request.headers;
        headers.remove("host");
        headers.remove("content-length");
        let mut body = request.body;
        normalize(
            headers
                .get_mut("x-request-id")
                .ok_or_else(|| std::io::Error::other("no request id"))?,
            &mut ids,
        );
        if let Some(Value::String(key)) = body.get_mut("prompt_cache_key") {
            normalize(key, &mut ids);
        }
        let data = if request.path == "/responses" {
            &data.responses
        } else {
            &data.chat
        };
        sends.push(json!({
            "url":format!("https://api.githubcopilot.com{}",request.path),
            "headers":headers,"body":body,
        }));
        provider_peer::reply(socket, status, if status == 200 { data } else { "{}" }).await?;
    }
    Ok(sends)
}

async fn scenario(case: &Call, fixture: &Fixture) -> Test {
    let home = login_home::Home::create()?;
    let file = LoginFile::at(home.0.join("offline.json"));
    let revision = file.commit(&fixture.login, None).await?;
    let issuer = TcpListener::bind("127.0.0.1:0").await?;
    let login = CopilotTokens::new(LoginFile::at(file.path())).api_root(&format!("http://{}", issuer.local_addr()?))?;
    let mut config = Copilot::default();
    if case.forced {
        config.overrides.insert(case.id.clone(), CopilotEndpoint::Responses);
    }
    let mut entry = CatalogModel::new(&case.id);
    entry.name = Some("Example".into());
    config.models.push(entry);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    config.base_url = Some(format!("http://{}", listener.local_addr()?));
    let decisions = Arc::new(Mutex::new(Vec::new()));
    let log = decisions.clone();
    let model = CopilotModel::new(config, Arc::new(login))?.on_endpoint(move |decision| {
        log.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(json!(decision));
    });
    assert_eq!(serde_json::to_value(model.catalog())?, case.catalog);
    assert_eq!(serde_json::to_value(model.resolve_model(&case.id)?)?, case.resolved);
    let events = Arc::new(Mutex::new(Vec::new()));
    let runtime = Runtime::builder()
        .model_provider("copilot", capture::Capture(model, events.clone()))
        .build()?;
    let trace = oauth_peer::Trace::default();
    let (requests, result, exchange) = tokio::join!(
        serve(listener, &fixture.data),
        run(&runtime, &case.id, &case.failures),
        trace.serve(issuer, vec![(200, fixture.token.clone())])
    );
    result?;
    exchange?;
    runtime.close(Duration::from_secs(1)).await;
    assert_eq!(trace.take().len(), case.exchanges);
    assert_eq!(requests?, case.sends);
    assert_eq!(file.revision().await?, Some(revision));
    assert_eq!(*events.lock().map_err(|_| "capture failed")?, case.success);
    assert_eq!(*decisions.lock().map_err(|_| "log failed")?, case.decisions);
    Ok(())
}
async fn run(runtime: &Runtime, id: &str, failures: &[Value]) -> Test {
    let agent = Agent::builder("caller")
        .model("copilot", id)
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
async fn copilot_provider_matches_typescript() -> Test {
    let fixture: Fixture = serde_json::from_str(include_str!("copilot_provider.json"))?;
    assert_eq!(fixture.calls.len(), 3);
    for call in &fixture.calls {
        tokio::time::timeout(Duration::from_secs(10), scenario(call, &fixture)).await??;
    }
    Ok(())
}

const ID: &str = "gpt-6-luna";

async fn observe_options(
    listener: TcpListener,
    model: impl ai_agent_sdk::Model + 'static,
    data: &str,
    expected: &Value,
) -> Test {
    let runtime = Runtime::builder().model_provider("fixture", model).build()?;
    let agent = Agent::builder("a")
        .model("fixture", ID)
        .instructions("Answer.")
        .memory(false)
        .build()?;
    let mut session = runtime.session(&agent).open()?;
    let peer = async {
        let (mut socket, _) = listener.accept().await?;
        let request = provider_peer::request(&mut socket).await?;
        provider_peer::reply(socket, 200, data).await?;
        Ok::<_, std::io::Error>(request)
    };
    let (request, result) = tokio::join!(peer, session.run("hello"));
    let request = request?;
    assert_eq!(result?.text, "Aé🦋");
    let mut actual = vec![json!("installed"), json!(request.path.trim_start_matches('/'))];
    for name in ["editor-version", "editor-plugin-version", "authorization", "x-tenant"] {
        actual.push(json!(request.headers.get(name)));
    }
    assert_eq!(&Value::Array(actual), expected);
    Ok(())
}

async fn installed_options() -> Test {
    use ai_agent_sdk::runtime::http::{HttpModel, OpenAi, ProviderConfig};
    let fixture: Fixture = serde_json::from_str(include_str!("copilot_provider.json"))?;
    let expected: Value = serde_json::from_str(include_str!("provider_getters.json"))?;
    let open = expected.pointer("/open/events/0").ok_or("no OpenAI request")?;
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let mut config = ProviderConfig::new(OpenAi::default());
    config.base_url = Some(format!("http://{}", server.local_addr()?));
    config.headers.insert("x-tenant".into(), "new".into());
    config.models.push(CatalogModel::new(ID));
    let model = HttpModel::named(config, || async { Ok("renewed".into()) })?;
    observe_options(server, model, &fixture.data.responses, open).await?;

    let home = login_home::Home::create()?;
    let file = LoginFile::at(home.0.join("offline.json"));
    file.commit(&fixture.login, None).await?;
    let issuer = TcpListener::bind("127.0.0.1:0").await?;
    let login = CopilotTokens::new(file)
        .api_root(&format!("http://{}", issuer.local_addr()?))?
        .editor("fixture/0.1".into(), "test/2".into());
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let config = Copilot {
        responses_model_prefixes: Some(vec!["gpt-6".into()]),
        base_url: Some(format!("http://{}", listener.local_addr()?)),
        models: vec![CatalogModel::new(ID)],
        ..Default::default()
    };
    let model = CopilotModel::new(config, Arc::new(login))?;
    let trace = oauth_peer::Trace::default();
    let token = json!({"token":"fixture","expires_at":2_200_000_000u64});
    let pilot = expected.pointer("/pilot/events/1").ok_or("no Copilot request")?;
    let (observed, exchange) = tokio::join!(
        observe_options(listener, model, &fixture.data.responses, pilot),
        trace.serve(issuer, vec![(200, token)]),
    );
    exchange?;
    observed?;
    assert_eq!(trace.take().len(), 1);
    Ok(())
}

#[tokio::test]
async fn transports_use_configured_headers_and_prefixes() -> Test {
    tokio::time::timeout(Duration::from_secs(10), installed_options()).await?
}

#[test]
fn typed_overrides_accept_only_supported_copilot_endpoints() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("copilot_inputs.json"))?;
    let expected = fixture
        .get("overrides")
        .and_then(Value::as_array)
        .ok_or("missing overrides")?;
    // JS also has an undefined entry. It has no value in a Rust map.
    let inputs = [Value::Null, json!(false), json!("chat-completions"), json!("responses")];
    assert_eq!(expected.len(), inputs.len() + 1);
    for (value, row) in inputs.into_iter().zip(expected.iter().skip(1)) {
        let Ok(endpoint) = serde_json::from_value::<CopilotEndpoint>(value.clone()) else {
            assert_eq!(
                row.get("code").and_then(Value::as_str),
                Some("COPILOT_ENDPOINT_OVERRIDE_INVALID")
            );
            continue;
        };
        let mut config = Copilot::default();
        config.overrides.insert("m".into(), endpoint);
        assert_eq!(row.as_str(), Some("accepted"));
        assert_eq!(serde_json::to_value(config.router().decide("m").endpoint)?, value);
    }
    Ok(())
}
