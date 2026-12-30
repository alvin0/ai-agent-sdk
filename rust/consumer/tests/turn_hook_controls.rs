//! Model, tool, retry and terminal hook contexts from the shared 0.1.19 fixture.
use ai_agent_sdk::{
    Agent, Cancel, CheckpointContext, Chunk, CompactionEvent, CompactionStatus, CompactionTrigger, Error, Event,
    Finish, HookEvents, HookSnapshot, ModelRequest, RequestError, RetryDecision, SessionBuilder, StepAction,
    TurnEndContext, TurnEndDecision, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<Value>>>);

impl Log {
    fn push(&self, item: Value) {
        if let Ok(mut rows) = self.0.lock() {
            rows.push(item);
        }
    }
}

fn history(snapshot: &HookSnapshot) -> Vec<Value> {
    snapshot
        .entries()
        .iter()
        .map(|entry| json!([entry.seq, entry.kind()]))
        .collect()
}

fn candidate(context: &TurnEndContext) -> Result<Value, Error> {
    let raw = serde_json::to_value(context.outcome()).map_err(|e| Error::host(e.to_string()))?;
    let report = raw
        .get("usageReport")
        .and_then(Value::as_object)
        .ok_or_else(|| Error::host("usage"))?;
    let mut keys = report.keys().collect::<Vec<_>>();
    keys.sort();
    Ok(json!({
        "text":context.text,"reason":raw.get("reason"),"steps":context.steps,"toolCalls":context.tool_calls,
        "yielded":raw.get("yielded")==Some(&Value::Bool(true)),
        "usage":context.usage(),"traced":!context.trace_id().is_empty(),"canContinue":context.can_continue,
        "snapshot":history(&context.snapshot),"report":keys
    }))
}

async fn control(kind: &str, stage: &str, signal: Cancel) -> Result<(), Error> {
    if kind == "coded" {
        return Err(Error::Hook {
            code: "CUSTOM".into(),
            message: "step blocked".into(),
        });
    }
    if kind == "stop" {
        return Err(Error::Hook {
            code: "LIFECYCLE_HOOK_STOP".into(),
            message: "stop".into(),
        });
    }
    if kind == "abort" {
        return Err(Error::Hook {
            code: "TOOL_ABORTED".into(),
            message: "interrupted".into(),
        });
    }
    if kind == "step-teardown" && stage == "step" {
        std::future::pending::<()>().await;
    }
    if kind == format!("{stage}-timeout") {
        signal.cancelled().await;
    }
    if kind == format!("{stage}-failure") {
        let name = if stage == "complete" { "review" } else { stage };
        return Err(Error::host(format!("{name} failed")));
    }
    Ok(())
}

async fn review(kind: &str, log: Log, input: RequestError) -> Result<RetryDecision, Error> {
    let Error::Model { code, .. } = input.failure else {
        return Err(Error::host("missing failure"));
    };
    log.push(json!([
        "retry",
        code,
        input.consecutive_failures,
        input.retries,
        history(&input.snapshot)
    ]));
    if kind == "retry-emit" {
        notify(&input.events, "retry".into());
    }
    if kind == "retry-error" {
        return Err(Error::host("retry failed"));
    }
    control(kind, "retry", input.cancel).await?;
    Ok(if matches!(kind, "retry" | "retry-emit") {
        RetryDecision::Retry
    } else {
        RetryDecision::Fail
    })
}

async fn checkpoint(kind: &str, log: Log, input: CheckpointContext) -> Result<(), Error> {
    let name = input.kind();
    log.push(json!(["checkpoint", name, history(&input.snapshot)]));
    if kind == name {
        return Err(Error::host("checkpoint failed"));
    }
    control(kind, "checkpoint", input.cancel).await
}

fn recovery(builder: SessionBuilder, recover: bool, kind: &'static str, log: &Log) -> SessionBuilder {
    let recovery = log.clone();
    if recover {
        builder.on_terminal_recovery(move |input| {
            let evidence = input
                .evidence()
                .map(|(name, text)| json!({"toolName":name,"text":text}))
                .collect::<Vec<_>>();
            recovery.push(json!(["recover", input.text(), input.default_text(), evidence]));
            if kind == "recovery-error" {
                return Err(Error::host("cannot format"));
            }
            Ok("restored".into())
        })
    } else {
        builder
    }
}

fn notify(events: &HookEvents, id: String) {
    let trigger = CompactionTrigger::Manual;
    events.emit(CompactionEvent::CompactionStart {
        compaction_id: id.clone(),
        trigger,
        estimated_input_tokens: 42,
    });
    events.emit(CompactionEvent::CompactionEnd {
        compaction_id: id,
        trigger,
        status: CompactionStatus::Failed,
        shadowed_seqs: Vec::new(),
        estimated_tokens_before: 42,
        estimated_tokens_after: 42,
        threshold_tokens: None,
        estimated_non_compactable_tokens: None,
        backoff_reason: None,
        cooldown_steps: None,
        summary: None,
        error: Some("busy".into()),
        usage: None,
    });
}

fn configure(builder: SessionBuilder, recover: bool, kind: &'static str, log: &Log) -> SessionBuilder {
    let (step, check, retry) = (log.clone(), log.clone(), log.clone());
    let (batch, before, end) = (log.clone(), log.clone(), log.clone());
    recovery(builder, recover, kind, log)
        .hook_timeout(Duration::from_millis(50))
        .hook_teardown_timeout(Duration::from_millis(500))
        .try_before_step(move |input| {
            step.push(json!([
                "step",
                input.step,
                input.work_step,
                input.phase,
                history(&input.snapshot)
            ]));
            if kind == "retry-emit" {
                notify(&input.events, format!("step-{}", input.step));
            }
            async move {
                control(kind, "step", input.cancel).await?;
                Ok(StepAction::Proceed)
            }
        })
        .checkpoint(move |input| checkpoint(kind, check.clone(), input))
        .try_on_request_error(move |input| review(kind, retry.clone(), input))
        .try_after_tool_batch(move |calls, signal| {
            let values = calls
                .into_iter()
                .map(|c| (c.tool_name, c.call_id, c.is_error))
                .collect::<Vec<_>>();
            batch.push(json!(["batch", values]));
            async move { control(kind, "batch", signal).await }
        })
        .try_before_completion(move |input| {
            let log = before.clone();
            async move {
                log.push(json!(["before", candidate(&input)?]));
                control(kind, "complete", input.cancel).await?;
                Ok(TurnEndDecision::End)
            }
        })
        .try_on_turn_end(move |input| {
            let log = end.clone();
            async move {
                log.push(json!(["end", candidate(&input)?]));
                control(kind, "end", input.cancel).await?;
                Ok(TurnEndDecision::End)
            }
        })
}

fn chunks(kind: &str, n: usize) -> Vec<Result<Chunk, Error>> {
    if (n == 0 && kind.starts_with("retry")) || (n == 1 && kind.starts_with("recovery")) {
        return vec![Err(Error::Model {
            code: "SERVER".into(),
            message: "bad".into(),
            retryable: true,
            status: None,
            retry_after: None,
        })];
    }
    let (block, finish) = if n == 0 {
        (Chunk::tool_call(0, "a", "t", json!({})), Finish::ToolCalls)
    } else {
        (Chunk::text_end(0, "done"), Finish::Stop)
    };
    vec![Ok(block), Ok(Chunk::usage(5, 2)), Ok(Chunk::Finish(finish))]
}

async fn scenario(case: &'static str) -> Test<Value> {
    let kind = case.strip_prefix("plain-").unwrap_or(case);
    let log = Log::default();
    let requests = Arc::new(AtomicUsize::default());
    let count = requests.clone();
    let body = log.clone();
    let builder = Agent::builder("a")
        .instructions("x")
        .model("p", "test")
        .tool(tool("t", "t", json!({"type":"object"}), move |_: Value, _| {
            body.push(json!("body"));
            async { Ok(7) }
        }))
        .build()?
        .session()
        .model_provider("p", move |_: ModelRequest| {
            stream::iter(chunks(kind, count.fetch_add(1, Ordering::SeqCst)))
        });
    let mut session = configure(builder, !case.starts_with("plain-"), kind, &log).open()?;
    let mut run = session.stream("hi");
    while let Some(event) = run.next().await {
        if let Ok(item) = event
            && let Event::CompactionStart { id, .. } | Event::CompactionEnd { id, .. } = &item
        {
            log.push(json!([item.kind(), id]));
        }
    }
    let (status, outcome) = match run.finish().await {
        Ok(response) => ("success", json!({"text":response.text})),
        Err(Error::Model { code, message, .. } | Error::Hook { code, message }) => {
            ("error", json!({"code":code,"message":message}))
        }
        Err(error) => return Err(error.into()),
    };
    let rows = log.0.lock().map_err(|_| "events")?;
    Ok(json!({"kind":case,"log":*rows,"requests":requests.load(Ordering::SeqCst),"status":status,"outcome":outcome}))
}

#[tokio::test]
async fn turn_hooks_observe_the_candidate_turn_and_preserve_checkpoint_failures() -> Test {
    let rows: Vec<Value> = serde_json::from_str(include_str!("turn_hook_controls.json"))?;
    for kind in [
        "success",
        "plain-step-failure",
        "plain-retry-timeout",
        "plain-before-model-request",
        "recovery",
        "recovery-error",
        "retry-emit",
        "step-teardown",
        "retry",
        "retry-error",
        "retry-timeout",
        "before-model-request",
        "before-tool-dispatch",
        "coded",
        "abort",
        "stop",
        "step-failure",
        "step-timeout",
        "checkpoint-timeout",
        "batch-failure",
        "batch-timeout",
        "complete-failure",
        "complete-timeout",
        "end-failure",
        "end-timeout",
    ] {
        let expected = rows
            .iter()
            .find(|r| r.get("kind") == Some(&json!(kind)))
            .ok_or("missing case")?;
        assert_eq!(&scenario(kind).await?, expected, "{kind}");
    }
    Ok(())
}

#[tokio::test]
async fn a_team_lead_gets_the_same_step_deadline_and_snapshot() -> Test {
    let log = Log::default();
    let agent = Agent::builder("lead").model("offline", "test").build()?;
    let session = agent.session().model_provider("offline", |_: ModelRequest| {
        stream::iter([Ok(Chunk::text_end(0, "late")), Ok(Chunk::Finish(Finish::Stop))])
    });
    let team = ai_agent_sdk::Team::from_lead(configure(session, false, "step-timeout", &log)).open()?;
    let response = tokio::time::timeout(Duration::from_secs(5), team.run("hi")).await?;
    team.close().await?;
    let Err(Error::Hook { code, message }) = response else {
        return Err("missing deadline on lead callback".into());
    };
    let rows: Vec<Value> = serde_json::from_str(include_str!("turn_hook_controls.json"))?;
    let row = rows
        .iter()
        .find(|r| r.get("kind") == Some(&json!("step-timeout")))
        .ok_or("case")?;
    assert_eq!(row.get("outcome"), Some(&json!({"code":code,"message":message})));
    let events = log.0.lock().map_err(|_| "events")?;
    assert_eq!(events.first(), row.pointer("/log/0"));
    Ok(())
}
