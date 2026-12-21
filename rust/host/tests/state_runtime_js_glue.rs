use ai_agent_sdk::{
    TokioHost,
    core::{
        accounting::{
            UsageCounters,
            policy::{TerminalDelivery, terminal_delivery},
        },
        attempts::{AttemptCoverage, ModelAttemptSequence, supplemented_attempt_coverage, terminal_attempt_coverage},
        io::{AbortSignal, Host, HostError, Value},
        routing::{FailoverClassification, FailoverRoutes, classify_failure},
        runtime::{Discovery, cooldown, discover, policy::call_first_output_ms},
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, io, rc::Rc};

#[tokio::test(flavor = "current_thread")]
async fn replays_attempt_admission_and_usage() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/runtime/model-call-attempts.json"
    ))?;
    for row in rows {
        let scenario = row
            .get("scenario")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("missing attempt scenario"))?;
        let signal = AbortSignal::default();
        let mut sequence = ModelAttemptSequence::default();
        let reserved = sequence.reserve();
        let scenario = scenario.to_owned();
        let which = scenario.clone();
        let host = TokioHost::new()?.with_callback("checkpoint", async move |_, _| match which.as_str() {
            "accepted" => Ok(json!({ "status": "accepted", "durable": true })),
            "refused" => Ok(json!({ "status": "rejected", "durable": false })),
            _ => Err(HostError::Callback(json!({ "message": "fixture exporter failure" }))),
        });
        let checkpoint = host.call("checkpoint", Value::Null, &signal).await;
        let recorded_attempts = row
            .get("attempts")
            .and_then(Value::as_array)
            .ok_or_else(|| io::Error::other("missing attempts"))?;
        let admitted = match checkpoint {
            Ok(receipt) => {
                terminal_delivery(
                    receipt.get("status").and_then(Value::as_str) == Some("accepted"),
                    receipt.get("durable").and_then(Value::as_bool) == Some(true),
                    true,
                ) == TerminalDelivery::Accepted
            }
            Err(HostError::Callback(cause)) => {
                assert_eq!(
                    cause.get("message"),
                    row.pointer("/report/delivery/lastFailure/message")
                );
                false
            }
            Err(error) => return Err(error.into()),
        };
        assert_eq!(recorded_attempts.len(), usize::from(admitted), "{scenario}");
        let Some(attempt) = recorded_attempts.first() else {
            continue;
        };
        assert_eq!(attempt.get("attemptNumber").and_then(Value::as_f64), Some(reserved));
        assert_eq!(sequence.usage_target(0.0, 0.0), reserved);
        assert_attempt_usage(attempt);
    }
    Ok(())
}

fn assert_attempt_usage(attempt: &Value) {
    let terminal = UsageCounters {
        input_tokens: Some(4.0),
        ..UsageCounters::default()
    }
    .validate(true);
    let coverage = terminal_attempt_coverage(false, terminal.complete, terminal.counters.input_tokens.is_some());
    assert_eq!(coverage, AttemptCoverage::Partial);
    let merged = UsageCounters {
        output_tokens: Some(2.0),
        ..terminal.counters
    }
    .validate(true);
    let code = supplemented_attempt_coverage(f64::from(coverage as u32), false, merged.complete);
    assert_eq!(code, f64::from(AttemptCoverage::Partial as u32));
    assert_eq!(attempt.get("coverage").and_then(Value::as_str), Some("partial"));
    for (key, value) in [
        ("inputTokens", merged.counters.input_tokens),
        ("outputTokens", merged.counters.output_tokens),
        ("totalTokens", merged.counters.total_tokens),
    ] {
        assert_eq!(
            attempt.pointer(&format!("/reported/{key}")).and_then(Value::as_f64),
            value
        );
    }
    assert_eq!(
        attempt.get("firstOutputMs").and_then(Value::as_f64),
        Some(call_first_output_ms(100.0, 107.0, 12.0))
    );
}

type Effects = Rc<RefCell<Vec<Value>>>;
type Routes = Rc<RefCell<FailoverRoutes>>;

#[derive(Clone, Copy)]
enum Operation {
    List,
    Prepare,
    Reject,
}

fn host(operation: Operation, effects: &Effects, routes: &Routes) -> Result<TokioHost, Box<dyn Error>> {
    let reads = Rc::clone(effects);
    let switches = Rc::clone(effects);
    let routes = Rc::clone(routes);
    Ok(TokioHost::new()?
        .with_callback("member", async move |value, _| {
            let primary = value == json!(0);
            let (id, provider, model) = if primary {
                ("primary", "a", "requested")
            } else {
                ("backup", "b", "backup-model")
            };
            if matches!(operation, Operation::List) {
                reads.borrow_mut().push(json!(["list", id, provider]));
                return Ok(if primary { Value::Null } else { json!(true) });
            }
            reads.borrow_mut().push(json!(["prepare", id, provider, model]));
            if primary {
                Err(HostError::Callback(json!({ "code": "AUTH", "handle": 1 })))
            } else {
                Ok(json!(true))
            }
        })
        .with_callback("aborted", async |_, _| Ok(json!(false)))
        .with_callback("eligible", async move |_, _| {
            Ok(json!(
                !matches!(operation, Operation::Reject)
                    && classify_failure("AUTH") != FailoverClassification::Ineligible
            ))
        })
        .with_callback("trip", async move |payload, _| {
            assert_eq!(payload, json!({ "member": 0, "tried": [0] }));
            let delay = routes.borrow_mut().trip(0, 0.0, cooldown("AUTH", f64::NAN));
            let delay = serde_json::from_str::<Value>(&delay.to_string())
                .map_err(|error| HostError::Other(error.to_string()))?;
            switches
                .borrow_mut()
                .push(json!(["switch", "primary", "backup", "AUTH", delay]));
            Ok(Value::Null)
        }))
}

#[tokio::test(flavor = "current_thread")]
async fn replays_failover_discovery_and_cooldown() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/runtime/failover-js-glue.json"
    ))?;
    let effects = Effects::default();
    let routes = Rc::new(RefCell::new(FailoverRoutes::new(2)));
    let signal = AbortSignal::default();
    for (operation, discovery) in [
        (Operation::List, Discovery::List),
        (Operation::Prepare, Discovery::Prepare),
        (Operation::List, Discovery::List),
    ] {
        let order = routes.borrow().order(0.0);
        let host = host(operation, &effects, &routes)?;
        assert_eq!(discover(&host, &signal, discovery, order).await, Ok(json!(true)));
    }
    let rejected = host(Operation::Reject, &effects, &routes)?;
    let error = discover(&rejected, &signal, Discovery::Prepare, vec![0]).await;
    assert_eq!(error, Err(json!({ "code": "AUTH", "handle": 1 })));
    let expected = fixture
        .get("effects")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("missing failover effects"))?;
    let discovery_effects: Vec<_> = expected
        .iter()
        .filter(|event| {
            matches!(
                event.get(0).and_then(Value::as_str),
                Some("list" | "prepare" | "switch")
            )
        })
        .cloned()
        .collect();
    assert_eq!(*effects.borrow(), discovery_effects);
    Ok(())
}
