//! Observe the complete wire request and stream of each built-in dialect through public items.
mod capture;
mod provider_peer;

use ai_agent_sdk::{
    Agent, Runtime,
    runtime::http::{
        Anthropic, AnthropicDialect, CacheTtl, ChatCompletionsDialect, ChatReasoning, Gemini, HttpModel,
        MaxTokensField, OpenAi, OpenAiChat, ProviderConfig, ReasoningSummary, ResponsesDialect, Thinking,
    },
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::TcpListener, time::timeout};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Case {
    protocol: String,
    calls: Vec<Call>,
    data: String,
    events: Vec<Value>,
}
#[derive(Deserialize)]
struct Call {
    path: String,
    headers: BTreeMap<String, String>,
    body: Value,
}

fn configure(name: &str) -> Result<ProviderConfig, String> {
    Ok(match name {
        "responses" => ProviderConfig::responses(
            OpenAi::default(),
            ResponsesDialect {
                max_output_tokens: Some(false),
                include: Some(vec!["message.output_text.logprobs".into()]),
                reasoning_summary: Some(ReasoningSummary::Concise),
                ..Default::default()
            },
        ),
        "chat" => ProviderConfig::chat(
            OpenAiChat {
                developer_role: true,
                stream_usage: false,
                ..Default::default()
            },
            ChatCompletionsDialect {
                max_tokens_field: Some(MaxTokensField::Disabled),
                path: Some("/custom/chat".into()),
                prompt_cache_key: Some("fixture-key".into()),
                reasoning_format: Some(ChatReasoning::DeepSeek),
                ..Default::default()
            },
        ),
        "anthropic" => ProviderConfig::messages(
            Anthropic {
                prompt_caching: true,
                beta: vec!["one".into()],
                bearer: true,
                ..Default::default()
            },
            AnthropicDialect {
                thinking: Some(Thinking::Disabled),
                prompt_caching_ttl: Some(CacheTtl::OneHour),
                ..Default::default()
            },
        ),
        "gemini" => ProviderConfig::new(Gemini {
            store: true,
            disable_summaries: true,
            bearer: true,
        }),
        _ => return Err(name.into()),
    })
}

async fn observe(case: Case) -> Test {
    let [call] = case.calls.as_slice() else {
        return Err("expected a single attempt".into());
    };
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let mut config = configure(&case.protocol)?;
    config.base_url = Some(format!("http://{}/edge", listener.local_addr()?));
    config.default_max_tokens = Some(333);
    let model = HttpModel::named(config, || async { Ok("fixture".into()) })?;
    let events = Arc::new(Mutex::new(Vec::new()));
    let runtime = Runtime::builder()
        .model_provider("fixture", capture::Capture(model, events.clone()))
        .build()?;
    let agent = Agent::builder("caller")
        .model("fixture", "gpt-6-luna")
        .instructions("Test")
        .memory(false)
        .build()?;
    let peer = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await?;
        let request = provider_peer::request(&mut socket).await?;
        provider_peer::reply(socket, 200, &case.data).await?;
        Ok::<_, std::io::Error>(request)
    });
    let response = runtime.session(&agent).open()?.run("hello").await?;
    let mut request = peer.await??;
    request.headers.remove("host");
    request.headers.remove("content-length");
    assert_eq!(request.path, call.path);
    assert_eq!(request.headers, call.headers);
    assert_eq!(request.body, call.body);
    assert_eq!(*events.lock().map_err(|_| "events unavailable")?, case.events);
    assert_eq!(response.report.model_calls, 1);
    assert_eq!(response.usage.total_tokens, Some(5));
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

#[tokio::test]
async fn dialects_match_http_provider() -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("wire_dialects.json"))?;
    assert_eq!(cases.len(), 4);
    for case in cases {
        timeout(Duration::from_secs(10), observe(case)).await??;
    }
    Ok(())
}
