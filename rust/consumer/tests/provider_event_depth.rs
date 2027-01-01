//! Replay provider events with deep extensions through the public HTTP runtimes.
mod loopback;
use ai_agent_sdk::{
    Agent, Error, Runtime,
    runtime::http::{HttpModel, ModelProtocol},
};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};
use tokio::{net::TcpListener, time::timeout};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Frames {
    body: String,
    trace: Vec<Value>,
}

async fn verify(name: &str, frames: Frames) -> Test {
    let protocol = match name {
        "chat" => ModelProtocol::ChatCompletions,
        "responses" => ModelProtocol::Responses,
        "anthropic" => ModelProtocol::AnthropicMessages,
        "gemini" | "unknown" => ModelProtocol::GeminiInteractions,
        _ => return Err(name.to_owned().into()),
    };
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/stream", server.local_addr()?);
    let provider = HttpModel::for_protocol(protocol, &url, || async { Ok("local".into()) })?;
    let runtime = Runtime::builder().model_provider("local", provider).build()?;
    let agent = Agent::builder("client").model("local", "gpt-6-luna").build()?;
    let mut session = runtime.session(&agent).open()?;
    let peer = tokio::spawn(async move {
        let (mut socket, _) = server.accept().await?;
        loopback::request(&mut socket, "/stream").await?;
        loopback::reply(socket, &frames.body).await
    });
    let result = session.run("hello").await;
    peer.await??;
    if name == "unknown" {
        let Some(Error::Model { code, .. }) = result.err() else {
            return Err("expected a stream error".into());
        };
        assert_eq!(frames.trace.first().and_then(|v| v.get(1)), Some(&Value::from(code)));
        return Ok(());
    }
    let expected = frames
        .trace
        .iter()
        .find(|v| v.get(0).and_then(Value::as_str) == Some("text-delta"))
        .and_then(|v| v.get(1))
        .and_then(Value::as_str)
        .ok_or("expected text")?;
    assert_eq!(result?.text, expected, "{name}");
    Ok(())
}

#[tokio::test]
async fn ignores_deep_extension_values_in_provider_events() -> Test {
    let cases: BTreeMap<String, Frames> = serde_json::from_str(include_str!("provider_event_depth.json"))?;
    for (name, frames) in cases {
        timeout(Duration::from_secs(5), verify(&name, frames)).await??;
    }
    Ok(())
}

async fn gemini_arguments(body: String) -> Result<String, Box<dyn std::error::Error>> {
    use ai_agent_sdk::{Model, ModelRequest};
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/stream", server.local_addr()?);
    let (send, mut results) = tokio::sync::mpsc::unbounded_channel();
    let provider = HttpModel::for_protocol(ModelProtocol::GeminiInteractions, &url, || async {
        Ok("fixture".into())
    })?
    .on_protocol_chunk(move |chunk| {
        let row = serde_json::json!(chunk);
        if let Some(text) = row.pointer("/block/arguments").and_then(Value::as_str) {
            let _ = send.send(text.to_owned());
        }
    });
    let peer = tokio::spawn(async move {
        let (mut socket, _) = server.accept().await?;
        loopback::request(&mut socket, "/stream").await?;
        loopback::reply(socket, &body).await
    });
    let mut stream = provider.stream(ModelRequest::new("gemini", "gpt-6-luna"));
    while let Some(chunk) = stream.next().await {
        chunk?;
    }
    peer.await??;
    Ok(results.try_recv()?)
}

// Compare everything outside the already checked array with a bounded JSON parser.
fn shallow(text: &str, tree: &str) -> Result<Value, Box<dyn std::error::Error>> {
    let mut object: Value = serde_json::from_str(&text.replace(tree, "1"))?;
    let fields = object.as_object_mut().ok_or("missing arguments")?;
    assert_eq!(fields.remove("n").and_then(|value| value.as_f64()), Some(1.0));
    Ok(object)
}

#[tokio::test]
async fn initial_arguments_keep_javascript_spelling_or_the_deep_value() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("event_data_depth.json"))?;
    let odd = fixture.get("odd").and_then(Value::as_array).ok_or("missing cases")?;
    for (expected, n) in odd.iter().zip([2, 200]) {
        let tree = format!("{}1{}", "[".repeat(n), "]".repeat(n));
        let args = format!(r#"{{"n": 1.0, "2": true, "1": false, "dup": 1, "dup": 2, "s": "\u0061", "a": {tree}}}"#);
        let step = r#"{"type":"function_call","id":"ask","name":"traverse","arguments":"#;
        let start = format!(r#"{{"event_type":"step.start","index":0,"step":{step}{args}}}}}"#);
        let stop = r#"{"event_type":"step.stop","index":0}"#;
        let end = r#"{"event_type":"interaction.completed","interaction":{"status":"completed"}}"#;
        let body = format!("data: {start}\n\ndata: {stop}\n\ndata: {end}\n\n");
        let actual = timeout(Duration::from_secs(5), gemini_arguments(body)).await??;
        if let Some(spelling) = expected.get("text") {
            assert_eq!(&Value::String(actual), spelling);
        } else {
            assert_eq!(actual, args);
            let target = expected.get("value").and_then(Value::as_str).ok_or("missing value")?;
            assert!(target.contains(&tree));
            assert_eq!(shallow(&actual, &tree)?, shallow(target, &tree)?);
        }
    }
    Ok(())
}
