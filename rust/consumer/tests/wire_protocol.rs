//! Install an application SSE codec over the production HTTP exchange.
mod capture;
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest,
    runtime::http::{HttpModel, SseEvent, WireProtocol, WireRequest, WireTranslator},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Log = Arc<Mutex<Vec<Value>>>;

struct Echo(Log);
struct Decoder {
    text: String,
    log: Log,
    terminal: bool,
}

impl WireProtocol for Echo {
    fn id(&self) -> &str {
        "echo"
    }
    fn prepare(&self, request: &ModelRequest) -> Result<WireRequest, Error> {
        let log = self.0.clone();
        let body = json!({"model":request.model,"count":request.messages.len()});
        Ok(WireRequest::json(&body, move || Decoder {
            log: log.clone(),
            text: String::new(),
            terminal: false,
        })?
        .header("x-echo", "42"))
    }
}

impl WireTranslator for Decoder {
    fn push(&mut self, event: SseEvent) -> Result<Vec<Chunk>, Error> {
        self.log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(json!({"event":event.event,"data":event.data}));
        if event.event.as_deref() == Some("completed") {
            self.terminal = true;
            let mut usage = ai_agent_sdk::Usage::new(1, 2);
            usage.total_tokens = Some(3);
            return Ok(vec![
                Chunk::text_end(0, &self.text),
                Chunk::Usage(usage),
                Chunk::Finish(Finish::Stop),
            ]);
        }
        self.text.push_str(&event.data);
        Ok(vec![Chunk::delta(0, event.data)])
    }

    fn finish(&mut self) -> Result<Vec<Chunk>, Error> {
        if self.terminal {
            Ok(vec![])
        } else {
            Err(Error::model("STREAM_CLOSED", "Missing echo completion"))
        }
    }
}

async fn serve(listener: TcpListener, log: Log, frames: String) -> std::io::Result<()> {
    let (mut socket, _) = listener.accept().await?;
    let mut read = BufReader::new(&mut socket);
    let mut line = String::new();
    read.read_line(&mut line).await?;
    let path = line.split_whitespace().nth(1).unwrap_or_default().to_owned();
    let mut headers = std::collections::BTreeMap::new();
    loop {
        line.clear();
        if read.read_line(&mut line).await? == 0 || line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    assert!(!headers.contains_key("authorization"));
    let size = headers
        .get("content-length")
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| std::io::Error::other("size"))?;
    let mut body = vec![0; size];
    read.read_exact(&mut body).await?;
    let body: Value = serde_json::from_slice(&body)?;
    log.lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(json!({"path":path,"body":body,
        "accept":headers.get("accept"),"version":headers.get("x-echo")}));
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\n\r\n",
        frames.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(frames.as_bytes()).await?;
    socket.shutdown().await
}

async fn echo(frames: String) -> Test<Vec<Value>> {
    let log = Log::default();
    let socket = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/v1/echo", socket.local_addr()?);
    let server = tokio::spawn(serve(socket, log.clone(), frames));
    let model = HttpModel::custom(&url, Echo(log.clone()))?;
    let mut session = Agent::builder("test")
        .model("fixture", "echo")
        .memory(false)
        .build()?
        .session()
        .model_provider("fixture", capture::Capture(model, log.clone()))
        .open()?;
    let result = session.run("go").await;
    server.await??;
    let mut records = log.lock().map_err(|_| "log poisoned")?.clone();
    match result {
        Ok(response) => assert_eq!(response.text, "🍎!"),
        Err(Error::Model { code, message, .. }) => records.push(json!({"code":code,"message":message})),
        Err(e) => return Err(e.into()),
    }
    Ok(records)
}

#[tokio::test]
async fn custom_translation_matches_the_wire_protocol() -> Test {
    let reference: Value = serde_json::from_str(include_str!("wire_protocol.json"))?;
    let first = ": heartbeat\n\ndata: 🍎\n\nevent: more\ndata: !\n\n";
    let both = format!("{first}event: completed\ndata: end\n\ndata: late\n\n");
    let result = [echo(both).await?, echo(first.into()).await?];
    assert_eq!(json!(result), reference);
    Ok(())
}
