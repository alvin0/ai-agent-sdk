use ai_agent_sdk::{
    TokioHost,
    core::{
        interop::TeamWakeState,
        io::{AbortController, HostError, Value},
        team::wake,
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, rc::Rc};

#[derive(Default)]
struct Replay {
    wake: TeamWakeState,
    scenario: String,
    caller: AbortController,
    outcome: Value,
    runs: u32,
    events: Vec<&'static str>,
}

impl Replay {
    fn execute(&mut self, operation: &'static str, payload: Value) -> Result<Value, HostError> {
        match operation {
            "pending" => return Ok(json!(self.wake.pending())),
            "waitForStart" | "held" | "running" => return Ok(json!(false)),
            "waitForIdle" => self.events.push("idle"),
            "requested" => return Ok(json!(self.wake.requested())),
            "answered" => return Ok(json!(self.scenario == "already answered")),
            "recordAnswered" => {
                self.wake.consume(payload.as_f64().unwrap_or_default());
                self.outcome = json!({ "kind": "completed", "text": "Earlier response" });
            }
            "emitStart" => self.events.push("member-run-start"),
            "runPending" => self.run_pending()?,
            "recordResponse" => {
                self.wake.consume(payload.as_f64().unwrap_or_default());
                self.outcome = json!({ "kind": "completed", "text": "New response" });
                return Ok(json!(false));
            }
            "emitEnd" => self.events.push("member-run-end"),
            "publishTerminal" => {}
            "recordError" => {
                self.consume_through(&payload);
                self.outcome = json!({ "kind": "failed", "message": payload.pointer("/error/message") });
                self.events.push("member-run-error");
            }
            "cancelOne" => {
                self.consume_through(&payload);
                self.events.push("member-run-cancelled");
            }
            _ => return Err(HostError::Other(format!("Unexpected wake effect {operation}"))),
        }
        Ok(Value::Null)
    }

    fn consume_through(&mut self, payload: &Value) {
        self.wake
            .consume(payload.get("through").and_then(Value::as_f64).unwrap_or_default());
    }

    fn run_pending(&mut self) -> Result<(), HostError> {
        self.events.push("run");
        if self.scenario == "request during run" && self.runs == 0 {
            self.wake.request(2.0, true);
        }
        self.runs += 1;
        if self.scenario == "cancel" {
            self.caller.abort("cancelled");
        }
        if self.scenario == "failure" {
            return Err(HostError::Callback(json!({ "message": "provider failed" })));
        }
        Ok(())
    }
}

fn create_host(replay: &Rc<RefCell<Replay>>) -> Result<TokioHost, HostError> {
    let mut host = TokioHost::new()?;
    for operation in [
        "pending",
        "waitForStart",
        "waitForIdle",
        "held",
        "requested",
        "answered",
        "recordAnswered",
        "emitStart",
        "runPending",
        "recordResponse",
        "emitEnd",
        "publishTerminal",
        "running",
        "recordError",
        "cancelOne",
    ] {
        let replay = Rc::clone(replay);
        host = host.with_callback(operation, async move |payload, _| {
            replay.borrow_mut().execute(operation, payload)
        });
    }
    Ok(host)
}

#[tokio::test]
async fn replays_local_wake_with_tokio_host() -> Result<(), Box<dyn Error>> {
    let fixtures: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/wake.json"))?;
    for expected in fixtures {
        let scenario = expected
            .get("scenario")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let replay = Rc::new(RefCell::new(Replay {
            scenario,
            ..Replay::default()
        }));
        replay.borrow_mut().wake.request(1.0, false);
        let caller = replay.borrow().caller.signal();
        let host = create_host(&replay)?;
        let run = wake::run(&host, &caller).await;
        let replay = replay.borrow();
        assert_eq!(run, Ok(Value::Null), "{}", replay.scenario);
        assert_eq!(
            expected,
            json!({ "scenario": replay.scenario, "events": replay.events, "pending": replay.wake.pending(),
                "outcome": replay.outcome }),
        );
    }
    Ok(())
}
