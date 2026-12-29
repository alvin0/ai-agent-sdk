//! One loopback peer per process, with the same seven Responses events as runtime.mjs.
#[path = "../../tests/loopback/mod.rs"]
mod loopback;

use ai_agent_sdk::{Agent, Error, Runtime, runtime::http::HttpModel};
use serde_json::json;
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
    time::Duration,
};
use tokio::{
    io::AsyncWriteExt,
    net::{TcpListener, TcpStream},
    sync::oneshot,
    task::JoinHandle,
};

const CLOSE: Duration = Duration::from_secs(5);

fn frames() -> Vec<String> {
    let item = json!({"id":"item","type":"message","role":"assistant","content":[]});
    let part = json!({"type":"output_text","text":"word","annotations":[]});
    let message = json!({"id":"item","type":"message","role":"assistant","status":"completed","content":[part]});
    let response = json!({"id":"response","model":"gpt-6-luna"});
    let events = [
        json!({"type":"response.created","response":response}),
        json!({"type":"response.output_item.added","output_index":0,"item":item}),
        json!({"type":"response.content_part.added","output_index":0,"item_id":"item","content_index":0,
            "part":{"type":"output_text","text":"","annotations":[]}}),
        json!({"type":"response.output_text.delta","output_index":0,"item_id":"item","content_index":0,"delta":"word"}),
        json!({"type":"response.output_text.done","output_index":0,"item_id":"item","content_index":0,"text":"word"}),
        json!({"type":"response.output_item.done","output_index":0,"item":message}),
        json!({"type":"response.completed","response":{"id":"response","model":"gpt-6-luna","status":"completed",
            "output":[message],"usage":{"input_tokens":3,"output_tokens":1,"total_tokens":4}}}),
    ];
    events
        .iter()
        .map(|event| {
            let kind = event.get("type").and_then(|value| value.as_str()).unwrap_or_default();
            format!("event: {kind}\ndata: {event}\n\n")
        })
        .collect()
}

async fn send(mut socket: TcpStream, frames: &[String]) -> io::Result<()> {
    let body = loopback::request(&mut socket, "/responses").await?;
    if body.get("model").and_then(|value| value.as_str()) != Some("gpt-6-luna") {
        return loopback::reply(socket, "data: invalid request\n\n").await;
    }
    socket.set_nodelay(true)?;
    let length = frames.iter().map(String::len).sum::<usize>();
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n"
    );
    socket.write_all(head.as_bytes()).await?;
    for frame in frames {
        tokio::task::yield_now().await;
        socket.write_all(frame.as_bytes()).await?;
    }
    socket.shutdown().await
}

fn host(error: impl std::fmt::Display) -> Error {
    Error::host(error.to_string())
}

pub(super) struct Http {
    runtime: Runtime,
    requests: Arc<AtomicUsize>,
    stop: oneshot::Sender<()>,
    task: JoinHandle<io::Result<()>>,
}

impl Http {
    pub(super) async fn open() -> Result<Self, Error> {
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(host)?;
        let url = format!("http://{}/responses", listener.local_addr().map_err(host)?);
        let model = HttpModel::new(&url, || async { Ok("offline".into()) })?;
        let runtime = Runtime::builder().model_provider("openai", model).build()?;
        let requests = Arc::new(AtomicUsize::new(0));
        let count = requests.clone();
        let data = frames();
        let (stop, mut closed) = oneshot::channel();
        let task = tokio::spawn(async move {
            loop {
                let (socket, _) = tokio::select! {
                    connection = listener.accept() => connection?,
                    _ = &mut closed => return Ok(()),
                };
                count.fetch_add(1, Relaxed);
                send(socket, &data).await?;
            }
        });
        Ok(Self {
            runtime,
            requests,
            stop,
            task,
        })
    }

    pub(super) async fn measure(&self) -> Result<(), Error> {
        let before = self.requests.load(Relaxed);
        let agent = Agent::builder("http")
            .model("openai", "gpt-6-luna")
            .instructions("Read.")
            .build()?;
        let mut session = self.runtime.session(&agent).open()?;
        let reply = session.run("hi").await?;
        assert_eq!(reply.text, "word");
        assert_eq!(reply.usage.total_tokens, Some(4));
        assert_eq!(self.requests.load(Relaxed), before + 1);
        Ok(())
    }

    pub(super) async fn close(self) -> Result<(), Error> {
        let _ = self.stop.send(());
        self.task.await.map_err(host)?.map_err(host)?;
        assert_eq!(self.runtime.close(CLOSE).await.aborted, 0);
        Ok(())
    }
}

pub(super) async fn start_runtime() -> Result<(), Error> {
    let (guard, dropped) = oneshot::channel::<()>();
    let model = HttpModel::new("http://127.0.0.1:0/responses", move || {
        let _ = &guard;
        async { Err(Error::host("unexpected send during startup")) }
    })?;
    let runtime = Runtime::builder().model_provider("openai", model).build()?;
    assert_eq!(runtime.close(CLOSE).await.aborted, 0);
    drop(runtime);
    // A dropped credential port confirms the last provider was released.
    assert!(tokio::time::timeout(CLOSE, dropped).await.map_err(host)?.is_err());
    Ok(())
}
