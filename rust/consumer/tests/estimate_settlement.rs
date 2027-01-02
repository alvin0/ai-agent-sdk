//! Estimates follow the owner of the bill, including failed reads and automatic summaries.
use ai_agent_sdk::{
    Agent, Chunk, Compaction, Error, Finish, ModelRequest, Usage, UsageEstimationInput, UsageEstimator, UsagePolicy,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

type Trace<T> = Arc<Mutex<Vec<T>>>;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn policy(log: Trace<Value>) -> UsagePolicy {
    let counters = Arc::new(UsageEstimator::new("counters", |_| async { Ok(Usage::new(17, 6)) }));
    let estimator = UsageEstimator::new("local", move |input: UsageEstimationInput| {
        let counters = counters.clone();
        let calls = log.clone();
        async move {
            let linked = !input.run_id().is_empty()
                && !input.model_call_id().is_empty()
                && input.run_id() == input.report.run_id
                && input.model_call_id() == input.report.model_call_id;
            let report = &input.report;
            let call = json!({
                "coverage":report.coverage, "status":report.status, "reported":report.reported,
                "model":input.model(), "provider":input.provider(), "linked":linked,
                "messages":input.request.messages.len(), "matches":report.model.as_ref()==Some(&input.request.model),
                "interrupted":input.cancel.reason().is_some(),
            });
            calls.lock().map_err(|_| Error::host("trace"))?.push(call);
            counters.estimate(input).await
        }
    });
    assert_eq!(estimator.id(), "local");
    let installed = UsagePolicy::Estimate(estimator);
    assert_eq!(installed.estimator().map(UsageEstimator::id), Some("local"));
    installed
}

async fn settled(partial: bool, ok: bool) -> Test<Value> {
    let log = Trace::default();
    let mut session = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .build()?
        .session()
        .usage_policy(policy(log.clone()))
        .model_provider("p", move |_: ModelRequest| {
            let mut values = Vec::new();
            if partial {
                let mut usage = Usage::default();
                usage.input_tokens = Some(2);
                values.push(Ok(Chunk::Usage(usage)));
            }
            if ok {
                values.push(Ok(Chunk::text_end(0, "ok")));
                values.push(Ok(Chunk::Finish(Finish::Stop)));
            } else {
                values.push(Err(Error::model("SERVER", "bad")));
            }
            stream::iter(values)
        })
        .open()?;
    assert_eq!(session.run("hi").await.is_ok(), ok);
    let bill = session.last_report().ok_or("missing bill")?;
    let calls = log.lock().map_err(|_| "calls")?;
    Ok(json!({"calls":*calls, "reported":bill.usage,"estimated":bill.estimated,"budgetTokens":bill.budget_tokens}))
}

async fn maintain(automatic: bool) -> Test<Value> {
    let log = Trace::default();
    let routes = Trace::default();
    let track = routes.clone();
    let compaction = Compaction {
        max_input_tokens: Some(if automatic { 1200 } else { 100000 }),
        compaction_retries: 0,
        retain_tokens: Some(10),
        summarization_provider: Some("p".into()),
        summarization_model: Some("summary".into()),
        ..Default::default()
    };
    let mut session = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .compaction(Some(compaction))
        .context_window(32000)
        .build()?
        .session()
        .usage_policy(policy(log.clone()))
        .model_provider("p", move |request: ModelRequest| {
            let summary = request.model == "summary";
            track.lock().unwrap_or_else(|e| e.into_inner()).push(request.model);
            let mut values = vec![Chunk::text_end(0, if summary { "short" } else { "ok" })];
            if !summary {
                values.push(Chunk::usage(5, 2));
            }
            values.push(Chunk::Finish(Finish::Stop));
            stream::iter(values.into_iter().map(Ok))
        })
        .open()?;
    session.run("detail ".repeat(800)).await?;
    if automatic {
        session.run("keep me").await?;
    } else {
        session.compact(Duration::from_secs(5)).await?;
    }
    let calls = log.lock().map_err(|_| "calls")?;
    let routes = routes.lock().map_err(|_| "routes")?;
    Ok(json!({"calls":*calls, "routes":*routes}))
}

#[tokio::test]
async fn estimates_bind_to_the_failed_or_maintenance_call() -> Test {
    let baseline: Value = serde_json::from_str(include_str!("estimate_settlement.json"))?;
    let rows = [
        settled(false, false).await?,
        settled(true, false).await?,
        settled(false, true).await?,
        maintain(false).await?,
        maintain(true).await?,
    ];
    assert_eq!(baseline, json!(rows));
    Ok(())
}
