//! Shared interactive and persistent broker scenarios. No model credentials or network.
use ai_agent_sdk::{
    Agent, Approval, ApprovalBroker, ApprovalDecision, ApprovalStateStore, Chunk, Error, Finish,
    InteractiveApprovalBroker, ModelRequest, StoreFuture, ToolDecision, tool,
};
use futures_util::stream;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Log = Arc<Mutex<Vec<Value>>>;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn record(log: &Log, item: Value) {
    if let Ok(mut rows) = log.lock() {
        rows.push(item);
    }
}

fn name(decision: ApprovalDecision) -> &'static str {
    match decision {
        ApprovalDecision::Allow => "allow",
        ApprovalDecision::Deny => "deny",
        ApprovalDecision::Abort => "abort",
    }
}

struct Store {
    log: Log,
    kind: &'static str,
}

impl ApprovalStateStore for Store {
    fn save_pending(&self, input: Arc<Approval>) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            record(&self.log, json!(["pending", input.call.tool_name, input.reason]));
            if self.kind == "error-pending" {
                return Err(Error::host("pending failed"));
            }
            Ok(())
        })
    }

    fn save_decision(&self, input: Arc<Approval>, answer: ApprovalDecision) -> StoreFuture<'_, ()> {
        Box::pin(async move {
            record(&self.log, json!(["saved", input.call.context.call_id, name(answer)]));
            if self.kind == "error-decision" {
                return Err(Error::host("decision failed"));
            }
            Ok(())
        })
    }
}

fn observe(kind: &str, broker: &InteractiveApprovalBroker, input: &Approval, log: &Log) {
    let call = &input.call;
    let ctx = &call.context;
    record(
        log,
        json!([
            "issue",
            ctx.call_id,
            input.provider_call_id(),
            call.tool_name,
            call.args,
            input.reason,
            ctx.turn,
            ctx.step,
            input.run_id.is_some(),
            input.conversation_id.is_some(),
            input.id != ctx.call_id,
            broker.pending().len()
        ]),
    );
    match kind {
        "run" => broker.abort_run(input.run_id.as_deref().unwrap_or_default()),
        "session" => broker.abort_session(input.conversation_id.as_deref().unwrap_or_default()),
        "all" => broker.abort_all(),
        "allow" | "deny" | "error-decision" => {
            let answer = if kind == "deny" {
                ApprovalDecision::Deny
            } else {
                ApprovalDecision::Allow
            };
            record(
                log,
                json!([
                    "answer",
                    broker.resolve(&input.id, answer),
                    broker.resolve(&input.id, ApprovalDecision::Deny)
                ]),
            );
        }
        _ => {}
    }
}

fn respond(request: ModelRequest, log: &Log) -> Vec<Chunk> {
    let mut initial = true;
    for block in request
        .messages
        .iter()
        .flat_map(|m| m.content.iter())
        .filter(|b| b.kind == "tool-result")
    {
        record(log, json!(block));
        initial = false;
    }
    if initial {
        vec![
            Chunk::tool_call(0, "c", "t", json!({"n":1})),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::ToolCalls),
        ]
    } else {
        vec![
            Chunk::text_end(0, "ok"),
            Chunk::usage(5, 2),
            Chunk::Finish(Finish::Stop),
        ]
    }
}

async fn scenario(kind: &'static str) -> Test<Value> {
    let broker = InteractiveApprovalBroker::with_max_pending(1)?;
    let log = Log::default();
    let results = Log::default();
    let events = log.clone();
    let _listen = broker.on_request(move |b, v| observe(kind, b, v, &events));
    let inner = if kind == "fixed" {
        ApprovalBroker::fixed(ApprovalDecision::Allow)
    } else {
        broker.clone().into()
    };
    let approval = inner.with_persistence(Store { kind, log: log.clone() });
    let body = log.clone();
    let seen = results.clone();
    let function = tool("t", "t", json!({"type":"object"}), move |_: Value, _| {
        record(&body, json!(["ran"]));
        std::future::ready(Ok(7))
    });
    let mut session = Agent::builder("a")
        .model("p", "test")
        .instructions("x")
        .tool(function)
        .build()?
        .session()
        .before_tool(|_| async { ToolDecision::Ask("access".into()) })
        .approvals(approval)
        .model_provider("p", move |request: ModelRequest| {
            stream::iter(respond(request, &seen).into_iter().map(Ok))
        })
        .open()?;
    let outcome = match session.run("hi").await {
        Ok(reply) => json!(reply.text),
        Err(Error::Tool { code, message }) => json!([code, message]),
        Err(error) => return Err(error.into()),
    };
    Ok(json!({"kind":kind,"log":*log.lock().map_err(|_|"log")?,
        "results":*results.lock().map_err(|_|"results")?,
        "pending":broker.pending().len(),"outcome":outcome}))
}

#[tokio::test]
async fn broker_installs_waiter_before_journaling_and_drops_failed_requests() -> Test {
    let expected: Vec<Value> = serde_json::from_str(include_str!("approval_journal.json"))?;
    for kind in [
        "allow",
        "deny",
        "fixed",
        "run",
        "session",
        "all",
        "error-pending",
        "error-decision",
    ] {
        let row = expected
            .iter()
            .find(|v| v.get("kind") == Some(&json!(kind)))
            .ok_or("case")?;
        assert_eq!(&scenario(kind).await?, row, "{kind}");
    }
    Ok(())
}

fn issue(cancel: ai_agent_sdk::Cancel) -> Result<ai_agent_sdk::ApprovalRequest, Error> {
    let context = ai_agent_sdk::ToolContext::new("same", 3, 4, cancel);
    let call = ai_agent_sdk::ToolReview {
        tool_name: "edit".into(),
        args: json!({"id":2}),
        context,
    };
    Ok(ai_agent_sdk::ApprovalRequest::new(call)?.reason("check"))
}

async fn withdraw(
    broker: &ApprovalBroker,
    interactive: &InteractiveApprovalBroker,
) -> Test<(usize, bool, ApprovalDecision, ApprovalDecision)> {
    let cancel = ai_agent_sdk::Cancel::new();
    let waiting = issue(cancel.clone())?;
    let id = waiting.id().to_owned();
    let withdrawn = broker.request(waiting);
    cancel.cancel("no longer needed");
    let remaining = interactive.pending().len();
    let late = interactive.resolve(&id, ApprovalDecision::Allow);
    let fresh = issue(ai_agent_sdk::Cancel::new())?;
    let key = fresh.id().to_owned();
    let admitted = broker.request(fresh);
    assert!(interactive.resolve(&key, ApprovalDecision::Deny));
    Ok((remaining, late, withdrawn.await?, admitted.await?))
}

#[tokio::test]
async fn issue_outside_a_session_and_consume_exactly_one_decision() -> Result<(), Box<dyn std::error::Error>> {
    use ai_agent_sdk::Cancel;
    let interactive = InteractiveApprovalBroker::with_max_pending(1)?;
    let broker = ApprovalBroker::from(interactive.clone());
    let first = issue(Cancel::new())?;
    let other = issue(Cancel::new())?;
    let id = first.id().to_owned();
    let distinct = other.id() != id;
    let answer = broker.request(first);
    let replay = broker
        .request(other)
        .await
        .err()
        .ok_or("expected capacity error")?
        .to_string();
    let cancel = Cancel::new();
    cancel.cancel("cancelled");
    let cancelled = broker.request(issue(cancel)?).await?;
    let pending = interactive
        .pending()
        .into_iter()
        .map(|item| {
            json!([
                item.provider_call_id(),
                item.call.tool_name,
                item.call.args,
                item.call.context.turn,
                item.call.context.step
            ])
        })
        .collect::<Vec<_>>();
    let wrong = interactive.resolve("same", ApprovalDecision::Deny);
    let accepted = interactive.resolve(&id, ApprovalDecision::Allow);
    let again = interactive.resolve(&id, ApprovalDecision::Deny);
    let fixed = ApprovalBroker::fixed(ApprovalDecision::Deny)
        .request(issue(Cancel::new())?)
        .await?;
    let (remaining, late, withdrawn, admitted) = withdraw(&broker, &interactive).await?;
    let invalid = InteractiveApprovalBroker::with_max_pending(0)
        .err()
        .ok_or("expected error")?;
    let value = json!({"kind":"direct","invalidLimit":invalid.to_string(),
        "withdrawn":name(withdrawn),"late":late,"admitted":name(admitted),"pending":pending,"distinct":distinct,"replay":replay,
        "cancelled":name(cancelled),"wrong":wrong,"accepted":accepted,"again":again,
        "answer":name(answer.await?),"fixed":name(fixed),"remaining":remaining});
    let rows: Vec<Value> = serde_json::from_str(include_str!("approval_journal.json"))?;
    assert_eq!(rows.last(), Some(&value));
    let waiting = broker.request(issue(Cancel::new())?);
    assert_eq!(interactive.pending().len(), 1);
    drop(waiting);
    assert!(interactive.pending().is_empty());
    Ok(())
}

#[tokio::test]
async fn wrap_an_application_broker_and_record_its_decision() -> Test {
    let log = Log::default();
    let seen = log.clone();
    let broker = ApprovalBroker::new(move |req| {
        record(&seen, json!(["issue", req.call.tool_name]));
        async move {
            assert_eq!(req.reason.as_deref(), Some("check"));
            Ok(ApprovalDecision::Deny)
        }
    })
    .with_persistence(Store {
        kind: "custom",
        log: log.clone(),
    });
    let result = broker.request(issue(ai_agent_sdk::Cancel::new())?).await?;
    assert_eq!(result, ApprovalDecision::Deny);
    assert_eq!(
        *log.lock().map_err(|_| "log")?,
        vec![
            json!(["issue", "edit"]),
            json!(["pending", "edit", "check"]),
            json!(["saved", "same", "deny"])
        ]
    );
    Ok(())
}
