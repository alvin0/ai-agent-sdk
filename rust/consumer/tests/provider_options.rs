//! Shared request fixtures for provider extensions, tool selection and provider-executed tools.
mod provider_peer;
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ImageBackground, ImageFormat, ImageGeneration, ImageQuality, ImageSize, ModelRequest,
    NativeTool, NativeToolName, ProviderOptions, Runtime, SearchContent, SearchSize, ToolChoice, WebSearch,
    WebSearchLocation, model_stream,
    runtime::http::{Anthropic, CatalogModel, Gemini, HttpModel, OpenAi, OpenAiChat, ProviderConfig},
    tool,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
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
    message: String,
    code: String,
}

fn image() -> NativeTool {
    NativeTool::ImageGeneration(ImageGeneration {
        quality: Some(ImageQuality::Medium),
        size: Some(ImageSize::Landscape),
        format: Some(ImageFormat::Webp),
        background: Some(ImageBackground::Transparent),
        partial_images: Some(2),
    })
}

fn native_tools() -> Vec<NativeTool> {
    let search = WebSearch {
        allowed_domains: Some(vec!["example.org".into()]),
        search_context_size: Some(SearchSize::Low),
        user_location: Some(WebSearchLocation {
            city: Some("Tokyo".into()),
            country: Some("JP".into()),
            timezone: Some("Asia/Tokyo".into()),
            ..Default::default()
        }),
        search_content_types: Some(vec![SearchContent::Text, SearchContent::Image]),
        max_uses: Some(3),
        ..Default::default()
    };
    vec![NativeTool::WebSearch(search), image()]
}

fn options(variant: &str) -> ProviderOptions {
    let mut options = ProviderOptions::default();
    if variant == "body merge" {
        options.body.insert("instructions".into(), Value::Null);
        options.body.insert("metadata".into(), json!({"nested":{"flag":false}}));
        options.body.insert("extra".into(), json!([1, 2]));
        return options;
    }
    if variant == "reserved" {
        options.headers.insert("content-length".into(), "4".into());
    } else {
        options.headers.insert("X-Notice".into(), "from-agent".into());
    }
    if variant == "body" {
        options.body.insert("cache".into(), json!(false));
        options.body.insert("order".into(), json!([1, 2]));
    }
    options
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
        config.models.push(CatalogModel::new(MODEL));
        config.default_context_window = Some(16384);
        config.default_max_tokens = Some(1111);
        Ok(config)
    }

    fn agent(&self, provider: &str) -> Result<Agent, Error> {
        let builder = Agent::builder("a")
            .model(provider, MODEL)
            .instructions("Reply.")
            .compaction(None);
        let builder = match self.variant.as_str() {
            "search" => builder.native_tools(vec![NativeTool::WebSearch(WebSearch::default())]),
            "image" => builder.native_tools(vec![image()]),
            "details" => builder
                .native_tools(native_tools())
                .tool_choice(ToolChoice::Native(NativeToolName::WebSearch)),
            "duplicate" => builder.native_tools(vec![NativeTool::WebSearch(WebSearch::default()); 2]),
            "search empty" => builder.native_tools(vec![NativeTool::WebSearch(WebSearch {
                search_content_types: Some(Vec::new()),
                ..Default::default()
            })]),
            "empty choice" => builder.tool_choice(ToolChoice::Tool(String::new())),
            other => builder.provider_options(options(other)),
        };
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
        let agent = match (self.agent(name), &self.expected.error) {
            (Err(Error::Tool { code, message }), Some(expected)) => {
                assert_eq!(code, expected.code);
                assert_eq!(message, expected.message);
                assert!(self.expected.calls.is_empty());
                runtime.close(Duration::from_secs(1)).await;
                return Ok(());
            }
            (result, _) => result?,
        };
        let mut session = runtime.session(&agent).open()?;
        let invocation = session.run("hello");
        tokio::pin!(invocation);
        let mut calls = Vec::new();
        let result = loop {
            tokio::select! {
                response = &mut invocation => break response,
                accepted = server.accept() => {
                    let (mut socket, _) = accepted?;
                    let req = provider_peer::request(&mut socket).await?;
                    assert_eq!(req.path, path);
                    calls.push(json!({"body":req.body,"caller":req.headers.get("x-notice")}));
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
                let view = json!({"text": answer.text, "end": answer.reason.kind()});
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
async fn native_tools_and_provider_overrides_on_each_wire() -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("provider_options.json"))?;
    let frames: Vec<Frames> = serde_json::from_str(include_str!("generation.json"))?;
    assert_eq!(cases.len(), 28);
    for row in cases {
        let source = frames
            .iter()
            .find(|source| source.protocol == row.protocol)
            .ok_or("missing frames")?;
        timeout(Duration::from_secs(10), row.exercise(&source.data)).await??;
    }
    Ok(())
}

fn record(requests: &Mutex<Vec<Value>>, input: &ModelRequest) {
    if let Ok(mut rows) = requests.lock() {
        rows.push(offered(input));
    }
}

fn offered(request: &ModelRequest) -> Value {
    let mut tools: Vec<_> = request.tools.iter().map(|t| json!(t.name)).collect();
    tools.extend(request.native_tools.iter().map(|t| json!(t)));
    json!({"tools":tools, "toolChoice":request.tool_choice})
}

#[tokio::test]
async fn model_observes_all_tool_choice_modes() -> Test {
    let table: Vec<Value> = serde_json::from_str(include_str!("options.json"))?;
    let expected = table
        .into_iter()
        .filter_map(|row| row.get("requests")?.get(0).cloned())
        .filter(|row| row.get("toolChoice").is_some())
        .map(|row| json!({"tools":row.get("tools"),"toolChoice":row.get("toolChoice")}))
        .collect::<Vec<_>>();
    let capture = Arc::new(Mutex::new(Vec::new()));
    for choice in [
        ToolChoice::Auto,
        ToolChoice::None,
        ToolChoice::Required,
        ToolChoice::Tool("t".into()),
        ToolChoice::Native(NativeToolName::WebSearch),
    ] {
        let mut builder = Agent::builder("a")
            .model("p", MODEL)
            .instructions("Respond.")
            .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async {
                Ok("ok".to_owned())
            }));
        if matches!(choice, ToolChoice::Native(_)) {
            builder = builder.native_tools(native_tools());
        }
        let agent = builder.tool_choice(choice).build()?;
        let requests = capture.clone();
        let mut session = agent
            .session()
            .model_provider("p", move |input: ModelRequest| {
                record(&requests, &input);
                model_stream([Chunk::text_end(0, "done"), Chunk::Finish(Finish::Stop)])
            })
            .open()?;
        session.run("check").await?;
    }
    let rows = capture.lock().map_err(|_| "capture")?;
    assert_eq!(*rows, expected);
    Ok(())
}
