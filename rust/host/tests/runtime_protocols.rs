//! Exercise each optional wire using the public model and a loopback service.
#![cfg(any(
    feature = "wire-openai-chat-completions",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]

use ai_agent_sdk::{
    Agent, Runtime,
    runtime::http::{HttpModel, ModelProtocol},
};
use serde_json::{Value, json};
use std::{io, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

type Test = Result<(), Box<dyn std::error::Error>>;

struct Fixture {
    protocol: ModelProtocol,
    model: &'static str,
    path: &'static str,
    credential: &'static str,
    events: Vec<Value>,
}

fn check_headers(headers: &[String], request: &Fixture) {
    assert!(headers.contains(&format!("POST {} HTTP/1.1", request.path)));
    assert!(headers.iter().any(|line| line == request.credential), "{headers:?}");
    assert_eq!(headers.iter().filter(|line| line.contains("fixture-token")).count(), 1);
    if request.path == "/v1/messages" {
        assert!(headers.iter().any(|line| line.starts_with("anthropic-version: ")));
    }
}

async fn serve(server: TcpListener, request: Fixture) -> io::Result<()> {
    let (mut socket, _) = server.accept().await?;
    let mut reader = BufReader::new(&mut socket);
    let mut headers = Vec::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).await? == 0 || line == "\r\n" {
            break;
        }
        if let Some(value) = line.strip_prefix("content-length: ") {
            length = value.trim().parse().map_err(io::Error::other)?;
        }
        headers.push(line.trim().to_owned());
    }
    check_headers(&headers, &request);
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).await?;
    let body: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(body.get("model"), Some(&json!(request.model)));
    assert_eq!(body.get("stream"), Some(&json!(true)));
    assert!(body.to_string().contains("hello"));
    assert!(!body.to_string().contains("fixture-token"));
    let mut reply: String = request
        .events
        .iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect();
    if request.path == "/v1/chat/completions" {
        reply.push_str("data: [DONE]\n\n");
    }
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n",
        reply.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(reply.as_bytes()).await
}

async fn verify(fixture: Fixture) -> Test {
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}{}", server.local_addr()?, fixture.path);
    let provider = HttpModel::for_protocol(fixture.protocol, &url, || async { Ok("fixture-token".into()) })?;
    let runtime = Runtime::builder().model_provider("local", provider).build()?;
    let agent = Agent::builder("assistant").model("local", fixture.model).build()?;
    let mut session = runtime.session(&agent).open()?;
    let job = tokio::spawn(serve(server, fixture));
    let result = tokio::time::timeout(Duration::from_secs(10), session.run("hello")).await?;
    let served = tokio::time::timeout(Duration::from_secs(10), job).await?;
    served??;
    assert_eq!(result?.text, "ok");
    assert_eq!(runtime.usage().tokens.total_tokens, Some(5));
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

#[cfg(feature = "wire-openai-chat-completions")]
#[tokio::test]
async fn chat_completions() -> Test {
    verify(Fixture {
        protocol: ModelProtocol::ChatCompletions,
        path: "/v1/chat/completions",
        model: "gpt-6-luna",
        credential: "authorization: Bearer fixture-token",
        events: vec![
            json!({"choices":[{"index":0,"delta":{"role":"assistant","content":"ok"}}]}),
            json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}),
            json!({"choices":[],"usage":{"prompt_tokens":3,"completion_tokens":2,"total_tokens":5}}),
        ],
    })
    .await
}

#[cfg(feature = "wire-anthropic-messages")]
#[tokio::test]
async fn anthropic_messages() -> Test {
    verify(Fixture {
        protocol: ModelProtocol::AnthropicMessages,
        path: "/v1/messages",
        model: "fixture-anthropic",
        credential: "x-api-key: fixture-token",
        events: vec![
            json!({"type":"message_start","message":{"usage":{"input_tokens":3,"output_tokens":0}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ok"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":2}}),
            json!({"type":"message_stop"}),
        ],
    })
    .await
}

#[cfg(feature = "wire-gemini-interactions")]
#[tokio::test]
async fn gemini_interactions() -> Test {
    verify(Fixture {
        protocol: ModelProtocol::GeminiInteractions,
        path: "/interactions",
        model: "fixture-gemini",
        credential: "x-goog-api-key: fixture-token",
        events: vec![
            json!({"event_type":"step.start","index":0,"step":{"type":"model_output"}}),
            json!({"event_type":"step.delta","index":0,"delta":{"type":"text","text":"ok"}}),
            json!({"event_type":"step.stop","index":0}),
            json!({"event_type":"interaction.completed","interaction":{"status":"completed",
                "usage":{"total_input_tokens":3,"total_output_tokens":2,"total_tokens":5}}}),
        ],
    })
    .await
}
