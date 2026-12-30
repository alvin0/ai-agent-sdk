use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, Model, ModelRequest, ModelStream, ReasoningBlock, ReasoningKind, Usage,
    runtime::{RetryModel, RetryPolicy},
};
use futures_util::stream::{self, unfold};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};
type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
struct Scenario {
    mode: String,
    trace: Vec<Value>,
}
#[derive(Default, Clone)]
struct Trace(Arc<Mutex<Vec<Value>>>);
impl Trace {
    fn push(&self, event: Value) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(event);
    }
}

struct Audit(RetryModel, Trace);
impl Model for Audit {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        ModelStream::new(unfold(
            (self.0.stream(request), self.1.clone()),
            |(mut stream, trace)| async move {
                let item = stream.next().await?;
                trace.push(match &item {
                    Ok(Chunk::ReasoningDelta { text, .. }) => json!(["reasoning-delta", text]),
                    Ok(chunk) => json!(chunk.kind()),
                    Err(Error::Model { code, .. }) => json!({"error":code}),
                    Err(error) => json!(error.to_string()),
                });
                Some((item, (stream, trace)))
            },
        ))
    }
}

fn failure(mode: &str) -> Error {
    match mode {
        "requested" | "excess" => Error::Model {
            code: "RATE_LIMIT".into(),
            message: "wait".into(),
            status: Some(429),
            retryable: true,
            retry_after: Some(Duration::from_millis(if mode == "requested" { 2 } else { 9 })),
        },
        "always" | "deny" | "allow" => Error::model("AUTH", "key"),
        _ => Error::model("SERVER", "retry"),
    }
}

fn thought(mode: &str, sent: u32) -> Vec<Result<Chunk, Error>> {
    let kind = ReasoningKind::Content;
    let text = format!("step {sent}");
    let mut rows = vec![Ok(Chunk::ReasoningStart(0))];
    if mode == "thought-usage" {
        rows.push(Ok(Chunk::UsageProgress(Usage::new(2, 0))));
    }
    rows.push(Ok(Chunk::ReasoningDelta {
        index: 0,
        kind,
        text: text.clone(),
    }));
    rows.push(Ok(Chunk::ReasoningEnd {
        index: 0,
        block: ReasoningBlock::new(text, kind),
    }));
    rows
}

fn adapter(mode: String, trace: Trace) -> impl Model {
    let count = AtomicU32::new(0);
    move |request: ModelRequest| {
        let sent = count.fetch_add(1, Ordering::Relaxed) + 1;
        trace.push(json!({"sent":sent,"provider":request.provider}));
        let mut items = if mode.starts_with("thought") {
            thought(&mode, sent)
        } else {
            Vec::new()
        };
        if mode == "thought-end" || mode == "empty" && sent == 1 {
            return stream::iter(items);
        }
        if mode != "limit" && sent > 2 {
            items.push(Ok(Chunk::Finish(Finish::Stop)));
        } else {
            if mode == "visible" {
                items.push(Ok(Chunk::TextStart(0)));
            }
            if mode == "progress" {
                items.push(Ok(Chunk::UsageProgress(Usage::new(1, 0))));
            }
            items.push(Err(failure(&mode)));
        }
        stream::iter(items)
    }
}

fn policy(mode: &str) -> RetryPolicy {
    let normal = RetryPolicy::normal(2);
    let normal = match mode {
        "thought-cap" => normal.buffer_reasoning_prefix(std::num::NonZeroU32::new(2)),
        "thought-exact" => normal.buffer_reasoning_prefix(std::num::NonZeroU32::new(3)),
        "thought-end" | "thought-usage" => normal.buffer_reasoning_prefix(None),
        _ => normal,
    };
    match mode {
        "allow" => normal.retryable_codes(["AUTH"]),
        "always" => RetryPolicy::always(),
        _ => normal,
    }
    .backoff(Duration::from_millis(4), Duration::from_millis(8), 0.5)
}

async fn run(case: Scenario) -> Test {
    let trace = Trace::default();
    let (sample, observe) = (trace.clone(), trace.clone());
    let broken = case.mode == "observer";
    let provider = RetryModel::new(adapter(case.mode.clone(), trace.clone()), policy(&case.mode))?
        .random(move || {
            sample.push(json!("random"));
            0.25
        })
        .on_retry(move |event| {
            let Error::Model { code, .. } = event.failure else {
                return Err("invalid error".into());
            };
            observe.push(json!({"attempt":event.attempt,"provider":event.provider,
                "maxRetries":event.max_retries,"code":code,"delayMs":event.delay.as_millis()}));
            if broken { Err("metrics failed".into()) } else { Ok(()) }
        });
    let agent = Agent::builder("helper").model("pool", "m").build()?;
    let mut session = agent
        .session()
        .model_provider("pool", Audit(provider, trace.clone()))
        .open()?;
    let _response = session.run("hello").await;
    if case.mode == "thought-usage" {
        let report = session.last_report().ok_or("missing retry report")?;
        assert_eq!(report.usage.input_tokens, Some(6));
        let counters: Vec<_> = report
            .attempts
            .iter()
            .map(|a| (a.number, a.usage.input_tokens))
            .collect();
        assert_eq!(counters, [(1, Some(2)), (2, Some(2)), (3, Some(2))]);
    }
    assert_eq!(*trace.0.lock().map_err(|_| "trace")?, case.trace, "{}", case.mode);
    Ok(())
}

#[tokio::test]
async fn retry_traces_match_typescript() -> Test {
    let cases: Vec<Scenario> = serde_json::from_str(include_str!("retry_policy.json"))?;
    assert_eq!(cases.len(), 15);
    for case in cases {
        run(case).await?;
    }
    Ok(())
}

#[test]
fn reject_duplicates_and_invalid_backoff() {
    let check = |policy| RetryModel::new(adapter("unused".into(), Trace::default()), policy).is_err();
    assert!(check(RetryPolicy::normal(1).retryable_codes(["AUTH", "AUTH"])));
    assert!(check(RetryPolicy::always().backoff(
        Duration::ZERO,
        Duration::from_secs(1),
        0.1
    )));
    assert!(check(RetryPolicy::default().backoff(
        Duration::from_secs(2),
        Duration::from_secs(1),
        0.1
    )));
}

#[tokio::test(start_paused = true)]
async fn cancelled_backoff_does_not_resend() -> Test {
    let trace = Trace::default();
    let cancel = ai_agent_sdk::Cancel::new();
    let signal = cancel.clone();
    let provider =
        RetryModel::new(adapter("always".into(), trace.clone()), RetryPolicy::always())?.on_retry(move |_| {
            cancel.cancel("stop");
            Ok(())
        });
    let agent = Agent::builder("helper").model("pool", "m").build()?;
    let mut session = agent.session().model_provider("pool", provider).open()?;
    let result = session.run_with_cancel("hello", signal).await;
    assert!(matches!(result,Err(Error::Cancelled{reason}) if reason=="stop"));
    assert_eq!(
        *trace.0.lock().map_err(|_| "trace")?,
        [json!({"sent":1,"provider":"pool"})]
    );
    Ok(())
}
