//! Estimates supplement the unreported portion of a provider bill.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, ModelRequest, Usage, UsageEstimationInput, UsageEstimator, UsagePolicy,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

type Log = Arc<Mutex<Vec<Value>>>;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn reply(kind: &str) -> Vec<Chunk> {
    let mut updates = vec![Chunk::text_end(0, "ok")];
    match kind {
        "complete" => updates.push(Chunk::usage(5, 2)),
        "partial" => {
            let mut usage = Usage::default();
            usage.input_tokens = Some(3);
            usage.cache_read_tokens = Some(5);
            updates.push(Chunk::Usage(usage));
        }
        _ => (),
    }
    updates.push(Chunk::Finish(Finish::Stop));
    updates
}

fn settings(kind: &'static str, calls: Log) -> UsagePolicy {
    let timeout = if kind == "timeout" { 20 } else { 5000 };
    let estimator = UsageEstimator::new("local", move |input: UsageEstimationInput| {
        let log = calls.clone();
        async move {
            let report = input.report;
            let entry = json!({
                "provider":report.provider, "model":report.model, "request":input.request.model,
                "reported":report.reported, "coverage":report.coverage,
                "aborted":input.cancel.reason().is_some(),
                "requestAbort":input.request.cancel.reason().is_some(),
                "ids":!report.run_id.is_empty() && !report.model_call_id.is_empty()
            });
            log.lock().map_err(|_| Error::host("log"))?.push(entry);
            match kind {
                "timeout" => std::future::pending().await,
                "throw" => Err(Error::host("broken")),
                "empty" => Ok(Usage::default()),
                _ => {
                    let mut usage = Usage::new(8, 4);
                    usage.cache_read_tokens = Some(7);
                    usage.reasoning_tokens = Some(2);
                    Ok(usage)
                }
            }
        }
    })
    .timeout(Duration::from_millis(timeout));
    match kind {
        "warn" => UsagePolicy::Warn,
        "fail" => UsagePolicy::Fail,
        _ => UsagePolicy::Estimate(estimator),
    }
}

async fn run(kind: &'static str) -> Test<Value> {
    let calls = Log::default();
    let mut session = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .build()?
        .session()
        .usage_policy(settings(kind, calls.clone()))
        .model_provider("p", move |_: ModelRequest| {
            stream::iter(reply(kind).into_iter().map(Ok))
        })
        .open()?;
    let result = session.run("hi").await;
    let entries = calls.lock().map_err(|_| "log")?;
    Ok(match result {
        Ok(reply) => json!({
            "kind":kind, "calls":*entries,"reported":reply.report.usage, "estimated":reply.report.estimated,
            "authoritative":reply.report.authoritative, "budgetTokens":reply.report.budget_tokens
        }),
        Err(Error::Model { code, message, .. }) if code == "INVALID_MODEL_STREAM" => {
            let report = session.last_report().ok_or("aborted model report")?;
            json!({
                "kind":kind, "calls":*entries,"reported":report.usage, "estimated":report.estimated,
                "authoritative":report.authoritative, "budgetTokens":report.budget_tokens,
                "failure":{"code":code,"message":message}
            })
        }
        Err(Error::Model { message, .. } | Error::Limit { message, .. }) => {
            json!({"kind":kind, "calls":*entries, "error":message})
        }
        Err(error) => json!({"kind":kind, "calls":*entries, "error":error.to_string()}),
    })
}

#[tokio::test]
async fn estimates_only_supply_missing_provider_fields() -> Test {
    let rows: Value = serde_json::from_str(include_str!("usage_estimation.json"))?;
    for kind in [
        "warn", "fail", "complete", "missing", "partial", "empty", "throw", "timeout",
    ] {
        let expected = rows
            .as_array()
            .and_then(|rows| rows.iter().find(|r| r.get("kind") == Some(&json!(kind))));
        assert_eq!(Some(&run(kind).await?), expected, "{kind}");
    }
    Ok(())
}

async fn pending_estimate(resume: bool) -> Test {
    let (sent, mut started) = tokio::sync::mpsc::unbounded_channel();
    let finish = Arc::new(tokio::sync::Notify::new());
    let done = finish.clone();
    let estimator = UsageEstimator::new("paused", move |input| {
        let started = sent.send(input.cancel);
        let done = done.clone();
        async move {
            started.map_err(|_| Error::host("missing receiver"))?;
            done.notified().await;
            Ok(Usage::new(7, 4))
        }
    });
    let mut session = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .build()?
        .session()
        .usage_policy(UsagePolicy::Estimate(estimator))
        .model_provider("p", |_: ModelRequest| {
            stream::iter(reply("missing").into_iter().map(Ok))
        })
        .open()?;
    let mut run = session.stream("prompt");
    let signal = loop {
        tokio::select! {
            cancel = started.recv() => break cancel.ok_or("estimator never started")?,
            event = run.next() => { event.ok_or("run ended during estimation")??; }
        }
    };
    assert!(signal.reason().is_none());
    if resume {
        finish.notify_one();
        let answer = run.finish().await?;
        assert_eq!(answer.report.budget_tokens, Some(11));
        assert!(answer.report.usage.input_tokens.is_none());
    } else {
        drop(run);
    }
    assert!(signal.reason().is_some());
    assert!(started.try_recv().is_err());
    Ok(())
}

#[tokio::test]
async fn estimator_survives_interrupted_next_and_stops_with_the_run() -> Test {
    for resume in [true, false] {
        tokio::time::timeout(Duration::from_secs(3), pending_estimate(resume)).await??;
    }
    Ok(())
}
