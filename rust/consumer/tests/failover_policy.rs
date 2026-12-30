//! Comparison of failure, clock and observer order across calls to one failover route.
use ai_agent_sdk::{Agent, Chunk, Error, Finish, ModelRequest, Runtime, runtime::FailoverPolicy};
use futures_util::stream;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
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
        self.0.lock().unwrap_or_else(|error| error.into_inner()).push(event);
    }
}

fn code(error: &Error) -> &str {
    match error {
        Error::Model { code, .. } => code,
        _ => "unexpected",
    }
}

fn policy(mode: &str, trace: &Trace, now: Arc<AtomicU64>) -> FailoverPolicy {
    let mode = mode.to_owned();
    let broken_delay = mode == "clock";
    let (clock, predicate, cooldown, event) = (trace.clone(), trace.clone(), trace.clone(), trace.clone());
    FailoverPolicy::new()
        .member_ids(["primary", "fallback"])
        .now(move || {
            let now = now.load(Ordering::SeqCst);
            clock.push(json!({"now":now}));
            Duration::from_millis(now)
        })
        .should_failover(move |error| {
            predicate.push(json!({"consider":code(error)}));
            if mode == "broken" {
                return Err("failed predicate".into());
            }
            Ok(mode != "deny" && (mode != "skip" || code(error) != "AUTH"))
        })
        .cooldown(move |error| {
            cooldown.push(json!({"cooldown":code(error)}));
            if broken_delay {
                return Err("failed delay".into());
            }
            Ok(Duration::from_millis(25))
        })
        .on_failover(move |switch| {
            event.push(json!({
                "provider":switch.provider,"from":switch.from,"to":switch.to,
                "code":code(switch.failure),"cooldownMs":switch.cooldown.as_millis(),
            }));
            Err("failed notification".into())
        })
}

async fn run(case: Scenario) -> Test {
    let trace = Trace::default();
    let now = Arc::new(AtomicU64::new(0));
    let fail_secondary = matches!(case.mode.as_str(), "skip" | "exhaust");
    let adapter = || {
        let sent = trace.clone();
        move |request: ModelRequest| {
            sent.push(json!({"sent":request.provider,"model":request.model}));
            let result = if request.provider == "first" {
                Err(Error::model("INVALID_REQUEST", "invalid"))
            } else if fail_secondary {
                Err(Error::model("AUTH", "bad key"))
            } else {
                Ok(Chunk::Finish(Finish::Stop))
            };
            stream::iter([result])
        }
    };
    let registry = ai_agent_sdk::runtime::ModelRegistry::new();
    let mut fallback = registry.register(["spare"], adapter())?;
    let runtime = Runtime::builder()
        .model_provider("first", adapter())
        .model_registry(registry)
        .failover_with(
            "pool",
            [("first", "a"), ("spare", "b")],
            policy(&case.mode, &trace, now.clone()),
        )
        .build()?;
    // Candidate resolution is a snapshot. Unpublishing a route cannot split
    // a group already built from it.
    fallback.dispose()?;
    let agent = Agent::builder("helper").model("pool", "auto").build()?;
    for tick in [0, 24, 25] {
        now.store(tick, Ordering::SeqCst);
        let result = runtime.session(&agent).open()?.run("hello").await;
        trace.push(match result {
            Ok(_) => json!("finish"),
            Err(error) => json!({"error":code(&error)}),
        })
    }
    runtime.close(Duration::from_secs(1)).await;
    assert_eq!(*trace.0.lock().map_err(|_| "trace")?, case.trace, "{}", case.mode);
    Ok(())
}

#[tokio::test]
async fn callbacks_and_cooldown_match_typescript() -> Test {
    let cases: Vec<Scenario> = serde_json::from_value(
        serde_json::from_str::<Value>(include_str!("routing.json"))?
            .get("policy")
            .cloned()
            .ok_or("missing policy fixture")?,
    )?;
    assert_eq!(cases.len(), 6);
    for case in cases {
        run(case).await?;
    }
    Ok(())
}

#[tokio::test]
async fn configured_groups_require_distinct_ids() -> Test {
    let shared = |_: ModelRequest| stream::iter([Ok(Chunk::Finish(Finish::Stop))]);
    let create = |policy: FailoverPolicy| {
        Runtime::builder()
            .model_provider("same", shared)
            .failover_with("pool", [("same", "one"), ("same", "two")], policy)
            .build()
    };
    for policy in [FailoverPolicy::new(), FailoverPolicy::new().member_ids(["a", "a"])] {
        let Err(Error::Config { message }) = create(policy) else {
            return Err("expected configuration error".into());
        };
        assert_eq!(
            message,
            "withFailover members need distinct ids (set `id` for members sharing a provider)"
        );
    }
    let runtime = create(FailoverPolicy::new().member_ids(["a", "b"]))?;
    runtime.close(Duration::ZERO).await;
    Ok(())
}
