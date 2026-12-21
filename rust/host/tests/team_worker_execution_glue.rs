use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, Host, HostError, bridge::policy::Fault},
        team::{dispatch, worker},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, rc::Rc};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;
type Trace = Rc<RefCell<Vec<Value>>>;

#[tokio::test(flavor = "current_thread")]
async fn replays_worker_handoff_and_published_outcomes() -> TestResult {
    let records: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/team/managed-worker-glue.json"
    ))?;
    for record in records {
        let mode = record
            .get("mode")
            .and_then(Value::as_str)
            .ok_or("missing worker mode")?;
        let trace = Trace::default();
        let host = worker_host(mode, &trace)?;
        run_worker_task(&host, "start").await?;
        if mode != "handoff" {
            run_worker_task(&host, "follow").await?;
        }
        assert_eq!(record.get("trace"), Some(&json!(trace.take())));
    }
    Ok(())
}

async fn run_worker_task(host: &TokioHost, operation: &str) -> TestResult {
    worker::run(host, operation).await.map_err(|error| error.to_string())?;
    Ok(())
}

fn worker_host(mode: &str, trace: &Trace) -> TestResult<TokioHost> {
    let handoff = mode == "handoff";
    let complete = mode == "complete";
    let mut host = TokioHost::new()?;
    for (effect, entry) in [("notify", "notify"), ("settle", "settle"), ("release", "release")] {
        let trace = Rc::clone(trace);
        host = host.with_callback(effect, async move |_, _| {
            trace.borrow_mut().push(json!([entry]));
            Ok(Value::Null)
        });
    }
    let host = start_callbacks(host, trace, handoff);
    let host = host
        .with_callback("awaitRun", {
            let trace = Rc::clone(trace);
            async move |_, _| {
                trace.borrow_mut().push(json!(["run"]));
                Ok(Value::Null)
            }
        })
        .with_callback("deadline", async |_, _| Ok(json!(false)))
        .with_callback("failure", async move |_, _| {
            Ok(if complete { Value::Null } else { json!("offline") })
        })
        .with_callback("partial", async |_, _| Ok(json!(true)));
    Ok(host.with_callback("recordResponse", {
        let trace = Rc::clone(trace);
        async move |result, _| {
            let outcome = if result.get("completed") == Some(&json!(true)) {
                json!({ "kind": "completed", "text": "finding", "structured": { "refs": ["one"] } })
            } else {
                assert_eq!(result.get("partial"), Some(&json!(true)));
                json!({ "kind": "failed", "message": result.get("message"), "status": "failed", "text": "finding" })
            };
            trace.borrow_mut().push(json!(["outcome", "worker", outcome, true]));
            Ok(Value::Null)
        }
    }))
}

fn start_callbacks(host: TokioHost, trace: &Trace, handoff: bool) -> TokioHost {
    host.with_callback("deliverDependencies", {
        let trace = Rc::clone(trace);
        async move |_, _| {
            if handoff {
                trace.borrow_mut().push(json!(["send"]));
                return Err(HostError::Other("mailbox refused".to_owned()));
            }
            Ok(Value::Null)
        }
    })
    .with_callback("begin", {
        let trace = Rc::clone(trace);
        async move |_, _| {
            trace
                .borrow_mut()
                .extend([json!(["unhold"]), json!(["pending", "worker"]), json!(["track"])]);
            Ok(Value::Null)
        }
    })
    .with_callback("handoffFailed", {
        let trace = Rc::clone(trace);
        async move |message, _| {
            trace.borrow_mut().extend([
                json!(["unhold"]),
                json!(["pending", "worker"]),
                json!(["outcome", "worker", { "kind": "failed", "message": message }, false]),
            ]);
            Ok(Value::Null)
        }
    })
    .with_callback("errorMessage", async |_, _| Ok(json!("mailbox refused")))
    .with_callback("clearDependencies", async |_, _| Ok(Value::Null))
    .with_callback("reportable", async |_, _| Ok(json!(true)))
}

#[tokio::test(flavor = "current_thread")]
async fn replays_team_disposal_failure_from_ordered_host_outcomes() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/work-glue.json"))?;
    let trace = Rc::new(RefCell::new(Vec::new()));
    let host = TokioHost::new()?
        .with_callback("cancelMember", {
            let trace = Rc::clone(&trace);
            async move |name, signal| {
                assert!(!signal.is_aborted());
                trace.borrow_mut().extend([name.clone(), json!("same reason")]);
                (name == "remote")
                    .then(|| HostError::Other("cancel failed".into()))
                    .map_or(Ok(Value::Null), Err)
            }
        })
        .with_callback("clear", {
            let trace = Rc::clone(&trace);
            async move |_, _| {
                trace.borrow_mut().push(json!("clear"));
                Ok(Value::Null)
            }
        });
    let signal = AbortSignal::default();
    let results = [
        host.call("cancelMember", json!("local"), &signal).await,
        host.call("cancelMember", json!("remote"), &signal).await,
    ];
    host.call("clear", Value::Null, &signal).await?;
    let failure = dispatch("teamDisposalFailure", &json!(results.len()), &mut |name, index| {
        assert_eq!(name, "rejected");
        let index = index
            .as_u64()
            .and_then(|index| usize::try_from(index).ok())
            .ok_or_else(|| Fault::new("Error", "invalid disposal result index"))?;
        Ok(json!(results.get(index).is_some_and(Result::is_err)))
    })?;
    assert_eq!(failure, json!(1));
    assert_eq!(fixture.get("trace"), Some(&json!(trace.take())));
    Ok(())
}
