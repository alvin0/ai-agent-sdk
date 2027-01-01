//! Wire requests and normalized responses recorded by upgrade-http-generation.spec.ts.
mod loopback;
use ai_agent_sdk::{
    Agent, Error, Runtime,
    runtime::http::{Copilot, CopilotEndpoint, HttpModel, ModelProtocol, OpenAiChat, ProviderConfig},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{net::TcpListener, time::timeout};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Case {
    protocol: String,
    data: String,
    overrides: Vec<Option<u32>>,
    expected: Value,
}

fn connect(protocol: &str, base: &str) -> Result<(HttpModel, String), Box<dyn std::error::Error>> {
    let token = || async { Ok("local".into()) };
    let protocol = match protocol {
        "responses" => ModelProtocol::Responses,
        "chat" => ModelProtocol::ChatCompletions,
        "anthropic" => ModelProtocol::AnthropicMessages,
        "gemini" => ModelProtocol::GeminiInteractions,
        "named" | "copilot" => {
            let mut config = if protocol == "named" {
                ProviderConfig::new(OpenAiChat::default())
            } else {
                Copilot::default().side(CopilotEndpoint::ChatCompletions, "chat-fixture")
            };
            config.base_url = Some(base.into());
            return Ok((HttpModel::named(config, token)?, "/chat/completions".into()));
        }
        _ => return Err(protocol.to_owned().into()),
    };
    let model = HttpModel::for_protocol(protocol, &format!("{base}/generation"), token)?;
    Ok((model, "/generation".into()))
}

async fn verify(row: Case) -> Test {
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let (provider, path) = connect(&row.protocol, &format!("http://{}", server.local_addr()?))?;
    let runtime = Runtime::builder().model_provider("local", provider).build()?;
    let agent = Agent::builder("a")
        .instructions("Reply.")
        .model("local", "gpt-6-luna")
        .effort("high")
        .max_tokens(8192)
        .compaction(None)
        .build()?;
    let mut session = runtime.session(&agent).open()?;
    let count = row.overrides.len();
    let peer = tokio::spawn(async move {
        let mut calls = Vec::new();
        for _ in 0..count {
            let (mut socket, _) = server.accept().await?;
            calls.push(loopback::request(&mut socket, &path).await?);
            loopback::reply(socket, &row.data).await?;
        }
        Ok::<_, std::io::Error>(calls)
    });
    let mut results = Vec::new();
    for limit in row.overrides {
        let response = match limit {
            Some(limit) => session.stream("hello").with_max_tokens(limit)?.finish().await?,
            None => session.run("hello").await?,
        };
        results.push(json!({
            "text":response.text, "end":response.reason.kind(),
            "usage":response.usage, "authoritative":response.report.authoritative
        }));
    }
    let calls = peer.await??;
    runtime.close(Duration::from_secs(1)).await;
    assert_eq!(
        json!({ "calls":calls, "results":results }),
        row.expected,
        "{}",
        row.protocol
    );
    Ok(())
}

async fn compare(protocol: &str) -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("generation.json"))?;
    assert_eq!(cases.len(), 5);
    let source = if protocol == "named" { "chat" } else { protocol };
    let mut row = cases
        .into_iter()
        .find(|row| row.protocol == source)
        .ok_or("missing case")?;
    row.protocol = protocol.into();
    timeout(Duration::from_secs(10), verify(row)).await?
}

#[tokio::test]
async fn effort_limit_override_and_finish_reason_match_typescript() -> Test {
    compare("responses").await
}

#[tokio::test]
async fn chat_generation() -> Test {
    compare("chat").await
}

#[tokio::test]
async fn named_chat_generation() -> Test {
    compare("named").await
}

#[tokio::test]
async fn copilot_chat_generation() -> Test {
    compare("copilot").await
}

#[tokio::test]
async fn anthropic_generation() -> Test {
    compare("anthropic").await
}

#[tokio::test]
async fn gemini_generation() -> Test {
    compare("gemini").await
}

#[test]
fn invalid_generation_options_fail_before_the_model() -> Test {
    let builder = || Agent::builder("a").instructions("Reply.").model("local", "gpt-6-luna");
    assert!(matches!(
        builder().effort(" \u{feff} ").build(),
        Err(Error::Config { message }) if message == "agent effort must be a non-empty string"
    ));
    assert!(matches!(
        builder().max_tokens(0).build(),
        Err(Error::Config { message }) if message == "agent maxTokens must be a positive safe integer"
    ));
    let agent = builder().build()?;
    let mut session = agent
        .session()
        .model_provider("local", |_| futures_util::stream::empty())
        .open()?;
    assert!(matches!(
        session.stream("hello").with_max_tokens(0),
        Err(Error::Config { message }) if message == "Runtime invocation maxTokens must be a positive safe integer"
    ));
    Ok(())
}

#[tokio::test]
async fn run_reserve_triggers_pressure_without_leaking_into_summaries() -> Test {
    use ai_agent_sdk::{Chunk, Compaction, Event, Finish, ModelRequest, ToolChoice};
    use std::sync::{Arc, Mutex};
    let calls = Arc::new(Mutex::new(Vec::new()));
    let captured = calls.clone();
    let agent = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("x")
        .memory(false)
        .effort("high")
        .context_window(8192)
        .max_tokens(200)
        .compaction(Some(Compaction {
            retain_tokens: Some(20),
            max_summary_tokens: 150,
            ..Default::default()
        }))
        .build()?;
    let mut session = agent
        .session()
        .model_provider("p", move |request: ModelRequest| {
            let mut log = captured.lock().unwrap_or_else(|e| e.into_inner());
            let summary = matches!(request.tool_choice, Some(ToolChoice::None));
            log.push(json!([request.max_tokens, request.reasoning_effort, summary]));
            let value = match log.len() {
                1 => "ok",
                2 => "brief",
                3 => "done",
                _ => "after",
            };
            futures_util::stream::iter([
                Ok(Chunk::text_start(0)),
                Ok(Chunk::delta(0, value)),
                Ok(Chunk::text_end(0, value)),
                Ok(Chunk::usage(5, 2)),
                Ok(Chunk::Finish(Finish::Stop)),
            ])
        })
        .open()?;
    session
        .run("one two three four five six seven eight nine ten ".repeat(200))
        .await?;
    let mut run = session.stream("again").with_max_tokens(7792)?;
    let mut triggers = Vec::new();
    while let Some(event) = run.next().await {
        if let Event::CompactionStart { trigger, .. } = event? {
            triggers.push(trigger.kind());
        }
    }
    let response = run.finish().await?;
    session.run("after").await?;
    let observed = calls.lock().map_err(|_| "mutex")?;
    let expected: Value = serde_json::from_str(include_str!("generation_pressure.json"))?;
    assert_eq!(
        json!({"text":response.text, "calls": *observed, "triggers": triggers}),
        expected
    );
    Ok(())
}

mod replay {
    //! Deep replay arguments are forwarded only if the entire captured JSON value is valid.
    use super::loopback;
    use ai_agent_sdk::{
        Message, Model, ModelRequest,
        runtime::http::{HttpModel, ModelProtocol},
    };
    use serde::Deserialize;
    use serde_json::json;
    use std::{sync::Arc, time::Duration};
    use tokio::{net::TcpListener, time::timeout};

    type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

    #[derive(Deserialize)]
    struct Row {
        raw: String,
        inputs: Vec<String>,
        user: bool,
    }

    fn message(text: &str) -> Test<Vec<Arc<Message>>> {
        let user = json!({"role":"user","content":[{"type":"text","text":text}]});
        let call = |id: &str, raw: &str| {
            json!({"role":"assistant","content":[
                {"type":"tool-call","id":id,"name":"f","arguments":raw}
            ]})
        };
        let result = |id: &str| {
            json!({"type":"tool-result","name":"f","callId":id,
        "content":[{"type":"text","text":"ok"}],"isError":false})
        };
        let reply = json!({"role":"tool","content":[result("a"),result("b")]});
        Ok([user, call("a", text), call("b", r#"{"same":"value"}"#), reply]
            .into_iter()
            .map(|row| serde_json::from_value(row).map(Arc::new))
            .collect::<Result<_, _>>()?)
    }

    async fn replay(raw: &str, options: Option<ai_agent_sdk::ProviderOptions>) -> Test<String> {
        let server = TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/messages", server.local_addr()?);
        let provider = HttpModel::for_protocol(ModelProtocol::AnthropicMessages, &url, || async {
            Ok("fixture".into())
        })?;
        let mut request = ModelRequest::new("anthropic", "gpt-6-luna");
        request.messages = message(raw)?.into();
        request.provider_options = options.map(Arc::new);
        let peer = tokio::spawn(async move {
            let (mut socket, _) = server.accept().await?;
            let bytes = loopback::raw_request(&mut socket, "/messages").await?;
            loopback::reply(socket, "data: {\"type\":\"message_stop\"}\n\n").await?;
            Ok::<_, std::io::Error>(bytes)
        });
        let mut stream = provider.stream(request);
        let _end = stream.next().await;
        Ok(String::from_utf8(peer.await??)?)
    }

    #[tokio::test]
    async fn gemini_sends_deep_arguments_only_in_the_original_call() -> Test {
        let raw = format!(r#"{{"key":{}0{}}}"#, "[".repeat(200), "]".repeat(200));
        timeout(Duration::from_secs(5), gemini(&raw)).await?
    }

    async fn gemini(raw: &str) -> Test {
        let server = TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/interactions", server.local_addr()?);
        let provider = HttpModel::for_protocol(ModelProtocol::GeminiInteractions, &url, || async {
            Ok("fixture".into())
        })?;
        let mut request = ModelRequest::new("gemini", "gpt-6-luna");
        request.messages = message(raw)?.into();
        let mut stream = provider.stream(request);
        let peer = async {
            let (mut socket, _) = server.accept().await?;
            let body = loopback::raw_request(&mut socket, "/interactions").await?;
            let event = r#"{"event_type":"interaction.completed","interaction":{"status":"completed"}}"#;
            loopback::reply(socket, &format!("data: {event}\n\n")).await?;
            Test::Ok(String::from_utf8(body)?)
        };
        let send = async {
            let _first = stream.next().await.ok_or("empty stream")??;
            Test::Ok(())
        };
        let (frame, ()) = tokio::try_join!(peer, send)?;
        assert!(frame.contains(&format!(r#""text":{}"#, serde_json::to_string(raw)?)));
        assert_eq!(frame.matches(&format!(r#""arguments":{raw}"#)).count(), 1);
        assert!(frame.contains(r#""arguments":{"same":"value"}"#));
        Ok(())
    }

    #[tokio::test]
    async fn tool_arguments_survive_anthropic_replay() -> Test {
        let rows: Vec<Row> = serde_json::from_str(include_str!("anthropic_replay.json"))?;
        for row in rows {
            let frame = timeout(Duration::from_secs(4), replay(&row.raw, None)).await??;
            check_frame(&frame, row)?;
        }
        Ok(())
    }

    fn check_frame(frame: &str, row: Row) -> Test {
        assert_eq!(
            row.user,
            frame.contains(&format!(r#""text":{}"#, serde_json::to_string(&row.raw)?))
        );
        assert_eq!(frame.matches(r#""type":"tool_use""#).count(), row.inputs.len());
        for input in row.inputs {
            assert!(
                frame.contains(&format!(r#""input":{input}"#)),
                "lost input for {} bytes",
                row.raw.len()
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn replay_respects_explicit_body_overrides() -> Test {
        let rows: Vec<Row> = serde_json::from_str(include_str!("anthropic_replay.json"))?;
        let row = rows.iter().max_by_key(|row| row.raw.len()).ok_or("fixture")?;
        let input = row.inputs.first().ok_or("tool")?;
        let mut options = ai_agent_sdk::ProviderOptions::default();
        options.body.insert("metadata".into(), json!({"input":null}));
        let frame = timeout(Duration::from_secs(4), replay(&row.raw, Some(options.clone()))).await??;
        assert!(frame.contains(r#""metadata":{"input":null}"#));
        assert!(frame.contains(&format!(r#""input":{input}"#)));
        options.body.insert("messages".into(), json!([]));
        let frame = timeout(Duration::from_secs(4), replay(&row.raw, Some(options))).await??;
        assert!(frame.contains(r#""messages":[]"#));
        assert!(!frame.contains("tool_use"));
        Ok(())
    }
}
