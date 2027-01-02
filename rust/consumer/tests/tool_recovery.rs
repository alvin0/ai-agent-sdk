//! Recorded turn outcomes from upgrade-tool-recovery.spec.ts.
use ai_agent_sdk::{Agent, Chunk, Event, Finish, GuardLimits, Limits, ModelRequest, ToolContext, tool};
use futures_util::stream;
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering},
};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Case {
    exempt: bool,
    safe: bool,
    same: bool,
    runs: Vec<String>,
    results: Vec<Value>,
}

fn reply(index: u32, same: bool) -> Vec<Chunk> {
    if index >= 2 {
        return vec![Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)];
    }
    let id = if index == 0 { "a" } else { "b" };
    let args = if same || index == 0 { json!({}) } else { json!({"n":1}) };
    vec![Chunk::tool_call(0, id, "t", args), Chunk::Finish(Finish::ToolCalls)]
}

async fn verify(case: Case) -> Test {
    let runs = Arc::new(Mutex::new(Vec::new()));
    let executed = runs.clone();
    let t = tool(
        "t",
        "t",
        json!({"type":"object"}),
        move |_: Value, context: ToolContext| {
            let mut log = executed.lock().unwrap_or_else(|err| err.into_inner());
            log.push(context.call_id);
            let count = log.len();
            async move { Ok(count) }
        },
    )
    .budget_exempt(case.exempt)
    .is_concurrency_safe(move |_| case.safe);
    let agent = Agent::builder("a")
        .model("test", "m")
        .tool(t)
        .limits(Limits {
            steps: Some(5),
            guards: Some(GuardLimits {
                repeats: Some(2),
                repeat_warning: 2,
                ..Default::default()
            }),
            ..Default::default()
        })
        .build()?;
    let step = AtomicU32::new(0);
    let mut session = agent
        .session()
        .model_provider("test", move |_: ModelRequest| {
            let chunks = reply(step.fetch_add(1, Ordering::SeqCst), case.same);
            stream::iter(chunks.into_iter().map(Ok))
        })
        .open()?;
    let mut output = session.stream("hi");
    let mut results = Vec::new();
    while let Some(event) = output.next().await {
        if let Event::ToolResult { result, .. } = event? {
            results.push(json!([
                result.value(),
                result.duplicate_of_call_id(),
                result.failure().map(|(code, _)| code)
            ]));
        }
    }
    output.finish().await?;
    assert_eq!(*runs.lock().map_err(|_| "poisoned log")?, case.runs);
    assert_eq!(results, case.results);
    Ok(())
}

#[tokio::test]
async fn only_identical_chargeable_calls_reuse_a_result() -> Test {
    let cases: Vec<Case> = serde_json::from_str(include_str!("tool_recovery.json"))?;
    assert_eq!(cases.len(), 4);
    for case in cases {
        verify(case).await?;
    }
    Ok(())
}
