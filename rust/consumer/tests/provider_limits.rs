//! Provider ceilings, request overrides and input headroom via the public HTTP runtime.
mod loopback;
use ai_agent_sdk::{
    Agent, Error, Runtime,
    runtime::http::{Anthropic, CatalogModel, Gemini, HttpModel, OpenAi, OpenAiChat, ProviderConfig},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{net::TcpListener, time::timeout};

type Test = Result<(), Box<dyn std::error::Error>>;
const MODEL: &str = "gpt-6-luna";

#[derive(Deserialize)]
struct Frames {
    protocol: String,
    data: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Settings {
    max_tokens: Option<u32>,
    default_max_tokens: Option<u32>,
    context_window: Option<u32>,
    max_context_window: Option<u32>,
}

#[derive(Deserialize)]
struct Case {
    protocol: String,
    variant: String,
    #[serde(default)]
    agent: Settings,
    #[serde(default)]
    model: Settings,
    #[serde(rename = "override")]
    requested: Option<u32>,
    expected: Expected,
}

#[derive(Deserialize)]
struct Expected {
    calls: Vec<Value>,
    result: Option<Value>,
    error: Option<Failure>,
}

#[derive(Deserialize)]
struct Failure {
    code: String,
}

impl Case {
    fn config(&self) -> Result<ProviderConfig, String> {
        let mut config = match self.protocol.as_str() {
            "responses" => ProviderConfig::new(OpenAi::default()),
            "chat" => ProviderConfig::new(OpenAiChat::default()),
            "anthropic" => ProviderConfig::new(Anthropic::default()),
            "gemini" => ProviderConfig::new(Gemini::default()),
            _ => return Err(self.protocol.clone()),
        };
        let mut model = CatalogModel::new(MODEL);
        model.max_tokens = self.model.max_tokens;
        model.default_max_tokens = self.model.default_max_tokens;
        model.context_window = self.model.context_window;
        model.max_context_window = self.model.max_context_window;
        config.models.push(model);
        config.default_context_window = Some(16384);
        config.default_max_tokens = Some(1111);
        Ok(config)
    }

    fn agent(&self, provider: &str) -> Result<Agent, Error> {
        let mut builder = Agent::builder("a")
            .model(provider, MODEL)
            .instructions("Reply.")
            .compaction(None);
        if let Some(window) = self.agent.context_window {
            builder = builder.context_window(window);
        }
        if let Some(output) = self.agent.max_tokens {
            builder = builder.max_tokens(output);
        }
        builder.build()
    }

    async fn exercise(&self, data: &str) -> Test {
        let mut config = self.config()?;
        let server = TcpListener::bind("127.0.0.1:0").await?;
        let base = format!("http://{}", server.local_addr()?);
        config.base_url = Some(base.clone());
        let endpoint = config.endpoint();
        let path = endpoint.strip_prefix(&base).ok_or("unexpected URL")?;
        let name = config.provider();
        let model = HttpModel::named(config, || async { Ok("fixture".into()) })?;
        let runtime = Runtime::builder().model_provider(name, model).build()?;
        let agent = self.agent(name)?;
        let mut session = runtime.session(&agent).open()?;
        let invocation = async {
            match self.requested {
                Some(limit) => session.stream("hello").with_max_tokens(limit)?.finish().await,
                None => session.run("hello").await,
            }
        };
        tokio::pin!(invocation);
        let mut calls = Vec::new();
        let result = loop {
            tokio::select! {
                response = &mut invocation => break response,
                accepted = server.accept() => {
                    let (mut socket, _) = accepted?;
                    calls.push(loopback::request(&mut socket, path).await?);
                    loopback::reply(socket, data).await?;
                }
            }
        };
        runtime.close(Duration::from_secs(1)).await;
        let label = &self.variant;
        assert_eq!(calls, self.expected.calls, "{label}");
        match (result, &self.expected.error) {
            (Ok(answer), None) => {
                let view = json!({"text": answer.text, "end": answer.reason.kind()});
                assert_eq!(Some(view), self.expected.result, "{label}");
            }
            (Err(Error::Limit { code, .. } | Error::Model { code, .. }), Some(expected)) => {
                assert_eq!(code, expected.code, "{label}");
            }
            (Err(error), _) => return Err(error.into()),
            _ => return Err(format!("{label} unexpectedly succeeded").into()),
        }
        Ok(())
    }
}

#[tokio::test]
async fn named_model_defaults_and_constraints_match_typescript() -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("provider_limits.json"))?;
    let frames: Vec<Frames> = serde_json::from_str(include_str!("generation.json"))?;
    assert_eq!(cases.len(), 11);
    for row in cases {
        let source = frames
            .iter()
            .find(|source| source.protocol == row.protocol)
            .ok_or("missing frames")?;
        timeout(Duration::from_secs(10), row.exercise(&source.data)).await??;
    }
    Ok(())
}
