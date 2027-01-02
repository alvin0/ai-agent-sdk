//! Public retry helpers and the order of provider effects, recorded on 0.1.19.
use ai_agent_sdk::{
    Error, Model, ModelRequest, ModelStream,
    runtime::{ResolvedRetryPolicy, RetryModel, RetryPolicy, http::retry_after},
};
use futures_util::stream;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, UNIX_EPOCH},
};

type Test = Result<(), Box<dyn std::error::Error>>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Resolved {
    mode: String,
    max_retries: u32,
    retryable_codes: Vec<String>,
    initial_delay_ms: u64,
    max_delay_ms: u64,
    jitter_ratio: f64,
}

#[derive(Deserialize)]
struct Cases {
    closed: Vec<Value>,
    resolved: Resolved,
    eligible: Vec<bool>,
    waits: Vec<u64>,
    dates: Vec<(String, Option<u64>)>,
    trace: Vec<Value>,
    hung: Vec<Value>,
}

fn policy() -> RetryPolicy {
    RetryPolicy::normal(2)
        .retryable_codes(["SERVER"])
        .backoff(Duration::from_millis(2), Duration::from_millis(8), 0.0)
}

#[test]
fn parses_legacy_headers_without_a_local_timezone() -> Test {
    let cases: Cases = serde_json::from_str(include_str!("retry_scheduling.json"))?;
    let now = UNIX_EPOCH + Duration::from_millis(784_111_770_000);
    for (input, wait) in cases.dates {
        assert_eq!(retry_after(&input, now), wait.map(Duration::from_millis), "{input}");
    }
    Ok(())
}

#[test]
fn inspects_validated_policy_and_schedules_without_opening_a_model() -> Test {
    let cases: Cases = serde_json::from_str(include_str!("retry_scheduling.json"))?;
    let policy = policy();
    let ResolvedRetryPolicy::Normal {
        backoff,
        max_retries,
        retryable_codes,
    } = policy.resolve()?
    else {
        return Err("expected bounded retries".into());
    };
    let bounded = policy.resolve()?;
    assert!(!bounded.is_always());
    assert_eq!(bounded.max_retries(), Some(max_retries));
    assert_eq!(bounded.retryable_codes(), Some(retryable_codes));
    let expected = cases.resolved;
    assert_eq!(expected.mode, "normal");
    assert_eq!(expected.max_retries, max_retries);
    assert_eq!(expected.retryable_codes, retryable_codes);
    assert_eq!(Duration::from_millis(expected.initial_delay_ms), backoff.initial_delay);
    assert_eq!(Duration::from_millis(expected.max_delay_ms), backoff.max_delay);
    assert_eq!(expected.jitter_ratio.to_bits(), backoff.jitter_ratio.to_bits());
    for (attempt, expected) in (0..).zip(cases.eligible) {
        assert_eq!(policy.is_retryable("SERVER", attempt), expected);
    }
    for (attempt, expected) in (1..).zip(cases.waits) {
        assert_eq!(policy.backoff_delay(attempt, 0.25)?, Duration::from_millis(expected));
    }
    Ok(())
}

#[test]
fn unlimited_policy_has_no_cutoff_or_failure_code_filter() -> Test {
    let always = RetryPolicy::always();
    let unlimited = always.resolve()?;
    assert!(unlimited.is_always());
    assert_eq!(unlimited.max_retries(), None);
    assert_eq!(unlimited.retryable_codes(), None);
    assert!(matches!(unlimited, ResolvedRetryPolicy::Always { .. }));
    Ok(())
}

#[derive(Default, Clone)]
struct Trace(Arc<Mutex<Vec<Value>>>);

impl Trace {
    fn push(&self, row: Value) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(row);
    }
}

struct Provider(Trace, bool);

impl Model for Provider {
    fn stream(&self, _: ModelRequest) -> ModelStream {
        self.0.push(json!("open"));
        let (trace, hung) = (self.0.clone(), self.1);
        ModelStream::new(stream::iter([Err(Error::model("SERVER", "retry"))])).with_teardown(async move {
            trace.push(json!("close"));
            if hung {
                std::future::pending().await
            }
        })
    }
}

async fn check(hung: bool, expected: Vec<Value>) -> Test {
    let trace = Trace::default();
    let observer = trace.clone();
    let retry = RetryModel::new(Provider(trace.clone(), hung), policy())?
        .teardown_timeout(Duration::from_millis(12))?
        .on_retry(move |event| {
            observer.push(json!(["retry", event.attempt]));
            Ok(())
        });
    let metric = trace.clone();
    let request = ModelRequest::new("p", "m").on_provider_retry(move |event| {
        metric.push(json!({"nextAttemptNumber":event.next_attempt_number,
            "delayMs":event.delay.as_millis(),"failureCode":event.failure_code}));
    });
    let mut stream = retry.stream(request);
    let Some(Err(Error::Model { code, message, .. })) = stream.next().await else {
        return Err("missing terminal failure".into());
    };
    trace.push(json!([code, message]));
    assert!(stream.next().await.is_none());
    assert_eq!(*trace.0.lock().map_err(|_| "trace lock")?, expected);
    Ok(())
}

#[tokio::test]
async fn scheduling_waits_for_teardown_and_precedes_on_retry() -> Test {
    let cases: Cases = serde_json::from_str(include_str!("retry_scheduling.json"))?;
    let (normal, hung) = tokio::join!(check(false, cases.trace), check(true, cases.hung));
    normal?;
    hung
}

#[tokio::test]
async fn request_error_carries_the_runtime_logger() -> Test {
    use ai_agent_sdk::{
        Agent, RetryDecision, Runtime,
        observability::{BusOptions, LogLevel, MemoryObservationExporter, ObservationBus},
    };
    let sink = MemoryObservationExporter::default();
    let bus = ObservationBus::new(BusOptions::default(), sink.clone())?;
    let runtime = Runtime::builder()
        .logger(bus.logger())
        .model_provider("p", |_: ModelRequest| stream::iter([Err(Error::model("AUTH", "key"))]))
        .build()?;
    let agent = Agent::builder("check").model("p", "m").instructions("start").build()?;
    let mut session = runtime
        .session(&agent)
        .on_request_error(|input| async move {
            if let Some(logger) = input.logger {
                let _receipt = logger.log(LogLevel::Error, "request error");
            }
            RetryDecision::Fail
        })
        .open()?;
    assert!(session.run("go").await.is_err());
    bus.flush().await?;
    assert!(
        sink.events()?
            .iter()
            .any(|event| json!(event).to_string().contains("request error"))
    );
    runtime.close(Duration::from_secs(1)).await;
    bus.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn cancellation_interrupts_stalled_cleanup_without_scheduling() -> Test {
    let trace = Trace::default();
    let retry = RetryModel::new(Provider(trace.clone(), true), policy())?;
    let request = ModelRequest::new("p", "m");
    let cancel = request.cancel.clone();
    let mut stream = retry.stream(request);
    assert!(
        tokio::time::timeout(Duration::from_millis(20), stream.next())
            .await
            .is_err()
    );
    cancel.cancel("stop");
    let result = tokio::time::timeout(Duration::from_secs(1), stream.next()).await?;
    assert!(matches!(result, Some(Err(Error::Cancelled { reason })) if reason == "stop"));
    assert_eq!(
        *trace.0.lock().map_err(|_| "trace lock")?,
        [json!("open"), json!("close")]
    );
    Ok(())
}

#[tokio::test]
async fn session_telemetry_is_scoped_to_each_call() -> Test {
    use ai_agent_sdk::Agent;
    let trace = Trace::default();
    let retry = RetryModel::new(Provider(Trace::default(), false), policy())?;
    let observer = trace.clone();
    let mut session = Agent::builder("agent")
        .model("p", "m")
        .instructions("start")
        .build()?
        .session()
        .model_provider("p", retry)
        .on_provider_retry(move |event| observer.push(json!(event.next_attempt_number)))
        .open()?;
    for _ in 0..2 {
        assert!(session.run("go").await.is_err());
    }
    assert_eq!(
        *trace.0.lock().map_err(|_| "trace lock")?,
        [json!(2), json!(3), json!(2), json!(3)]
    );
    Ok(())
}

struct Visible(Trace);

impl Model for Visible {
    fn stream(&self, _: ModelRequest) -> ModelStream {
        let trace = self.0.clone();
        ModelStream::new(stream::iter([Ok(ai_agent_sdk::Chunk::delta(0, "visible"))])).with_teardown(async move {
            trace.push(json!("close"));
            std::future::pending().await
        })
    }
}

#[tokio::test]
async fn closing_committed_output_bounds_async_teardown() -> Test {
    let cases: Cases = serde_json::from_str(include_str!("retry_scheduling.json"))?;
    let trace = Trace::default();
    let retry = RetryModel::new(Visible(trace.clone()), policy())?.teardown_timeout(Duration::from_millis(12))?;
    let mut stream = retry.stream(ModelRequest::new("p", "m"));
    assert!(matches!(stream.next().await, Some(Ok(_))));
    let Err(Error::Model { code, message, .. }) = stream.close().await else {
        return Err("expected explicit close to time out".into());
    };
    trace.push(json!(code));
    trace.push(json!(message));
    assert_eq!(*trace.0.lock().map_err(|_| "trace lock")?, cases.closed);
    let mut exhausted = retry.stream(ModelRequest::new("p", "m"));
    assert!(matches!(exhausted.next().await, Some(Ok(_))));
    assert!(exhausted.next().await.is_none());
    exhausted.close().await?;
    assert_eq!(*trace.0.lock().map_err(|_| "trace lock")?, cases.closed);
    Ok(())
}
