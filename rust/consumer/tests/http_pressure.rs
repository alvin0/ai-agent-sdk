//! Exercise a real socket with a stalled reader, without relying on process-wide thread counts.
mod loopback;
#[path = "loopback/thread.rs"]
mod thread;
use ai_agent_sdk::{
    Cancel, Chunk, Error, Model, ModelRequest, ModelStream,
    core::run_engine::{
        ModelStage,
        agent::{Definition, RequestTemplate},
    },
    runtime::http::{HttpModel, ModelProtocol, Retry, SseLimits},
};
use std::{
    sync::{Arc, Weak},
    time::Duration,
};
use thread::stopped;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::oneshot,
    time::{sleep, timeout},
};

type Test = Result<(), Box<dyn std::error::Error>>;
const BOUND: Duration = Duration::from_secs(5);
const FRAME: &str = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"A\"}}]}\r\n\r\n";
const END: &str = concat!(
    "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\r\n\r\n",
    "data: [DONE]\r\n\r\n",
);

fn request(cancel: Cancel) -> Result<ModelRequest, Error> {
    let definition = Definition {
        id: "caller".into(),
        provider: "local".into(),
        model: "gpt-6-luna".into(),
        ..Default::default()
    };
    let template = RequestTemplate::new(Arc::new(definition))?;
    Ok(template.request(ModelStage::Standard, Default::default(), cancel))
}

#[test]
fn no_session_for_direct_request() -> Test {
    let template = RequestTemplate::new(Arc::new(Definition::default()))?;
    let direct = template.request(ModelStage::Standard, Default::default(), Cancel::new());
    assert_eq!(direct.session_id, None);
    Ok(())
}

struct Probe {
    model: HttpModel,
    peer: TcpListener,
    alive: Weak<()>,
}

async fn probe() -> Result<Probe, Box<dyn std::error::Error>> {
    let peer = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/stream", peer.local_addr()?);
    let (register, alive) = thread::marker();
    let model = HttpModel::for_protocol(ModelProtocol::ChatCompletions, &url, move || {
        register();
        async { Ok("local".into()) }
    })?;
    let model = model.with_retry(Retry {
        codes: vec!["TIMEOUT".into(), "STREAM_CLOSED".into()],
        max_retries: 1,
        initial_delay_ms: 1,
        max_delay_ms: 1,
    });
    Ok(Probe { model, peer, alive })
}

#[tokio::test]
async fn never_polled_dispatches_nothing() -> Test {
    let Probe { model, peer, alive } = probe().await?;
    drop(model.stream(request(Cancel::new())?));
    drop(model);
    stopped(alive).await?;
    assert!(timeout(Duration::from_millis(100), peer.accept()).await.is_err());
    Ok(())
}

async fn opened(peer: &TcpListener) -> std::io::Result<tokio::net::TcpStream> {
    let (mut socket, _) = peer.accept().await?;
    loopback::request(&mut socket, "/stream").await?;
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(FRAME.repeat(3).as_bytes()).await?;
    Ok(socket)
}

async fn stalled(peer: TcpListener, full: Option<oneshot::Sender<()>>) -> std::io::Result<()> {
    let mut socket = opened(&peer).await?;
    if let Some(blocked) = full {
        let data = FRAME.repeat(512);
        let mut sent = 0;
        loop {
            match timeout(Duration::from_millis(80), socket.write_all(data.as_bytes())).await {
                Ok(result) => result?,
                Err(_) => break,
            }
            sent += data.len();
            assert!(sent < 32 * 1024 * 1024, "server never experienced backpressure");
        }
        let _ = blocked.send(());
    }
    let read = socket.read(&mut [0]).await;
    assert!(matches!(read, Ok(0)) || read.is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionReset));
    assert!(timeout(Duration::from_millis(80), peer.accept()).await.is_err());
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum End {
    Drop,
    Cancel,
    Attempt,
    Idle,
}

async fn verify_failure(stream: &mut ModelStream, end: End) -> Test {
    let error = timeout(BOUND, stream.next())
        .await?
        .ok_or("missing failure")?
        .err()
        .ok_or("stale buffered output")?;
    match end {
        End::Cancel => assert!(matches!(error, Error::Cancelled { reason } if reason == "stop")),
        _ => assert!(
            matches!(error,Error::Model{ref code,..} if code=="TIMEOUT"),
            "{error:?}"
        ),
    }
    assert!(timeout(BOUND, stream.next()).await?.is_none());
    Ok(())
}

async fn exercise(end: End, full: bool) -> Test {
    let Probe { mut model, peer, alive } = probe().await?;
    if end == End::Attempt {
        model = model.with_attempt_timeout(Duration::from_millis(900));
    }
    if end == End::Idle {
        model = model.with_stream_limits(SseLimits {
            idle_timeout_ms: 900,
            ..Default::default()
        });
    }
    let cancel = Cancel::new();
    let mut stream = model.stream(request(cancel.clone())?);
    let (send, ready) = oneshot::channel();
    let server = tokio::spawn(stalled(peer, full.then_some(send)));
    let first = timeout(BOUND, stream.next()).await?.ok_or("missing first chunk")??;
    assert!(matches!(first, Chunk::TextStart(0)));
    drop(model);
    if full {
        timeout(BOUND, ready).await??;
    }
    if end == End::Cancel {
        cancel.cancel("stop");
    }
    if end == End::Drop {
        drop(stream);
        timeout(BOUND, server).await???;
    } else {
        timeout(BOUND, server).await???;
        verify_failure(&mut stream, end).await?;
        drop(stream);
    }
    stopped(alive).await?;
    Ok(())
}

#[tokio::test]
async fn attempt_timeout_with_full_buffer() -> Test {
    exercise(End::Attempt, true).await
}

#[tokio::test]
async fn idle_deadline_during_consumer_pause() -> Test {
    exercise(End::Idle, false).await
}

#[tokio::test]
async fn cancellation_with_full_buffer() -> Test {
    exercise(End::Cancel, true).await
}

#[tokio::test]
async fn drop_with_full_buffer() -> Test {
    exercise(End::Drop, true).await
}

#[tokio::test]
async fn drop_in_middle() -> Test {
    exercise(End::Drop, false).await
}

#[tokio::test]
async fn last_model_handle_can_drop_while_the_reader_owns_the_request() -> Test {
    let Probe { model, peer, alive } = probe().await?;
    let mut stream = model.stream(request(Cancel::new())?);
    let server = tokio::spawn(async move {
        let mut socket = opened(&peer).await?;
        sleep(Duration::from_millis(80)).await;
        socket.write_all(END.as_bytes()).await?;
        socket.shutdown().await?;
        assert_eq!(socket.read(&mut [0]).await?, 0);
        Ok::<_, std::io::Error>(())
    });
    let item = timeout(BOUND, stream.next()).await?.ok_or("missing first item")??;
    assert!(matches!(item, Chunk::TextStart(0)));
    drop(model);
    let mut text = String::new();
    while let Some(item) = timeout(BOUND, stream.next()).await? {
        if let Chunk::Delta { text: delta, .. } = item? {
            text.push_str(&delta);
        }
    }
    assert_eq!(text, "AAA");
    timeout(BOUND, server).await???;
    drop(stream);
    stopped(alive).await?;
    Ok(())
}

async fn consume_finish(stream: &mut ModelStream) -> Test {
    loop {
        let chunk = timeout(BOUND, stream.next()).await?.ok_or("missing finish")??;
        if matches!(chunk, Chunk::Finish(_)) {
            break;
        }
    }
    Ok(())
}

async fn pause_in_complete_body(after_finish: bool) -> Test {
    let Probe { model, peer, alive } = probe().await?;
    let model = model.with_stream_limits(SseLimits {
        idle_timeout_ms: 500,
        ..Default::default()
    });
    let server = tokio::spawn(async move {
        let (mut socket, _) = peer.accept().await?;
        loopback::request(&mut socket, "/stream").await?;
        loopback::reply(socket, &format!("{FRAME}{END}")).await
    });
    let mut stream = model.stream(request(Cancel::new())?);
    assert!(matches!(
        timeout(BOUND, stream.next()).await?,
        Some(Ok(Chunk::TextStart(0)))
    ));
    drop(model);
    timeout(BOUND, server).await???;
    if after_finish {
        consume_finish(&mut stream).await?;
    }
    sleep(Duration::from_millis(900)).await;
    assert!(matches!(
        timeout(BOUND, stream.next()).await?,
        Some(Err(Error::Model { code, .. })) if code == "TIMEOUT"
    ));
    drop(stream);
    stopped(alive).await?;
    Ok(())
}

#[tokio::test]
async fn idle_deadline_with_a_completed_response() -> Test {
    pause_in_complete_body(false).await
}

#[tokio::test]
async fn idle_deadline_after_finish() -> Test {
    pause_in_complete_body(true).await
}

type Peer = tokio::task::JoinHandle<std::io::Result<TcpListener>>;

async fn cached_response() -> Result<(HttpModel, Peer), Box<dyn std::error::Error>> {
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!("http_usage.json"))?;
    let body = rows
        .iter()
        .find(|row| {
            row.get("protocol").is_some_and(|p| p == "responses") && row.get("name").is_some_and(|n| n == "cached")
        })
        .and_then(|row| row.get("data")?.as_str())
        .ok_or("missing cached Responses case")?
        .to_owned();
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/responses", listener.local_addr()?);
    let model = HttpModel::new(&url, || async { Ok("local".into()) })?
        .with_attempt_timeout(Duration::from_millis(500))
        .with_retry(Retry {
            codes: vec!["TIMEOUT".into()],
            max_retries: 1,
            initial_delay_ms: 1,
            max_delay_ms: 1,
        });
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await?;
        loopback::request(&mut socket, "/responses").await?;
        loopback::reply(socket, &body).await?;
        Ok::<_, std::io::Error>(listener)
    });
    Ok((model, server))
}

fn verify_report(runtime: &ai_agent_sdk::Runtime, report: &ai_agent_sdk::Report) {
    assert_eq!(report.attempts.len(), 1);
    assert_eq!(report.usage.total_tokens, Some(31));
    assert_eq!(report.attempts.first().map(|row| row.usage), Some(report.usage));
    assert!(!report.authoritative);
    assert_eq!(runtime.usage().tokens, report.usage);
}

async fn consume_until_pause(reader: &mut ai_agent_sdk::Run<'_>, after_usage: bool) -> Test {
    use ai_agent_sdk::Event;
    loop {
        let event = reader.next().await.ok_or("missing billed row")??;
        if matches!(event, Event::Usage(_)) || !after_usage && matches!(event, Event::TextDelta { .. }) {
            assert_eq!(matches!(event, Event::Usage(_)), after_usage);
            break;
        }
    }
    Ok(())
}

async fn bill_after_pause(after_usage: bool) -> Test {
    use ai_agent_sdk::{Agent, Runtime};
    let (model, server) = cached_response().await?;
    let runtime = Runtime::builder().model_provider("local", model).build()?;
    let agent = Agent::builder("caller").model("local", "gpt-6-luna").build()?;
    let mut session = runtime.session(&agent).open()?;
    let mut reader = session.stream("hi");
    consume_until_pause(&mut reader, after_usage).await?;
    let listener = server.await??;
    sleep(Duration::from_millis(900)).await;
    let result = reader.finish().await;
    assert!(
        matches!(&result,Err(Error::Model { code, .. }) if code == "TIMEOUT"),
        "{result:?}"
    );
    assert!(timeout(Duration::from_millis(80), listener.accept()).await.is_err());
    verify_report(&runtime, session.last_report().ok_or("missing report")?);
    runtime.close(BOUND).await;
    Ok(())
}

#[tokio::test]
async fn retired_rows_do_not_lose_decoded_usage() -> Test {
    timeout(BOUND, bill_after_pause(false)).await?
}

#[tokio::test]
async fn committed_usage_is_billed_once_when_demand_expires() -> Test {
    timeout(BOUND, bill_after_pause(true)).await?
}

#[tokio::test]
async fn an_interrupted_stream_reports_the_partial_response_once() -> Test {
    let Probe { model, peer, alive } = probe().await?;
    let (send, mut reports) = tokio::sync::mpsc::unbounded_channel();
    let model = model.with_response_logger(move |record| {
        let send = send.clone();
        async move {
            let _ = send.send(record.frames.len());
            std::future::pending::<()>().await;
        }
    });
    let cancel = Cancel::new();
    let mut stream = model.stream(request(cancel.clone())?);
    let server = tokio::spawn(stalled(peer, None));
    let first = timeout(BOUND, stream.next()).await?.ok_or("first chunk")??;
    assert!(matches!(first, Chunk::TextStart(0)));
    drop(model);
    cancel.cancel("stop");
    timeout(BOUND, server).await???;
    verify_failure(&mut stream, End::Cancel).await?;
    drop(stream);
    stopped(alive).await?;
    assert!(reports.try_recv()? > 0);
    assert_eq!(timeout(BOUND, reports.recv()).await?, None);
    Ok(())
}
