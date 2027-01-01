//! Decisions over HTTP without the JS binding.
#[path = "provider_peer/read.rs"]
mod provider_peer;
use ai_agent_sdk::decision::{Decision, Question, Typesafe, TypesafeOptions};
use serde_json::{Value, json};
use tokio::{
    io::AsyncWriteExt,
    net::TcpListener,
    time::{Duration, timeout},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

async fn serve(listener: TcpListener, case: &Value) -> Result<Value> {
    let (mut socket, _) = listener.accept().await?;
    let request = provider_peer::request(&mut socket).await?;
    let mut headers = request.headers;
    headers.remove("host");
    headers.remove("content-length");
    let data = case.get("body").ok_or("no body")?.to_string();
    let status = u16::try_from(case.get("status").and_then(Value::as_u64).ok_or("no status")?)?;
    let url = format!("https://api.typesafe.ai{}", request.path);
    let expected_body = case.pointer("/log/1/body").ok_or("missing expected body")?;
    assert_eq!(request.body.to_string(), expected_body.to_string());
    let captured = json!({"method":"POST","url":url,"headers":headers,"body":request.body});
    let metadata = "Content-Type: application/json\r\nx-request-id: req-test\r\nConnection: close";
    let retry = if status == 429 { "retry-after: 1.25\r\n" } else { "" };
    let response = format!(
        "HTTP/1.1 {status} Fixture\r\n{metadata}\r\n{retry}Content-Length: {}\r\n\r\n{data}",
        data.len()
    );
    socket.write_all(response.as_bytes()).await?;
    socket.shutdown().await?;
    Ok(captured)
}

fn questions(fixture: &Value) -> Result<Decision> {
    let state = fixture.get("state").ok_or("missing state")?.clone();
    let mut input = Decision::new("jev-latest", state);
    let choice = Question::choice("Choose department", [("billing", "Refunds"), ("support", "Bugs")]);
    input.ask("route", choice)?;
    input.ask("urgency", Question::score("Urgency?", ["low", "high"]))?;
    input.ask(
        "urgent",
        Question::boolean("Is urgent?").criteria("time sensitive", "routine"),
    )?;
    input.traceparent = fixture.get("traceparent").and_then(Value::as_str).map(str::to_owned);
    Ok(input)
}

async fn execute(fixture: &Value, case: &Value) -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let mut options = TypesafeOptions {
        base_url: Some(format!("{base}/v1")),
        allow_insecure_http: true,
        ..TypesafeOptions::default()
    };
    options.headers.insert("x-fixture".into(), "offline".into());
    let adapter = Typesafe::new(options, "offline")?;
    let request = questions(fixture)?;
    let (evaluation, server) = tokio::join!(adapter.evaluate(request), serve(listener, case));
    let attempt = evaluation.attempt.ok_or("missing attempt")?;
    let start = serde_json::to_string(&attempt.start)?.replace(&base, "https://api.typesafe.ai");
    let start: Value = serde_json::from_str(&start)?;
    let log = json!([{"start":start},server?,{"end":attempt.end}]);
    assert_eq!(case.get("log"), Some(&log));
    let answer = match evaluation.result {
        Ok(result) => json!(result),
        Err(error) => json!({"code":error.code,"message":error.message,"failure":error}),
    };
    assert_eq!(case.get("answer"), Some(&answer));
    Ok(())
}

#[tokio::test]
async fn decisions_and_attempts_match_typescript() -> Result<()> {
    let data: Value = serde_json::from_str(include_str!("typesafe.json"))?;
    let cases = data.get("cases").and_then(Value::as_array).ok_or("missing fixture")?;
    assert_eq!(cases.len(), 4);
    for case in cases {
        timeout(Duration::from_secs(10), execute(&data, case)).await??;
    }
    Ok(())
}

#[test]
fn request_keeps_question_and_choice_order() -> Result<()> {
    let mut decision = Decision::new("jev-latest", json!({}));
    let later = Question::choice("Pick", [("z", "last"), ("a", "first")]);
    decision.ask("z", later)?;
    decision.ask("a", Question::boolean("Ask"))?;
    assert!(decision.ask("z", Question::boolean("Should not replace")).is_err());
    let packet = json!(decision);
    for path in ["/questions", "/questions/z/options"] {
        let map = packet
            .pointer(path)
            .and_then(Value::as_object)
            .ok_or("missing ordered input")?;
        assert_eq!(map.keys().map(String::as_str).collect::<Vec<_>>(), ["z", "a"]);
    }
    Ok(())
}

#[tokio::test]
async fn dropping_an_evaluation_closes_the_connection() -> Result<()> {
    use tokio::io::AsyncReadExt;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let options = TypesafeOptions {
        base_url: Some(format!("http://{}/v1", listener.local_addr()?)),
        allow_insecure_http: true,
        ..Default::default()
    };
    let adapter = Typesafe::new(options, "offline")?;
    let input = questions(&json!({"state":"pending"}))?;
    let mut socket = timeout(Duration::from_secs(10), async {
        tokio::select! {
            _=adapter.evaluate(input)=>Err(std::io::Error::other("unexpected early result")),
            accepted=async{
                let (mut socket,_)=listener.accept().await?;
                let _request=provider_peer::request(&mut socket).await?;
                Ok::<_,std::io::Error>(socket)
            }=>accepted,
        }
    })
    .await??;
    let mut buffer = [0; 64];
    let observed = timeout(Duration::from_secs(2), socket.read(&mut buffer)).await;
    // Close the peer even on failure so the test runtime can shut down cleanly.
    drop(socket);
    assert_eq!(observed??, 0);
    Ok(())
}

#[tokio::test]
async fn decisions_keep_valid_answers_with_deep_extensions() -> Result<()> {
    let data: Value = serde_json::from_str(include_str!("typesafe.json"))?;
    let mut case = data.pointer("/cases/0").ok_or("missing fixture")?.clone();
    let response = case
        .pointer_mut("/body/answers/route")
        .and_then(Value::as_object_mut)
        .ok_or("missing answer")?;
    response.insert(
        "unused".into(),
        (0..200).fold(Value::Null, |inner, _| Value::Array(vec![inner])),
    );
    timeout(Duration::from_secs(10), execute(&data, &case)).await??;
    Ok(())
}
