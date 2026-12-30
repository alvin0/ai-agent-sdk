//! Scripted executors need no interpreter, model or network.
use ai_agent_sdk::{
    Cancel,
    code_mode::{
        ChildAccess, CodeModeBridge, CodeModeError, CodeModeExecutor, CodeModeLimits, CodeModeRequest,
        CodeModeRunResult, CodeModeTool, ProgramInvocation,
    },
    tool,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Trace = Arc<Mutex<Vec<Value>>>;
struct Script(Trace);

impl Script {
    fn push(&self, item: Value) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(item);
    }
}

impl CodeModeExecutor for Script {
    async fn execute(&self, request: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        self.push(
            json!({"code":request.code,"prelude":request.prelude,"catalog":request.catalog,
            "limits":request.limits,"aborted":request.signal.reason().is_some()}),
        );
        match request.code.as_str() {
            "fail" => CodeModeRunResult::failure("GUEST", "script failed"),
            "oversize" => CodeModeRunResult::success(json!("ab".repeat(70))).logs(["line one", "line two"]),
            "approval" => {
                let child = bridge.call("double", json!({"n":21}), true).await;
                let ok = child.is_ok();
                self.push(refused(child));
                CodeModeRunResult::success(json!(ok))
            }
            "wait" => std::future::pending().await,
            _ => self.call(bridge).await.unwrap_or_else(CodeModeRunResult::error),
        }
    }
}

impl Script {
    async fn call(&self, bridge: &mut CodeModeBridge<'_>) -> Result<CodeModeRunResult, CodeModeError> {
        let child = bridge.call("double", json!({"n":21}), true).await?;
        let Some(handle) = child.handle.as_deref() else {
            return Err(CodeModeError::new("HANDLE", "missing"));
        };
        self.push(json!({"ok":true,"value":child.value,"schema":child.schema,"handle":true}));
        let loaded = bridge.load(handle)?;
        let p = loaded.provenance;
        self.push(
            json!({"ok":true,"value":loaded.value,"schema":loaded.schema,"provenance":{
            "callId":p.call_id,"parentCallId":p.parent_call_id,"storedAt":"number","toolName":p.tool_name}}),
        );
        self.push(refused(bridge.load("missing")));
        self.push(refused(bridge.call("outside", json!({}), false).await));
        self.push(refused(bridge.call("double", json!({"n":7}), false).await));
        Ok(CodeModeRunResult::success(loaded.value).logs(["answer"]))
    }
}

fn refused<T>(result: Result<T, CodeModeError>) -> Value {
    match result {
        Ok(_) => Value::Null,
        Err(e) => json!({"ok":false,"code":e.code,"message":e.message}),
    }
}

fn program(trace: Trace, access: ChildAccess) -> Test<CodeModeTool<Script>> {
    let mut limits = CodeModeLimits::default();
    limits.max_log_bytes = 10;
    limits.max_result_bytes = 100;
    limits.max_source_bytes = 12;
    let params = json!({"type":"object","properties":{"n":{"type":"number"}},"required":["n"]});
    let callback = trace.clone();
    let double = tool("double", "Double a number.", params, move |args: Value, context| {
        assert_eq!(context.call_id, "code-1:1");
        callback.lock().unwrap_or_else(|e| e.into_inner()).push(args.clone());
        async move {
            let n = args.get("n").and_then(Value::as_i64).unwrap_or_default();
            Ok(json!({"value":n*2}))
        }
    });
    Ok(CodeModeTool::builder(Script(trace), 2)
        .limits(limits)
        .prelude("const helper = 1")
        .grant(double, access)
        .build()?)
}

async fn run(code: &str, access: ChildAccess) -> Test<Vec<Value>> {
    let trace = Trace::default();
    let tool = program(trace.clone(), access)?;
    let invocation = ProgramInvocation::new("code-1", code, Cancel::new());
    let output = match tool.run(invocation).await {
        Ok(value) => json!({"isError":false,"value":value,"content":[{
            "type":"text","text":serde_json::to_string_pretty(&value)?}]}),
        Err(e) => json!({"isError":true,"error":e,"content":[{
            "type":"text","text":format!("[{}] {}",e.code,e.message)}]}),
    };
    let mut rows = trace.lock().unwrap_or_else(|e| e.into_inner()).clone();
    rows.push(output);
    Ok(rows)
}

#[tokio::test]
async fn code_limits_grants_and_retention_match_typescript() -> Test {
    let mut report = Vec::new();
    for code in ["return 42", "oversize", "fail", "💡💡💡💡"] {
        report.push(run(code, ChildAccess::Unconditional).await?);
    }
    let denied = run("approval", ChildAccess::Approval).await?;
    assert_eq!(run("approval", ChildAccess::Permission).await?, denied);
    report.push(denied);
    let recorded: Value = serde_json::from_str(include_str!("code_program.json"))?;
    assert_eq!(json!(report), recorded);
    Ok(())
}

#[tokio::test]
async fn cancellation_stops_an_executor_and_blocks_late_dispatch() -> Test {
    let trace = Trace::default();
    let tool = program(trace.clone(), ChildAccess::Unconditional)?;
    let signal = Cancel::new();
    let request = || ProgramInvocation::new("code-1", "wait", signal.clone());
    let mut run = Box::pin(tool.run(request()));
    std::future::poll_fn(|cx| {
        assert!(run.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    signal.cancel("stopped");
    let err = run.await.err().ok_or("expected cancellation")?;
    assert_eq!(err.code, "PROGRAM_CLOSED");
    assert_eq!(tool.run(request()).await.err(), Some(err));
    assert_eq!(trace.lock().unwrap_or_else(|e| e.into_inner()).len(), 1);
    Ok(())
}
