//! Compare persisted messages and on-wire input for the same invocation.
mod provider_peer;

use ai_agent_sdk::{
    Agent, Document, Error, Image, ImageDetail, InputModality, InputPolicy, MessageSource, Runtime, UserMessage,
    runtime::http::{Anthropic, CatalogModel, Gemini, HttpModel, OpenAi, OpenAiChat, ProviderConfig},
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

#[derive(Deserialize)]
struct Case {
    protocol: String,
    variant: String,
    #[serde(default, rename = "override")]
    override_model: bool,
    content: String,
    model: Option<Capabilities>,
    source: Option<MessageSource>,
    #[serde(default)]
    options: Options,
    expected: Expected,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Capabilities {
    input_modalities: Vec<InputModality>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Options {
    image_policy: Option<InputPolicy>,
    document_policy: Option<InputPolicy>,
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
    fn input(&self) -> UserMessage {
        let mut message = UserMessage::new()
            .text("hello")
            .source(self.source.clone().unwrap_or_default());
        if matches!(self.content.as_str(), "both" | "image") {
            message = message.image(Image::base64("image/png", "YQ==").detail(ImageDetail::High));
        }
        if self.content == "image" {
            return message;
        }
        let mut document = match self.content.as_str() {
            "url" => Document::url("https://offline.invalid/brief.pdf"),
            "file" => Document::file("file-9"),
            _ => Document::pdf("JVBERi0="),
        };
        document.filename = Some("brief.pdf".into());
        document.title = Some("Title".into());
        document.pages = Some(2);
        document.context = Some("facts".into());
        message.document(document)
    }

    fn config(&self) -> Result<ProviderConfig, String> {
        let mut config = match self.protocol.as_str() {
            "responses" => ProviderConfig::new(OpenAi::default()),
            "chat" => ProviderConfig::new(OpenAiChat::default()),
            "anthropic" => ProviderConfig::new(Anthropic::default()),
            "gemini" => ProviderConfig::new(Gemini::default()),
            _ => return Err(self.protocol.clone()),
        };
        let mut entry = CatalogModel::new(MODEL);
        entry.input_modalities = self.model.as_ref().map(|info| info.input_modalities.clone());
        config.models.push(entry);
        config.default_context_window = Some(16384);
        config.default_max_tokens = Some(1111);
        Ok(config)
    }

    fn runtime(&self, server: &TcpListener) -> Result<(Runtime, Agent), Box<dyn std::error::Error>> {
        let mut config = self.config()?;
        config.base_url = Some(format!("http://{}", server.local_addr()?));
        let name = config.provider();
        let mut other = ProviderConfig::new(Anthropic::default());
        other.base_url = config.base_url.clone();
        let model = HttpModel::named(config, || async { Ok("fixture".into()) })?;
        let mut providers = Runtime::builder().model_provider(name, model);
        let name = if self.override_model {
            let backup = HttpModel::named(other, || async { Ok("fixture".into()) })?;
            providers = providers.model_provider("anthropic", backup);
            "anthropic"
        } else {
            name
        };
        let runtime = providers.build()?;
        let agent = Agent::builder("a")
            .model(name, MODEL)
            .instructions("Reply.")
            .compaction(None)
            .build()?;
        Ok((runtime, agent))
    }

    async fn exercise(&self, data: &str) -> Test {
        let server = TcpListener::bind("127.0.0.1:0").await?;
        let (runtime, agent) = self.runtime(&server)?;
        let mut session = runtime.session(&agent).open()?;
        let mut run = session.stream(self.input());
        if self.override_model {
            run = run.with_model("openai", MODEL)?;
        }
        if let Some(policy) = self.options.image_policy {
            run = run.with_image_policy(policy)?;
        }
        if let Some(policy) = self.options.document_policy {
            run = run.with_document_policy(policy)?;
        }
        let invocation = run.finish();
        tokio::pin!(invocation);
        let mut calls = Vec::new();
        let result = loop {
            tokio::select! {
                result = &mut invocation => break result,
                accepted = server.accept() => {
                    let (mut socket, _) = accepted?;
                    let request=provider_peer::request(&mut socket).await?;
                    assert!(request.path.starts_with('/'));
                    assert_eq!(request.headers.get("content-type").map(String::as_str), Some("application/json"));
                    calls.push(request.body);
                    provider_peer::reply(socket, 200, data).await?;
                }
            }
        };
        runtime.close(Duration::from_secs(1)).await;
        self.check(calls, result)
    }

    fn check(&self, calls: Vec<Value>, result: Result<ai_agent_sdk::Response, Error>) -> Test {
        let label = (&self.protocol, &self.variant);
        assert_eq!(calls, self.expected.calls, "{label:?}");
        match (result, &self.expected.error) {
            (Ok(answer), None) => {
                let user = answer
                    .messages
                    .iter()
                    .find(|msg| msg.role == "user")
                    .ok_or("missing prompt")?;
                let view = json!({"text": answer.text, "end": answer.reason.kind(),
                    "source": user.extra.get("source"), "content":user.content});
                assert_eq!(Some(view), self.expected.result, "{label:?}");
            }
            (Err(Error::Model { code, .. }), Some(expected)) => assert_eq!(code, expected.code, "{label:?}"),
            (Err(error), _) => return Err(error.into()),
            _ => return Err(format!("{label:?} unexpectedly succeeded").into()),
        }
        Ok(())
    }
}

#[tokio::test]
async fn typed_input_history_and_model_projection() -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("content_input.json"))?;
    let frames: Vec<Frames> = serde_json::from_str(include_str!("generation.json"))?;
    assert_eq!(cases.len(), 32);
    for row in cases {
        let source = frames
            .iter()
            .find(|source| source.protocol == row.protocol)
            .ok_or("missing frames")?;
        timeout(Duration::from_secs(10), row.exercise(&source.data)).await??;
    }
    Ok(())
}
