//! A tool body is owned by its run. Provider streams can additionally return asynchronous cleanup.
use ai_agent_sdk::{Agent, Cancel, Chunk, Error, Event, Finish, Limits, Model, ModelRequest, ModelStream, tool};
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use std::{
    future::pending,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::time::{sleep, timeout};

type Test = Result<(), Box<dyn std::error::Error>>;
const OUTER: Duration = Duration::from_secs(3);

struct Lease {
    control: Cancel,
    mode: String,
    done: Arc<AtomicBool>,
}

impl Model for Lease {
    fn stream(&self, _: ModelRequest) -> ModelStream {
        let limit = self.mode.starts_with("limit");
        let stuck = self.mode.ends_with("stuck");
        if self.mode.starts_with("cancel") {
            self.control.cancel("external");
        }
        let released = self.done.clone();
        let visible = [Ok(Chunk::text_start(0)), Ok(Chunk::delta(0, "done"))];
        let values = if limit {
            visible.into_iter().collect()
        } else {
            Vec::new()
        };
        ModelStream::new(stream::iter(values).chain(stream::pending())).with_teardown(async move {
            if stuck {
                pending::<()>().await;
            }
            sleep(Duration::from_millis(5)).await;
            released.store(true, Ordering::SeqCst);
        })
    }
}

async fn model(case: &Value) -> Test {
    let mode = case.get("mode").and_then(Value::as_str).ok_or("missing recording")?;
    let done = Arc::new(AtomicBool::new(false));
    let cancel = Cancel::new();
    let lease = Lease {
        control: cancel.clone(),
        mode: mode.into(),
        done: done.clone(),
    };
    let mut session = Agent::builder("a")
        .model("p", "test")
        .instructions("go")
        .build()?
        .session()
        .limits(Limits {
            model_idle: (!mode.starts_with("total")).then_some(Duration::from_millis(100)),
            model_timeout: mode.starts_with("total").then_some(Duration::from_millis(100)),
            teardown_timeout: Some(Duration::from_millis(80)),
            model_stream_events: (mode == "limit").then_some(1),
            ..Default::default()
        })
        .model_provider("p", lease)
        .open()?;
    let result = timeout(OUTER, session.run_with_cancel("one", cancel)).await?;
    assert_eq!(
        case.get("released"),
        Some(&json!(done.load(Ordering::SeqCst))),
        "{mode}"
    );
    let report = session.last_report().ok_or("missing report")?;
    assert_eq!(case.get("codes"), Some(&json!(report.error_codes)), "{mode} {result:?}");
    let status = match &result {
        Err(Error::Cancelled { .. }) => "aborted",
        Err(_) => "error",
        Ok(_) => "success",
    };
    assert_eq!(case.get("status"), Some(&json!(status)), "{mode}");
    if mode == "timeout-stuck" {
        assert!(matches!(result,Err(Error::Model{code,..}) if code=="MODEL_TEARDOWN_TIMEOUT"));
    }
    Ok(())
}

#[tokio::test]
async fn closes_provider_before_reporting_cancellation_timeout_or_stop() -> Test {
    let data: Value = serde_json::from_str(include_str!("run_cleanup.json"))?;
    let cases = data.get("rows").and_then(Value::as_array).ok_or("missing rows")?;
    assert_eq!(cases.len(), 8);
    for case in cases {
        model(case).await?;
    }
    Ok(())
}

struct Guard(Arc<AtomicBool>);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

async fn blocked_tool(abort: bool) -> Test {
    let done = Arc::new(AtomicBool::new(false));
    let owned = done.clone();
    let cancel = Cancel::new();
    let control = cancel.clone();
    let wait = tool("t", "t", json!({"type":"object"}), move |_: Value, _| {
        let held = Guard(owned.clone());
        let control = control.clone();
        async move {
            let _held = held;
            if abort {
                control.cancel("external");
            }
            pending::<Result<Value, Error>>().await
        }
    });
    let first = AtomicBool::new(true);
    let mut session = Agent::builder("a")
        .model("p", "m")
        .tool(wait)
        .build()?
        .session()
        .limits(Limits {
            tool_duration: Some(Duration::from_millis(100)),
            ..Default::default()
        })
        .model_provider("p", move |_: ModelRequest| {
            let items = if first.swap(false, Ordering::SeqCst) {
                vec![
                    Chunk::tool_call(0, "a", "t", json!({})),
                    Chunk::Finish(Finish::ToolCalls),
                ]
            } else {
                vec![Chunk::text_end(0, "ok"), Chunk::Finish(Finish::Stop)]
            };
            stream::iter(items.into_iter().map(Ok))
        })
        .open()?;
    let mut reader = session.stream("hi").with_cancel(cancel);
    let mut code = None;
    while let Some(Ok(event)) = reader.next().await {
        if let Event::ToolResult { result, .. } = event {
            assert!(done.load(Ordering::SeqCst));
            code = result.failure().map(|(code, _)| code.to_owned());
        }
    }
    let result = reader.finish().await;
    assert!(done.load(Ordering::SeqCst));
    if abort {
        assert!(matches!(result, Err(Error::Cancelled { .. })));
    } else {
        let data: Value = serde_json::from_str(include_str!("run_cleanup.json"))?;
        assert!(code.is_some());
        assert_eq!(data.get("tool"), Some(&json!(code)));
    }
    Ok(())
}

#[tokio::test]
async fn drops_tool_guard_before_deadline_result() -> Test {
    timeout(OUTER, blocked_tool(false)).await?
}

#[tokio::test]
async fn drops_tool_guard_before_cancelled_run_result() -> Test {
    timeout(OUTER, blocked_tool(true)).await?
}
