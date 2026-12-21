use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, Host, HostError, bridge::policy::Fault},
        leaf,
    },
};
use serde_json::{Value, json};

#[derive(Default)]
struct Evidence {
    clock: u32,
    next_id: u32,
    events: Vec<Value>,
    terminal: bool,
}

impl Evidence {
    fn effect(&mut self, kind: &str, input: Value) -> Result<Value, Fault> {
        Ok(match kind {
            "randomId" => {
                self.next_id += 1;
                json!(format!("{:032x}", self.next_id))
            }
            "clock" => {
                self.clock += 1;
                json!(self.clock)
            }
            "log" => {
                self.events
                    .push(json!({"message": input.get("message"), "data": input.get("fields")}));
                Value::Null
            }
            "markTerminal" => {
                self.terminal = true;
                Value::Null
            }
            "ownError" if input == "code" => json!("FIXTURE"),
            _ => return Err(Fault::new("Error", format!("Unexpected capability effect {kind}"))),
        })
    }

    fn close(&mut self, state: &Value, status: &str) -> Result<(), Fault> {
        leaf::dispatch(
            "capabilityEnd",
            &json!({"state": state, "status": status, "terminal": self.terminal}),
            &mut |kind, input| self.effect(kind, input),
        )?;
        Ok(())
    }
}

#[tokio::test(flavor = "current_thread")]
async fn replays_capability_evidence_through_portable_policies_and_tokio_callbacks()
-> Result<(), Box<dyn std::error::Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/platform/capability-glue.json"
    ))?;
    let cancel = AbortController::new();
    let signal = cancel.signal();
    let host = TokioHost::new()?.with_callback("coreCapabilityOperation", async move |mode, _| match mode.as_str() {
        Some("error") => Err(HostError::Callback(json!({"code": "FIXTURE"}))),
        Some("abort") => {
            cancel.abort(json!({"code": "FIXTURE"}));
            Ok(json!("discarded"))
        }
        _ => Ok(json!("value")),
    });
    let mut evidence = Evidence::default();
    for mode in ["manual", "error", "thenable", "abort"] {
        evidence.terminal = false;
        let state = leaf::dispatch(
            "capabilityStart",
            &json!({"family": "core-memory-store", "name": "load"}),
            &mut |kind, input| evidence.effect(kind, input),
        )?;
        if mode == "manual" {
            evidence.close(&state, "success")?;
            evidence.close(&state, "error")?;
        } else {
            let result = host.call("coreCapabilityOperation", json!(mode), &signal).await;
            let status = status(signal.is_aborted(), result.is_err());
            evidence.close(&state, status)?;
        }
        assert!(evidence.terminal);
    }
    let expected = fixture
        .get("events")
        .and_then(Value::as_array)
        .ok_or("missing capability events")?;
    assert_eq!(evidence.events.len(), expected.len());
    for (event, expected) in evidence.events.iter().zip(expected) {
        assert_eq!(
            event.pointer("/data/durationMs").and_then(Value::as_f64),
            expected.pointer("/data/durationMs").and_then(Value::as_f64)
        );
        assert_eq!(without_duration(event), without_duration(expected));
    }
    Ok(())
}

fn status(aborted: bool, failed: bool) -> &'static str {
    match (aborted, failed) {
        (true, _) => "aborted",
        (false, true) => "error",
        (false, false) => "success",
    }
}

fn without_duration(value: &Value) -> Value {
    let mut value = value.clone();
    if let Some(data) = value.get_mut("data").and_then(Value::as_object_mut) {
        data.remove("durationMs");
    }
    value
}
