//! Public runTurn bounds, severity of a spent budget and review of the forced draft.
use ai_agent_sdk::{
    Agent, AutoLimit, Chunk, Content, EndReason, Finish, History, HistoryWrite, Limits, MessageSource, ModelRequest,
    TurnFinalize, UserMessage, run_turn, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn journal() -> Test<History> {
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("q", "hi"))?;
    Ok(history)
}

fn action(id: &str, name: &str, args: Value) -> Vec<Chunk> {
    vec![
        Chunk::tool_call(0, id, name, args),
        Chunk::usage(5, 2),
        Chunk::Finish(Finish::ToolCalls),
    ]
}

fn answer(text: &str) -> Vec<Chunk> {
    vec![
        Chunk::text_start(0),
        Chunk::delta(0, text),
        Chunk::text_end(0, text),
        Chunk::usage(5, 2),
        Chunk::Finish(Finish::Stop),
    ]
}

#[derive(Clone, Default)]
struct Review {
    prompts: Arc<Mutex<Vec<Value>>>,
    checks: Arc<AtomicU32>,
    dispatched: Arc<AtomicU32>,
}

impl Review {
    fn handler(&self, mode: &str) -> TurnFinalize {
        let prompts = self.prompts.clone();
        let checks = self.checks.clone();
        let skip = mode == "skip";
        let accept = mode != "reject";
        let tools = (mode != "exclude").then_some("x");
        TurnFinalize::new(
            tools,
            move |input| {
                let EndReason::BudgetExhausted {
                    budget,
                    forced_final_answer,
                } = input.reason
                else {
                    return Err(ai_agent_sdk::Error::host("wrong reason"));
                };
                let reason =
                    json!({"kind":"budget-exhausted","budget":budget.label(),"forcedFinalAnswer":forced_final_answer});
                prompts
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(json!({"text":input.text,"reason":reason}));
                let source = MessageSource::App {
                    producer: "review".into(),
                };
                Ok((!skip).then(|| UserMessage::new().source(source).text("confirm")))
            },
            move || {
                checks.fetch_add(1, Ordering::SeqCst);
                Ok(accept)
            },
        )
    }
}

async fn verify(mode: &str) -> Test<Value> {
    let trace = Review::default();
    let mut agent = Agent::builder("a").model("p", "test");
    for name in ["t", "x"] {
        let log = trace.dispatched.clone();
        agent = agent.tool(
            tool(name, name, json!({"type":"object"}), move |_: Value, _| {
                log.fetch_add(1, Ordering::SeqCst);
                async { Ok(1) }
            })
            .budget_exempt(name == "x"),
        );
    }
    let step = AtomicU32::new(0);
    let builder = agent
        .build()?
        .session()
        .limits(Limits {
            steps: Some(1),
            finalize_steps: Some(2),
            ..Default::default()
        })
        .finalize(trace.handler(mode))
        .model_provider("p", move |_: ModelRequest| {
            let reply = match step.fetch_add(1, Ordering::SeqCst) {
                0 => action("a", "t", json!({})),
                1 => answer("draft"),
                2 => action("b", "x", json!({})),
                _ => answer("final"),
            };
            stream::iter(reply.into_iter().map(Ok))
        });
    let (output, _) = run_turn(builder, journal()?)?.finish().await;
    let reply = output?;
    let calls = trace.dispatched.load(Ordering::SeqCst);
    let dispatched: Vec<bool> = (0..if reply.steps > 2 { 2 } else { 1 }).map(|n| n < calls).collect();
    let prompts = trace.prompts.lock().map_err(|_| "calls")?;
    Ok(
        json!({"mode":mode,"prompts":*prompts,"checks":trace.checks.load(Ordering::SeqCst),"text":reply.text,
        "steps":reply.steps,"toolCalls":reply.tool_calls,"dispatched":dispatched}),
    )
}

#[tokio::test]
async fn confirms_the_draft_only_with_the_allowed_tools() -> Test {
    let recorded: Value = serde_json::from_str(include_str!("turn_bounds.json"))?;
    let rows = recorded.get("reviews").and_then(Value::as_array).ok_or("reviews")?;
    assert_eq!(rows.len(), 4);
    for row in rows {
        let mode = row.get("mode").and_then(Value::as_str).ok_or("missing mode")?;
        assert_eq!(row, &verify(mode).await?);
    }
    Ok(())
}

async fn reminders(thresholds: Vec<u32>) -> Test<Value> {
    let views = Arc::new(Mutex::new(Vec::new()));
    let seen = views.clone();
    let builder = Agent::builder("a")
        .model("p", "test")
        .limits(Limits {
            tool_calls: Some(4),
            steps: Some(1),
            total_tokens: Some(1),
            ..Default::default()
        })
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async { Ok(1) }))
        .build()?
        .session()
        .automatic_limit(AutoLimit::Steps)
        .automatic_limit(AutoLimit::TotalTokens)
        .tool_budget_remind_at(thresholds)
        .model_provider("p", move |request: ModelRequest| {
            let messages = request
                .messages
                .iter()
                .flat_map(|row| row.blocks())
                .filter_map(|block| match block {
                    Content::Text(s) if s != "hi" => Some(s.to_owned()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let mut log = seen.lock().unwrap_or_else(|e| e.into_inner());
            log.push(messages);
            let chunks = match log.len() {
                1 => action("a", "t", json!({})),
                2 => action("b", "t", json!({"n":1})),
                _ => answer("ok"),
            };
            stream::iter(chunks.into_iter().map(Ok))
        });
    let (result, _) = run_turn(builder, journal()?)?.finish().await;
    assert_eq!(result?.text, "ok");
    let rows = views.lock().map_err(|_| "messages")?;
    Ok(json!(*rows))
}

#[tokio::test]
async fn automatic_bounds_replace_caps_and_reminders_are_optional() -> Test {
    let recorded: Value = serde_json::from_str(include_str!("turn_bounds.json"))?;
    for (name, values) in [("quiet", vec![]), ("custom", vec![2, 2, 9])] {
        assert_eq!(recorded.get(name), Some(&reminders(values).await?));
    }
    Ok(())
}
