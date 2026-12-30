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
