//! A person's wait is bounded by the declared timeout, not the default tool timeout.
use ai_agent_sdk::{
    Agent, ApprovalBroker, ApprovalDecision, Chunk, Finish, Limits, Model, ModelRequest, ToolDecision, ToolInterceptor,
    code_mode::{CodeModeBridge, CodeModeExecutor, CodeModeRequest, CodeModeRunResult, CodeModeTool},
    tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Seen = Arc<Mutex<Vec<Value>>>;

fn fixture(case: &str) -> Test<Value> {
    let data: Value = serde_json::from_str(include_str!("limit_decisions.json"))?;
    data.get(case).cloned().ok_or_else(|| "expected recording".into())
}

fn note(log: &Seen, row: Value) {
    if let Ok(mut list) = log.lock() {
        list.push(row)
    }
}

fn provider(program: bool, log: Seen) -> impl Model {
    let started = AtomicBool::new(false);
    move |request: ModelRequest| {
        let rows = if started.swap(true, Ordering::Relaxed) {
            for block in request
                .messages
                .iter()
                .flat_map(|msg| msg.content.iter())
                .filter(|b| b.kind == "tool-result")
            {
                note(
                    &log,
                    json!({"content":block.fields.get("content"),"failed":block.fields.get("isError")}),
                );
            }
            vec![
                Chunk::text_end(0, "ok"),
                Chunk::usage(5, 2),
                Chunk::Finish(Finish::Stop),
            ]
        } else {
            let call = if program {
                Chunk::tool_call(0, "a", "run_code", json!({"code":"go"}))
            } else {
                Chunk::tool_call(0, "a", "ask", json!({}))
            };
            vec![call, Chunk::usage(5, 2), Chunk::Finish(Finish::ToolCalls)]
        };
        stream::iter(rows.into_iter().map(Ok))
    }
}

#[tokio::test]
async fn a_late_approval_must_not_start_the_body() -> Test {
    let log = Seen::default();
    let calls = log.clone();
    let broker = log.clone();
    let tool = tool("ask", "ask", json!({"type":"object"}), move |_: Value, _| {
        note(&calls, json!("execute"));
        async { Ok(1) }
    })
    .timeout(Duration::from_millis(30))
    .awaits_person(true);
    let mut session = Agent::builder("a")
        .instructions("x")
        .model("p", "gpt-6-luna")
        .tool(tool)
        .build()?
        .session()
        .model_provider("p", provider(false, log.clone()))
        .interceptor(ToolInterceptor::new().before(|_| std::future::ready(ToolDecision::Ask("check".into()))))
        .approvals(ApprovalBroker::new(move |_| {
            note(&broker, json!("approve"));
            async {
                tokio::time::sleep(Duration::from_millis(100)).await;
                Ok(ApprovalDecision::Allow)
            }
        }))
        .open()?;
    session.run("now").await?;
    let mut rows = log.lock().map_err(|_| "lock")?;
    let mut result = rows.pop().ok_or("result")?;
    result
        .as_object_mut()
        .ok_or("output")?
        .insert("log".into(), json!(*rows));
    assert_eq!(result, fixture("approval")?);
    Ok(())
}

struct Program(Seen);
impl CodeModeExecutor for Program {
    async fn execute(&self, _: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        let result = bridge.call("pause", json!({}), false).await;
        let ok = result.is_ok();
        note(&self.0, result.map_or_else(|e| json!(e.code), |r| r.value));
        CodeModeRunResult::success(json!(ok))
    }
}

#[tokio::test]
async fn a_nested_person_wait_is_excluded_from_the_turn_tool_deadline() -> Test {
    nested(false).await
}

#[tokio::test]
async fn the_resumed_program_deadline_also_applies_to_the_result_review() -> Test {
    nested(true).await
}

async fn nested(review: bool) -> Test {
    let log = Seen::default();
    let reviews = Seen::default();
    let program = CodeModeTool::builder(Program(log.clone()), 1).for_agent(["pause"])?;
    let child = tool("pause", "pause", json!({"type":"object"}), |_: Value, _| async {
        tokio::time::sleep(Duration::from_millis(650)).await;
        Ok("ack")
    })
    .awaits_person(true);
    let builder = Agent::builder("a")
        .instructions("x")
        .model("p", "gpt-6-luna")
        .tool(child)
        .program(program)
        .build()?
        .session()
        .limits(Limits {
            tool_duration: Some(Duration::from_millis(400)),
            ..Default::default()
        })
        .model_provider("p", provider(true, Seen::default()));
    let mut session = if review {
        let seen = reviews.clone();
        builder.interceptor(ToolInterceptor::new().after(move |input| {
            note(&seen, json!(input.call.tool_name));
            std::future::ready(ai_agent_sdk::PostToolDecision::Accept)
        }))
    } else {
        builder
    }
    .open()?;
    let response = session.run("now").await?;
    let expected = fixture(if review { "staged" } else { "nested" })?;
    if review {
        assert_eq!(
            expected.get("after"),
            Some(&json!(*reviews.lock().map_err(|_| "lock")?))
        );
    }
    assert_eq!(expected.get("reason"), Some(&json!(response.reason.kind())));
    assert_eq!(expected.get("replies"), Some(&json!(*log.lock().map_err(|_| "lock")?)));
    Ok(())
}
