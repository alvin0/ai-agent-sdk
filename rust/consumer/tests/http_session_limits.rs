//! Compare transport pool slots and backpressure to the Node HTTP/2 test peer.
use ai_agent_sdk::http2::{Http2Client, Http2Response, Http2Settings, HttpRequest};
use serde_json::{Value, json};
use std::{error::Error, time::Duration};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{mpsc, watch},
    task::JoinSet,
    time::timeout,
};

type Test<T = ()> = Result<T, Box<dyn Error + Send + Sync>>;
const ROOT: &[u8] = include_bytes!("../../../tests/fixtures/tls/localhost-cert.pem");

async fn service(
    socket: TcpStream,
    tx: mpsc::UnboundedSender<(String, usize)>,
    release: watch::Receiver<bool>,
) -> Test {
    let mut connection = h2::server::handshake(socket).await?;
    let mut streams = JoinSet::new();
    while let Some(request) = connection.accept().await {
        let (req, mut reply) = request?;
        let path = req.uri().path().to_owned();
        tx.send((path.clone(), streams.len() + 1))?;
        let mut body = reply.send_response(http::Response::new(()), false)?;
        body.send_data("begin".into(), false)?;
        let mut wait = release.clone();
        streams.spawn(async move {
            wait.wait_for(|ready| *ready).await?;
            body.send_data(path.into(), true)?;
            Ok::<_, Box<dyn Error + Send + Sync>>(())
        });
    }
    while let Some(result) = streams.join_next().await {
        result??;
    }
    Ok(())
}

async fn peer(listener: TcpListener, release: watch::Receiver<bool>) -> Test<Value> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    let mut peers = JoinSet::new();
    let mut calls = Vec::new();
    let mut peak = 0;
    let mut sessions = 0;
    while calls.len() < 2 || !peers.is_empty() {
        tokio::select! {
            Some((path,count))=rx.recv()=>{
                peak=peak.max(count);
                calls.push(path);
            }
            next=listener.accept()=>{
                peers.spawn(service(next?.0,tx.clone(),release.clone()));
                sessions+=1;
            }
            Some(done)=peers.join_next()=>done??,
        }
    }
    Ok(json!({"sessions":sessions,"peak":peak,"calls":calls}))
}

async fn body(mut response: Http2Response) -> Test<String> {
    let mut text = Vec::new();
    while let Some(bytes) = response.next_chunk().await? {
        text.extend(bytes);
    }
    Ok(String::from_utf8(text)?)
}

async fn concurrent(limit: u32) -> Test<Value> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    let (release, wait) = watch::channel(false);
    let server = tokio::spawn(peer(listener, wait));
    let request = |path: &str| HttpRequest {
        method: "GET".into(),
        url: format!("http://{address}/{path}"),
        headers: vec![],
        body: None,
    };
    let mut settings = Http2Settings::default().prior_knowledge();
    settings.max_streams_per_session = limit;
    let pool = Http2Client::with_ca_bundle(settings, ROOT)?;
    let first = pool.send(request("one")).await?;
    let second = pool.clone().send(request("two")).await?;
    release.send(true)?;
    let bodies = [body(first).await?, body(second).await?];
    drop(pool);
    let mut result = server.await??;
    let fields = result.as_object_mut().ok_or("missing fields")?;
    fields.insert("bodies".into(), json!(bodies));
    fields.insert("maxStreamsPerSession".into(), json!(limit));
    Ok(result)
}

#[tokio::test]
async fn unread_bodies_hold_pool_slots_until_released() -> Test {
    let expected: Value = serde_json::from_str(include_str!("http_session_limits.json"))?;
    let mut streams = Http2Settings::default();
    streams.max_streams_per_session = 0;
    let mut ttl = Http2Settings::default();
    ttl.fallback_ttl = Duration::ZERO;
    let invalid = [streams.validate().err(), ttl.validate().err()];
    let mut rows = Vec::new();
    for limit in [1, 2] {
        rows.push(timeout(Duration::from_secs(10), concurrent(limit)).await??);
    }
    assert_eq!(json!({"rows":rows,"invalid":invalid}), expected);
    assert!(Http2Client::with_ca_bundle(Http2Settings::default(), b"bad PEM").is_err());
    Ok(())
}
