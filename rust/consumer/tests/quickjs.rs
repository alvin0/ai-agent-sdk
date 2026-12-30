//! A real, isolated QuickJS program and its granted tool bridge. No JavaScript host.
use ai_agent_sdk::{
    Cancel,
    code_mode::{
        ChildAccess, CodeModeBridge, CodeModeExecutor, CodeModeLimits, CodeModeRequest, CodeModeRunResult,
        CodeModeTool, ProgramInvocation, QuickJsCodeExecutor, QuickJsMode, QuickJsWorkerEvent,
    },
    tool,
};
use serde_json::{Value, json};
use std::{
    num::NonZeroUsize,
    sync::{Arc, Mutex},
};
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Default, Clone)]
struct Records(Arc<Mutex<Vec<Value>>>);
impl Records {
    fn push(&self, value: Value) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(value);
    }
    fn values(&self) -> Vec<Value> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

struct Capture {
    vm: QuickJsCodeExecutor,
    output: Records,
    abort: bool,
    limits: CodeModeLimits,
}

impl CodeModeExecutor for Capture {
    async fn execute(&self, mut request: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        // The comparison observes the executor boundary, including its own independent deadline.
        request.limits = self.limits;
        request.signal = Cancel::new();
        if self.abort {
            request.signal.cancel("stop");
        }
        let run = self.vm.execute(request, bridge).await;
        let mut output = json!({"logs":run.logs});
        if let Some(fields) = output.as_object_mut() {
            if let Some(result) = &run.result {
                fields.insert("result".into(), result.clone());
            }
            if let Some(error) = &run.error {
                fields.insert("error".into(), json!(error));
            }
            if let Some(dropped) = &run.logs_dropped {
                fields.insert("logsDropped".into(), json!(dropped));
            }
        }
        self.output.push(output);
        run
    }
}

fn executor(case: &Value, events: &Records) -> Test<QuickJsCodeExecutor> {
    let mode = match case.get("mode").and_then(Value::as_str) {
        Some("async") => QuickJsMode::Async,
        Some("sync") => QuickJsMode::Sync,
        _ => return Err("mode".into()),
    };
    let worker = events.clone();
    let mut vm = QuickJsCodeExecutor::default().mode(mode).observer(move |event| {
        worker.push(json!(match event {
            QuickJsWorkerEvent::Started => "start",
            QuickJsWorkerEvent::Exited => "exit",
            QuickJsWorkerEvent::Detached => "detached",
            _ => "unknown",
        }));
    });
    if let Some(max) = case.pointer("/input/maxReplyBytes") {
        let max: NonZeroUsize = serde_json::from_value(max.clone())?;
        vm = vm.max_reply_bytes(max);
    }
    Ok(vm)
}

fn limits(case: &Value) -> Test<CodeModeLimits> {
    let mut defaults = json!(CodeModeLimits::default());
    if let Some(overrides) = case.pointer("/input/limits").and_then(Value::as_object) {
        defaults.as_object_mut().ok_or("defaults")?.extend(overrides.clone());
    }
    Ok(serde_json::from_value(defaults)?)
}

async fn compare(case: &Value) -> Test {
    let events = Records::default();
    let output = Records::default();
    let vm = Capture {
        vm: executor(case, &events)?,
        limits: limits(case)?,
        output: output.clone(),
        abort: case.pointer("/input/abort") == Some(&json!(true)),
    };
    let calls = events.clone();
    let echo = tool(
        "echo",
        "Echo an object.",
        json!({"type":"object"}),
        move |args: Value, _| {
            calls.push(json!(["echo", args]));
            async move { Ok(args) }
        },
    );
    let mut builder = CodeModeTool::builder(vm, 4).grant(echo, ChildAccess::Unconditional);
    if let Some(prelude) = case.pointer("/input/prelude").and_then(Value::as_str) {
        builder = builder.prelude(prelude);
    }
    let program = builder.build()?;
    let code = case.pointer("/input/code").and_then(Value::as_str).ok_or("source")?;
    let published = program
        .run(ProgramInvocation::new("program", code, Cancel::new()))
        .await;
    let expected = case.get("output").ok_or("output")?;
    assert_eq!(output.values(), vec![expected.clone()], "{case}");
    let trace = case.get("calls").and_then(Value::as_array).ok_or("calls")?;
    let calls: Vec<_> = trace
        .iter()
        .filter_map(|call| {
            if call.is_string() {
                return Some(call.clone());
            }
            if call.get(0)? == "echo" {
                Some(json!([call.get(0), call.get(1)]))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(events.values(), calls, "{case}");
    if let Some(result) = expected.get("result") {
        let result_native = published?;
        assert_eq!(result_native.result, *result);
        if trace.contains(&json!(["load", true])) {
            assert_eq!(result_native.tools_used.first().ok_or("retained call")?.calls, 1);
            assert_eq!(result.get(0), result.get(1));
        }
    } else {
        assert!(published.is_err());
    }
    Ok(())
}

#[tokio::test]
async fn sync_and_async_guests_match_typescript_with_limits_and_tool_calls() -> Test {
    let cases: Vec<Value> = serde_json::from_str(include_str!("quickjs.json"))?;
    assert_eq!(cases.len(), 56);
    for case in cases {
        compare(&case).await?;
    }
    Ok(())
}

#[tokio::test]
async fn dropping_the_outer_future_interrupts_guest_execution_and_observes_exit() -> Test {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let vm = QuickJsCodeExecutor::default().observer(move |event| {
        let _sent = tx.send(event);
    });
    let echo = tool(
        "echo",
        "Echo an object.",
        json!({"type":"object"}),
        |args: Value, _| async move { Ok(args) },
    );
    let program = CodeModeTool::builder(vm, 1)
        .grant(echo, ChildAccess::Unconditional)
        .build()?;
    let task = tokio::spawn(async move {
        program
            .run(ProgramInvocation::new("infinite", "for(;;){}", Cancel::new()))
            .await
    });
    assert_eq!(rx.recv().await, Some(QuickJsWorkerEvent::Started));
    task.abort();
    assert!(task.await.is_err());
    let exit = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv()).await?;
    assert_eq!(exit, Some(QuickJsWorkerEvent::Exited));
    Ok(())
}

async fn bounded(prefix: &str, count: usize) -> Test {
    let cases: Vec<Value> = serde_json::from_str(include_str!("quickjs.json"))?;
    let mut seen = 0;
    for case in cases {
        let source = case.pointer("/input/code").and_then(Value::as_str).ok_or("source")?;
        if source.starts_with(prefix) {
            tokio::time::timeout(std::time::Duration::from_secs(2), compare(&case)).await??;
            seen += 1;
        }
    }
    assert_eq!(seen, count);
    Ok(())
}

#[tokio::test]
async fn cpu_interrupts_endless_loops_and_wall_deadlines_win_independently() -> Test {
    bounded("while (true)", 4).await
}

#[tokio::test]
async fn endless_allocation_stops_at_the_guest_heap_limit() -> Test {
    bounded("const held", 2).await
}

#[tokio::test]
async fn recursion_stops_at_the_guest_stack_limit() -> Test {
    bounded("function dive", 2).await
}

#[tokio::test]
async fn unresolved_promises_without_jobs_are_rejected() -> Test {
    bounded("return new Promise", 2).await
}

#[tokio::test]
async fn regular_expression_backtracking_obeys_the_cpu_interrupt() -> Test {
    bounded("return /^(a+)+$/", 2).await
}

#[tokio::test]
async fn guest_has_no_system_or_module_bindings() -> Test {
    bounded("return [typeof std", 2).await
}
