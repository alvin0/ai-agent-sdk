use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_loop::{program::Program, slot, stream},
        io::{AbortSignal, HostError, Value},
        protocol::{Admission, ChunkKind, StreamAdmission},
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, rc::Rc};

type TestResult = Result<(), Box<dyn Error>>;
const SLOT: &str = include_str!("../../../tests/fixtures/parity/loop-schedule/slot-program-glue.json");
const PUMP: &str = include_str!("../../../tests/fixtures/parity/turn-stream/pump-glue.json");

#[tokio::test(flavor = "current_thread")]
async fn replays_recovery_and_restriction_before_slot_dispatch() -> TestResult {
    let recording: Value = serde_json::from_str(SLOT)?;
    let order = Rc::new(RefCell::new(Vec::new()));
    let mut decline = Value::Null;
    for (call, restricted) in [("cached", false), ("restricted", true)] {
        let recorded = Rc::new(RefCell::new(Value::Null));
        let host = slot_replay_host(call, restricted, &order, &recorded)?;
        let result = slot::run(
            &host,
            &json!({"exclusive":true, "teardown":100}),
            &AbortSignal::default(),
        )
        .await
        .map_err(HostError::Callback)?;
        assert_eq!(
            result,
            json!({"dispatched":false, "declined":restricted, "concludes":false})
        );
        if restricted {
            decline = recorded.take();
        }
    }
    let order = order.borrow();
    let expected = recording.get("order").and_then(Value::as_array).ok_or("slot order")?;
    assert_eq!(
        json!(*order).as_array().ok_or("actual slot order")?,
        expected.get(..4).ok_or("recorded slots")?
    );
    let results = recording
        .pointer("/outcome/results")
        .and_then(Value::as_array)
        .ok_or("slot results")?;
    assert_eq!(&decline, results.get(1).ok_or("declined slot")?);
    Ok(())
}

fn slot_replay_host(
    call: &'static str,
    restricted: bool,
    order: &Rc<RefCell<Vec<String>>>,
    recorded: &Rc<RefCell<Value>>,
) -> Result<TokioHost, Box<dyn Error>> {
    let mut host = TokioHost::new()?;
    for effect in [
        "open",
        "callerAborted",
        "aborted",
        "restrict",
        "recover",
        "beginStage",
        "awaitStage",
        "closeProgram",
        "hasAuthorization",
        "render",
        "bound",
        "snapshot",
        "publish",
        "endSpan",
        "appendContext",
        "summary",
    ] {
        let order = order.clone();
        host = host.with_callback(effect, async move |_, _| {
            slot_replay_effect(effect, call, restricted, &order)
        });
    }
    let recorded = recorded.clone();
    Ok(host.with_callback("decline", async move |payload, _| {
        recorded.replace(payload);
        Ok(Value::Null)
    }))
}

fn slot_replay_effect(
    effect: &str,
    call: &str,
    restricted: bool,
    order: &RefCell<Vec<String>>,
) -> Result<Value, HostError> {
    Ok(match effect {
        "open" => {
            order.borrow_mut().push(format!("call:{call}"));
            Value::Null
        }
        "publish" => {
            let kind = if restricted { "declined" } else { "recovered" };
            order.borrow_mut().push(format!("result:{call}:{kind}"));
            Value::Null
        }
        "callerAborted" | "aborted" | "hasAuthorization" => Value::Bool(false),
        "restrict" if restricted => json!("steps"),
        "recover" => Value::Bool(true),
        "summary" => json!({"dispatched": false, "declined": restricted, "concludes": false}),
        "restrict" | "beginStage" | "awaitStage" | "closeProgram" | "render" | "bound" | "snapshot" | "endSpan"
        | "appendContext" => Value::Null,
        _ => return Err(HostError::Other(format!("Unexpected slot effect {effect}"))),
    })
}

#[test]
fn replays_first_child_sequence_and_latched_call_cap() -> TestResult {
    let recording: Value = serde_json::from_str(SLOT)?;
    let mut program = Program::new(1.0);
    assert_eq!(program.step("request", &Value::Null), Value::Null);
    let sequence = program.step("sequence", &Value::Null);
    assert_eq!(
        recording.pointer("/children/1/callId"),
        Some(&json!(format!("outer:{sequence}")))
    );
    program.step("settled", &Value::Null);
    let cap = program.step("request", &Value::Null);
    assert_eq!(Some(&cap), recording.pointer("/children/3"));
    assert_eq!(program.step("abort", &Value::Null), cap);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_pump_admission_and_acknowledgment() -> TestResult {
    let recording: Value = serde_json::from_str(PUMP)?;
    let order = Rc::new(RefCell::new(Vec::new()));
    let pump_order = order.clone();
    let closed_order = order.clone();
    let host = TokioHost::new()?
        .with_callback("requestSize", async |_, _| Ok(json!(32)))
        .with_callback("openStream", async |_, _| Ok(Value::Null))
        .with_callback("pumpStream", async move |_, _| {
            replay_pump(&pump_order);
            Ok(Value::Null)
        })
        .with_callback("closeStream", async |_, _| Ok(Value::Null))
        .with_callback("recordReport", async move |settled, _| {
            if settled == true && closed_order.borrow().last().is_some_and(|event| event == "close") {
                Ok(Value::Null)
            } else {
                Err(HostError::Other("Expected stream to settle before its report".into()))
            }
        });
    let limits = serde_json::from_value(json!({
        "modelIdleTimeoutMs": 600_000, "maxRequestBytes": 1024, "maxResponseBytes": 1024, "teardownTimeoutMs": 100,
    }))?;
    stream::run(&host, &AbortSignal::default(), limits)
        .await
        .map_err(HostError::Callback)?;
    assert_eq!(recording.get("order"), Some(&json!(*order.borrow())));
    Ok(())
}

fn replay_pump(order: &RefCell<Vec<String>>) {
    let mut admission = StreamAdmission::new(f64::INFINITY, 1_024.0);
    let kinds = [
        ChunkKind::BlockDelta,
        ChunkKind::BlockEnd,
        ChunkKind::BlockDelta,
        ChunkKind::Finish,
    ];
    for (index, kind) in kinds.into_iter().enumerate() {
        order.borrow_mut().push(format!("pull:{index}"));
        if admission.accept(32.0, kind, 0.0) == Admission::Publish && kind == ChunkKind::BlockDelta {
            order.borrow_mut().extend([
                "emit:commentary:visible".to_owned(),
                "consumer-ready".to_owned(),
                "ack".to_owned(),
            ]);
        }
    }
    order.borrow_mut().push("close".to_owned());
}
