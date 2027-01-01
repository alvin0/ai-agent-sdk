//! MCP over a loopback HTTP server. No JavaScript protocol implementation is required.
use ai_agent_sdk::mcp::{BearerAuth, ClientOptions, HttpOptions, Protocol, connect_http};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::timeout,
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    tokens: u32,
    calls: Vec<Value>,
    catalog_revision: u64,
    names: Vec<String>,
    status: String,
    result: Value,
}

async fn read(stream: &mut TcpStream) -> Result<Value> {
    let mut input = BufReader::new(stream);
    let mut line = String::new();
    input.read_line(&mut line).await?;
    let method = line
        .strip_suffix(" /mcp HTTP/1.1\r\n")
        .ok_or("unexpected path")?
        .to_owned();
    let mut headers = BTreeMap::new();
    loop {
        line.clear();
        if input.read_line(&mut line).await? == 0 {
            return Err("early EOF".into());
        }
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':').ok_or("malformed request")?;
        headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
    }
    headers.remove("host");
    let length = headers
        .remove("content-length")
        .map(|n| n.parse::<usize>())
        .transpose()?
        .unwrap_or_default();
    let message = if length == 0 {
        Value::Null
    } else {
        let mut bytes = vec![0; length];
        input.read_exact(&mut bytes).await?;
        serde_json::from_slice(&bytes)?
    };
    Ok(json!({"method":method,"headers":headers,"message":message}))
}

fn result(method: &str) -> Result<Value> {
    Ok(match method {
        "server/discover" => json!({"supportedVersions":["2026-07-28"],"capabilities":{"tools":{"listChanged":false}},
            "_meta":{"io.modelcontextprotocol/serverInfo":{"name":"sample","version":"2"}}}),
        "initialize" => json!({"protocolVersion":"2025-11-25","capabilities":{"tools":{}},
            "serverInfo":{"name":"sample","version":"2"}}),
        "tools/list" => {
            json!({"tools":[{"name":"add","description":"Add two numbers","inputSchema":{"type":"object"}}]})
        }
        "tools/call" => json!({"content":[{"type":"text","text":"42"}],"structuredContent":{"sum":42}}),
        _ => return Err(format!("unknown method {method}").into()),
    })
}

fn reply(call: &Value) -> Result<(u16, String)> {
    let Some(message) = call.get("message").filter(|m| !m.is_null()) else {
        return Ok((405, String::new()));
    };
    let Some(id) = message.get("id") else {
        return Ok((202, String::new()));
    };
    let mut output = result(message.get("method").and_then(Value::as_str).ok_or("missing method")?)?;
    if call.pointer("/headers/mcp-method").is_some() {
        let fields = output.as_object_mut().ok_or("invalid result")?;
        fields.insert("resultType".into(), json!("complete"));
        fields.insert("cacheScope".into(), json!("private"));
        fields.insert("ttlMs".into(), json!(0));
    }
    Ok((200, json!({"jsonrpc":"2.0","id":id,"result":output}).to_string()))
}

async fn serve(listener: TcpListener, expected: Vec<Value>) -> Result {
    for call in expected {
        let (mut peer, _) = listener.accept().await?;
        let request = read(&mut peer).await?;
        assert_eq!(request, call);
        let (status, body) = reply(&request)?;
        let headers = format!("HTTP/1.1 {status} test\r\ncontent-length: {}\r\n", body.len());
        peer.write_all(headers.as_bytes()).await?;
        peer.write_all(b"content-type: application/json\r\nconnection: close\r\n\r\n")
            .await?;
        peer.write_all(body.as_bytes()).await?;
    }
    Ok(())
}

async fn compare(case: Case, protocol: Protocol) -> Result {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let mut http = HttpOptions::new(format!("http://{}/mcp", listener.local_addr()?));
    http.allow_private_network = true;
    http.require_https = false;
    let tokens = Arc::new(AtomicU32::new(0));
    if protocol == Protocol::Auto {
        let log = tokens.clone();
        http.bearer = Some(BearerAuth::new(move || {
            let n = log.fetch_add(1, Ordering::Relaxed) + 1;
            async move { Ok(Some(format!("offline-{n}"))) }
        }));
    }
    let mut options = ClientOptions::new("math");
    options.client_name = "demo".into();
    options.client_version = "1.0".into();
    options.protocol = protocol;
    let run = async {
        let mut connection = connect_http(options, http).await?;
        assert_eq!(connection.status(), case.status);
        assert_eq!(connection.revision(), case.catalog_revision);
        let tools = connection.tools();
        assert_eq!(
            tools.iter().map(|tool| &tool.name).collect::<Vec<_>>(),
            case.names.iter().collect::<Vec<_>>()
        );
        let name = tools.first().ok_or("missing tool")?.name.clone();
        let reply = connection.call(&name, json!({"a":2,"b":40})).await?;
        assert_eq!(json!(reply), case.result);
        connection.close().await?;
        assert_eq!(tokens.load(Ordering::Relaxed), case.tokens);
        Ok::<_, Box<dyn std::error::Error>>(())
    };
    tokio::try_join!(run, serve(listener, case.calls))?;
    Ok(())
}

#[tokio::test]
async fn discovery_and_initialization_match_typescript() -> Result {
    let Report { http: cases, .. } = serde_json::from_str(include_str!("mcp_http.json"))?;
    assert_eq!(cases.len(), 2);
    for (case, protocol) in cases.into_iter().zip([Protocol::Auto, Protocol::Legacy]) {
        timeout(Duration::from_secs(10), compare(case, protocol)).await??;
    }
    Ok(())
}

#[derive(Deserialize)]
struct Report {
    http: Vec<Case>,
    refused: Vec<Value>,
}

#[derive(Clone, Default)]
struct Trace(Arc<Mutex<Vec<String>>>);
impl Trace {
    fn add(&self, event: impl Into<String>) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(event.into());
    }
    fn bearer(&self, renew: bool) -> BearerAuth {
        let keys = self.clone();
        let auth = BearerAuth::new(move || {
            keys.add("token");
            async { Ok(Some("offline-invalid".into())) }
        });
        if !renew {
            return auth;
        }
        let refusals = self.clone();
        auth.on_unauthorized(move |challenge| {
            refusals.add(format!("refused-{}", challenge.status));
            async { Ok(()) }
        })
    }
}

async fn reject(listener: TcpListener, trace: &Trace, renew: bool) -> Result {
    for _ in 0..=u8::from(renew) {
        let (mut peer, _) = listener.accept().await?;
        let request = read(&mut peer).await?;
        let header = request
            .pointer("/headers/authorization")
            .and_then(Value::as_str)
            .ok_or("missing bearer")?;
        trace.add(header);
        peer.write_all(b"HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n")
            .await?;
        peer.write_all(b"www-authenticate: Bearer realm=\"fixture\"\r\n\r\n")
            .await?;
    }
    Ok(())
}

async fn refused(renew: bool) -> Result<Value> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let mut http = HttpOptions::new(format!("http://{}/mcp", listener.local_addr()?));
    let trace = Trace::default();
    http.allow_private_network = true;
    http.require_https = false;
    http.bearer = Some(trace.bearer(renew));
    let attempt = connect_http(ClientOptions::new("private"), http);
    let (result, peer) = tokio::join!(attempt, reject(listener, &trace, renew));
    peer?;
    let Err(error) = result else {
        return Err("refusal ignored".into());
    };
    let trace = trace.0.lock().unwrap_or_else(|e| e.into_inner());
    let status = error.status();
    if let Some(auth) = error.authorization {
        return Ok(json!({"status":status,"authorization":{"kind":auth.kind,"reason":auth.reason},"trace":*trace}));
    }
    Ok(json!({"status":status,"trace":*trace}))
}

#[tokio::test]
async fn bearer_challenge_matches_typescript() -> Result {
    let report: Report = serde_json::from_str(include_str!("mcp_http.json"))?;
    assert_eq!(report.refused.len(), 2);
    for (case, renew) in report.refused.into_iter().zip([false, true]) {
        assert_eq!(timeout(Duration::from_secs(5), refused(renew)).await??, case);
    }
    Ok(())
}

async fn send_events(mut peer: TcpStream, id: &Value, tool_call: bool) -> Result {
    let mut frames = Vec::new();
    if id == &json!(1) {
        frames.push(json!({"jsonrpc":"2.0","method":"ping","id":"p"}));
        frames.push(json!({"jsonrpc":"2.0","method":"fixture/unknown","id":11}));
        frames.push(json!({"jsonrpc":"2.0","result":{},"id":999}));
    }
    let data = if tool_call {
        json!({"content":[{"type":"text","text":"🍎"}],"structuredContent":{"id":id}})
    } else {
        json!({"tools":[{"name":"echo","description":"Answer","inputSchema":{"type":"object"}}]})
    };
    frames.push(json!({"jsonrpc":"2.0","id":id,"result":data}));
    let head = b"HTTP/1.1 200 test\r\ncontent-type: text/event-stream; charset=utf-8\r\nconnection: close\r\n\r\n";
    peer.write_all(head).await?;
    peer.write_all(b": hello\r\n\r\n").await?;
    for frame in frames {
        for byte in format!("event: message\r\ndata: {frame}\r\n\r\n").bytes() {
            peer.write_u8(byte).await?;
        }
    }
    // A server can leave the event stream open after sending the answer.
    assert_eq!(peer.read(&mut [0]).await?, 0);
    Ok(())
}

async fn interleaved_peer(listener: TcpListener) -> Result<Vec<Value>> {
    let mut replies = Vec::new();
    for _ in 0..3 {
        let (mut peer, _) = listener.accept().await?;
        let request = read(&mut peer).await?;
        let (status, body) = reply(&request)?;
        let headers = format!("HTTP/1.1 {status} test\r\ncontent-length: {}\r\n", body.len());
        peer.write_all(headers.as_bytes()).await?;
        peer.write_all(b"content-type: application/json\r\nconnection: close\r\n\r\n")
            .await?;
        peer.write_all(body.as_bytes()).await?;
    }
    for _ in 0..5 {
        let (mut peer, _) = listener.accept().await?;
        let call = read(&mut peer).await?;
        let message = call.get("message").ok_or("missing request")?;
        if let Some(method) = message.get("method") {
            let id = message.get("id").ok_or("no id")?;
            if id == &json!(1) {
                // Dispatch ping replies on fresh connections before releasing this one.
                send_frames_with_replies(&listener, peer, id, &mut replies).await?;
            } else {
                send_events(peer, id, method == "tools/call").await?;
            }
        } else {
            return Err("unexpected message".into());
        }
        if message.get("method") == Some(&json!("tools/call")) {
            break;
        }
    }
    Ok(replies)
}

async fn send_frames_with_replies(
    listener: &TcpListener,
    peer: TcpStream,
    id: &Value,
    replies: &mut Vec<Value>,
) -> Result {
    let receive = async {
        for _ in 0..2 {
            let (mut peer, _) = listener.accept().await?;
            let request = read(&mut peer).await?;
            replies.push(request.get("message").ok_or("reply")?.clone());
            peer.write_all(b"HTTP/1.1 202 ok\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                .await?;
        }
        Ok::<(), Box<dyn std::error::Error>>(())
    };
    tokio::try_join!(send_events(peer, id, false), receive)?;
    Ok(())
}

#[tokio::test]
async fn streamed_server_requests_match_typescript() -> Result {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let mut http = HttpOptions::new(format!("http://{}/mcp", listener.local_addr()?));
    http.require_https = false;
    http.allow_private_network = true;
    let mut options = ClientOptions::new("peer");
    options.protocol = Protocol::Legacy;
    let call = async move {
        let mut client = connect_http(options, http).await?;
        client.refresh().await?;
        let name = client.tools().first().ok_or("tool")?.name.clone();
        let result = client.call(&name, json!({})).await?;
        client.close().await?;
        Ok::<_, Box<dyn std::error::Error>>(result)
    };
    let (call, replies) = timeout(Duration::from_secs(6), async {
        tokio::try_join!(call, interleaved_peer(listener))
    })
    .await??;
    let fixture: Value = serde_json::from_str(include_str!("mcp_interleaving.json"))?;
    assert_eq!(fixture.get("http"), Some(&json!({"replies":replies,"call":call})));
    Ok(())
}

async fn nested_reply(depth: usize, streaming: bool) -> Result {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let mut http = HttpOptions::new(format!("http://{}/mcp", listener.local_addr()?));
    http.allow_private_network = true;
    http.require_https = false;
    let mut options = ClientOptions::new("deep");
    options.protocol = Protocol::Legacy;
    let send = async move {
        let (mut socket, _) = listener.accept().await?;
        let request = read(&mut socket).await?;
        let id = request.pointer("/message/id").ok_or("missing id")?;
        let nested = format!("{}7{}", "[".repeat(depth), "]".repeat(depth));
        let data = format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{"nested":{nested}}}}}"#);
        let (media, body) = if streaming {
            ("text/event-stream", format!("data: {data}\n\n"))
        } else {
            ("application/json", data)
        };
        let headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {media}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        socket.write_all(headers.as_bytes()).await?;
        socket.write_all(body.as_bytes()).await?;
        socket.shutdown().await?;
        Result::Ok(())
    };
    let (sent, reply) = tokio::join!(send, connect_http(options, http));
    sent?;
    let error = reply.err().ok_or("unexpected connection")?;
    assert_eq!(error.status(), "failed");
    assert!(error.message.contains("recursion limit exceeded"), "{error}");
    Ok(())
}

#[tokio::test]
async fn http_and_sse_report_the_json_depth_limit() -> Result {
    for depth in [200, 100_000] {
        for streaming in [false, true] {
            timeout(Duration::from_secs(5), nested_reply(depth, streaming)).await??;
        }
    }
    Ok(())
}
