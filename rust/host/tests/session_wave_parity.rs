use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_definition, agent_loop, agent_policy,
        io::{AbortController, AbortSignal, HostError},
        observation,
        session::{PendingInput, SessionInputAdmission, SessionInputEvent},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, io, rc::Rc};

const RECORDING: &str = include_str!("../../../tests/fixtures/parity/core-internal/session-wave.json");

#[test]
fn replays_session_input_admission() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(RECORDING)?;
    let input = fixture.get("input").unwrap_or(&Value::Null);
    let mut state = InputState::default();
    let mut output = Vec::new();
    for (kind, span) in [
        ("span-start", Some("chat")),
        ("inject", None),
        ("text-delta", None),
        ("step-end", None),
        ("snapshot", None),
        ("tool-call", None),
        ("step-end", None),
        ("snapshot", None),
        ("request", None),
        ("inject", None),
        ("deliver", None),
        ("snapshot", None),
        ("agent-end", None),
    ] {
        state.step(kind, span)?;
        if matches!(kind, "inject" | "snapshot") {
            output.push((
                state.stored,
                state.stored + state.pending,
                state.admission.pending() == PendingInput::Extending,
                kind == "inject",
            ));
        }
    }
    assert_eq!(input.get("delivered"), Some(&json!(state.delivered)));
    let snapshots = input
        .get("snapshots")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    assert_eq!(snapshots.len(), output.len());
    for (row, (stored, snapshot, queued, injected)) in snapshots.iter().zip(output) {
        let sizes = ["stored", "snapshot"].map(|key| row.get(key).and_then(Value::as_array).map(Vec::len));
        assert_eq!(sizes, [Some(stored), Some(snapshot)]);
        assert_eq!(row.get("queued"), Some(&json!(queued)));
        assert_eq!(row.get("injected").and_then(Value::as_u64).is_some(), injected);
    }
    assert_eq!(input.get("preservedOutcome"), Some(&json!(state.outcome)));
    Ok(())
}

#[derive(Default)]
struct InputState {
    admission: SessionInputAdmission,
    stored: usize,
    pending: usize,
    delivered: bool,
    outcome: bool,
}

impl InputState {
    fn step(&mut self, kind: &str, span: Option<&str>) -> io::Result<()> {
        let input = match kind {
            "request" => {
                self.admission.set_round(true);
                return Ok(());
            }
            "deliver" => {
                self.delivered = self.admission.claim_extending();
                if self.delivered {
                    self.drain();
                }
                return Ok(());
            }
            "snapshot" | "text-delta" => return Ok(()),
            "inject" => ("sessionInject", json!({"running":true})),
            _ => ("sessionInputBoundary", json!({"type":kind, "kind":span})),
        };
        agent_policy::dispatch(input.0, &input.1, &mut |effect, _| Ok(self.effect(effect)))
            .map_err(|fault| io::Error::other(fault.message))?;
        Ok(())
    }

    fn drain(&mut self) {
        self.stored += self.pending;
        self.pending = 0;
        self.admission.clear_queued();
    }

    fn effect(&mut self, effect: &str) -> Value {
        let event = match effect {
            "chat" => SessionInputEvent::ChatStarted,
            "tool" => SessionInputEvent::ToolCalled,
            "stepEnd" => SessionInputEvent::StepEnded,
            "terminal" => SessionInputEvent::Terminal,
            "inFlight" => return json!(self.admission.in_flight()),
            other => {
                self.update(other);
                return Value::Null;
            }
        };
        json!(self.admission.observe(event))
    }

    fn update(&mut self, effect: &str) {
        match effect {
            "queue" => {
                self.pending += 1;
                self.admission.record_queued(true);
            }
            "append" => self.stored += 1,
            "outcome" => self.outcome = true,
            _ => self.drain(),
        }
    }
}

#[tokio::test]
async fn replays_session_memory_accounting_with_tokio_host() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(RECORDING)?;
    let traces = Rc::new(RefCell::new(Vec::new()));
    for (action, fails) in [("load", false), ("commit", false), ("load", true)] {
        let host = memory_host(&traces, (action, fails))?;
        let result = agent_definition::run(
            &host,
            &AbortSignal::default(),
            json!({"operation":"sessionMemory", "action":action}),
        )
        .await;
        let expected = if fails {
            Err(json!({"handle":12}))
        } else {
            Ok(Value::Null)
        };
        assert_eq!(result, expected);
    }
    assert_eq!(fixture.pointer("/memory/trace"), Some(&json!(*traces.borrow())));
    Ok(())
}

fn memory_host(traces: &Rc<RefCell<Vec<Value>>>, case: (&'static str, bool)) -> Result<TokioHost, Box<dyn Error>> {
    let mut host = TokioHost::new()?;
    for effect in ["logger", "start", "load", "commit", "aborted", "end"] {
        let traces = Rc::clone(traces);
        host = host.with_callback(effect, async move |value, _| {
            memory_effect(&mut traces.borrow_mut(), effect, value, case)
        });
    }
    Ok(host)
}

fn memory_effect(
    traces: &mut Vec<Value>,
    effect: &str,
    value: Value,
    (action, fails): (&str, bool),
) -> Result<Value, HostError> {
    match effect {
        "logger" => return Ok(json!(true)),
        "aborted" => return Ok(json!(false)),
        "start" => traces.push(json!(["start", "memory", {"data":{"action":value}}, true])),
        "load" if fails => return Err(HostError::Callback(json!({"handle":12}))),
        "load" => {
            traces.push(json!(["load", "conversation", true, true, true]));
            return Ok(json!("missing"));
        }
        "commit" => {
            traces.push(json!(["commit", "conversation", true, true, "r1", true, true]));
            return Ok(json!("disabled"));
        }
        "end" => {
            let (status, details) = match (action, value.as_str()) {
                ("load", Some("success")) => ("success", json!([{}])),
                (_, Some("disabled")) => ("error", json!([{"error":{"evidence":"unavailable"}}])),
                _ => ("error", json!([])),
            };
            traces.push(json!(["end", "memory-op", status, details, true]));
        }
        _ => return Err(HostError::Callback(json!({"message":"unexpected memory effect"}))),
    }
    Ok(Value::Null)
}

#[tokio::test]
async fn replays_session_skill_failure_with_tokio_host() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(RECORDING)?;
    let traces = Rc::new(RefCell::new(Vec::new()));
    let mut host = TokioHost::new()?;
    for effect in [
        "begin",
        "hasCatalog",
        "isReference",
        "discover",
        "legacyFacts",
        "activate",
        "clearActivations",
        "aborted",
        "finishFailure",
    ] {
        let traces = Rc::clone(&traces);
        host = host.with_callback(effect, async move |value, _| {
            skill_effect(&mut traces.borrow_mut(), effect, &value)
        });
    }
    let result = agent_definition::run(
        &host,
        &AbortSignal::default(),
        json!({"operation":"sessionPrepareSkills", "count":1}),
    )
    .await;
    assert_eq!(result, Err(json!({"handle":17})));
    assert_eq!(fixture.pointer("/skills/trace"), Some(&json!(*traces.borrow())));
    Ok(())
}

fn skill_effect(traces: &mut Vec<Value>, effect: &str, value: &Value) -> Result<Value, HostError> {
    Ok(match effect {
        "begin" => {
            traces.push(json!(["start", "skill"]));
            Value::Null
        }
        "hasCatalog" => json!(true),
        "isReference" | "aborted" => json!(false),
        "discover" => {
            traces.push(json!(["discover", true, false]));
            Value::Null
        }
        "legacyFacts" => json!({"id":"manual","available":true,"owner":true,"resource":true}),
        "activate" => {
            traces.push(json!(["activate", "manual"]));
            return Err(HostError::Callback(json!({"handle":17})));
        }
        "clearActivations" => {
            traces.push(json!(["clear"]));
            Value::Null
        }
        "finishFailure" => {
            let preserved = value.pointer("/error/handle").and_then(Value::as_u64) == Some(17);
            traces.push(json!(["end", "skill-op", value.get("status"), preserved]));
            Value::Null
        }
        _ => return Err(HostError::Callback(json!({"message":"unexpected skill effect"}))),
    })
}

#[test]
fn replays_bus_options_with_portable_policy() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(RECORDING)?;
    let actual = observation::dispatch("busOptions", &Value::Null, &mut |name, key| {
        Ok(match name {
            "content" => json!("none"),
            "minimumLogLevel" => json!("info"),
            "includeErrorStacks" => json!(false),
            "limit" if key == "maxQueueEvents" => json!([15, false]),
            "limit" => json!([null, true]),
            _ => Value::Null,
        })
    })
    .map_err(|fault| io::Error::other(fault.message))?;
    let mut expected = fixture
        .pointer("/bus/options")
        .and_then(Value::as_object)
        .cloned()
        .ok_or_else(|| io::Error::other("missing bus recording"))?;
    expected.remove("redactors");
    assert_eq!(actual, Value::Object(expected));
    Ok(())
}

#[tokio::test]
async fn replays_turn_hook_cancellation_with_tokio_host() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(RECORDING)?;
    let traces = Rc::new(RefCell::new(Vec::new()));
    for abort in [false, true] {
        let host = turn_hook_host(&traces)?;
        let controller = AbortController::new();
        if abort {
            controller.abort(json!({"marker":"abort"}));
        }
        let result = agent_loop::hooks::run(&host, &json!({"name":"step"}), &controller.signal()).await;
        assert_eq!(
            result,
            if abort {
                Err(json!({"handle":10}))
            } else {
                Ok(Value::Null)
            }
        );
    }
    assert_eq!(fixture.pointer("/turnHook/trace"), Some(&json!(*traces.borrow())));
    Ok(())
}

fn turn_hook_host(traces: &Rc<RefCell<Vec<Value>>>) -> Result<TokioHost, Box<dyn Error>> {
    let mut host = TokioHost::new()?;
    for effect in ["start", "await", "settle", "cancel", "end", "reject"] {
        let traces = Rc::clone(traces);
        host = host.with_callback(effect, async move |value, _| {
            turn_hook_effect(&mut traces.borrow_mut(), effect, &value)
        });
    }
    Ok(host)
}

fn turn_hook_effect(traces: &mut Vec<Value>, effect: &str, value: &Value) -> Result<Value, HostError> {
    match effect {
        "start" => {
            traces.push(json!(["start", "hook"]));
            return Ok(json!({"teardown":30_000}));
        }
        "cancel" => {
            traces.push(json!(["cancel", value == false]));
            return Ok(json!({"cancelled":true}));
        }
        "end" => {
            let cancelled = value.pointer("/error/cancelled") == Some(&json!(true));
            traces.push(json!([
                "end",
                "hook-op",
                value.get("status"),
                cancelled.then_some("StreamAbortError"),
                cancelled
            ]));
        }
        "reject" => return Err(HostError::Callback(json!({"handle":10}))),
        _ => {}
    }
    Ok(Value::Null)
}

#[tokio::test]
async fn replays_session_hook_order_with_tokio_host() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(RECORDING)?;
    let trace = Rc::new(RefCell::new(Vec::new()));
    for operation in ["sessionHookAfterBatch", "sessionHookStep", "sessionHookRequestError"] {
        let host = session_hook_host(&trace, operation)?;
        let result = agent_definition::run(&host, &AbortSignal::default(), json!({"operation":operation})).await;
        let expected = if operation == "sessionHookRequestError" {
            fixture.pointer("/hooks/retry").cloned().unwrap_or_default()
        } else {
            Value::Null
        };
        assert_eq!(result, Ok(expected));
    }
    let expected = fixture
        .pointer("/hooks/trace")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.get(0).and_then(Value::as_str))
        .collect::<Vec<_>>();
    assert_eq!(*trace.borrow(), expected);
    Ok(())
}

fn session_hook_host(
    trace: &Rc<RefCell<Vec<&'static str>>>,
    operation: &'static str,
) -> Result<TokioHost, Box<dyn Error>> {
    let mut host = TokioHost::new()?;
    for name in [
        "user",
        "skills",
        "drain",
        "compactor",
        "stopped",
        "memory",
        "prepend",
        "recovery",
    ] {
        let trace = Rc::clone(trace);
        host = host.with_callback(name, async move |_, _| {
            let result = match (operation, name) {
                ("sessionHookAfterBatch", "user") => ("batch", Value::Null),
                ("sessionHookStep", "user") => ("step", json!("proceed")),
                ("sessionHookRequestError", "user") => ("retry", json!("retry")),
                (_, "stopped") => return Ok(json!(false)),
                (_, "skills" | "drain") => (name, Value::Null),
                _ => return Ok(Value::Null),
            };
            trace.borrow_mut().push(result.0);
            Ok(result.1)
        });
    }
    Ok(host)
}
