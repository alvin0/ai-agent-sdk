//! Compare application-owned lifecycle scopes and the typed end proposal to direct calls on 0.1.19.
use ai_agent_sdk::{
    Agent, Chunk, EndReason, Error, Finish, History, HistoryWrite, Hook, HookDecision, HookEvent, HookOutput, Limits,
    ModelRequest, Role, SessionBuilder, StepAction, TurnEndDecision, run_agent, run_turn, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn history() -> Test<History> {
    let mut prior = History::new(Default::default())?;
    prior.append(HistoryWrite::user("id", "hi"))?;
    Ok(prior)
}

fn session(reported: bool) -> Test<SessionBuilder> {
    let tool = tool("t", "Tool", json!({"type":"object"}), |_: Value, _| async { Ok(1) });
    let agent = Agent::builder("a").model("p", "gpt-6-luna").tool(tool).build()?;
    Ok(agent.session().model_provider("p", move |request: ModelRequest| {
        let first = !request.messages.iter().any(|m| m.role() == Role::Assistant);
        let mut rows = if first {
            vec![Chunk::tool_call(0, "a", "t", json!({}))]
        } else {
            vec![Chunk::text_start(0), Chunk::delta(0, "ok"), Chunk::text_end(0, "ok")]
        };
        if reported || !first {
            rows.push(Chunk::usage(5, 2));
        }
        rows.push(Chunk::Finish(if first { Finish::ToolCalls } else { Finish::Stop }));
        stream::iter(rows.into_iter().map(Ok))
    }))
}

fn tool_name(event: HookEvent, subject: Option<&str>) -> &str {
    match event {
        HookEvent::PreToolUse | HookEvent::PostToolUse => subject.unwrap_or_default(),
        _ => "",
    }
}

async fn reuse(agent: bool) -> Test<Value> {
    use HookEvent::{PostToolBatch, PostToolUse, PreToolUse, SessionEnd, SessionStart, Stop, UserPromptSubmit};
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut builder = session(true)?.conversation_id("trace");
    for name in [
        SessionStart,
        SessionEnd,
        UserPromptSubmit,
        PreToolUse,
        PostToolUse,
        PostToolBatch,
        Stop,
    ] {
        let capture = calls.clone();
        builder = builder.lifecycle_hook(Hook::new(name), move |input| {
            let log = capture.clone();
            async move {
                let tool = tool_name(input.event, input.subject.as_deref());
                let conversation = input.conversation_id.as_deref().unwrap_or_default();
                let row = format!("{}{tool}/{conversation}/{}", input.event.name(), input.run_id.is_some());
                log.lock().map_err(|_| Error::host("capture"))?.push(row);
                Ok(HookOutput::default())
            }
        });
    }
    let mut owner = builder.open()?;
    let scope = owner.lifecycle_scope();
    let run = if agent { run_agent } else { run_turn };
    for _ in 0..2 {
        let direct = session(true)?.lifecycle_scope(scope.clone());
        run(direct, history()?)?.finish().await.0?;
    }
    owner.close().await?;
    Ok(json!(calls.lock().map_err(|_| "calls")?.clone()))
}

type Log = Arc<Mutex<Vec<Value>>>;

fn append(log: &Log, row: Value) -> Result<(), Error> {
    log.lock().map_err(|_| Error::host("log"))?.push(row);
    Ok(())
}

fn respond(seen: &Log, request: ModelRequest) -> Vec<Chunk> {
    let first = !request.messages.iter().any(|m| m.role() == Role::Assistant);
    if first {
        let messages = json!(request.messages);
        let text = messages.pointer("/0/content/0/text").cloned().unwrap_or_default();
        seen.lock().unwrap_or_else(|e| e.into_inner()).push(text);
        vec![
            Chunk::tool_call(0, "a", "t", json!({"value":1})),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::ToolCalls),
        ]
    } else {
        vec![
            Chunk::text_start(0),
            Chunk::delta(0, "ok"),
            Chunk::text_end(0, "ok"),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ]
    }
}

async fn policy(agent: bool, deny: bool) -> Test<Value> {
    let log = Log::default();
    let (prompts, checks, executed) = (log.clone(), log.clone(), log.clone());
    let mut owner = session(true)?
        .conversation_id("scope")
        .lifecycle_hook(Hook::new(HookEvent::UserPromptSubmit), move |_| {
            let log = prompts.clone();
            async move {
                append(&log, json!("prompt"))?;
                Ok(HookOutput::default().updated_prompt("checked"))
            }
        })
        .lifecycle_hook(Hook::new(HookEvent::PreToolUse), move |_| {
            let log = checks.clone();
            async move {
                append(&log, json!("review"))?;
                let answer = HookOutput::default();
                Ok(if deny {
                    answer.decide(HookDecision::Deny).with_reason("hold")
                } else {
                    answer.updated_args(json!({"value":2}))
                })
            }
        })
        .open()?;
    let t = tool("t", "Send", json!({"type":"object"}), move |args: Value, _| {
        let log = executed.clone();
        async move {
            append(&log, args)?;
            Ok(1)
        }
    });
    let captured = Log::default();
    let seen = captured.clone();
    let builder = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .tool(t)
        .build()?
        .session()
        .lifecycle_scope(owner.lifecycle_scope())
        .model_provider("p", move |request: ModelRequest| {
            let rows = respond(&seen, request);
            stream::iter(rows.into_iter().map(Ok))
        });
    let run = if agent { run_agent } else { run_turn };
    run(builder, history()?)?.finish().await.0?;
    owner.close().await?;
    let log = log.lock().map_err(|_| "calls")?.clone();
    let text = captured.lock().map_err(|_| "text")?.clone();
    Ok(json!({"log":log,"text":text}))
}

async fn budget(reserve: bool) -> Test<Value> {
    let steps = Arc::new(Mutex::new(Vec::new()));
    let reasons = Arc::new(Mutex::new(Vec::new()));
    let (seen, captured) = (steps.clone(), reasons.clone());
    let mut builder = session(reserve)?
        .limits(Limits {
            total_tokens: Some(10),
            final_report_reserve_tokens: Some(4),
            ..Default::default()
        })
        .before_step(move |step| {
            seen.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(step.logger.is_some());
            async { StepAction::Proceed }
        })
        .on_turn_end(move |input| {
            let trigger = input.trigger();
            let id = input.model_call_id();
            let reason = match &input.reason {
                Ok(EndReason::BudgetExhausted {
                    budget,
                    forced_final_answer,
                }) => json!({
                    "kind":"budget-exhausted","budget":budget.label(),
                    "forcedFinalAnswer":forced_final_answer,"trigger":trigger
                }),
                Ok(reason) if id.is_some() => {
                    json!({"kind":reason.kind(),"identified":id.is_some_and(|s|!s.is_empty())})
                }
                Ok(reason) => json!({"kind":reason.kind()}),
                Err(error) => json!(error.to_string()),
            };
            captured.lock().unwrap_or_else(|e| e.into_inner()).push(reason);
            async { TurnEndDecision::End }
        });
    if reserve {
        builder = builder.tool_logger(|_, _, _| {});
    }
    run_turn(builder, history()?)?.finish().await.0?;
    let steps = steps.lock().map_err(|_| "steps")?.clone();
    let reasons = reasons.lock().map_err(|_| "reasons")?.clone();
    Ok(json!({"steps":steps,"reasons":reasons}))
}

#[tokio::test]
async fn direct_calls_inherit_the_scope_without_restarting_its_session() -> Test {
    let expected: Value = serde_json::from_str(include_str!("scope_reuse.json"))?;
    let actual = json!({"changed":[policy(false,false).await?,policy(true,false).await?],
        "denied":[policy(false,true).await?,policy(true,true).await?],"calls":[reuse(false).await?,reuse(true).await?],
        "budgets":[budget(true).await?,budget(false).await?]});
    assert_eq!(actual, expected);
    Ok(())
}
