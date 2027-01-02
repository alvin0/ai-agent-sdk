//! An application port records the original request before admitting a batch.
use ai_agent_sdk::{
    AccountingFuture, Agent, Chunk, EndReason, EndRunOperationInput, Error, Finish, History, HistoryWrite,
    ModelCallPolicyDecision, ModelCallReport, ModelRequest, RunAccountingPort, StartRunOperationInput, StepAction,
    TurnEndDecision, run_turn, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Default)]
struct Trace(Arc<Mutex<Vec<Value>>>);
impl Trace {
    fn note(&self, value: Value) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(value);
    }
    fn step<T>(&self, label: &str, value: T) -> std::future::Ready<T> {
        self.note(json!(label));
        std::future::ready(value)
    }
}

struct Port(Trace, String, Option<ModelCallReport>);

impl RunAccountingPort for Port {
    fn usage_stop(&self) -> Option<ModelCallPolicyDecision> {
        self.2.clone().map(|report| ModelCallPolicyDecision {
            report,
            usage_required: self.1 == "prior",
            usage_unavailable: self.1 == "priorUnavailable",
        })
    }
    fn model_invocation(&self) -> ai_agent_sdk::ModelInvocationContext {
        ai_agent_sdk::ModelInvocationContext {
            agent_id: Some("caller".into()),
            ..Default::default()
        }
    }
    fn run_id(&self) -> Option<&str> {
        Some("run")
    }
    fn trace_id(&self) -> Option<&str> {
        Some("11111111111111111111111111111111")
    }
    fn start_operation(&self, input: StartRunOperationInput) -> String {
        let name = match input {
            StartRunOperationInput::Turn { .. } => "turn",
            StartRunOperationInput::Hook { name } => name,
            StartRunOperationInput::Approval { .. } => "user-input",
            _ => "other",
        };
        self.0.note(json!(["start", name]));
        name.into()
    }
    fn end_operation(&self, id: String, input: EndRunOperationInput<'_>) {
        if id == "onTurnEnd" {
            assert!(input.error.is_none());
        }
        self.0.note(json!(["end", id, input.status]));
    }
    fn record_model_call(
        &self,
        report: ModelCallReport,
        request: ModelRequest,
    ) -> AccountingFuture<ModelCallPolicyDecision> {
        let mode = self.1.clone();
        let trace = self.0.clone();
        Box::pin(async move {
            tokio::task::yield_now().await;
            assert_eq!(report.run_id, "run");
            assert_eq!(
                request.invocation.as_ref().and_then(|call| call.agent_id.as_deref()),
                Some("caller")
            );
            trace.note(json!([
                "record",
                report.status,
                request.provider,
                request.model,
                request.messages.iter().count()
            ]));
            Ok(ModelCallPolicyDecision {
                report,
                usage_required: mode == "require",
                usage_unavailable: mode == "unavailable",
            })
        })
    }
}

fn provider(fail: bool) -> impl ai_agent_sdk::Model {
    let first = AtomicBool::new(true);
    move |_: ModelRequest| {
        let chunks = if fail {
            vec![Err(Error::model("SERVER", "bad"))]
        } else if first.swap(false, Ordering::SeqCst) {
            vec![
                Ok(Chunk::tool_call(0, "a", "t", json!({}))),
                Ok(Chunk::usage(5, 2)),
                Ok(Chunk::Finish(Finish::ToolCalls)),
            ]
        } else {
            vec![
                Ok(Chunk::text_start(0)),
                Ok(Chunk::delta(0, "done")),
                Ok(Chunk::text_end(0, "done")),
                Ok(Chunk::usage(5, 2)),
                Ok(Chunk::Finish(Finish::Stop)),
            ]
        };
        stream::iter(chunks)
    }
}

async fn exercise(mode: &str) -> Test<Value> {
    let out = Trace::default();
    let (step, check, batch, completion, end) = (out.clone(), out.clone(), out.clone(), out.clone(), out.clone());
    let mut history = History::new(Default::default())?;
    history.append(HistoryWrite::user("input", "hi"))?;
    let previous = if mode.starts_with("prior") {
        let mut seed = Agent::builder("a")
            .model("p", "test")
            .build()?
            .session()
            .model_provider("p", |_: ModelRequest| {
                stream::iter([Ok(Chunk::usage(5, 2)), Ok(Chunk::Finish(Finish::Stop))])
            })
            .open()?;
        let reply = seed.run("seed").await?;
        Some(reply.report.calls.first().ok_or("missing call")?.clone())
    } else {
        None
    };
    let session = Agent::builder("a")
        .model("p", "test")
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async { Ok(1) }))
        .build()?
        .session()
        .model_provider("p", provider(mode == "failure"))
        .accounting(Port(out.clone(), mode.into(), previous))
        .before_step(move |_| step.step("step", StepAction::Proceed))
        .checkpoint(move |_| check.step("checkpoint", Ok(())))
        .after_tool_batch(move |_| batch.step("batch", ()))
        .before_completion(move |_| completion.step("completion", TurnEndDecision::End))
        .on_turn_end(move |_| end.step("end", TurnEndDecision::End));
    let session = if mode == "approval" {
        use ai_agent_sdk::{ApprovalAnswer, ToolDecision, ToolInterceptor};
        let prompt = out.clone();
        session
            .interceptor(ToolInterceptor::default().before(|_| std::future::ready(ToolDecision::Ask("check".into()))))
            .approve(move |_| prompt.step("approve", ApprovalAnswer::Allow))
    } else {
        session
    };
    let (result, _) = run_turn(session, history)?.finish().await;
    let log = out.0.lock().map_err(|_| "log")?;
    Ok(match result {
        Ok(answer) => {
            let reason = match answer.reason {
                EndReason::Completed => "completed",
                EndReason::UsageUnavailable => "usage-unavailable",
                _ => return Err("unexpected reason".into()),
            };
            json!({"mode":mode,"log":*log,"reason":reason})
        }
        Err(Error::Model { code, .. }) => {
            json!({"mode":mode,"log":*log,"reason":"error","code":code})
        }
        Err(error) => return Err(error.into()),
    })
}

#[tokio::test]
async fn caller_accepts_a_bill_before_dispatching_the_next_batch() -> Test {
    let rows: Vec<Value> = serde_json::from_str(include_str!("bill_port.json"))?;
    assert_eq!(rows.len(), 7);
    for row in rows {
        let mode = row.get("mode").and_then(Value::as_str).ok_or("missing mode")?;
        assert_eq!(row, exercise(mode).await?);
    }
    Ok(())
}

struct Stalled {
    pending: Arc<tokio::sync::Notify>,
    released: Arc<AtomicBool>,
}

struct Lease(Arc<AtomicBool>);
impl Drop for Lease {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

impl RunAccountingPort for Stalled {
    fn start_operation(&self, _: StartRunOperationInput) -> String {
        String::from("one")
    }
    fn end_operation(&self, _: String, _: EndRunOperationInput<'_>) {}
    fn record_model_call(&self, _: ModelCallReport, _: ModelRequest) -> AccountingFuture<ModelCallPolicyDecision> {
        let started = self.pending.clone();
        let guard = Lease(self.released.clone());
        Box::pin(async move {
            let _guard = guard;
            started.notify_one();
            std::future::pending().await
        })
    }
}

#[tokio::test]
async fn abort_drops_only_the_pending_bill_and_keeps_the_provider_evidence() -> Test {
    use std::time::Duration;
    let pending = Arc::new(tokio::sync::Notify::new());
    let released = Arc::new(AtomicBool::new(false));
    let mut session = Agent::builder("a")
        .model("p", "test")
        .tool(tool("t", "t", json!({"type":"object"}), |_: Value, _| async { Ok(1) }))
        .build()?
        .session()
        .model_provider("p", provider(false))
        .accounting(Stalled {
            pending: pending.clone(),
            released: released.clone(),
        })
        .open()?;
    let cancel = ai_agent_sdk::Cancel::new();
    let future = session.run_with_cancel("hi", cancel.clone());
    let (result, ()) = tokio::time::timeout(Duration::from_secs(3), async {
        tokio::join!(future, async {
            pending.notified().await;
            cancel.cancel("stop");
        })
    })
    .await?;
    assert!(matches!(result, Err(Error::Cancelled { .. })));
    assert!(released.load(Ordering::Acquire));
    let report = session.last_report().ok_or("report")?;
    assert_eq!(report.calls.len(), 1);
    assert_eq!(report.usage.total_tokens, Some(7));
    assert_eq!(report.tool_calls, 0);
    Ok(())
}

#[tokio::test]
async fn an_estimator_gets_the_full_record_when_the_owner_also_accounts_for_it() -> Test {
    use ai_agent_sdk::{Usage, UsageEstimator, UsagePolicy};
    let trace = Trace::default();
    let witness = trace.clone();
    let estimator = UsageEstimator::new("local", move |input| {
        let seen = witness.clone();
        async move {
            let call: ModelCallReport = input.report;
            assert_eq!(input.request.model, "test");
            assert!(!call.span_id.is_empty() && !call.trace_id.is_empty());
            assert!(!call.authoritative);
            seen.note(json!(["estimate", call.run_id, call.status]));
            Ok(Usage::new(3, 2))
        }
    });
    let port = Arc::new(Port(trace.clone(), "normal".into(), None));
    let mut session = Agent::builder("a")
        .model("p", "test")
        .build()?
        .session()
        .shared_accounting(port.clone())
        .model_provider("p", |_: ModelRequest| {
            stream::iter([Ok(Chunk::text_end(0, "ok")), Ok(Chunk::Finish(Finish::Stop))])
        })
        .usage_policy(UsagePolicy::Estimate(estimator))
        .open()?;
    let reply = session.run("hello").await?;
    let bill = port.finalize(reply.report.clone(), reply.completed(), None).await?;
    assert!(Arc::ptr_eq(&reply.report, &bill));
    assert_eq!(bill.budget_tokens, Some(5));
    let log = trace.0.lock().map_err(|_| "log")?;
    assert!(log.contains(&json!(["estimate", "run", "success"])));
    assert_eq!(log.iter().filter(|row| row.get(0) == Some(&json!("record"))).count(), 1);
    Ok(())
}
