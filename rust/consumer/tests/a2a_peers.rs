//! A2A unary JSON-RPC over loopback, with independent contexts and owner-scoped storage.
use ai_agent_sdk::{
    Agent, Chunk, Content, Finish, ModelRequest, Runtime,
    a2a::{
        AgentCard, AgentLink, AgentServer, InMemoryTaskStore, LinkOptions, SendMessage, ServerCallContext, TaskState,
        TaskStore,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    error::Error,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::timeout,
};

#[path = "provider_peer/read.rs"]
mod peer;
type Test<T = ()> = Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
struct Fixture {
    client: Client,
    card: Value,
    server: Value,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Client {
    agent_id: String,
    calls: Vec<Value>,
    results: Vec<Value>,
}

async fn respond(socket: &mut TcpStream, value: Value) -> Test {
    let raw = serde_json::to_vec(&value)?;
    let head = format!(
        "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n",
        raw.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(&raw).await?;
    socket.shutdown().await?;
    Ok(())
}

async fn serve_card(listener: &TcpListener, mut card: Value) -> Test<Value> {
    let (mut socket, _) = listener.accept().await?;
    let mut input = BufReader::new(&mut socket);
    let mut line = String::new();
    input.read_line(&mut line).await?;
    let path = line
        .strip_prefix("GET ")
        .and_then(|s| s.strip_suffix(" HTTP/1.1\r\n"))
        .ok_or("expected GET")?;
    let call = json!({"method":"GET","url":format!("https://peer.example{path}")});
    loop {
        line.clear();
        if input.read_line(&mut line).await? == 0 {
            return Err("incomplete request".into());
        }
        if line == "\r\n" {
            break;
        }
    }
    let url = card
        .pointer_mut("/supportedInterfaces/0/url")
        .ok_or("missing interface")?;
    *url = json!(format!("http://{}/rpc", listener.local_addr()?));
    respond(&mut socket, card).await?;
    Ok(call)
}

async fn server(listener: TcpListener, card: Value) -> Test<Vec<Value>> {
    let mut calls = vec![serve_card(&listener, card).await?];
    let message = json!({"message":{"messageId":"reply","role":"ROLE_AGENT","contextId":"thread",
        "parts":[{"text":"received","mediaType":"text/plain"}]}});
    let task = json!({"task":{"id":"finished","contextId":"thread","status":{"state":"TASK_STATE_COMPLETED"},
        "artifacts":[{"artifactId":"part","parts":[{"text":"complete","mediaType":"text/plain"}]}]}});
    for result in [message, task] {
        let (mut socket, _) = listener.accept().await?;
        let mut request = peer::request(&mut socket).await?;
        for field in ["host", "content-length"] {
            request.headers.remove(field);
        }
        let id = request.body.get_mut("id").ok_or("missing request id")?;
        let number = id.as_u64().ok_or("expected numeric id")?;
        *id = json!("number");
        calls.push(
            json!({"method":"POST","url":format!("https://peer.example{}",request.path),
            "body":request.body,"headers":request.headers}),
        );
        respond(&mut socket, json!({"jsonrpc":"2.0","id":number,"result":result})).await?;
    }
    Ok(calls)
}

fn message(id: &str, text: &str) -> SendMessage {
    let mut input = SendMessage::text("team", "lead", id, text);
    input.sender_agent_id = Some("lead".to_owned());
    input
}

async fn compare() -> Test {
    let Fixture {
        client: reference,
        card,
        ..
    } = serde_json::from_str(include_str!("a2a_peers.json"))?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let mut options = LinkOptions::new(&base);
    options.allowed_origins = Some(vec![base]);
    options.history_length = Some(3);
    let run = async {
        let mut link = AgentLink::connect(options).await?;
        assert_eq!(link.agent_id(), reference.agent_id);
        let mut results = Vec::new();
        for id in ["m1", "m2"] {
            results.push(json!(link.send(message(id, &format!("job {id}"))).await?));
        }
        Ok::<_, Box<dyn Error>>(results)
    };
    let (results, calls) = tokio::try_join!(run, server(listener, card))?;
    assert_eq!(calls, reference.calls);
    assert_eq!(results, reference.results);
    Ok(())
}

#[tokio::test]
async fn discovery_messages_and_tasks_match_typescript() -> Test {
    timeout(Duration::from_secs(6), compare()).await?
}

type Calls = Arc<Mutex<Vec<Vec<String>>>>;
fn runtime(log: Calls) -> Test<Runtime> {
    let runtime = Runtime::builder()
        .model_provider("offline", move |request: ModelRequest| {
            let texts = request
                .messages
                .iter()
                .flat_map(|m| m.blocks())
                .filter_map(|block| match block {
                    Content::Text(s) => Some(s.to_owned()),
                    _ => None,
                })
                .collect();
            let mut calls = log.lock().unwrap_or_else(|e| e.into_inner());
            calls.push(texts);
            let answer = format!("echo {}", calls.len());
            futures_util::stream::iter([Ok(Chunk::text_end(0, answer)), Ok(Chunk::Finish(Finish::Stop))])
        })
        .build()?;
    Ok(runtime)
}

#[tokio::test]
async fn server_context_and_task_visibility_match_typescript() -> Test {
    let fixture: Fixture = serde_json::from_str(include_str!("a2a_peers.json"))?;
    let card = AgentCard::new("peer", "https://peer.example/rpc")?;
    assert_eq!(json!(card), fixture.card);
    let calls = Calls::default();
    let runtime = runtime(calls.clone())?;
    let agent = Agent::builder("peer")
        .model("offline", "test")
        .instructions("Test only")
        .build()?;
    let store = InMemoryTaskStore::default();
    let mut handler = AgentServer::new(card, runtime.clone(), agent, store.clone());
    let owner = ServerCallContext::authenticated("org", "worker");
    let peer = ServerCallContext::authenticated("org", "other");
    let outside = ServerCallContext::authenticated("different", "worker");
    let mut context = None;
    let mut tasks = Vec::new();
    for id in ["request1", "request2"] {
        let mut work = message(id, id);
        work.context_id = context.clone();
        let result = handler.send_message(&owner, work).await?;
        assert_eq!(result.state, TaskState::Completed);
        context = Some(result.context_id.clone());
        let mut visible = Vec::new();
        for caller in [&owner, &peer, &outside] {
            visible.push(store.load(&result.id, caller).await?.is_some());
        }
        tasks.push(json!({"state":result.state.number(),"parts":result.parts,"visible":visible}));
    }
    runtime.close(Duration::from_secs(1)).await;
    let calls = calls.lock().map_err(|_| "trace poisoned")?;
    assert_eq!(json!({"tasks":tasks,"calls":*calls}), fixture.server);
    Ok(())
}

#[tokio::test]
async fn admission_precedes_discovery() -> Test {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    for (tls, private, origins, expected) in [
        (true, true, None, "must use https"),
        (false, false, None, "private or local"),
        (false, true, Some(Vec::new()), "is not allowed"),
    ] {
        let mut options = LinkOptions::new(&base);
        options.require_https = tls;
        options.allow_private_network = private;
        options.allowed_origins = origins;
        let Err(e) = timeout(Duration::from_secs(1), AgentLink::connect(options)).await? else {
            return Err("discovery reached a denied origin".into());
        };
        assert!(e.to_string().contains(expected));
    }
    Ok(())
}

#[derive(Default)]
struct RecordingStore(Mutex<Vec<TaskState>>);

impl TaskStore for RecordingStore {
    async fn save(
        &self,
        task: &ai_agent_sdk::a2a::Task,
        _: &ServerCallContext,
    ) -> Result<(), ai_agent_sdk::a2a::A2aError> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(task.state);
        Ok(())
    }
    async fn load(
        &self,
        _: &str,
        _: &ServerCallContext,
    ) -> Result<Option<ai_agent_sdk::a2a::Task>, ai_agent_sdk::a2a::A2aError> {
        Ok(None)
    }
}

#[tokio::test]
async fn persist_work_before_polling_and_do_not_publish_errors() -> Test {
    use ai_agent_sdk::a2a::{A2aError, Task};
    let owner = ServerCallContext::authenticated("org", "worker");
    let store = RecordingStore::default();
    let task = Task::submitted("t".to_owned(), "c".to_owned())?;
    let fail = async {
        assert_eq!(
            *store.0.lock().unwrap_or_else(|e| e.into_inner()),
            [TaskState::Submitted, TaskState::Working]
        );
        Err(A2aError("private failure".into()))
    };
    let snapshot = task.drive(&store, &owner, ("peer", fail)).await?;
    assert_eq!(snapshot.state, TaskState::Failed);
    assert!(snapshot.parts.is_empty());
    assert!(!serde_json::to_string(&snapshot)?.contains("private failure"));
    assert_eq!(
        *store.0.lock().map_err(|_| "task trace")?,
        [TaskState::Submitted, TaskState::Working, TaskState::Failed]
    );
    Ok(())
}
