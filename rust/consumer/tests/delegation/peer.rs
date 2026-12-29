//! A loopback Responses server for the same script as the mock model.
use super::{
    loopback,
    script::{Reply, Script},
};
use ai_agent_sdk::runtime::http::{HttpModel, ModelProtocol};
use serde_json::{Value, json};
use std::{
    io,
    sync::{Arc, Weak},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    task::JoinHandle,
};

fn completion(item: &Value) -> Value {
    json!({
        "type":"response.completed",
        "response":{"id":"r","status":"completed","output":[item],"usage":{
            "input_tokens":21,"output_tokens":2,"total_tokens":31,
            "input_tokens_details":{"cached_tokens":7,"cache_write_tokens":11},
            "output_tokens_details":{"reasoning_tokens":1}
        }}
    })
}

fn events(first: Value, delta: Value, item: Value) -> String {
    [
        json!({"type":"response.output_item.added","output_index":0,"item":first}),
        delta,
        json!({"type":"response.output_item.done","output_index":0,"item":item}),
        completion(&item),
    ]
    .iter()
    .map(|row| format!("data: {row}\r\n\r\n"))
    .collect()
}

fn response(reply: Reply) -> Option<String> {
    match reply {
        Reply::Text(text) => Some(events(
            json!({"id":"i","type":"message"}),
            json!({"type":"response.output_text.delta","item_id":"i","output_index":0,"content_index":0,"delta":text}),
            json!({"id":"i","type":"message","role":"assistant","status":"completed",
                "content":[{"type":"output_text","text":text,"annotations":[]}]}),
        )),
        Reply::Call(name, args) => {
            let id = args.get("name").and_then(Value::as_str).unwrap_or(name);
            let args = args.to_string();
            Some(events(
                json!({"id":"i","type":"function_call","call_id":id,"name":name,"arguments":""}),
                json!({"type":"response.function_call_arguments.delta","item_id":"i","output_index":0,"delta":args}),
                json!({"id":"i","type":"function_call","call_id":id,"status":"completed",
                    "name":name,"arguments":args}),
            ))
        }
        Reply::Lost => None,
    }
}

pub(super) struct Peer {
    worker: Weak<()>,
    stop: oneshot::Sender<()>,
    task: JoinHandle<io::Result<()>>,
}

async fn serve(mut socket: TcpStream, script: &Script) -> io::Result<()> {
    let input = loopback::request(&mut socket, "/responses").await?;
    let reply = script.reply(&input.to_string());
    if let Reply::Call(name, _) = &reply {
        let tools = input
            .get("tools")
            .and_then(Value::as_array)
            .ok_or_else(|| io::Error::other("tools"))?;
        assert!(
            tools
                .iter()
                .any(|row| row.get("name").and_then(Value::as_str) == Some(name))
        );
    }
    if let Some(answer) = response(reply) {
        loopback::reply(&mut socket, &answer).await?;
    } else {
        let error = b"HTTP/1.1 500 Offline\r\nConnection: close\r\nContent-Length: 9\r\n\r\nlost beta";
        socket.write_all(error).await?;
        socket.shutdown().await?;
    }
    assert_eq!(socket.read(&mut [0]).await?, 0, "HTTP client did not close");
    Ok(())
}

impl Peer {
    pub async fn listen(script: Arc<Script>) -> Result<(Self, HttpModel), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/responses", listener.local_addr()?);
        let (register, worker) = super::thread::marker();
        let provider = HttpModel::for_protocol(ModelProtocol::Responses, &url, move || {
            register();
            async { Ok("fixture".into()) }
        })?;
        let (stop, mut closed) = oneshot::channel();
        let task = tokio::spawn(async move {
            loop {
                let (socket, _) = tokio::select! {
                    peer = listener.accept() => peer?,
                    _ = &mut closed => return Ok(()),
                };
                serve(socket, &script).await?;
            }
        });
        Ok((Self { stop, task, worker }, provider))
    }

    pub async fn close(self) -> super::Test {
        let _ = self.stop.send(());
        self.task.await??;
        super::thread::stopped(self.worker).await?;
        Ok(())
    }
}
