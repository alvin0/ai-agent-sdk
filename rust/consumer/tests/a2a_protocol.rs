//! Exercise the public protocol boundary with the responses of 0.1.19.
#[path = "a2a_protocol/continued.rs"]
mod continued;
use ai_agent_sdk::{
    Agent, Chunk, Finish, ModelRequest, Runtime,
    a2a::{
        A2aError, AgentCard, AgentExecutor, AgentServer, DefinedAgentExecutor, HttpRequest, InMemoryTaskStore,
        ServerCallContext, ServerOptions, Task, TaskContext, TaskPublisher, TaskState, TaskStore,
    },
    model_stream,
};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Trace = Arc<Mutex<Vec<Vec<String>>>>;
type Peer = AgentServer<InMemoryTaskStore>;
fn fixture() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("a2a_protocol.json"))?)
}
fn owner() -> ServerCallContext {
    ServerCallContext::authenticated("", "worker")
}
fn card() -> Result<AgentCard, A2aError> {
    AgentCard::new("peer", "https://peer.example/rpc")
}
fn message() -> Value {
    json!({"messageId":"m","contextId":"thread","role":"ROLE_USER","parts":[{"text":"hello"}]})
}
fn packet(method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":"q","method":method,"params":params})
}
fn send(options: Value) -> Value {
    let mut params = json!({"message":message()});
    if let (Some(p), Some(fields)) = (params.as_object_mut(), options.as_object()) {
        p.extend(fields.clone());
    }
    packet("SendMessage", params)
}
fn configuration() -> Value {
    json!({"historyLength":1,"acceptedOutputModes":["audio/mpeg"]})
}
fn log(request: &ModelRequest, trace: &Trace) -> usize {
    let items = request
        .messages
        .iter()
        .flat_map(|m| &m.content)
        .filter_map(|c| c.fields.get("text")?.as_str())
        .filter(|s| !s.starts_with("<task-memory>"))
        .map(str::to_owned)
        .collect();
    let mut guard = trace.lock().unwrap_or_else(|e| e.into_inner());
    guard.push(items);
    guard.len()
}
fn server(trace: &Trace) -> Test<Peer> {
    let trace = trace.clone();
    let runtime = Runtime::builder()
        .model_provider("offline", move |request: ModelRequest| {
            let n = log(&request, &trace);
            model_stream([Chunk::text_end(0, format!("echo {n}")), Chunk::Finish(Finish::Stop)])
        })
        .build()?;
    let agent = Agent::builder("peer").model("offline", "test").build()?;
    Ok(AgentServer::new(card()?, runtime, agent, InMemoryTaskStore::default()))
}
async fn http<S: TaskStore + 'static>(server: &AgentServer<S>, request: &Value) -> Test<Value> {
    let bytes = match request.as_str() {
        Some(raw) => raw.as_bytes().to_vec(),
        None => serde_json::to_vec(request)?,
    };
    let request = HttpRequest {
        method: "POST".into(),
        url: "/rpc".into(),
        headers: vec![],
        body: Some(bytes),
    };
    let mut response = server.handle_http(&owner(), request).await?;
    assert_eq!(response.status, 200);
    let data = response.body.next_chunk().await?.ok_or("missing reply")?;
    assert!(response.body.next_chunk().await?.is_none());
    Ok(serde_json::from_slice(&data)?)
}
fn normalize_field(key: &str, v: &mut Value) {
    match key {
        "timestamp" => *v = json!("at"),
        "messageId" if v != "m" => *v = json!("REPLY"),
        "id" | "taskId" | "artifactId" if v.is_string() && v != "q" => *v = json!("ID"),
        "nextPageToken" if v != "" => *v = json!("cursor"),
        _ => normalize(v),
    }
}
fn normalize(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            for (key, v) in fields {
                normalize_field(key, v);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(normalize),
        _ => (),
    }
}

async fn errors(server: &Peer, reference: &Value) -> Test {
    for case in reference.get("errors").and_then(Value::as_array).ok_or("cases")? {
        let input = case.get("request").ok_or("input")?;
        let actual = http(server, input).await?;
        let expected = case.get("reply").ok_or("reply")?;
        if input.is_string() {
            // V8 and serde_json own the parser's detail. The protocol diagnostic is portable.
            for path in ["/jsonrpc", "/id", "/error/code", "/error/data"] {
                assert_eq!(actual.pointer(path), expected.pointer(path));
            }
            assert!(
                actual
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
            );
        } else {
            assert_eq!(&actual, expected, "request {input}");
        }
    }
    Ok(())
}

async fn queries(server: &Peer) -> Test<Value> {
    let first = http(server, &send(json!({"tenant":"org","configuration":configuration()}))).await?;
    let id = first
        .pointer("/result/task/id")
        .and_then(Value::as_str)
        .ok_or("task id")?
        .to_owned();
    let params = json!({"id":id,"tenant":"org"});
    // Paging uses millisecond timestamps, with random task ids as a tie breaker.
    tokio::time::sleep(Duration::from_millis(2)).await;
    let mut before = vec![first];
    for input in [
        packet("GetTask", json!({"id":id})),
        packet("GetTask", json!({"id":id,"tenant":"org","historyLength":0})),
        packet("GetTask", json!({"id":id,"tenant":"org","historyLength":1})),
        packet("CancelTask", params.clone()),
        packet("SubscribeToTask", params),
        send(
            json!({"tenant":"org","message":{"messageId":"m","contextId":"thread","role":"ROLE_USER",
        "parts":[{"text":"hello"}],"taskId":id}}),
        ),
        send(json!({"tenant":"org","configuration":{"historyLength":0}})),
    ] {
        let reply = http(server, &input).await?;
        before.push(serde_json::from_str::<Value>(&reply.to_string().replace(&id, "ID"))?);
    }
    let page = http(
        server,
        &packet("ListTasks", json!({"tenant":"org","pageSize":1,"historyLength":0})),
    )
    .await?;
    let token = page
        .pointer("/result/nextPageToken")
        .and_then(Value::as_str)
        .ok_or("cursor")?
        .to_owned();
    let mut after = vec![page];
    for options in [
        json!({"tenant":"org","pageSize":1,"historyLength":0,"pageToken":token,"includeArtifacts":true}),
        json!({"tenant":"org","historyLength":0,"pageToken":"MjAwMC0wMS0wMVQwMDowMDowMC4wMDBafHVua25vd24="}),
        json!({"tenant":"org","historyLength":0,"contextId":"other"}),
        json!({"tenant":"org","historyLength":0,"status":"TASK_STATE_FAILED"}),
        json!({"tenant":"org","historyLength":0,"statusTimestampAfter":"2100-01-01T00:00:00Z"}),
    ] {
        after.push(http(server, &packet("ListTasks", options)).await?);
    }
    let mut result = json!({"before":before,"after":after});
    normalize(&mut result);
    Ok(result)
}

#[tokio::test]
async fn rpc_failures_paging_and_history_match_typescript() -> Test {
    let reference = fixture()?;
    let calls = Trace::default();
    let peer = server(&calls)?;
    let start = send(
        json!({"message":{"messageId":"m","contextId":"early","role":"ROLE_USER",
        "parts":[{"text":"hello"}]},"configuration":{"returnImmediately":true}}),
    );
    let mut early = http(&peer, &start).await?;
    normalize(&mut early);
    assert_eq!(Some(&early), reference.get("early"));
    errors(&peer, &reference).await?;
    let result = queries(&peer).await?;
    assert_eq!(Some(&result), reference.get("methods"));
    let observed = json!(*calls.lock().map_err(|_| "calls")?);
    assert_eq!(Some(&observed), reference.get("calls"));
    let off = server(&calls)?.streaming(false);
    let refused = http(&off, &packet("SendStreamingMessage", json!({"message":message()}))).await?;
    assert_eq!(Some(&refused), reference.get("streaming"));
    Ok(())
}

struct Broken;
impl TaskStore for Broken {
    async fn load(&self, _: &str, _: &ServerCallContext) -> Result<Option<Task>, A2aError> {
        Err(A2aError("private store detail".into()))
    }
    async fn save(&self, _: &Task, _: &ServerCallContext) -> Result<(), A2aError> {
        Err(A2aError("private store detail".into()))
    }
}
#[tokio::test]
async fn storage_failures_are_private() -> Test {
    let agent = Agent::builder("peer").model("offline", "test").build()?;
    let peer = AgentServer::new(card()?, Runtime::builder().build()?, agent, Broken);
    for request in [packet("GetTask", json!({"id":"absent"})), send(json!({}))] {
        let response = http(&peer, &request).await?;
        assert_eq!(response.pointer("/error/code"), Some(&json!(-32603)));
        assert!(!response.to_string().contains("private store detail"));
        assert_eq!(response.get("id"), Some(&json!("q")));
    }
    let mut limits = ServerOptions::default();
    limits.max_input_bytes = 1;
    let limited = peer.with_options(limits)?;
    let response = http(&limited, &send(json!({}))).await?;
    assert_eq!(response.pointer("/error/code"), Some(&json!(-32602)));
    Ok(())
}

struct Custom(Arc<Mutex<Vec<Value>>>);
impl AgentExecutor for Custom {
    async fn execute(&self, ctx: &TaskContext, out: &TaskPublisher<'_>) -> Result<(), A2aError> {
        if ctx.task.context_id == "direct" {
            return out.message("reply", ctx.input.parts.clone());
        }
        let entry = json!([
            ctx.caller.tenant,
            ctx.task.context_id,
            ctx.configuration.accepted_output_modes,
            ctx.input.message_id
        ]);
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(entry);
        out.publish(&ctx.task).await?;
        if ctx.input.message_id == "wait" {
            return std::future::pending().await;
        }
        let mut result = ctx.task.clone();
        result.complete("peer", "no model")?;
        out.publish(&result).await
    }
    async fn cancel_task(&self, ctx: &TaskContext, out: &TaskPublisher<'_>) -> Result<(), A2aError> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(json!("cancel"));
        let mut canceled = ctx.task.clone();
        canceled.state = TaskState::Canceled;
        out.publish(&canceled).await
    }
}
struct Wrapper;
impl AgentExecutor for Wrapper {
    async fn execute(&self, ctx: &TaskContext, out: &TaskPublisher<'_>) -> Result<(), A2aError> {
        assert_eq!(ctx.caller.principal, "worker");
        DefinedAgentExecutor.execute(ctx, out).await
    }
}

#[tokio::test]
async fn an_application_can_wrap_or_replace_the_executor() -> Test {
    let calls = Arc::<Mutex<Vec<Value>>>::default();
    let peer = AgentServer::from_executor(card()?, Custom(calls.clone()), InMemoryTaskStore::default());
    let response = http(&peer, &send(json!({"tenant":"org","configuration":configuration()}))).await?;
    assert_eq!(
        response.pointer("/result/task/status/state"),
        Some(&json!(TaskState::Completed))
    );
    assert_eq!(
        Some(&json!(*calls.lock().map_err(|_| "log")?)),
        fixture()?.pointer("/custom/calls")
    );
    let request = send(
        json!({"message":{"contextId":"direct","messageId":"m","role":"ROLE_USER",
        "parts":[{"text":"hello"}]}}),
    );
    let answer = http(&peer, &request).await?;
    assert_eq!(Some(&answer), fixture()?.pointer("/custom/direct"));
    let mut stream = peer
        .send_message_stream(
            &owner(),
            ai_agent_sdk::a2a::SendMessage::text("", "worker", "wait", "x"),
        )
        .await?;
    let Some(ai_agent_sdk::a2a::TaskEvent::Snapshot(task)) = stream.next_event().await? else {
        return Err("first event".into());
    };
    let task = peer
        .cancel_and_wait(&owner(), &task.id)
        .await?
        .ok_or("missing cancel")?;
    assert_eq!(task.state, TaskState::Canceled);
    assert_eq!(calls.lock().map_err(|_| "log")?.last(), Some(&json!("cancel")));
    let trace = Trace::default();
    let wrapped = server(&trace)?.with_executor(Wrapper);
    let response = http(&wrapped, &send(json!({}))).await?;
    assert_eq!(
        response.pointer("/result/task/status/state"),
        Some(&json!(TaskState::Completed))
    );
    assert_eq!(trace.lock().map_err(|_| "trace")?.len(), 1);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn deadline_does_not_poison_the_next_turn() -> Test {
    use ai_agent_sdk::a2a::SendMessage;
    use futures_util::StreamExt;
    let trace = Trace::default();
    let calls = trace.clone();
    let runtime = Runtime::builder()
        .model_provider("offline", move |request: ModelRequest| {
            if log(&request, &calls) == 2 {
                return model_stream([Chunk::text_start(0), Chunk::delta(0, "interrupted output")])
                    .chain(futures_util::stream::pending())
                    .boxed();
            }
            model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)]).boxed()
        })
        .build()?;
    let agent = Agent::builder("peer").model("offline", "test").build()?;
    let mut options = ServerOptions::default();
    options.task_timeout_ms = 50;
    let server =
        AgentServer::new(card()?, runtime.clone(), agent, InMemoryTaskStore::default()).with_options(options)?;
    let mut states = vec![];
    for (turn, expected) in [
        ("first", TaskState::Completed),
        ("expire", TaskState::Failed),
        ("next", TaskState::Completed),
    ] {
        let mut request = SendMessage::text("t", "worker", turn, turn);
        request.context_id = Some("thread".into());
        let task = server.send_message(&owner(), request).await?;
        assert_eq!(task.state, expected);
        states.push(task.state);
    }
    runtime.close(Duration::from_secs(1)).await;
    let calls = trace.lock().map_err(|_| "trace")?;
    assert_eq!(calls.len(), 3);
    let observed = json!({"states":states,"calls":*calls});
    assert_eq!(Some(&observed), fixture()?.get("recovery"));
    Ok(())
}

#[path = "a2a_protocol/executor.rs"]
mod executor;
