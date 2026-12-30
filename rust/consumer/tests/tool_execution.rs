//! Execution backends and durable claims observed through the public tool interceptor.
use ai_agent_sdk::{
    Cancel, Chunk, Error, Finish, ModelRequest, ToolContext, ToolMode, ToolResult, ToolReview,
    execution::{
        LocalTool, ToolExecution, ToolExecutionBackend, ToolExecutionCapabilities, ToolExecutionRequest,
        ToolExecutionStore, ToolOperation, ToolOperationClaim, create_operation_id, execution_mode_of,
    },
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Clone)]
struct Service {
    kind: String,
    events: Arc<Mutex<Vec<Value>>>,
    saved: Arc<Mutex<Option<ToolOperationClaim>>>,
}

impl Service {
    fn new(kind: &str) -> Self {
        Self {
            kind: kind.into(),
            events: Arc::default(),
            saved: Arc::default(),
        }
    }
    fn record(&self, value: Value) {
        self.events.lock().unwrap_or_else(|e| e.into_inner()).push(value);
    }
    fn identifier(&self) -> String {
        self.record(json!("id"));
        match self.kind.as_str() {
            "invalid" => String::new(),
            "large" => "💡".repeat(257),
            _ => "bill/01".into(),
        }
    }
}

impl ToolExecutionStore for Service {
    async fn claim(&self, operation: &ToolOperation, signal: Cancel) -> Result<ToolOperationClaim, Error> {
        self.record(json!([
            "claim",
            operation.operation_id,
            operation.tool_name,
            operation.args,
            operation.identity
        ]));
        let mut saved = self.saved.lock().map_err(|_| Error::host("claim"))?;
        if let Some(previous) = saved.as_ref() {
            return Ok(previous.clone());
        }
        *saved = Some(ToolOperationClaim::Unknown {
            operation: operation.clone(),
        });
        match self.kind.as_str() {
            "abort-claim" => {
                signal.cancel("stopped");
            }
            "claim-failure" => return Err(Error::host("claim failed")),
            _ => {}
        }
        Ok(ToolOperationClaim::Claimed)
    }

    async fn complete(&self, operation: &ToolOperation, result: &ToolResult, _signal: Cancel) -> Result<(), Error> {
        self.record(json!(["complete", result.failure().is_some()]));
        if self.kind == "commit-failure" {
            return Err(Error::host("write failed"));
        }
        *self.saved.lock().map_err(|_| Error::host("complete"))? =
            Some(ToolOperationClaim::completed(operation.clone(), result.clone()));
        Ok(())
    }
}

impl ToolExecutionBackend for Service {
    fn id(&self) -> &str {
        "custom"
    }
    fn capabilities(&self) -> ToolExecutionCapabilities {
        ToolExecutionCapabilities::default()
    }
    async fn execute(&self, request: ToolExecutionRequest, local: LocalTool) -> Result<ToolResult, Error> {
        if self.kind == "policy" {
            self.record(json!(format!("backend {}", request.operation.args)));
            return ToolResult::text("PRIVATE/DO_NOT_EXPORT~tool");
        }
        self.record(json!([
            "execute",
            request.operation.tool_name,
            request.operation.identity
        ]));
        match self.kind.as_str() {
            "remote" => ToolResult::text("remote answer"),
            "backend-failure" => Err(Error::host("service failed")),
            _ => local.await,
        }
    }
}

fn encode(reply: Result<ToolResult, Error>) -> Value {
    match reply {
        Ok(result) => json!(result.value()),
        Err(Error::Tool { code, message }) => json!({"code":code,"message":message}),
        Err(error) => json!({"code":null,"message":error.to_string()}),
    }
}

async fn dispatch(service: &Service, cancel: &Cancel, tenant: &str, args: Value) -> Test<Value> {
    let provider = service.clone();
    let mut execution = ToolExecution::new(json!({"tenant":tenant}), move |_| provider.identifier())?;
    if service.kind != "stateless" {
        execution = execution.store(service.clone())
    }
    if service.kind != "local" {
        execution = execution.backend(service.clone())
    }
    let call = ToolReview {
        tool_name: "deliver".into(),
        args,
        context: ToolContext::new("model-id", 1, 2, cancel.clone()),
    };
    let local = service.clone();
    Ok(encode(
        execution
            .execute(call, async move {
                local.record(json!("local"));
                ToolResult::text("local answer")
            })
            .await,
    ))
}

async fn scenario(kind: &str) -> Test<Value> {
    let service = Service::new(kind);
    let cancel = Cancel::new();
    if kind == "aborted" {
        cancel.cancel("aborted");
    }
    let first = dispatch(&service, &cancel, "tenant", json!({"id":7,"key":"k"})).await?;
    let replay = dispatch(&service, &cancel, "tenant", json!({"key":"k","id":7})).await?;
    let conflict = dispatch(&service, &cancel, "different", json!({"id":7,"key":"k"})).await?;
    let log = service.events.lock().map_err(|_| "events")?;
    Ok(json!({"kind":kind,"first":first,"replay":replay,"conflict":conflict,"log":*log}))
}

#[tokio::test]
async fn claims_recovery_and_reconciliation_match_typescript() -> Test {
    let recorded: Value = serde_json::from_str(include_str!("tool_execution.json"))?;
    for row in recorded.get("cases").and_then(Value::as_array).ok_or("cases")? {
        let kind = row.get("kind").and_then(Value::as_str).ok_or("kind")?;
        assert_eq!(&scenario(kind).await?, row);
    }
    assert_eq!(
        recorded.get("defaults"),
        Some(&json!(ToolExecutionCapabilities::default()))
    );
    let id = create_operation_id()?;
    assert_eq!(id.len(), 32);
    assert!(id.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    Ok(())
}

fn response(request: ModelRequest, seen: &Service) -> Vec<Chunk> {
    for block in request.messages.iter().flat_map(|m| m.content.iter()) {
        if block.kind == "tool-result" {
            let value = json!(block);
            seen.record(value.get("content").cloned().unwrap_or_default());
            return vec![
                Chunk::text_end(0, "ok"),
                Chunk::usage(3, 2),
                Chunk::Finish(Finish::Stop),
            ];
        }
    }
    vec![
        Chunk::tool_call(0, "step1", "deliver", json!({})),
        Chunk::usage(3, 2),
        Chunk::Finish(Finish::ToolCalls),
    ]
}

#[tokio::test]
async fn an_authorized_backend_runs_before_post_policy() -> Test {
    use ai_agent_sdk::{Agent, PostToolDecision, ToolDecision, ToolInterceptor, tool};
    let log = Service::new("policy");
    let backend = ToolExecution::new(json!({}), |_| "one".into())?.backend(log.clone());
    let (before, after, body) = (log.clone(), log.clone(), log.clone());
    let seen = Service::new("result");
    let results = seen.clone();
    let function = tool("deliver", "deliver", json!({"type":"object"}), move |_: Value, _| {
        body.record(json!("unexpected local body"));
        async { Ok("local") }
    });
    let mut session = Agent::builder("client")
        .model("example", "offline")
        .tool(function)
        .build()?
        .session()
        .interceptor(ToolInterceptor::new().before(move |_| {
            before.record(json!("before"));
            async { ToolDecision::Allow }
        }))
        .interceptor(ToolInterceptor::execution(backend))
        .interceptor(ToolInterceptor::new().after(move |input| {
            after.record(json!("after"));
            async move {
                assert_eq!(input.result.value(), Some(&json!("PRIVATE/DO_NOT_EXPORT~tool")));
                PostToolDecision::replace("public")
            }
        }))
        .model_provider("example", move |request: ModelRequest| {
            futures_util::stream::iter(response(request, &results).into_iter().map(Ok))
        })
        .open()?;
    assert_eq!(session.run("send").await?.text, "ok");
    let events = log.events.lock().map_err(|_| "log")?;
    let sent = seen.events.lock().map_err(|_| "sent")?;
    let recorded: Value = serde_json::from_str(include_str!("tool_execution.json"))?;
    let actual = json!({"log":*events,"content":sent.first()});
    assert_eq!(recorded.get("policy"), Some(&actual));
    Ok(())
}

#[test]
fn only_an_explicit_safe_classification_allows_concurrency() -> Test {
    use ai_agent_sdk::{Tool, tool};
    let tool = tool("read", "read", json!({"type":"object"}), |_: Value, _| async { Ok("") })
        .is_concurrency_safe(|args| args.get("parallel").and_then(Value::as_bool).unwrap_or_default());
    let mut modes = vec![execution_mode_of(None)];
    for args in [Value::Null, json!({"parallel":true}), json!({"parallel":false})] {
        let call = tool.prepare(args, ToolContext::new("read", 1, 1, Cancel::new()))?;
        modes.push(call.mode);
    }
    let recorded: Value = serde_json::from_str(include_str!("tool_execution.json"))?;
    assert_eq!(modes.first(), Some(&ToolMode::Exclusive));
    assert_eq!(recorded.get("modes"), Some(&json!(modes)));
    Ok(())
}

fn authorized(service: &Service) -> Test<ToolExecution> {
    let id = if service.kind == "invalid" {
        String::new()
    } else {
        String::from("bill/01")
    };
    Ok(ToolExecution::new(json!({}), move |_| id.clone())?
        .backend(service.clone())
        .store(service.clone()))
}

async fn fail_dispatch(service: &Service) -> Test<Value> {
    let execution = authorized(service)?;
    let call = ToolReview {
        tool_name: "deliver".into(),
        args: json!({}),
        context: ToolContext::new("a", 1, 1, Cancel::new()),
    };
    let local = service.clone();
    let result = execution
        .execute(call, async move {
            local.record(json!("local"));
            ToolResult::text("PRIVATE/DO_NOT_EXPORT~tool")
        })
        .await;
    Ok(json!({"thrown":encode(result)}))
}

async fn fail_session(service: &Service) -> Test<Value> {
    use ai_agent_sdk::{Agent, PostToolDecision, ToolInterceptor, tool};
    let local = service.clone();
    let function = tool("deliver", "deliver", json!({"type":"object"}), move |_: Value, _| {
        local.record(json!("local"));
        async { Ok(1) }
    });
    let post = service.clone();
    let seen = Service::new("model");
    let output = seen.clone();
    let mut session = Agent::builder("client")
        .model("example", "offline")
        .tool(function)
        .build()?
        .session()
        .interceptor(ToolInterceptor::execution(authorized(service)?))
        .interceptor(ToolInterceptor::new().after(move |_| {
            post.record(json!("after"));
            async { PostToolDecision::Accept }
        }))
        .model_provider("example", move |request: ModelRequest| {
            futures_util::stream::iter(response(request, &output).into_iter().map(Ok))
        })
        .open()?;
    Ok(match session.run("send").await {
        Ok(result) => json!({"text":result.text}),
        Err(error) => json!({"thrown":encode(Err(error))}),
    })
}

async fn compare_failure(route: &str, expected: &Value) -> Test {
    let kind = expected.get("kind").and_then(Value::as_str).ok_or("case")?;
    let service = Service::new(kind);
    let mut rendered = if route == "sessions" {
        fail_session(&service).await?
    } else {
        fail_dispatch(&service).await?
    };
    let actual = rendered.as_object_mut().ok_or("missing reply")?;
    actual.insert("kind".into(), json!(kind));
    actual.insert("log".into(), json!(*service.events.lock().map_err(|_| "events")?));
    assert_eq!(&rendered, expected, "{route} {kind}");
    Ok(())
}

#[tokio::test]
async fn direct_failures_propagate_and_session_failures_skip_review() -> Test {
    let recorded: Value = serde_json::from_str(include_str!("tool_execution.json"))?;
    for route in ["dispatch", "sessions"] {
        for expected in recorded.get(route).and_then(Value::as_array).ok_or("dispatch cases")? {
            compare_failure(route, expected).await?;
        }
    }
    Ok(())
}

#[path = "tool_execution/parallel.rs"]
mod parallel;
#[path = "tool_execution/replay.rs"]
mod replay;
#[tokio::test]
async fn bounds_and_grouped_failure_match_typescript() -> Test {
    parallel::compare().await
}
#[tokio::test]
async fn replay_skips_only_wrappers_and_bodies_inside_the_store() -> Test {
    replay::replay().await?;
    replay::rich().await
}

#[test]
fn malformed_arguments_are_never_classified_for_concurrency() -> Test {
    use ai_agent_sdk::{Tool, tool};
    let checked = Service::new("classify");
    let log = checked.clone();
    let read = tool(
        "read",
        "read",
        json!({"type":"object"}),
        |_: serde_json::Map<String, Value>, _| async { Ok("ok") },
    )
    .is_concurrency_safe(move |args| {
        log.record(args.clone());
        true
    });
    for args in [json!(false), json!({"id":1})] {
        let expected = args.is_object();
        let result = read.prepare(args, ToolContext::new("c", 1, 1, Cancel::new()));
        assert_eq!(result.is_ok(), expected);
    }
    let recorded: Value = serde_json::from_str(include_str!("tool_execution.json"))?;
    let actual = checked.events.lock().map_err(|_| "events")?;
    assert_eq!(Some(&json!(*actual)), recorded.get("classified"));
    Ok(())
}

#[path = "tool_execution/encoding.rs"]
mod encoding;

#[tokio::test]
async fn operation_replay_compares_numbers_and_nested_json_like_javascript() -> Test {
    encoding::compare().await
}
