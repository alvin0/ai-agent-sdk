use std::{cell::RefCell, error::Error, io, rc::Rc};

use ai_agent_sdk::TokioHost;
use ai_agent_sdk::core::{
    composition::{
        Attempt, dispatch,
        observation_port::{self, Admission, Checkpoint},
        run_checkpoint,
    },
    io::{AbortSignal, HostError},
};
use serde_json::{Value, json};

fn fault(error: Value) -> io::Error {
    io::Error::other(error.to_string())
}

fn receipt(result: Checkpoint, boundary: &str) -> io::Result<Value> {
    let receipt = result
        .receipt(false, boundary != "none")
        .ok_or_else(|| io::Error::other("Pending receipt"))?;
    let mut result = json!({"status": receipt.status, "durable": receipt.durable, "boundary": boundary});
    if let (Some(reason), Some(fields)) = (receipt.reason, result.as_object_mut()) {
        fields.insert("reason".into(), json!(reason));
    }
    Ok(result)
}

#[tokio::test(flavor = "current_thread")]
async fn observation_port_replays_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/observation-port.json"
    ))?;
    let mut calls = vec![];
    let mut events = vec![];
    let rejected = process(1, &mut calls)?;
    assert!(!rejected);
    let rejected = receipt(event_checkpoint("rejected", "processor-failed", false), "none")?;
    if process(2, &mut calls)? {
        events.push(json!({"status": "success", "processed": true}));
        calls.push("stage");
    }
    assert!(matches!(event_checkpoint("accepted", "", true), Checkpoint::Deliver,));
    let calls = Rc::new(RefCell::new(calls));
    let host = checkpoint_host(Rc::clone(&calls))?;
    let report = run_checkpoint(&host, &json!(1), &AbortSignal::default())
        .await
        .map_err(fault)?;
    let boundary = report.get("reachedBoundary").and_then(Value::as_str).unwrap_or("none");
    let delivered = receipt(
        observation_port::delivered(
            report.get("requiredComplete") == Some(&json!(true)),
            boundary != "none",
            false,
        ),
        boundary,
    )?;
    assert!(process(3, &mut calls.borrow_mut())?);
    let closed = receipt(event_checkpoint("closed", "", false), "none")?;
    let health = dispatch(
        "observationHealth",
        &json!({
            "processorFailures": 1, "sealed": true, "delivery": {"exported": 1},
        }),
        &mut |_, _| Ok(Value::Null),
    )
    .map_err(fault)?;
    assert_eq!(
        json!({
            "rejected": rejected, "delivered": delivered, "closed": closed, "calls": *calls.borrow(), "events": events,
            "health": {
                "state": health.get("state"), "processorFailures": 1, "exported": 1,
                "lastFailure": health.get("lastFailure"),
            },
        }),
        expected
    );
    Ok(())
}

fn event_checkpoint(status: &str, reason: &str, has_entry: bool) -> Checkpoint {
    observation_port::checkpoint(
        false,
        false,
        Admission {
            status,
            reason,
            has_entry,
        },
    )
}

fn process(sequence: u32, calls: &mut Vec<&'static str>) -> io::Result<bool> {
    observation_port::process_event(1, &mut |effect, _| {
        if effect == "transform" {
            calls.push("transform");
            return Ok(json!(sequence != 1));
        }
        Ok(Value::Null)
    })
    .map(|result| result == true)
    .map_err(fault)
}

fn checkpoint_host(calls: Rc<RefCell<Vec<&'static str>>>) -> Result<TokioHost, Box<dyn Error>> {
    let attempt = Attempt::new_json(r#"{"boundary":"local-durable","events":["parity"],"runs":[]}"#)?;
    let attempt = Rc::new(RefCell::new(attempt));
    Ok(TokioHost::new()?.with_callback("checkpoint", move |payload: Value, _| {
        let calls = Rc::clone(&calls);
        let attempt = Rc::clone(&attempt);
        async move {
            match payload.get(0).and_then(Value::as_str) {
                Some("sealed") => Ok(json!(false)),
                Some("attempt") => {
                    calls.borrow_mut().push("export");
                    let report = attempt.borrow_mut().apply(
                        "settle",
                        &json!({
                            "outcome": "ack", "events": ["parity"], "runs": [],
                        }),
                    );
                    Ok(json!([["required", "local-durable"], report]))
                }
                _ => Err(HostError::Other("Unknown checkpoint callback".into())),
            }
        }
    }))
}
