//! The stored binding is checked before any run and the destination follows the conversation.
use ai_agent_sdk::{
    Agent, Chunk, Error, Finish, MemoryBinding, MemoryCommitResult, MemoryRequirement, MemoryScope, ModelRequest,
    Session, SessionBuilder, SessionSnapshot, define_memory_store, model_stream,
    observability::{CaptureReceipt, CaptureStatus, ObservationBoundary, validate_capture_receipt},
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Calls = Arc<Mutex<Vec<Value>>>;

fn field<'a>(row: &'a Value, key: &str) -> Test<&'a Value> {
    row.get(key).ok_or_else(|| format!("missing {key}").into())
}

fn fixture() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("store_scope.json"))?)
}

fn binding(scope: MemoryScope, id: &str, calls: Calls) -> Test<MemoryBinding> {
    let loads = calls.clone();
    let store = define_memory_store(
        "db",
        move |key, options| {
            let loads = loads.clone();
            async move {
                let mut rows = loads.lock().map_err(|_| Error::host("load"))?;
                options.log(ai_agent_sdk::observability::LogLevel::Info, "loading memory")?;
                rows.push(json!(["load", key, options.signal.reason().is_some()]));
                Ok(None)
            }
        },
        move |input, options| {
            let calls = calls.clone();
            async move {
                let mut rows = calls.lock().map_err(|_| Error::host("commit"))?;
                rows.push(json!([
                    "commit",
                    input.key,
                    input.expected_revision,
                    options.signal.reason().is_some(),
                    input.snapshot.version()
                ]));
                Ok(MemoryCommitResult {
                    revision: "rev".to_owned(),
                })
            }
        },
    )?;
    Ok(MemoryBinding::new(store, id, scope, MemoryRequirement::Required)?)
}

fn session(agent: &Agent) -> SessionBuilder {
    agent
        .session()
        .model_provider("p", |_: ModelRequest| model_stream([Chunk::Finish(Finish::Stop)]))
}

fn check_error(result: Result<Session, Error>, expected: &Value) -> Test {
    let Err(Error::MemoryBinding(code)) = result else {
        return Err("expected binding error".into());
    };
    assert_eq!(json!([code.code(), code.message()]), *expected);
    Ok(())
}

async fn run(scope: MemoryScope, expected: &Value) -> Test {
    let calls = Calls::default();
    let store = binding(scope.clone(), "saved", calls.clone())?;
    assert_eq!(&store.store.id(), field(expected, "id")?);
    assert_eq!(&store.store.kind(), field(expected, "kind")?);
    assert_eq!(&store.store.api_version(), field(expected, "version")?);
    let agent = Agent::builder("a").model("p", "test").instructions("x").build()?;
    let open = || session(&agent).memory_binding(store.clone());
    let mut first = open().conversation_id("id").open()?;
    first.run("go").await?;
    let saved: SessionSnapshot = serde_json::from_value(serde_json::to_value(first.snapshot()?)?)?;
    assert_eq!(&json!(saved.memory_binding_id()), field(expected, "binding")?);
    let mut resumed = open().restore(saved.clone())?;
    resumed.run("continue").await?;
    resumed.close().await?;
    check_error(session(&agent).restore(saved.clone()), field(expected, "missing")?)?;
    let other = binding(scope, "other", calls.clone())?;
    check_error(
        session(&agent).memory_binding(other).restore(saved),
        field(expected, "mismatch")?,
    )?;
    first.reset().await?;
    let fresh = first.conversation_id().ok_or("no fresh conversation")?.to_owned();
    assert_eq!(&json!(fresh != "id"), field(expected, "changed")?);
    first.run("again").await?;
    first.close().await?;
    let actual = serde_json::to_string(&*calls.lock().map_err(|_| "calls")?)?.replace(&fresh, "<fresh>");
    assert_eq!(&serde_json::from_str::<Value>(&actual)?, field(expected, "calls")?);
    Ok(())
}

#[tokio::test]
async fn store_keys_rebind_on_reset_and_saved_owners_are_checked_before_loading() -> Test {
    let saved = fixture()?;
    run(MemoryScope::shared("team"), field(&saved, "fixed")?).await?;
    run(MemoryScope::conversation("work"), field(&saved, "conversation")?).await
}

#[test]
fn validated_receipts_cover_disabled_and_rejected_capture() -> Test {
    let disabled = || CaptureReceipt {
        event_id: "e".into(),
        status: CaptureStatus::Disabled,
        durable: false,
        boundary: ObservationBoundary::None,
        reason: None,
    };
    let result = |receipt| match validate_capture_receipt(receipt, "e") {
        Ok(receipt) => json!(receipt),
        Err(error) => json!([null, error.to_string()]),
    };
    let outcomes = [
        result(disabled()),
        result(CaptureReceipt {
            durable: true,
            ..disabled()
        }),
        result(CaptureReceipt {
            event_id: "other".into(),
            ..disabled()
        }),
        result(CaptureReceipt {
            status: CaptureStatus::Rejected,
            reason: Some("capacity".into()),
            ..disabled()
        }),
    ];
    assert_eq!(&json!(outcomes), field(&fixture()?, "receipts")?);
    Ok(())
}

#[tokio::test]
async fn timed_out_load_signals_the_callback_and_never_commits() -> Test {
    use std::{
        sync::atomic::{AtomicBool, Ordering},
        time::Duration,
    };
    for (name, requirement) in [
        ("required", MemoryRequirement::Required),
        ("soft", MemoryRequirement::BestEffort),
    ] {
        let committed = Arc::new(AtomicBool::new(false));
        let writes = committed.clone();
        let signal = Arc::new(std::sync::OnceLock::new());
        let sent = signal.clone();
        let store = define_memory_store(
            "db",
            move |_, options| {
                let _ = sent.set(options.signal);
                std::future::pending()
            },
            move |_, _| {
                writes.store(true, Ordering::SeqCst);
                std::future::ready(Err(Error::host("commit after failed load")))
            },
        )?;
        let destination = MemoryBinding::new(store, "saved", MemoryScope::conversation("work"), requirement)?
            .timeout(Duration::from_millis(20))?;
        let agent = Agent::builder("a")
            .model("p", "test")
            .instructions("x")
            .memory_binding(destination)
            .build()?;
        let mut first = session(&agent.to_builder().build()?).open()?;
        let failed = tokio::time::timeout(Duration::from_secs(2), first.run("go"))
            .await?
            .is_err();
        let aborted = signal.get().ok_or("no load")?.reason().is_some();
        assert_eq!(
            &json!({"failed":failed,"aborted":aborted,"committed":committed.load(Ordering::SeqCst)}),
            field(&fixture()?, name)?
        );
    }
    Ok(())
}
