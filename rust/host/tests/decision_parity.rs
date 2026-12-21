use ai_agent_sdk::{
    TokioHost,
    core::{
        decision::{Outcome, policy, run},
        io::{AbortSignal, Value},
    },
};
use serde_json::json;
use std::{cell::RefCell, collections::VecDeque, error::Error, io, rc::Rc};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

type TestResult = Result<(), Box<dyn Error>>;

fn required<'a>(value: &'a Value, pointer: &str) -> io::Result<&'a Value> {
    value
        .pointer(pointer)
        .ok_or_else(|| io::Error::other(format!("missing fixture field {pointer}")))
}

fn accepted(result: Outcome) -> io::Result<Value> {
    result.map_err(|error| io::Error::other(error.to_string()))
}

fn fixtures() -> serde_json::Result<Vec<Value>> {
    serde_json::from_str(include_str!("../../../tests/fixtures/parity/decision/evaluate.json"))
}

#[tokio::test(flavor = "current_thread")]
async fn replays_decision_http_and_accounting_from_typescript() -> TestResult {
    for case in fixtures()? {
        let kind = required(&case, "/input/provider")?;
        if kind == "llm" {
            continue;
        }
        replay_http(&case, kind).await?;
    }
    Ok(())
}

async fn replay_http(case: &Value, kind: &Value) -> TestResult {
    let mut plan = required(case, "/input")?.clone();
    let settings = plan
        .as_object_mut()
        .ok_or_else(|| io::Error::other("missing plan object"))?;
    settings.insert("kind".into(), kind.clone());
    let request = accepted(policy("providerPlan", &plan))?;
    assert_eq!(request.get("body"), case.pointer("/wire/body"));
    let body = required(&request, "/body")?
        .as_str()
        .ok_or_else(|| io::Error::other("missing wire bytes"))?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base_url = format!("http://{}/v1", listener.local_addr()?);
    let response = required(case, "/raw")?.to_string();
    let server = tokio::spawn(serve(listener, response, body.len()));
    let accounting = Rc::new(RefCell::new(Vec::new()));
    let record = Rc::clone(&accounting);
    let host = TokioHost::new()?
        .with_callback("credential", async |_, _| Ok(json!("test")))
        .with_callback("startAttempt", async |_, _| Ok(json!({ "traceparent": "fixture" })))
        .with_callback("endAttempt", async move |value, _| {
            record.borrow_mut().push(value);
            Ok(Value::Null)
        });
    let result = run(&host, json!({
        "op": "http", "baseUrl": base_url, "path": request.get("path"), "body": body, "kind": kind,
        "provider": kind, "model": plan.get("model"), "questions": plan.get("questions"),
        "timeout": 5000, "maxResponse": 4096, "label": if kind == "typesafe" { "TypeSafe" } else { "OpenAI Decisions" }
    }), &AbortSignal::default()).await;
    compare_result(case, result)?;
    assert_eq!(json!(accounting.take()), *required(case, "/accounting")?);
    let (head, bytes) = server.await??;
    assert_eq!(bytes, body.as_bytes());
    assert_eq!(
        head.split_ascii_whitespace().nth(1),
        required(case, "/wire/url")?
            .as_str()
            .and_then(|url| url.find("/v1/").and_then(|offset| url.get(offset..)))
    );
    Ok(())
}

fn compare_result(case: &Value, result: Outcome) -> TestResult {
    if let Some(expected) = case.get("error") {
        let error = result
            .err()
            .ok_or_else(|| io::Error::other("expected decision error"))?;
        for field in ["code", "message"] {
            assert_eq!(error.get(field), expected.get(field));
        }
    } else {
        let returned = accepted(result)?;
        let mut value = required(&returned, "/value")?.clone();
        let object = value
            .as_object_mut()
            .ok_or_else(|| io::Error::other("missing result object"))?;
        object.insert("providerRequestId".into(), required(&returned, "/requestId")?.clone());
        assert_eq!(value, *required(case, "/result")?);
    }
    Ok(())
}

async fn serve(listener: TcpListener, response: String, size: usize) -> io::Result<(String, Vec<u8>)> {
    let (socket, _) = listener.accept().await?;
    let mut socket = BufReader::new(socket);
    let mut head = String::new();
    socket.read_line(&mut head).await?;
    loop {
        let mut header = String::new();
        if socket.read_line(&mut header).await? == 0 || header == "\r\n" {
            break;
        }
    }
    let mut body = vec![0; size];
    socket.read_exact(&mut body).await?;
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nX-Request-Id: parity-request\r\n\r\n{response}",
        response.len()
    );
    socket.write_all(reply.as_bytes()).await?;
    Ok((head, body))
}

#[tokio::test(flavor = "current_thread")]
async fn replays_llm_prompt_and_stream_from_typescript() -> TestResult {
    let case = fixtures()?
        .into_iter()
        .find(|case| case.pointer("/input/provider").and_then(Value::as_str) == Some("llm"))
        .ok_or_else(|| io::Error::other("missing LLM fixture"))?;
    let config = accepted(policy("llmOptions", &json!({ "adapter": true })))?;
    let mut input = required(&case, "/input")?.clone();
    let fields = input
        .as_object_mut()
        .ok_or_else(|| io::Error::other("missing LLM plan object"))?;
    fields.insert("config".into(), config.clone());
    let generation = accepted(policy("llmPlan", &input))?;
    let wire = required(&case, "/wire")?;
    for key in ["model", "provider", "system", "outputFormat"] {
        assert_eq!(required(&generation, "/generation")?.get(key), wire.get(key));
    }
    assert_eq!(generation.get("text"), wire.pointer("/messages/0/content/0/text"));
    let chunks: VecDeque<Value> = serde_json::from_value(required(&case, "/chunks")?.clone())?;
    let chunks = RefCell::new(chunks);
    let host = TokioHost::new()?.with_callback("next", async move |_, _| {
        Ok(chunks.borrow_mut().pop_front().unwrap_or(Value::Null))
    });
    let result = run(
        &host,
        json!({ "op": "llm", "config": config, "model": input.get("model"),
        "questions": input.get("questions"), "timeoutMs": 5000 }),
        &AbortSignal::default(),
    )
    .await;
    assert_eq!(accepted(result)?, *required(&case, "/result")?);
    Ok(())
}
