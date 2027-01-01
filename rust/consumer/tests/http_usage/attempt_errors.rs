//! Replay the HTTP error cases through a loopback provider. HttpModel never follows redirects.
use super::loopback;

use ai_agent_sdk::{
    Agent, Error, Runtime,
    runtime::http::{HttpModel, ModelProtocol},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{io::AsyncWriteExt, net::TcpListener, time::timeout};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Case {
    status: u16,
    message: String,
    followed: bool,
    code: String,
    ends: Vec<Value>,
}

async fn observe(row: &Case) -> Test<String> {
    let server = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/stream", server.local_addr()?);
    let provider = HttpModel::for_protocol(ModelProtocol::ChatCompletions, &url, || async { Ok("local".into()) })?;
    let runtime = Runtime::builder().model_provider("local", provider).build()?;
    let agent = Agent::builder("caller").model("local", "gpt-6-luna").build()?;
    let mut session = runtime.session(&agent).open()?;
    let body = if row.message.is_empty() {
        String::new()
    } else {
        json!({"error":{"message":row.message,"type":"invalid_request_error","code":"bad"}}).to_string()
    };
    let location = if row.status == 302 {
        "Location: /refused\r\n"
    } else {
        ""
    };
    let reply = format!(
        "HTTP/1.1 {} Error\r\n{location}X-Request-ID: r1\r\nContent-Type: application/json\r\n\
        Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        row.status,
        body.len()
    );
    let peer = async move {
        let (mut socket, _) = server.accept().await?;
        loopback::request(&mut socket, "/stream").await?;
        socket.write_all(reply.as_bytes()).await?;
        socket.shutdown().await
    };
    let (reply, sent) = tokio::join!(session.run("hello"), peer);
    sent?;
    let Some(Error::Model { code, .. }) = reply.err() else {
        return Err("expected a model failure".into());
    };
    Ok(code)
}

#[tokio::test]
async fn provider_status_and_message_limits_match_attempt_failures() -> Test {
    let rows: Vec<Case> = serde_json::from_str(include_str!("../http_attempt_errors.json"))?;
    let mut actual = Vec::new();
    let mut expected = Vec::new();
    for row in rows.iter().filter(|row| !row.followed) {
        let end = row.ends.first().ok_or("attempt missing")?;
        assert_eq!(
            end.pointer("/error/code").and_then(Value::as_str),
            Some(row.code.as_str())
        );
        actual.push(timeout(Duration::from_secs(5), observe(row)).await??);
        expected.push(row.code.clone());
    }
    assert_eq!(actual, expected);
    Ok(())
}
