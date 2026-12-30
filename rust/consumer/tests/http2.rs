//! Three POSTs on one HTTP/2 socket. The Rust peer uses prior knowledge on loopback.
mod capture;
use ai_agent_sdk::{
    AppIdentity,
    http2::{Http2Client, Http2Settings, HttpRequest},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{error::Error, time::Duration};
use tokio::{net::TcpListener, sync::oneshot, task::JoinSet, time::timeout};

type Result<T = ()> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Deserialize)]
struct Report {
    refused: String,
    sessions: u32,
    calls: Vec<Value>,
    replies: Vec<Value>,
}

async fn accept(listener: TcpListener, mut stop: oneshot::Receiver<()>) -> Result<Vec<Value>> {
    let (socket, _) = listener.accept().await?;
    let mut connection = h2::server::handshake(socket).await?;
    let mut tasks = JoinSet::<Result<(u32, Value)>>::new();
    let mut count = 0;
    loop {
        let stream = tokio::select! {
            _=&mut stop=>break,
            _=listener.accept()=>return Err("unexpected second connection".into()),
            next=connection.accept()=>next,
        };
        let Some(incoming) = stream else {
            break;
        };
        let (request, mut send) = incoming?;
        count += 1;
        tasks.spawn(async move {
            let (head, mut body) = request.into_parts();
            let mut bytes = Vec::new();
            while let Some(chunk) = body.data().await {
                bytes.extend_from_slice(&chunk?);
            }
            let text = String::from_utf8(bytes)?;
            let path = head.uri.path();
            let status = if path == "/deny" { 401 } else { 200 };
            let response = http::Response::builder()
                .status(status)
                .header("x-request-id", format!("id-{count}"))
                .body(())?;
            let mut output = send.send_response(response, false)?;
            output.send_data(format!("reply:{text}").into(), true)?;
            let id = head.headers.get("x-test").ok_or("missing header")?.to_str()?;
            let agent = head.headers.get("user-agent").ok_or("missing attribution")?.to_str()?;
            Ok((
                count,
                json!({"path":path,"method":head.method.as_str(),"id":id,"body":text,"agent":agent}),
            ))
        });
    }
    let mut calls = Vec::new();
    while let Some(task) = tasks.join_next().await {
        calls.push(task??);
    }
    calls.sort_by_key(|row| row.0);
    Ok(calls.into_iter().map(|(_, call)| call).collect())
}

async fn send(host: &Http2Client, url: String, path: &str) -> Result<Value> {
    let identity = AppIdentity {
        product: "demo",
        version: "2.4-rc",
        url: "https://demo.invalid/a?x=1",
    };
    let mut headers = identity.attribution_headers();
    headers.insert("x-test".into(), path.to_owned());
    let input = HttpRequest {
        method: "POST".to_owned(),
        url,
        headers: headers.into_iter().collect(),
        body: Some(format!("{} ☀", path.trim_start_matches('/')).into_bytes()),
    };
    fn portable<T: Send>(value: T) -> T {
        value
    }
    let pending = portable(host.send(input));
    let mut reply = portable(pending.await?);
    let id = reply
        .headers
        .iter()
        .find(|(name, _)| name == "x-request-id")
        .map(|(_, value)| value.clone());
    let mut bytes = Vec::new();
    while let Some(chunk) = portable(reply.next_chunk()).await? {
        bytes.extend(chunk);
    }
    Ok(json!({"status":reply.status,"id":id,"text":String::from_utf8(bytes)?}))
}

async fn compare() -> Result {
    let reference: Report = serde_json::from_str(include_str!("pool.json"))?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let origin = format!("http://{}", listener.local_addr()?);
    let host = Http2Client::new(Http2Settings::default().prior_knowledge())?;
    let (done, stop) = oneshot::channel();
    let request = async {
        let mut replies = Vec::new();
        for path in ["/first", "/deny", "/last"] {
            replies.push(send(&host, format!("{origin}{path}"), path).await?);
        }
        let _sent = done.send(());
        Result::Ok(replies)
    };
    let (calls, replies) = tokio::try_join!(accept(listener, stop), request)?;
    assert_eq!(reference.sessions, 1);
    assert_eq!(reference.calls, calls);
    assert_eq!(reference.replies, replies);
    Ok(())
}

#[tokio::test]
async fn reuse_after_error_matches_typescript() -> Result {
    timeout(Duration::from_secs(10), compare()).await?
}

#[test]
fn validate_timeouts_before_connecting() -> Result {
    let reference: Report = serde_json::from_str(include_str!("pool.json"))?;
    let mut settings = Http2Settings::default();
    assert_eq!(settings.connect_timeout, Duration::from_secs(10));
    assert_eq!(settings.idle_timeout, Duration::from_secs(30));
    assert_eq!(settings.body_timeout, Duration::from_secs(300));
    settings.connect_timeout = Duration::ZERO;
    assert_eq!(settings.validate(), Err(reference.refused.as_str()));
    assert!(Http2Client::new(settings).is_err());
    Ok(())
}

#[derive(Deserialize)]
struct Provider {
    protocol: String,
    custom: bool,
    sends: Vec<Attempt>,
    events: Vec<Value>,
    data: String,
}
#[derive(Deserialize)]
struct Attempt {
    headers: std::collections::BTreeMap<String, String>,
    body: Value,
}

async fn handle_model(listener: TcpListener, offline: Provider, mut stop: oneshot::Receiver<()>) -> Result {
    let (socket, _) = listener.accept().await?;
    let mut connection = h2::server::handshake(socket).await?;
    let (request, mut reply) = connection.accept().await.ok_or("no provider request")??;
    let check = async move {
        let (head, mut body) = request.into_parts();
        let [send] = offline.sends.as_slice() else {
            return Err("expected one recorded send".into());
        };
        assert_eq!(head.method, "POST");
        assert_eq!(head.uri.path(), "/v1/responses");
        let actual = head
            .headers
            .iter()
            .filter(|(key, _)| *key != http::header::CONTENT_LENGTH)
            .map(|(key, value)| Ok((key.to_string(), value.to_str()?.to_owned())))
            .collect::<Result<std::collections::BTreeMap<_, _>>>()?;
        assert_eq!(actual, send.headers);
        let mut bytes = Vec::new();
        while let Some(chunk) = body.data().await {
            bytes.extend_from_slice(&chunk?);
        }
        assert_eq!(serde_json::from_slice::<Value>(&bytes)?, send.body);
        let response = http::Response::builder()
            .header("content-type", "text/event-stream")
            .body(())?;
        let mut output = reply.send_response(response, false)?;
        output.send_data(offline.data.into(), true)?;
        Result::Ok(())
    };
    let pump = async {
        tokio::select! {
            _=&mut stop=>Result::Ok(()),
            next=connection.accept()=>match next{
                Some(_)=>Err("unexpected extra request".into()),
                None=>Ok(()),
            },
        }
    };
    tokio::try_join!(check, pump)?;
    Ok(())
}

async fn model() -> Result {
    use ai_agent_sdk::{
        Agent, Runtime,
        runtime::http::{CatalogModel, HttpModel, OpenAi, ProviderConfig},
    };
    const MODEL: &str = "gpt-6-luna";
    let rows: Vec<Provider> = serde_json::from_str(include_str!("providers.json"))?;
    let offline = rows
        .into_iter()
        .find(|row| row.protocol == "responses" && !row.custom)
        .ok_or("missing provider")?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let pool = Http2Client::new(Http2Settings::default().prior_knowledge())?;
    let mut config = ProviderConfig::new(OpenAi::default());
    config.base_url = Some(format!("http://{}/v1", listener.local_addr()?));
    let mut catalog = CatalogModel::new(MODEL);
    catalog.default_max_tokens = Some(333);
    config.models.push(catalog);
    let provider = HttpModel::named_http2(config, || async { Ok("fixture".into()) }, &pool)?;
    let expected = offline.events.clone();
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let captured = capture::Capture(provider, log.clone());
    let runtime = Runtime::builder().model_provider("openai", captured).build()?;
    let agent = Agent::builder("caller")
        .model("openai", MODEL)
        .instructions("Test")
        .memory(false)
        .build()?;
    let (done, stop) = oneshot::channel();
    let run = async {
        let response = runtime.session(&agent).open()?.run("hello").await?;
        assert_eq!(response.report.model_calls, 1);
        assert_eq!(response.text, "Aé🦋");
        assert_eq!(response.usage.total_tokens, Some(5));
        assert_eq!(*log.lock().map_err(|_| "event log")?, expected);
        let _sent = done.send(());
        runtime.close(Duration::from_secs(1)).await;
        Result::Ok(())
    };
    tokio::try_join!(run, handle_model(listener, offline, stop))?;
    Ok(())
}

#[tokio::test]
async fn named_provider_uses_the_configured_pool() -> Result {
    timeout(Duration::from_secs(10), model()).await?
}

async fn stall(listener: TcpListener, done: oneshot::Receiver<()>) -> Result {
    let (socket, _) = listener.accept().await?;
    let mut connection = h2::server::handshake(socket).await?;
    let (_, mut send) = connection.accept().await.ok_or("no request")??;
    let _pending = send.send_response(http::Response::new(()), false)?;
    tokio::select! {
        _=done=>Ok(()),
        _=connection.accept()=>Err("unexpected extra request".into()),
    }
}

#[tokio::test]
async fn body_deadline_drops_a_stalled_stream() -> Result {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let (done, stop) = oneshot::channel();
    let mut settings = Http2Settings::default().prior_knowledge();
    settings.body_timeout = Duration::from_millis(100);
    let client = Http2Client::new(settings)?;
    let request = HttpRequest {
        url: format!("http://{}/stall", listener.local_addr()?),
        method: "GET".into(),
        body: None,
        headers: Vec::new(),
    };
    let read = async {
        let mut response = client.send(request).await?;
        let Err(ai_agent_sdk::Error::Model { code, .. }) = response.next_chunk().await else {
            return Err("expected a timeout".into());
        };
        assert_eq!(code, "TIMEOUT");
        assert!(response.next_chunk().await?.is_none());
        let _sent = done.send(());
        Result::Ok(())
    };
    timeout(Duration::from_secs(5), async {
        tokio::try_join!(read, stall(listener, stop))
    })
    .await??;
    Ok(())
}
