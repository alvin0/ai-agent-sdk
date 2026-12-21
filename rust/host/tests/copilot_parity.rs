#[path = "copilot_parity/http_glue.rs"]
mod http_glue;

use ai_agent_sdk::{
    TokioHost,
    core::{io::AbortSignal, provider_copilot},
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    error::Error,
    io,
    rc::Rc,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

type TestResult = Result<(), Box<dyn Error>>;

fn policy(operation: &str, input: &Value) -> Result<Value, Box<dyn Error>> {
    provider_copilot::policy(&format!("copilot:{operation}"), input)
        .map_err(|error| io::Error::other(format!("{error:?}")).into())
}

fn field<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(&Value::Null)
}

fn fixture() -> serde_json::Result<Value> {
    serde_json::from_str(include_str!("../../../tests/fixtures/parity/copilot/provider.json"))
}

#[test]
fn copilot_policy_matches_typescript_recording() -> TestResult {
    let fixture = fixture()?;
    let settings = policy("router", fixture.get("settings").unwrap_or(&Value::Null))?;
    assert_eq!(policy("catalogLimits", &json!({}))?, *field(&fixture, "limits"));
    for (operation, key) in [("responsesDialect", "responsesDialect"), ("chatDialect", "chatDialect")] {
        assert_eq!(policy(operation, field(&fixture, "dialect"))?, *field(&fixture, key));
    }

    for detail in [
        "missing required header Editor-Version",
        "unsupported editor: header rejected",
    ] {
        assert_eq!(
            policy("missingEditorHeader", &json!({ "status": 400, "detail": detail }))?,
            json!(true)
        );
        assert_eq!(
            policy("missingEditorHeader", &json!({ "status": 401, "detail": detail }))?,
            json!(false)
        );
    }
    let decisions = field(&fixture, "decisions")
        .as_array()
        .ok_or_else(|| io::Error::other("missing decisions"))?;
    let generation = field(field(&fixture, "snapshot"), "generation")
        .as_array()
        .ok_or_else(|| io::Error::other("missing generation catalog"))?;
    for decision in decisions {
        let model = field(decision, "model");
        let declared = generation
            .iter()
            .find(|entry| field(field(entry, "model"), "id") == model)
            .and_then(|entry| entry.get("declaredEndpoint"));
        assert_eq!(
            policy(
                "route",
                &json!({ "settings": settings, "model": model, "declared": declared })
            )?,
            *decision
        );
    }
    let times = field(&fixture, "now")
        .as_array()
        .ok_or_else(|| io::Error::other("missing clock"))?;
    let refresh = times
        .iter()
        .map(|now| {
            policy(
                "shouldExchange",
                &json!({
                    "api": field(&fixture, "api"), "now": now, "marginMs": 300_000,
                }),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(json!(refresh), *field(&fixture, "refresh"));
    Ok(())
}

async fn serve(listener: TcpListener, body: String) -> io::Result<String> {
    Ok(serve_request(&listener, body).await?.0)
}

async fn serve_request(listener: &TcpListener, body: String) -> io::Result<(String, Vec<u8>)> {
    let (socket, _) = listener.accept().await?;
    let mut socket = BufReader::new(socket);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        if socket.read_line(&mut line).await? == 0 || line == "\r\n" {
            break;
        }
        head.push_str(&line);
    }
    let length = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find_map(|(key, value)| {
            key.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or_default();
    let mut request_body = vec![0; length];
    socket.read_exact(&mut request_body).await?;
    let reply = format!(
        concat!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n",
            "Connection: close\r\n",
            "Content-Length: {}\r\n\r\n{}"
        ),
        body.len(),
        body
    );
    socket.write_all(reply.as_bytes()).await?;
    Ok((head, request_body))
}

#[tokio::test(flavor = "current_thread")]
async fn copilot_http_matches_typescript_recording() -> TestResult {
    let fixture = fixture()?;
    let operations = [
        ("token exchange", "exchange", "api"),
        ("model catalog", "catalog", "snapshot"),
    ];
    let requests = field(&fixture, "requests")
        .as_array()
        .ok_or_else(|| io::Error::other("missing requests"))?;
    let host = TokioHost::new()?;
    for ((operation, body, result), record) in operations.into_iter().zip(requests) {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let path = field(record, "path")
            .as_str()
            .ok_or_else(|| io::Error::other("missing path"))?;
        let url = format!("http://{}{path}", listener.local_addr()?);
        let headers = field(record, "headers")
            .as_object()
            .ok_or_else(|| io::Error::other("missing headers"))?;
        let pairs: Vec<_> = headers.iter().collect();
        let plan = json!({ "operation": operation, "hostname": "127.0.0.1",
            "maxModels": field(field(&fixture, "limits"), "maxModels"),
            "request": { "url": url, "method": field(record, "method"), "headers": pairs } });
        let signal = AbortSignal::default();
        let (request, actual) = tokio::join!(
            serve(listener, field(&fixture, body).to_string()),
            provider_copilot::run(&host, &signal, &plan)
        );
        let request = request?;
        assert!(request.starts_with(&format!("GET {path} HTTP/1.1\r\n")));
        for (key, value) in headers {
            let value = value.as_str().unwrap_or_default();
            assert!(
                request.lines().any(|line| line == format!("{key}: {value}")),
                "missing header {key}"
            );
        }
        let actual = actual.map_err(|error| io::Error::other(error.to_string()))?;
        assert_record(&actual, field(&fixture, result), result);
    }
    Ok(())
}

fn assert_record(actual: &Value, expected: &Value, kind: &str) {
    if kind == "api" {
        for key in ["expiresAtMs", "refreshInSeconds"] {
            assert_eq!(field(actual, key).as_f64(), field(expected, key).as_f64());
        }
        for key in ["token", "declaredApiEndpoint"] {
            assert!(
                field(actual, key) == field(expected, key),
                "unexpected API token field {key}"
            );
        }
    } else {
        assert_eq!(actual, expected);
    }
}

#[tokio::test(flavor = "current_thread")]
async fn copilot_oauth_matches_typescript_recording() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/copilot/oauth.json"))?;
    let time = Rc::new(Cell::new(field(&fixture, "initialTime").as_f64().unwrap_or_default()));
    let waits = Rc::new(RefCell::new(Vec::new()));
    let polls = Rc::new(RefCell::new(Vec::new()));
    let host = oauth_host(&time, &waits, &polls)?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let origin = format!("http://{}", listener.local_addr()?);
    let signal = AbortSignal::default();
    let (server, client) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(
            serve_oauth(&listener, &fixture),
            run_oauth(&host, &signal, &origin, &fixture),
        )
    })
    .await?;
    server?;
    client?;
    assert_eq!(
        numeric_values(&json!(*waits.borrow())),
        numeric_values(field(&fixture, "waits"))
    );
    assert_eq!(
        numeric_values(&json!(*polls.borrow())),
        numeric_values(field(&fixture, "polls"))
    );
    Ok(())
}

type Records = Rc<RefCell<Vec<Value>>>;

fn oauth_host(time: &Rc<Cell<f64>>, waits: &Records, polls: &Records) -> Result<TokioHost, Box<dyn Error>> {
    let clock = Rc::clone(time);
    let timer = Rc::clone(time);
    let waits = Rc::clone(waits);
    let polls = Rc::clone(polls);
    Ok(TokioHost::new()?
        .with_callback("verificationUrl", async |data, _| Ok(data))
        .with_callback("clock", async move |_, _| Ok(json!(clock.get())))
        .with_callback("sleep", async move |milliseconds, _| {
            timer.set(timer.get() + milliseconds.as_f64().unwrap_or_default());
            waits.borrow_mut().push(milliseconds);
            Ok(Value::Null)
        })
        .with_callback("poll", async move |data, _| {
            polls.borrow_mut().push(data);
            Ok(Value::Null)
        }))
}

async fn serve_oauth(listener: &TcpListener, fixture: &Value) -> TestResult {
    let replies = array(fixture, "replies")?;
    let plans = array(fixture, "requests")?;
    for (reply, plan) in replies.iter().zip(plans) {
        let (head, body) = serve_request(listener, reply.to_string()).await?;
        let path = field(plan, "path").as_str().unwrap_or_default();
        assert!(head.starts_with(&format!("POST {path} HTTP/1.1\r\n")));
        assert!(
            Some(std::str::from_utf8(&body)?) == field(plan, "body").as_str(),
            "device request bytes differ"
        );
    }
    Ok(())
}

fn array<'a>(data: &'a Value, key: &str) -> io::Result<&'a [Value]> {
    field(data, key)
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| io::Error::other(format!("missing fixture array {key}")))
}

async fn run_oauth(host: &TokioHost, signal: &AbortSignal, origin: &str, fixture: &Value) -> TestResult {
    let plan = |device, operation, path| {
        json!({
            "device": device, "operation": operation, "clientId": "fixture-client",
            "scope": "read:user", "request": {
                "method": "POST", "url": format!("{origin}{path}"),
                "headers": [["accept", "application/json"], ["content-type", "application/json"]],
            },
        })
    };
    let code = provider_copilot::run(host, signal, &plan("code", "device code", "/login/device/code"))
        .await
        .map_err(|error| io::Error::other(error.to_string()))?;
    let prompt = array(fixture, "prompts")?
        .first()
        .ok_or_else(|| io::Error::other("missing prompt"))?;
    for field_name in ["verificationUrl", "userCode", "deviceCode"] {
        assert!(
            field(&code, field_name) == field(prompt, field_name),
            "unexpected code field {field_name}"
        );
    }
    for field_name in ["intervalSeconds", "expiresInSeconds"] {
        assert_eq!(field(&code, field_name).as_f64(), field(prompt, field_name).as_f64());
    }
    let mut poll = plan("token", "device token", "/login/oauth/access_token");
    if let Some(object) = poll.as_object_mut() {
        object.insert("code".into(), code);
    }
    let token = provider_copilot::run(host, signal, &poll)
        .await
        .map_err(|error| io::Error::other(error.to_string()))?;
    let stored = field(fixture, "stored");
    let github = field(stored, "github");
    assert!(
        field(&token, "accessToken") == field(github, "token"),
        "unexpected device token"
    );
    assert_eq!(field(&token, "tokenType"), field(github, "tokenType"));
    assert_eq!(field(&token, "scope"), field(github, "scope"));
    assert_eq!(field(&token, "account"), field(stored, "account"));
    Ok(())
}

fn numeric_values(record: &Value) -> Vec<f64> {
    match record {
        Value::Array(values) => values.iter().flat_map(numeric_values).collect(),
        value => value.as_f64().into_iter().collect(),
    }
}
