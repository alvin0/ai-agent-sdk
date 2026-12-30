//! Compare all four named provider dialects against the recorded TypeScript calls.
mod provider_peer;
use ai_agent_sdk::{
    Agent, Chunk, Model, ModelRequest, ModelStream, Runtime,
    runtime::http::{Anthropic, CatalogModel, Gemini, HttpModel, OpenAi, OpenAiChat, ProviderConfig},
};
use futures_util::stream::unfold;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpListener, time::timeout};

type Test = Result<(), Box<dyn std::error::Error>>;
const MODEL: &str = "gpt-6-luna";

#[derive(Deserialize)]
struct Case {
    protocol: String,
    custom: bool,
    provider: String,
    catalog: Value,
    resolved: Value,
    sends: Vec<Send>,
    events: Vec<Value>,
    data: String,
}

#[derive(Deserialize)]
struct Send {
    url: String,
    headers: BTreeMap<String, String>,
    body: Value,
}

fn config(row: &Case) -> Result<ProviderConfig, String> {
    let custom = row.custom;
    let mut config = match row.protocol.as_str() {
        "responses" => ProviderConfig::new(OpenAi {
            organization: custom.then(|| "org-test".into()),
            project: custom.then(|| "proj-test".into()),
            store: custom,
            prompt_cache_key: None,
        }),
        "chat" => ProviderConfig::new(OpenAiChat {
            completion_tokens: custom,
            stream_usage: !custom,
            organization: None,
            project: None,
            developer_role: false,
        }),
        "anthropic" => ProviderConfig::new(Anthropic {
            beta: if custom {
                vec!["one".into(), "two".into()]
            } else {
                vec![]
            },
            bearer: custom,
            prompt_caching: custom,
            version: None,
        }),
        "gemini" => ProviderConfig::new(Gemini {
            bearer: custom,
            store: custom,
            disable_summaries: false,
        }),
        _ => return Err(row.protocol.clone()),
    };
    if custom {
        config.base_url = Some("https://offline.invalid/edge/".into());
        config.headers.insert("X-Fixture".into(), "tag".into());
    }
    config.default_max_tokens = Some(999);
    let mut model = CatalogModel::new(MODEL);
    model.name = Some("Sample".into());
    model.context_window = Some(8192);
    model.default_max_tokens = Some(333);
    config.models.push(model);
    Ok(config)
}

fn event(chunk: &Chunk) -> Value {
    match chunk {
        Chunk::TextStart(index) => json!({"type":"block-start","index":index,"blockType":"text"}),
        Chunk::Delta { index, text } => json!({"type":"text-delta","index":index,"text":text}),
        Chunk::TextEnd { index, text } => json!({"type":"block-end","index":index,"block":{"type":"text","text":text}}),
        Chunk::Usage(usage) => json!({"type":"usage","usage":usage}),
        Chunk::UsageProgress(usage) => json!({"type":"usage-progress","usage":usage}),
        Chunk::Finish(finish) => json!({"type":"finish","reason":{"kind":finish.kind()}}),
        other => json!(format!("{other:?}")),
    }
}

struct Capture(HttpModel, Arc<Mutex<Vec<Value>>>);

impl Model for Capture {
    fn stream(&self, mut request: ModelRequest) -> ModelStream {
        // Match the direct adapter call in the reference fixture. The session normally
        // appends an agent-mode instruction to the configured system prompt.
        request.system = "Test".into();
        let events = self.1.clone();
        let state = (self.0.stream(request), events);
        ModelStream::new(unfold(state, |(mut stream, events)| async move {
            let item = stream.next().await?;
            if let Ok(chunk) = &item {
                events
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(event(chunk));
            }
            Some((item, (stream, events)))
        }))
    }
}

async fn verify(row: Case) -> Test {
    let [send] = row.sends.as_slice() else {
        return Err("expected one provider call".into());
    };
    let mut config = config(&row)?;
    assert_eq!(config.endpoint(), send.url);
    assert_eq!(config.provider(), row.provider);
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let path = send.url.splitn(4, '/').nth(3).ok_or("missing path")?;
    let prefix = path.split('/').next().ok_or("missing prefix")?;
    let base = if row.custom {
        "edge"
    } else if row.protocol == "anthropic" {
        ""
    } else {
        prefix
    };
    config.base_url = Some(format!("http://{}/{base}", server.local_addr()?));
    let provider = HttpModel::named(config, || async { Ok("fixture".into()) })?;
    assert_eq!(serde_json::to_value(provider.catalog())?, row.catalog);
    assert_eq!(serde_json::to_value(provider.resolve_model(MODEL)?)?, row.resolved);
    let events = Arc::new(Mutex::new(Vec::new()));
    let runtime = Runtime::builder()
        .model_provider(&row.provider, Capture(provider, events.clone()))
        .build()?;
    let agent = Agent::builder("caller")
        .model(row.provider, MODEL)
        .instructions("Test")
        .memory(false)
        .build()?;
    let peer = tokio::spawn(async move {
        let (mut socket, _) = server.accept().await?;
        let request = provider_peer::request(&mut socket).await?;
        provider_peer::reply(socket, 200, &row.data).await?;
        Ok::<_, std::io::Error>(request)
    });
    let response = runtime.session(&agent).open()?.run("hello").await?;
    let request = peer.await??;
    verify_request(request, path, send);
    assert_eq!(*events.lock().map_err(|_| "events unavailable")?, row.events);
    assert_eq!(response.report.model_calls, 1);
    assert_eq!(response.text, "Aé🦋");
    assert_eq!(response.usage.total_tokens, Some(5));
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

#[tokio::test]
async fn named_providers_match_typescript() -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("providers.json"))?;
    assert_eq!(cases.len(), 8);
    for case in cases {
        timeout(Duration::from_secs(10), verify(case)).await??;
    }
    Ok(())
}

async fn refused(config: ProviderConfig, expected: (&str, &str, usize)) -> Test {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let error = match HttpModel::named(config, move || {
        count.fetch_add(1, Ordering::SeqCst);
        async { Ok("fixture".into()) }
    }) {
        Err(error) => error,
        Ok(provider) => {
            let runtime = Runtime::builder().model_provider("openai", provider).build()?;
            let agent = Agent::builder("caller").model("openai", MODEL).build()?;
            let result = runtime.session(&agent).open()?.run("hello").await;
            runtime.close(Duration::from_secs(1)).await;
            result.err().ok_or("invalid endpoint succeeded")?
        }
    };
    let ai_agent_sdk::Error::Model { code, message, .. } = error else {
        return Err(error.into());
    };
    assert_eq!(
        (code.as_str(), message.as_str(), calls.load(Ordering::SeqCst)),
        expected
    );
    Ok(())
}

#[tokio::test]
async fn header_and_endpoint_refusals_match_typescript() -> Test {
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let endpoint = format!("http://{}/edge", server.local_addr()?);
    let mut headers = ProviderConfig::new(OpenAi::default());
    headers.base_url = Some(endpoint.clone());
    headers.headers.insert("authorization".into(), "forbidden".into());
    let mut query = ProviderConfig::new(OpenAi::default());
    query.base_url = Some(format!("{endpoint}?test=1"));
    tokio::select! {
        _=server.accept()=>Err("sent a refused request".into()),
        result=async {
            refused(headers,("HTTP_HEADER_RESERVED","Credential headers must be supplied by auth",0)).await?;
            refused(query,("INVALID_REQUEST","provider baseUrl must not contain a query or fragment",1)).await
        }=>result
    }
}

async fn unauthorized(row: Case) -> Test {
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let mut options = config(&row)?;
    options.base_url = Some(format!("http://{}", server.local_addr()?));
    let model = HttpModel::named(options, || async { Ok("fixture".into()) })?;
    let runtime = Runtime::builder().model_provider(&row.provider, model).build()?;
    let agent = Agent::builder("caller").model(&row.provider, MODEL).build()?;
    let expected = row.sends.first().ok_or("missing expected credentials")?;
    let peer = async {
        for _ in 0..2 {
            let (mut socket, _) = server.accept().await?;
            let request = provider_peer::request(&mut socket).await?;
            for key in ["authorization", "x-api-key", "x-goog-api-key"] {
                assert_eq!(request.headers.get(key), expected.headers.get(key));
            }
            provider_peer::reply(socket, 401, "{}").await?;
        }
        Ok::<_, std::io::Error>(())
    };
    let run = || async {
        let result = runtime.session(&agent).open()?.run("hello").await;
        match result {
            Err(ai_agent_sdk::Error::Model { code, status, .. }) => {
                assert_eq!((code, status), ("AUTH".into(), Some(401)));
                Ok(())
            }
            _ => Err::<(), _>(ai_agent_sdk::Error::host("missing AUTH error")),
        }
    };
    let (sent, first, second) = tokio::join!(peer, run(), run());
    sent?;
    first?;
    second?;
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

#[tokio::test]
async fn concurrent_refusals_do_not_replay() -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("providers.json"))?;
    for case in cases.into_iter().filter(|case| !case.custom) {
        timeout(Duration::from_secs(10), unauthorized(case)).await??;
    }
    Ok(())
}

fn verify_request(request: provider_peer::Request, path: &str, send: &Send) {
    assert_eq!(request.path, format!("/{path}"));
    let mut headers = request.headers;
    headers.remove("host");
    headers.remove("content-length");
    assert_eq!(headers, send.headers);
    assert_eq!(request.body, send.body);
}
