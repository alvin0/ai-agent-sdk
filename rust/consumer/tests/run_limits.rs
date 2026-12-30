//! Loop guards and run caps applied to the same ordinary tool requests as the binding.
use ai_agent_sdk::{
    Agent, Chunk, EndReason, Error, Finish, GuardLimits, LedgerLimits, Limits, ModelRequest, Response,
    ToolBudgetPolicy, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Default)]
struct Settings {
    limits: Limits,
    ledger: LedgerLimits,
    failed: bool,
    cycle: bool,
}

fn configured() -> Settings {
    let ms = |value| Some(Duration::from_millis(value));
    Settings {
        limits: Limits {
            total_tokens: Some(90),
            final_report_reserve_tokens: Some(6),
            finalize_steps: Some(2),
            turn_duration: ms(5000),
            model_timeout: ms(4200),
            model_idle: ms(3100),
            model_response_bytes: Some(300000),
            model_stream_events: Some(50),
            tool_result_bytes: Some(8000),
            tool_duration: ms(1900),
            parallel: Some(3),
            guards: Some(GuardLimits {
                errors: Some(5),
                error_warning: 2,
                repeat_warning: 2,
                repeats: Some(4),
                cycle_warning: 3,
                cycles: Some(5),
                maximum_cycle_length: 8,
            }),
            tool_result_tokens: Some(240),
            on_exhausted: Some(ToolBudgetPolicy::Continue),
            ..Default::default()
        },
        ledger: LedgerLimits {
            max_model_calls: Some(8),
            max_attempts_per_call: Some(2),
            max_tool_calls: Some(6),
            max_serialized_bytes: Some(200000),
        },
        ..Default::default()
    }
}

fn reply(call: u32, cycle: bool) -> Vec<Chunk> {
    if call < if cycle { 5 } else { 3 } {
        let args = if cycle { json!({"n":call%2}) } else { json!({}) };
        return vec![
            Chunk::tool_call(0, format!("id{call}"), "t", args),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::ToolCalls),
        ];
    }
    vec![
        Chunk::text_end(0, "ok"),
        Chunk::usage(5, 2),
        Chunk::Finish(Finish::Stop),
    ]
}

fn finish(reply: Result<Response, Error>) -> Value {
    let result = match reply {
        Ok(result) => result,
        Err(Error::Limit { message, .. } | Error::Model { message, .. }) => return json!(message),
        Err(error) => return json!(error.to_string()),
    };
    let mut answer = json!({"kind":result.reason.kind()});
    if let EndReason::BudgetExhausted {
        budget,
        forced_final_answer,
    } = result.reason
        && let Some(record) = answer.as_object_mut()
    {
        record.insert("budget".into(), json!(budget));
        record.insert("forcedFinalAnswer".into(), json!(forced_final_answer));
        if let Some(trigger) = result.budget_trigger {
            record.insert("trigger".into(), json!(trigger));
        }
    }
    answer
}

async fn run(options: Settings) -> Result<Value, Box<dyn std::error::Error>> {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let choices = requests.clone();
    let executions = Arc::new(AtomicU32::new(0));
    let count = executions.clone();
    let agent = Agent::builder("a")
        .model("p", "gpt-6-luna")
        .instructions("x")
        .limits(Limits {
            steps: options.limits.steps.or(Some(8)),
            tool_calls: Some(8),
            ..Default::default()
        })
        .tool(tool("t", "t", json!({"type":"object"}), move |_: Value, _| {
            let n = count.fetch_add(1, Ordering::SeqCst) + 1;
            async move {
                if options.failed {
                    Err(Error::tool("broken"))
                } else {
                    Ok(n)
                }
            }
        }))
        .build()?;
    let at = AtomicU32::new(0);
    let mut session = agent
        .session()
        .limits(options.limits)
        .ledger_limits(options.ledger)
        .model_provider("p", move |request: ModelRequest| {
            if let Ok(mut events) = choices.lock() {
                events.push(request.tool_choice);
            }
            let chunks = reply(at.fetch_add(1, Ordering::SeqCst), options.cycle);
            stream::iter(chunks.into_iter().map(Ok))
        })
        .open()?;
    let outcome = finish(session.run("hi").await);
    let rows = requests.lock().map_err(|_| "choices")?;
    Ok(json!({"finish":outcome,"choices":*rows,"executed":executions.load(Ordering::SeqCst)}))
}

fn limits(limits: Limits) -> Settings {
    Settings {
        limits,
        ..Default::default()
    }
}
fn examples() -> [Settings; 9] {
    let cap = |ledger| Settings {
        ledger,
        ..Default::default()
    };
    [
        configured(),
        limits(Limits {
            total_tokens: Some(15),
            final_report_reserve_tokens: Some(9),
            ..Default::default()
        }),
        limits(Limits {
            guards: Some(GuardLimits {
                repeat_warning: 1,
                repeats: Some(2),
                ..Default::default()
            }),
            ..Default::default()
        }),
        cap(LedgerLimits {
            max_model_calls: Some(1),
            ..Default::default()
        }),
        cap(LedgerLimits {
            max_tool_calls: Some(1),
            ..Default::default()
        }),
        cap(LedgerLimits {
            max_serialized_bytes: Some(1),
            ..Default::default()
        }),
        limits(Limits {
            steps: Some(1),
            ..Default::default()
        }),
        Settings {
            cycle: true,
            ..limits(Limits {
                guards: Some(GuardLimits {
                    cycle_warning: 1,
                    cycles: Some(2),
                    ..Default::default()
                }),
                ..Default::default()
            })
        },
        Settings {
            failed: true,
            ..limits(Limits {
                guards: Some(GuardLimits {
                    error_warning: 1,
                    errors: Some(2),
                    ..Default::default()
                }),
                ..Default::default()
            })
        },
    ]
}

#[tokio::test]
async fn the_same_ledger_and_step_limits_stop_at_the_same_request() -> Test {
    let mut rows = Vec::new();
    for item in examples() {
        rows.push(run(item).await?);
    }
    for policy in [
        ToolBudgetPolicy::Stop,
        ToolBudgetPolicy::ForceFinalAnswer,
        ToolBudgetPolicy::Continue,
    ] {
        rows.push(
            run(limits(Limits {
                tool_calls: Some(1),
                on_exhausted: Some(policy),
                ..Default::default()
            }))
            .await?,
        );
    }
    let expected: Value = serde_json::from_str(include_str!("run_limits.json"))?;
    assert_eq!(json!(rows), expected);
    Ok(())
}
