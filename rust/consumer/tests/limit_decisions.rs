//! Compare provider charges and the history admitted for each summary with the public TS session.
use ai_agent_sdk::{
    Agent, AttemptDispatch, AttemptStatus, Chunk, Compaction, Error, Finish, History, HistoryWrite, Limits, Model,
    ModelRequest, Runtime, Session, Usage, UsageEstimator, UsagePolicy, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
const MODEL: &str = "gpt-6-luna";
type Count = Arc<AtomicUsize>;

fn cases(key: &str) -> Test<Vec<Value>> {
    let data: Value = serde_json::from_str(include_str!("limit_decisions.json"))?;
    data.get(key)
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| "case".into())
}

fn limits() -> Limits {
    Limits {
        total_tokens: Some(1000),
        final_report_reserve_tokens: Some(0),
        ..Default::default()
    }
}

fn estimate(calls: Count, summary: bool) -> UsagePolicy {
    UsagePolicy::Estimate(UsageEstimator::new("local", move |_| {
        calls.fetch_add(1, Ordering::Relaxed);
        async move {
            if summary {
                return Ok(Usage::new(1, 1));
            }
            let mut usage = Usage::default();
            usage.output_tokens = Some(4);
            Ok(usage)
        }
    }))
}

fn complete() -> Vec<Chunk> {
    vec![
        Chunk::text_end(0, "ok"),
        Chunk::usage(5, 2),
        Chunk::Finish(Finish::Stop),
    ]
}

fn partial(calls: Count, terminal: bool, extra: bool) -> impl Model {
    move |input: ModelRequest| {
        if calls.fetch_add(1, Ordering::Relaxed) > 0 {
            return stream::iter(complete().into_iter().map(Ok));
        }
        if extra {
            input.record_provider_attempt(AttemptStatus::Error, AttemptDispatch::Sent, Usage::default());
        }
        let mut usage = Usage::default();
        usage.input_tokens = Some(3);
        input.record_provider_attempt(AttemptStatus::Success, AttemptDispatch::Sent, usage);
        let reply = if terminal {
            vec![Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)]
        } else {
            vec![
                Chunk::tool_call(0, "a", "t", json!({})),
                Chunk::Finish(Finish::ToolCalls),
            ]
        };
        stream::iter(reply.into_iter().map(Ok))
    }
}

#[tokio::test]
async fn approved_estimates_keep_partial_attempts_within_budget() -> Test {
    let agent = Agent::builder("a")
        .model("p", MODEL)
        .instructions("go")
        .compaction(None)
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async {
            Ok("ok")
        }))
        .build()?;
    let mut actual = Vec::new();
    let mut expected = Vec::new();
    for (i, row) in cases("partial")?.iter().enumerate() {
        let calls = Count::default();
        let estimates = Count::default();
        let mut session = agent
            .session()
            .limits(limits())
            .usage_policy(estimate(estimates.clone(), false))
            .model_provider("p", partial(calls.clone(), i % 2 == 1, i > 1))
            .open()?;
        let reply = session.run("go").await?;
        actual.push(json!([
            reply.reason.kind(),
            calls.load(Ordering::Relaxed),
            estimates.load(Ordering::Relaxed),
            reply.report.budget_tokens
        ]));
        expected.push(json!([
            row.get("reason"),
            row.get("calls"),
            row.get("estimates").and_then(Value::as_array).map(Vec::len),
            row.get("budget")
        ]));
    }
    assert_eq!(actual, expected);
    Ok(())
}

fn definition(auto: bool, limited: bool) -> Result<Agent, Error> {
    let mut config = Compaction {
        auto,
        retain_tokens: Some(10),
        max_input_tokens: Some(500),
        compaction_retries: 0,
        summarization_provider: Some("p".into()),
        summarization_model: Some("summary".into()),
        ..Default::default()
    };
    if limited {
        config.max_summary_stream_events = 2;
    }
    Agent::builder("a")
        .model("p", MODEL)
        .instructions("go")
        .context_window(32000)
        .compaction(Some(config))
        .build()
}

fn history(auto: bool) -> Result<History, Error> {
    let mut items = History::new(Default::default())?;
    items.append(HistoryWrite::user("old", "context to keep ".repeat(500)))?;
    if !auto {
        items.append(HistoryWrite::user("recent", "new ".repeat(200)))?;
    }
    Ok(items)
}

fn provider(calls: Count, broken: bool) -> impl Model {
    move |input: ModelRequest| {
        calls.fetch_add(1, Ordering::Relaxed);
        let mut chunks = vec![Ok(Chunk::text_start(0)), Ok(Chunk::delta(0, "short"))];
        if input.model != "summary" {
            chunks = complete().into_iter().map(Ok).collect()
        } else if broken {
            chunks.push(Err(Error::host("summary broke")))
        } else {
            chunks.extend([Ok(Chunk::text_end(0, "short")), Ok(Chunk::Finish(Finish::Stop))])
        }
        stream::iter(chunks)
    }
}

fn code(error: &Error) -> String {
    match error {
        Error::Model { code, .. } | Error::Limit { code, .. } | Error::Hook { code, .. } => code.clone(),
        error => error.to_string(),
    }
}

fn retained(session: &Session) -> bool {
    session.history().iter().flat_map(|m| m.content.iter()).any(|b| {
        b.fields
            .get("text")
            .and_then(Value::as_str)
            .is_some_and(|text| text.contains("context to keep"))
    })
}

async fn automatic(key: &str) -> Test {
    let agent = definition(true, key == "limited")?;
    let mut actual = Vec::new();
    let mut expected = Vec::new();
    for (i, row) in cases(key)?.iter().enumerate() {
        let calls = Count::default();
        let estimates = Count::default();
        let policy = match i {
            0 => UsagePolicy::Fail,
            1 => UsagePolicy::Warn,
            _ => estimate(estimates.clone(), true),
        };
        let mut session = agent
            .session()
            .limits(limits())
            .usage_policy(policy)
            .model_provider("p", provider(calls.clone(), key == "broken"))
            .open_with_history(history(true)?)?;
        let response = session.run("now").await;
        let stop = match &response {
            Ok(r) => r.reason.kind().to_owned(),
            Err(error) => code(error),
        };
        actual.push(json!([
            stop,
            calls.load(Ordering::Relaxed),
            estimates.load(Ordering::Relaxed),
            retained(&session),
            response.as_ref().ok().and_then(|r| r.report.budget_tokens)
        ]));
        let log = row.get("log").and_then(Value::as_array).ok_or("log")?;
        let billed = row.get("models").and_then(Value::as_array).ok_or("models")?;
        let saved = row.get("history").and_then(Value::as_array).ok_or("history")?;
        expected.push(json!([
            row.get("reason"),
            billed.len(),
            log.iter().filter(|event| *event == "estimate").count(),
            !saved.iter().any(|e| e == "compaction-summary"),
            row.get("budget")
        ]));
    }
    assert_eq!(actual, expected, "{key}");
    Ok(())
}

#[tokio::test]
async fn summary_event_cap_does_not_bypass_usage_policy() -> Test {
    automatic("limited").await
}

#[tokio::test]
async fn a_summary_stream_error_still_counts() -> Test {
    automatic("broken").await
}

#[tokio::test]
async fn refused_summary_must_not_replace_the_original_messages() -> Test {
    automatic("refused").await
}

async fn manual(runtime: bool) -> Test {
    let agent = definition(false, false)?;
    let mut actual = Vec::new();
    let mut expected = Vec::new();
    for (i, row) in cases(if runtime { "runtime" } else { "plain" })?.iter().enumerate() {
        let calls = Count::default();
        let estimates = Count::default();
        let policy = match (runtime, i) {
            (true, 0) => UsagePolicy::Warn,
            (false, 1) => estimate(estimates.clone(), true),
            _ => UsagePolicy::Fail,
        };
        let host = Runtime::builder()
            .model_provider("p", provider(calls.clone(), false))
            .build()?;
        let builder = if runtime {
            host.session(&agent)
        } else {
            agent.session().model_provider("p", provider(calls.clone(), false))
        };
        let mut session = builder
            .usage_policy(policy)
            .limits(limits())
            .open_with_history(history(false)?)?;
        let reply = match session.compact(Duration::from_secs(1)).await {
            Ok(result) => result.ok_or("missing summary")?.summary,
            Err(e) => code(&e),
        };
        actual.push(json!([
            reply,
            calls.load(Ordering::Relaxed),
            estimates.load(Ordering::Relaxed),
            retained(&session)
        ]));
        let outcome = row.get("outcome").ok_or("outcome")?;
        expected.push(json!([
            outcome.get("code").unwrap_or(outcome),
            row.get("calls"),
            row.get("estimates"),
            outcome.is_object()
        ]));
        host.close(Duration::from_secs(1)).await;
    }
    assert_eq!(actual, expected);
    Ok(())
}

#[tokio::test]
async fn manual_summary_in_a_runtime_uses_the_ledger() -> Test {
    manual(true).await
}

#[tokio::test]
async fn manual_summary_in_a_plain_session_omits_the_ledger() -> Test {
    manual(false).await
}
