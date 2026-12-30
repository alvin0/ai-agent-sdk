//! One conversation can select another route, including a provider with different defaults.
mod provider_peer;
use ai_agent_sdk::{
    Agent, Error, Runtime, Session,
    runtime::http::{Anthropic, CatalogModel, Gemini, HttpModel, OpenAi, ProviderConfig},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{net::TcpListener, time::timeout};

const MODEL: &str = "gpt-6-luna";
type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Frames {
    protocol: String,
    data: String,
}

fn route(mut config: ProviderConfig, base: &str) -> Result<(String, HttpModel), Error> {
    config.models.push(CatalogModel::new(MODEL));
    config.default_max_tokens = Some(500);
    config.base_url = Some(base.to_owned());
    let path = config.endpoint().trim_start_matches(base).to_owned();
    Ok((path, HttpModel::named(config, || async { Ok("fixture".into()) })?))
}

async fn turn(session: &mut Session, provider: Option<&str>, limit: Option<u32>) -> Result<Value, Error> {
    let mut run = session.stream("hello");
    if let Some(provider) = provider {
        run = run.with_model(provider, MODEL)?;
    }
    if let Some(tokens) = limit {
        run = run.with_max_tokens(tokens)?;
    }
    let result = run.finish().await?;
    Ok(json!({"text":result.text, "end":result.reason.kind()}))
}

fn definition(agent: &Agent) -> Value {
    let info = agent.definition();
    json!({"id":info.id,"name":info.name,"description":info.description,"instructions":info.instructions,
        "model":info.model,"provider":info.provider,"maxTokens":info.max_tokens})
}

fn agents() -> Result<(Agent, Agent), Error> {
    let original = Agent::builder("original")
        .name("Analyst")
        .description("Brief")
        .model("openai", MODEL)
        .instructions("Explain.")
        .max_tokens(1024)
        .compaction(None)
        .build()?;
    let agent = original
        .to_builder()
        .id("a")
        .name("Reviewer")
        .instructions("Reply.")
        .effort("high")
        .max_tokens(8192)
        .build()?;
    Ok((original, agent))
}

type Paths = std::collections::HashMap<String, &'static str>;

fn setup(base: &str) -> Result<(Runtime, Paths), Error> {
    let mut providers = Runtime::builder();
    let mut paths = std::collections::HashMap::new();
    for (name, config) in [
        ("responses", ProviderConfig::new(OpenAi::default())),
        ("anthropic", ProviderConfig::new(Anthropic::default())),
        ("gemini", ProviderConfig::new(Gemini::default())),
    ] {
        let provider = config.provider();
        let (path, model) = route(config, base)?;
        paths.insert(path, name);
        providers = providers.model_provider(provider, model);
    }
    let runtime = providers.build()?;

    Ok((runtime, paths))
}

async fn reply(
    mut socket: tokio::net::TcpStream,
    paths: &Paths,
    frames: &[Frames],
) -> Result<Value, Box<dyn std::error::Error>> {
    let request = provider_peer::request(&mut socket).await?;
    assert_eq!(
        request.headers.get("content-type").map(String::as_str),
        Some("application/json")
    );
    let protocol = paths.get(&request.path).ok_or("unknown path")?;
    let reply = frames
        .iter()
        .find(|row| row.protocol == *protocol)
        .ok_or("missing frames")?;
    provider_peer::reply(socket, 200, &reply.data).await?;
    Ok(json!({"protocol":protocol,"body":request.body}))
}

async fn exercise() -> Test {
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", server.local_addr()?);
    let (runtime, paths) = setup(&base)?;
    let (original, agent) = agents()?;
    let definitions = [definition(&original), definition(&agent)];
    let mut session = runtime.session(&agent).open()?;
    let frames: Vec<Frames> = serde_json::from_str(include_str!("generation.json"))?;
    let mut results = Vec::new();
    let mut calls = Vec::new();
    for (provider, limit) in [
        (Some("openai"), None),
        (Some("anthropic"), None),
        (Some("gemini"), Some(777)),
        (Some("absent"), None),
        (None, None),
    ] {
        let run = turn(&mut session, provider, limit);
        tokio::pin!(run);
        let answer = loop {
            tokio::select! {
                answer = &mut run => break answer,
                accepted = server.accept() => {
                    calls.push(reply(accepted?.0, &paths, &frames).await?);
                }
            }
        };
        results.push(match answer {
            Err(Error::Model { code, message, .. }) => json!({"code":code, "error":message}),
            other => other?,
        });
    }
    runtime.close(Duration::from_secs(1)).await;
    let expected: Value = serde_json::from_str(include_str!("route.json"))?;
    assert_eq!(
        json!({"calls":calls,"results":results,"definitions":definitions}),
        expected
    );
    Ok(())
}

#[tokio::test]
async fn route_changes_are_local_and_select_provider_defaults() -> Test {
    timeout(Duration::from_secs(15), exercise()).await?
}
