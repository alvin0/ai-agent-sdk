//! The transport adapter receives the same snapshots and terminal events as the TypeScript SDK.
use ai_agent_sdk::{
    Agent, Chunk, Finish, ModelRequest, Runtime,
    a2a::{
        AgentCard, AgentCardOptions, AgentProvider, AgentServer, HttpRequest, InMemoryTaskStore, ServerBody,
        ServerCallContext, ServerOptions,
    },
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{sync::Notify, time::timeout};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Server = AgentServer<InMemoryTaskStore>;

#[derive(Default, Clone)]
struct Trace {
    calls: Arc<Mutex<Vec<Value>>>,
    errors: Arc<Mutex<Vec<String>>>,
    evidence: Arc<Mutex<Vec<Value>>>,
    resume: Arc<Notify>,
}
impl Trace {
    fn runtime(&self) -> Test<Runtime> {
        let resume = self.resume.clone();
        let calls = self.calls.clone();
        let runtime = Runtime::builder()
            .model_provider("offline", move |req: ModelRequest| {
                let resume = resume.clone();
                let calls = calls.clone();
                futures_util::stream::once(async move {
                    let content = json!(req.messages.last().map(|m| &m.content));
                    calls
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push(content);
                    resume.notified().await;
                    Ok(Chunk::text_end(0, "echo 1"))
                })
                .chain(futures_util::stream::iter([Ok(Chunk::Finish(Finish::Stop))]))
            })
            .build()?;
        Ok(runtime)
    }
    fn server(&self, mode: &str) -> Test<(Runtime, Server)> {
        let mut options = ServerOptions::default();
        options.require_authenticated = true;
        options.expose_internal_errors = true;
        let loading = matches!(mode, "owner" | "factory");
        if mode == "deadline" || loading {
            options.task_timeout_ms = 35;
        }
        let errors = self.errors.clone();
        let evidence = self.evidence.clone();
        let runtime = self.runtime()?;
        let agent = Agent::builder("peer").model("offline", "test").memory(false).build()?;
        let card = AgentCard::new("peer", "https://peer.example/rpc")?;
        let server = AgentServer::new(card, runtime.clone(), agent, InMemoryTaskStore::default())
            .with_options(options)?
            .on_evidence(move |event| {
                let value = json!(event);
                evidence
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(json!([
                        value.get("integrationOperation"),
                        value.get("kind"),
                        value.get("status"),
                        value.get("errorCode")
                    ]));
            })
            .on_task_error(move |e, ctx| {
                let errors = errors.clone();
                async move {
                    let mut entries = errors.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    entries.extend(loading.then(|| ctx.task.context_id.clone()));
                    entries.push(e.to_string());
                }
            });
        let server = match mode {
            "owner" => server.session_owner_async(|_| std::future::pending()),
            "factory" => server.create_session_async(|_| std::future::pending()),
            _ => server,
        };
        Ok((runtime, server))
    }
}

use futures_util::StreamExt;

async fn open(server: &Server, owner: &ServerCallContext, method: &str, params: Value) -> Test<ServerBody> {
    let frame = json!({"jsonrpc":"2.0","id":3,"method":method,"params":params});
    let request = HttpRequest {
        method: "POST".into(),
        url: "https://peer.example/rpc".into(),
        body: Some(serde_json::to_vec(&frame)?),
        headers: vec![("content-type".into(), "application/json".into())],
    };
    let reply = server.handle_http(owner, request).await?;
    assert_eq!(reply.status, 200);
    assert!(
        reply
            .headers
            .iter()
            .any(|(k, v)| k == "content-type" && v.starts_with("text/event-stream"))
    );
    Ok(reply.body)
}

async fn next(body: &mut ServerBody) -> Test<Value> {
    let bytes = body.next_chunk().await?.ok_or("missing event")?;
    let event = std::str::from_utf8(&bytes)?
        .strip_prefix("data: ")
        .and_then(|v| v.strip_suffix("\n\n"))
        .ok_or("not SSE")?;
    Ok(serde_json::from_str(event)?)
}
fn normalize(value: &mut Value) {
    match value {
        Value::Array(rows) => rows.iter_mut().for_each(normalize),
        Value::Object(fields) => fields.iter_mut().for_each(|(name, v)| normalize_field(name, v)),
        _ => {}
    }
}
fn normalize_field(name: &str, v: &mut Value) {
    match name {
        "messageId" if v != "m1" => *v = json!("REPLY"),
        "timestamp" => *v = json!("at"),
        "taskId" | "artifactId" | "id" if v.is_string() => *v = json!("ID"),
        _ => normalize(v),
    }
}

async fn run(mode: &str, parts: &Value) -> Test<Value> {
    let trace = Trace::default();
    let (runtime, server) = trace.server(mode)?;
    let caller = if mode == "denied" {
        ServerCallContext::anonymous("org")
    } else {
        ServerCallContext::authenticated("org", "worker")
    };
    let message = json!({"messageId":"m1","contextId":"ctx","role":"ROLE_USER","parts":parts});
    let mut stream = open(&server, &caller, "SendStreamingMessage", json!({"message":message})).await?;
    let (first, id) = first_task(&mut stream).await?;
    let mut all = vec![first];
    let mut extra = vec![];
    if matches!(mode, "success" | "deadline") {
        all.push(next(&mut stream).await?);
    }
    if mode == "success" {
        extra = subscription(&server, &caller, &id, &trace).await?;
        all.push(next(&mut stream).await?);
    }
    all.push(next(&mut stream).await?);
    check_end(&server, &caller, &id, &mut stream).await?;
    runtime.close(Duration::from_secs(2)).await;
    transcript(&trace, all, extra)
}

async fn first_task(stream: &mut ServerBody) -> Test<(Value, String)> {
    let first = next(stream).await?;
    let id = first
        .pointer("/result/task/id")
        .and_then(Value::as_str)
        .ok_or("no task")?
        .to_owned();
    Ok((first, id))
}
async fn check_end(server: &Server, caller: &ServerCallContext, id: &str, stream: &mut ServerBody) -> Test {
    assert!(stream.next_chunk().await?.is_none());
    assert!(server.subscribe_to_task(caller, id).await.is_err());
    assert!(!server.dispose().await?.already_disposed);
    assert!(server.dispose().await?.already_disposed);
    Ok(())
}
async fn subscription(server: &Server, caller: &ServerCallContext, id: &str, trace: &Trace) -> Test<Vec<Value>> {
    let mut extra = vec![];
    let other = ServerCallContext::authenticated("org", "other");
    assert!(server.subscribe_to_task(&other, id).await.is_err());
    let mut sub = open(server, caller, "SubscribeToTask", json!({"id":id})).await?;
    extra.push(next(&mut sub).await?);
    trace.resume.notify_one();
    extra.push(next(&mut sub).await?);
    extra.push(next(&mut sub).await?);
    assert!(sub.next_chunk().await?.is_none());
    Ok(extra)
}
fn transcript(trace: &Trace, all: Vec<Value>, extra: Vec<Value>) -> Test<Value> {
    let mut result = json!({"all":all,"extra":extra,"calls":*trace.calls.lock().map_err(|_|"calls")?,
        "evidence":*trace.evidence.lock().map_err(|_|"log")?,
        "errors":*trace.errors.lock().map_err(|_|"errors")?});
    normalize(&mut result);
    Ok(result)
}

#[tokio::test]
async fn stream_events_attachments_access_and_deadlines_match_the_sdk() -> Test {
    let data: Value = serde_json::from_str(include_str!("a2a_streaming.json"))?;
    for mode in ["success", "denied", "deadline", "owner", "factory"] {
        let actual = timeout(Duration::from_secs(5), run(mode, data.get("parts").ok_or("parts")?)).await??;
        assert_eq!(data.get(mode), Some(&actual), "{mode}");
    }
    Ok(())
}

#[tokio::test]
async fn public_card_matches_definition_and_endpoint_policy() -> Test {
    let data: Value = serde_json::from_str(include_str!("a2a_streaming.json"))?;
    let agent = Agent::builder("peer").model("offline", "test").build()?;
    let mut options = AgentCardOptions::new("https://peer.example/rpc");
    options.require_https = true;
    options.version = Some("1.2.3".into());
    options.provider = Some(AgentProvider {
        organization: "Example".into(),
        url: "https://peer.example".into(),
    });
    options.documentation_url = Some("https://peer.example/docs".into());
    options.tags = Some(vec!["echo".into()]);
    options.examples.push("hello".into());
    let card = options.from_definition(agent.definition())?;
    options.url = "http://peer.example".into();
    assert!(options.from_definition(agent.definition()).is_err());
    let runtime = Runtime::builder().build()?;
    let server = AgentServer::new(card, runtime.clone(), agent, InMemoryTaskStore::default());
    let request = HttpRequest {
        method: "GET".into(),
        url: "/.well-known/agent-card.json".into(),
        headers: vec![],
        body: None,
    };
    let mut response = server
        .handle_http(&ServerCallContext::anonymous("public"), request)
        .await?;
    assert_eq!(response.status, 200);
    let bytes = response.body.next_chunk().await?.ok_or("no card")?;
    assert_eq!(data.get("card"), Some(&serde_json::from_slice(&bytes)?));
    assert!(response.body.next_chunk().await?.is_none());
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

#[tokio::test]
async fn custom_session_owner_does_not_grant_task_access() -> Test {
    let trace = Trace::default();
    let (runtime, server) = trace.server("success")?;
    use ai_agent_sdk::observability::{BusOptions, LogLevel, MemoryObservationExporter, ObservationBus};
    let sink = MemoryObservationExporter::default();
    let mut logging = BusOptions::default();
    logging.minimum_log_level = LogLevel::Trace;
    let bus = ObservationBus::new(logging, sink.clone())?;
    let server = server
        .logger(bus.logger())
        .session_owner(|_, _| Ok(ServerCallContext::authenticated("org", "queue")));
    let caller = ServerCallContext::authenticated("org", "principal");
    let message = json!({"messageId":"m1","contextId":"ctx","role":"ROLE_USER","parts":[{"text":"hello"}]});
    let mut body = open(&server, &caller, "SendStreamingMessage", json!({"message":message})).await?;
    let start = next(&mut body).await?;
    let id = start
        .pointer("/result/task/id")
        .and_then(Value::as_str)
        .ok_or("no task")?;
    let queue = ServerCallContext::authenticated("org", "queue");
    assert!(server.subscribe_to_task(&queue, id).await.is_err());
    assert!(!server.cancel_task(&queue, id)?);
    let active = server.subscribe_to_task(&caller, id).await?;
    let task = server.cancel_and_wait(&caller, id).await?.ok_or("not canceled")?;
    assert!(matches!(task.state, ai_agent_sdk::a2a::TaskState::Canceled));
    drop(active);
    server.dispose().await?;
    bus.shutdown().await?;
    let fixture: Value = serde_json::from_str(include_str!("a2a_streaming.json"))?;
    let records = sink.events()?;
    let mut evidence = Vec::new();
    for fields in records.iter().filter_map(|event| event.data.get("fields")) {
        if fields.get("integrationOperation") == Some(&json!("cancel")) {
            let keys = ["integrationOperation", "kind", "status", "errorCode"];
            evidence.push(json!(keys.map(|key| fields.get(key))));
        }
    }
    let result = json!({"state":task.state,"evidence":evidence});
    assert_eq!(fixture.get("cancellation"), Some(&result));
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

#[tokio::test]
async fn sdk_client_discovers_and_streams_from_the_sdk_server() -> Test {
    use ai_agent_sdk::a2a::{AgentLink, LinkOptions, SendMessage, TaskState};
    let trace = Trace::default();
    let (runtime, server) = trace.server("ok")?;
    let server = Arc::new(server);
    let remote = server.clone();
    let mut options = LinkOptions::new("https://peer.example");
    options.streaming = Some(true);
    let mut link = AgentLink::builder(options)
        .fetch(move |request| {
            let remote = remote.clone();
            async move {
                let caller = ServerCallContext::authenticated("org", "reader");
                remote.handle_http(&caller, request).await
            }
        })
        .connect()
        .await?;
    let mut input = SendMessage::text("test", "caller", "m1", "Please echo");
    input.sender_agent_id = Some("caller".into());
    trace.resume.notify_one();
    let result = link.send(input).await?;
    assert!(result.succeeded);
    assert_eq!(result.text, "echo 1");
    assert_eq!(result.state, Some(TaskState::Completed));
    assert!(result.task_id.is_some());
    assert!(result.context_id.is_some());
    server.dispose().await?;
    runtime.close(Duration::from_secs(1)).await;
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn disposal_preserves_the_original_timeout_evidence() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("a2a_streaming.json"))?;
    let trace = Trace::default();
    let (runtime, server) = trace.server("success")?;
    let mut options = ServerOptions::default();
    options.dispose_timeout_ms = 25;
    options.max_output_bytes = 1;
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let (start, stop) = (entered.clone(), release.clone());
    let server = server.with_options(options)?.on_task_error(move |_, _| {
        let (start, stop) = (start.clone(), stop.clone());
        async move {
            start.notify_one();
            stop.notified().await;
        }
    });
    trace.resume.notify_one();
    let owner = ServerCallContext::authenticated("org", "worker");
    let input = ai_agent_sdk::a2a::SendMessage::text("t", "worker", "m1", "work");
    let mut stream = server.send_message_stream(&owner, input).await?;
    timeout(Duration::from_secs(1), entered.notified()).await?;
    let reports = json!([server.dispose().await?, server.dispose().await?]);
    release.notify_one();
    while stream.next_event().await?.is_some() {}
    runtime.close(Duration::from_secs(1)).await;
    assert_eq!(Some(&reports), fixture.get("teardown"));
    Ok(())
}

#[test]
fn shutdown_before_worker_poll_releases_the_subscription() -> Test {
    let owner = ServerCallContext::authenticated("org", "worker");
    let input = ai_agent_sdk::a2a::SendMessage::text("t", "worker", "m1", "work");
    let trace = Trace::default();
    let worker = tokio::runtime::Builder::new_current_thread().enable_time().build()?;
    let (runtime, server, mut stream) = worker.block_on(async {
        let (runtime, server) = trace.server("success")?;
        let stream = server.send_message_stream(&owner, input).await?;
        Ok::<_, Box<dyn std::error::Error>>((runtime, server, stream))
    })?;
    drop(worker);
    let observer = tokio::runtime::Builder::new_current_thread().enable_time().build()?;
    observer.block_on(async {
        let result = timeout(Duration::from_secs(1), stream.next_event()).await?;
        assert!(result.is_err());
        server.dispose().await?;
        runtime.close(Duration::from_secs(1)).await;
        Ok(())
    })
}
#[test]
fn message_roles_and_protocol_version_match_the_public_card() -> Test {
    use ai_agent_sdk::a2a::{Binding, Role};
    let fixture: Value = serde_json::from_str(include_str!("a2a_streaming.json"))?;
    for (path, role) in [
        ("/success/all/0/result/task/history/0/role", Role::User),
        ("/success/all/3/result/statusUpdate/status/message/role", Role::Agent),
    ] {
        assert_eq!(fixture.pointer(path), Some(&json!(role)));
    }
    assert_eq!(
        fixture.pointer("/card/supportedInterfaces/0/protocolVersion"),
        Some(&json!(Binding::Rpc.version()))
    );
    Ok(())
}
