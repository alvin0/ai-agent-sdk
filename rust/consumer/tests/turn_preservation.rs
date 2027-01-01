//! A child can conclude the turn before the program reports its own failure.
use ai_agent_sdk::{
    Agent, Chunk, EndReason, Finish, ModelRequest,
    code_mode::{CodeModeBridge, CodeModeExecutor, CodeModeRequest, CodeModeRunResult, CodeModeTool},
    model_stream, tool,
};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

struct Submit(bool);

impl CodeModeExecutor for Submit {
    async fn execute(&self, _: CodeModeRequest, bridge: &mut CodeModeBridge<'_>) -> CodeModeRunResult {
        if let Err(err) = bridge.call("submit", json!({}), false).await {
            return CodeModeRunResult::error(err);
        }
        if self.0 {
            CodeModeRunResult::failure("GUEST", "after submit")
        } else {
            CodeModeRunResult::success(json!("ok"))
        }
    }
}

type Test = Result<(), Box<dyn std::error::Error>>;

async fn check(case: &Value, fail: bool) -> Test {
    let count = Arc::new(AtomicU32::new(0));
    let calls = count.clone();
    let program = CodeModeTool::builder(Submit(fail), 3).for_agent(["submit"])?;
    let child = tool(
        "submit",
        "submit",
        json!({"type":"object"}),
        |_: Value, ctx| async move {
            ctx.conclude_turn();
            Ok(7)
        },
    );
    let mut session = Agent::builder("submitter")
        .model("p", "gpt-6-luna")
        .instructions("x")
        .tool(child)
        .program(program)
        .build()?
        .session()
        .model_provider("p", move |_: ModelRequest| {
            if calls.fetch_add(1, Ordering::Relaxed) == 0 {
                let call = Chunk::tool_call(0, "a", "run_code", json!({"code":"go"}));
                model_stream([call, Chunk::Finish(Finish::ToolCalls)])
            } else {
                model_stream([Chunk::text_end(0, "extra"), Chunk::Finish(Finish::Stop)])
            }
        })
        .open()?;
    let answer = session.run("hi").await?;
    assert_eq!(Some(&json!(count.load(Ordering::Relaxed))), case.get("requests"));
    assert_eq!(Some(&json!(answer.tool_calls)), case.get("calls"));
    let EndReason::ConcludedByTool(name) = &answer.reason else {
        return Err("expected child conclusion".into());
    };
    assert_eq!(
        Some(&json!({"kind":answer.reason.kind(),"toolName":name})),
        case.get("reason")
    );
    Ok(())
}

#[tokio::test]
async fn a_child_ends_the_turn_even_when_the_program_returns_an_error() -> Test {
    let cases: Value = serde_json::from_str(include_str!("turn_preservation.json"))?;
    for (key, fail) in [("error", true), ("success", false)] {
        check(cases.get(key).ok_or("missing case")?, fail).await?;
    }
    Ok(())
}

fn direct_model(n: u32, late: bool) -> Vec<Chunk> {
    if n != 0 {
        return vec![Chunk::text_end(0, "extra"), Chunk::Finish(Finish::Stop)];
    }
    let mut calls = vec![Chunk::tool_call(0, "a", "submit", json!({}))];
    if late {
        calls.push(Chunk::tool_call(1, "b", "submit", json!({})));
    }
    calls.push(Chunk::Finish(Finish::ToolCalls));
    calls
}

async fn direct(case: &Value) -> Test {
    use ai_agent_sdk::{Error, ToolContext};
    let late = case.get("mode") == Some(&json!("late"));
    let fail = case.get("mode") == Some(&json!("failure"));
    let prior = std::sync::Mutex::new(None::<ToolContext>);
    let submit = tool("submit", "submit", json!({"type":"object"}), move |_: Value, ctx| {
        if late {
            if let Some(old) = prior.lock().unwrap_or_else(|e| e.into_inner()).replace(ctx) {
                old.conclude_turn();
            }
        } else {
            ctx.conclude_turn();
            ctx.conclude_turn();
        }
        async move {
            if fail {
                return Err(Error::tool("submission failed"));
            }
            Ok(7)
        }
    });
    let count = Arc::new(AtomicU32::new(0));
    let calls = count.clone();
    let mut session = Agent::builder("submitter")
        .model("p", "gpt-6-luna")
        .tool(submit)
        .build()?
        .session()
        .model_provider("p", move |_: ModelRequest| {
            let rows = direct_model(calls.fetch_add(1, Ordering::Relaxed), late);
            futures_util::stream::iter(rows.into_iter().map(Ok))
        })
        .open()?;
    let reply = session.run("hi").await?;
    assert_eq!(case.get("requests"), Some(&json!(count.load(Ordering::Relaxed))));
    assert_eq!(case.pointer("/reason/kind"), Some(&json!(reply.reason.kind())));
    Ok(())
}

#[tokio::test]
async fn conclusion_is_idempotent_and_local_to_one_successful_call() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("turn_preservation.json"))?;
    for case in fixture
        .get("direct")
        .and_then(Value::as_array)
        .ok_or("missing direct")?
    {
        direct(case).await?;
    }
    Ok(())
}
