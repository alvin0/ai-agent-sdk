//! Grant waits and executor ownership recorded against the TypeScript program tool.
use ai_agent_sdk::{
    Agent, ApprovalBroker, ApprovalDecision, Cancel, Chunk, Finish, ModelRequest, ToolDecision, ToolInterceptor,
    code_mode::{
        CallStyle, CodeModeBridge, CodeModeError, CodeModeExecutor, CodeModeRequest, CodeModeRunResult, CodeModeTool,
        QuickJsCodeExecutor, QuickJsMode,
    },
    model_stream, tool,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Trace = Arc<Mutex<Vec<Value>>>;
fn record(log: &Trace, item: Value) {
    log.lock().unwrap_or_else(|e| e.into_inner()).push(item);
}

struct Script(Trace);
impl CodeModeExecutor for Script {
    fn id(&self) -> &str {
        "application"
    }
    async fn close(&self) -> Result<(), CodeModeError> {
        record(&self.0, json!("closed"));
        Ok(())
    }
    async fn execute(&self, request: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        let names = request.catalog.iter().map(|tool| tool.name()).collect::<Vec<_>>();
        record(&self.0, json!(["call", names]));
        let log = self.0.clone();
        let subscription = request.on_wait(move |waiting| record(&log, json!(["wait", waiting])));
        let events = Trace::default();
        let copy = events.clone();
        let listener = bridge.on_wait(move |waiting| record(&copy, json!(waiting)));
        let first = bridge.call("review", json!({}), false).await;
        drop(subscription);
        let second = bridge.call("review", json!({}), false).await;
        drop(listener);
        let recorded = events.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(json!(*recorded), json!([true, false, true, false]));
        record(&self.0, json!([first.is_ok(), second.is_ok()]));
        CodeModeRunResult::success(json!("ok"))
    }
}

fn review() -> ToolInterceptor {
    ToolInterceptor::new().before(|call| {
        std::future::ready(if call.tool_name == "review" {
            ToolDecision::Ask("check".into())
        } else {
            ToolDecision::Continue
        })
    })
}

#[tokio::test]
async fn subscriptions_stop_on_drop_and_the_caller_owns_executor_close() -> Result<(), Box<dyn std::error::Error>> {
    let standalone = CodeModeRequest::new("return 1", Cancel::new());
    assert!(standalone.on_wait(|_| {}).is_none());
    let trace = Trace::default();
    for mode in [QuickJsMode::Async, QuickJsMode::Sync] {
        let builtin = QuickJsCodeExecutor::default().mode(mode);
        let style = match builtin.call_style() {
            CallStyle::Async => "await",
            CallStyle::Direct => "direct",
        };
        record(&trace, json!([builtin.id(), style]));
        builtin.close().await?;
    }
    let executor = Script(trace.clone());
    let id = executor.id().to_owned();
    let program = CodeModeTool::builder(executor, 4).code_mode()?;
    record(&trace, json!([id, program.id()]));
    let broker = trace.clone();
    let mut session = Agent::builder("desk")
        .model("p", "gpt-6-luna")
        .instructions("Run code.")
        .tool(tool(
            "review",
            "review",
            json!({"type":"object"}),
            |_: Value, _| async { Ok(1) },
        ))
        .program(program.clone())
        .build()?
        .session()
        .interceptor(review())
        .approvals(ApprovalBroker::new(move |_| {
            record(&broker, json!("approval"));
            std::future::ready(Ok(ApprovalDecision::Allow))
        }))
        .model_provider("p", |request: ModelRequest| {
            if request
                .messages
                .iter()
                .flat_map(|m| m.content.iter())
                .any(|b| b.kind == "tool-result")
            {
                model_stream([Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)])
            } else {
                model_stream([
                    Chunk::tool_call(0, "p", "run_code", json!({"code":"review"})),
                    Chunk::Finish(Finish::ToolCalls),
                ])
            }
        })
        .open()?;
    session.run("hi").await?;
    session.close().await?;
    record(&trace, json!("session closed"));
    program.close().await?;
    let expected: Value = serde_json::from_str(include_str!("program_waits.json"))?;
    assert_eq!(json!(*trace.lock().map_err(|_| "log")?), expected);
    Ok(())
}
