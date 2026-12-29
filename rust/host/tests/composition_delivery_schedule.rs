use std::cell::{Cell, RefCell};
use std::error::Error;
use std::io;
use std::rc::Rc;

use ai_agent_sdk::TokioHost;
use ai_agent_sdk::core::composition::{Attempt, dispatch, run_checkpoint};
use ai_agent_sdk::core::io::{AbortSignal, HostError};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Recording {
    seed: u32,
    schedule: Vec<Vec<usize>>,
    events: Vec<String>,
    staged: Vec<String>,
    failures: Vec<Value>,
    calls: Vec<Value>,
    reports: Vec<Value>,
}

struct Replay {
    events: Vec<String>,
    attempts: Vec<Attempt>,
    random: u32,
    calls: Vec<Value>,
}

impl Replay {
    fn closed(&mut self) -> Result<Value, io::Error> {
        for attempt in &mut self.attempts {
            attempt.apply("seal", &Value::Null);
        }
        let registrations = json!([["required", "local-durable"], ["best-effort", "local-durable"]]);
        dispatch("checkpointClosed", &registrations, &mut |_, _| Ok(Value::Null)).map_err(fault)
    }

    fn callback(&mut self, input: &Value, deferred: &[usize]) -> Result<Value, io::Error> {
        if input.get(0).is_some_and(|effect| effect == "sealed") {
            return Ok(json!(false));
        }
        let index = input
            .get(1)
            .and_then(Value::as_u64)
            .and_then(|index| usize::try_from(index).ok())
            .ok_or_else(|| io::Error::other("Missing exporter index"))?;
        self.attempt(index, deferred)
    }

    fn attempt(&mut self, index: usize, deferred: &[usize]) -> Result<Value, io::Error> {
        let attempt = self
            .attempts
            .get_mut(index)
            .ok_or_else(|| io::Error::other("Unknown exporter"))?;
        let requirement = if index == 0 { "required" } else { "best-effort" };
        let registration = json!([requirement, "local-durable"]);
        if deferred.contains(&index) {
            return Ok(json!([registration, attempt.apply("current", &json!(false))]));
        }
        let current = attempt.apply("send", &json!(false));
        if !current.is_null() {
            return Ok(json!([registration, current]));
        }
        let ids: Vec<_> = self
            .events
            .iter()
            .filter(|_| {
                self.random = self.random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                !self.random.is_multiple_of(3)
            })
            .collect();
        self.calls.push(json!({"index": index, "ids": ids}));
        let groups = json!([
            {"allowed": self.events, "accepted": ids},
            {"allowed": [], "accepted": []},
        ]);
        dispatch("deliveryAck", &groups, &mut |_, _| Err(json!("unexpected effect"))).map_err(fault)?;
        let outcome = attempt.apply("settle", &json!({"outcome": "ack", "events": ids, "runs": []}));
        Ok(json!([registration, outcome]))
    }
}

fn fault(value: Value) -> io::Error {
    io::Error::other(value.to_string())
}

fn recording() -> serde_json::Result<Recording> {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/delivery-schedule.json"
    ))
}

#[tokio::test(flavor = "current_thread")]
async fn checkpoints_replay_the_typescript_delivery_schedule() -> Result<(), Box<dyn Error>> {
    let expected = recording()?;
    let config = json!({"boundary": "local-durable", "events": expected.events, "runs": []}).to_string();
    let replay = Rc::new(RefCell::new(Replay {
        events: expected.events,
        attempts: [Attempt::new_json(&config)?, Attempt::new_json(&config)?].into(),
        random: expected.seed,
        calls: Vec::new(),
    }));
    let signal = AbortSignal::default();
    let mut reports = Vec::new();
    let count = expected.schedule.len();
    for (step, deferred) in expected.schedule.into_iter().enumerate() {
        let result = if step + 1 == count {
            replay.borrow_mut().closed()?
        } else {
            replay_checkpoint(Rc::clone(&replay), deferred, &signal).await?
        };
        reports.push(result);
    }
    assert_eq!(reports, expected.reports);
    assert_eq!(replay.borrow().calls, expected.calls);
    Ok(())
}

async fn replay_checkpoint(
    replay: Rc<RefCell<Replay>>,
    deferred: Vec<usize>,
    signal: &AbortSignal,
) -> Result<Value, Box<dyn Error>> {
    let deferred = Rc::new(deferred);
    let host = TokioHost::new()?.with_callback("checkpoint", move |input: Value, _| {
        let state = Rc::clone(&replay);
        let deferred = Rc::clone(&deferred);
        async move {
            state
                .borrow_mut()
                .callback(&input, &deferred)
                .map_err(|error| HostError::Other(error.to_string()))
        }
    });
    Ok(run_checkpoint(&host, &json!(2), signal).await.map_err(fault)?)
}

#[test]
fn staging_fan_out_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let expected = recording()?;
    let open = Cell::new(true);
    let mut staged = Vec::new();
    let mut failures = Vec::new();
    for event in expected.events.iter().take(2) {
        dispatch("deliveryStage", &json!(2), &mut |effect, input| {
            Ok(match effect {
                "open" => json!(open.get()),
                "prepared" => json!(true),
                "invoke" => {
                    staged.push(format!("{input}:{event}"));
                    record_staging_failure(input, open.get(), &mut failures)?;
                    Value::Null
                }
                _ => Value::Null,
            })
        })
        .map_err(fault)?;
        open.set(false);
    }
    assert_eq!(staged, expected.staged);
    assert_eq!(failures, expected.failures);
    Ok(())
}

fn record_staging_failure(index: Value, open: bool, failures: &mut Vec<Value>) -> Result<(), Value> {
    if index == 0 {
        dispatch("deliveryStageFailure", &json!([index, true]), &mut |effect, failure| {
            if effect == "open" {
                return Ok(json!(open));
            }
            failures.push(failure);
            Ok(Value::Null)
        })?;
    }
    Ok(())
}

#[test]
fn deadline_transitions_match_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/deadline-schedule.json"
    ))?;
    for case in cases {
        let action = case
            .get("action")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("Missing action"))?;
        let now = Cell::new(if action == "pre-expired" { "10" } else { "0" });
        let aborted = Cell::new(false);
        let mut callback = |effect: &str, _| {
            Ok(match effect {
                "clock" => json!(now.get()),
                "callerAborted" => json!(action == "pre-aborted"),
                "scopeAborted" => json!(aborted.get()),
                "cancel" => {
                    aborted.set(true);
                    Value::Null
                }
                _ => Value::Null,
            })
        };
        let mut step = |name| dispatch("boundedDeadline", &json!([name, "10"]), &mut callback);
        let result = step("admit").and_then(|_| {
            if action == "late-start" {
                now.set("10");
            }
            step("check")?;
            if action == "late-result" {
                now.set("10");
            }
            if action == "throw" {
                return Err(json!({"message": step("reason")?}));
            }
            step("check")
        });
        assert_eq!(
            result.err().as_ref().and_then(|error| error.get("message")),
            case.get("reason"),
            "{action}"
        );
        assert_eq!(
            Some(&json!(aborted.get() && action != "late-start")),
            case.get("aborted"),
            "{action}"
        );
    }
    Ok(())
}

#[test]
fn integration_evidence_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/integration-evidence.json"
    ))?;
    let rows = fixture
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(|| io::Error::other("Missing cases"))?;
    let outcomes: Vec<_> = rows
        .iter()
        .map(|row| {
            dispatch("integrationEvidence", row, &mut |_, _| Err(json!("unexpected effect")))
                .unwrap_or_else(|error| json!({"name": error.get("name"), "message": error.get("message")}))
        })
        .collect();
    assert_eq!(Some(&json!(outcomes)), fixture.get("outcomes"));
    Ok(())
}

#[test]
fn resource_metadata_matches_the_typescript_recording() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/composition/delivery-schedule.json"
    ))?;
    let mut slots = vec![json!({"serviceName": "parity", "attributes": {"versions": [1, {"active": true}]}})];
    let resource = dispatch("deliveryResource", &Value::Null, &mut |effect, input| {
        Ok(resource_effect(&mut slots, effect, &input))
    })
    .map_err(fault)?;
    assert_eq!(Some(&resource), fixture.get("resource"));
    Ok(())
}

fn resource_effect(slots: &mut Vec<Value>, effect: &str, input: &Value) -> Value {
    let value = resolve_slot(slots, input);
    match effect {
        "keys" => json!(
            resolve_slot(slots, input.get(0).unwrap_or(&Value::Null))
                .as_object()
                .into_iter()
                .flat_map(serde_json::Map::keys)
                .collect::<Vec<_>>()
        ),
        "read" => read_resource_field(slots, input),
        "length" => json!(value.as_array().map(Vec::len)),
        "describe" => match value {
            Value::Object(_) => json!(["object", input]),
            Value::Array(_) => json!(["array", input]),
            Value::String(_) => json!(["text", value]),
            _ => json!(["scalar"]),
        },
        "array" => {
            let array: Vec<_> = input
                .as_array()
                .into_iter()
                .flatten()
                .map(|slot| resolve_slot(slots, slot).clone())
                .collect();
            resource_slot(slots, json!(array))
        }
        "object" => {
            let object = input
                .get(0)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|field| {
                    Some((
                        field.get(0)?.as_str()?.to_owned(),
                        resolve_slot(slots, field.get(1)?).clone(),
                    ))
                })
                .collect();
            resource_slot(slots, Value::Object(object))
        }
        "size" => json!(value.to_string().len()),
        "publish" => {
            let mut resource = json!({"sdkName": "ai-agent-sdk", "sdkVersion": env!("CARGO_PKG_VERSION"),
                "runtime": "unknown", "runtimeId": "a".repeat(32)});
            if let (Some(target), Some(metadata)) = (resource.as_object_mut(), value.as_object()) {
                target.extend(metadata.clone());
            }
            resource
        }
        _ => Value::Null,
    }
}

fn read_resource_field(slots: &mut Vec<Value>, input: &Value) -> Value {
    let source = resolve_slot(slots, input.get(0).unwrap_or(&Value::Null));
    let key = input.get(1).and_then(Value::as_str).unwrap_or_default();
    let child = if source.is_array() {
        key.parse::<usize>().ok().and_then(|index| source.get(index))
    } else {
        source.get(key)
    };
    child.cloned().map_or(Value::Null, |value| resource_slot(slots, value))
}

fn resolve_slot<'a>(slots: &'a [Value], index: &Value) -> &'a Value {
    index
        .as_u64()
        .and_then(|index| usize::try_from(index).ok())
        .and_then(|index| slots.get(index))
        .unwrap_or(&Value::Null)
}

fn resource_slot(slots: &mut Vec<Value>, value: Value) -> Value {
    let slot = slots.len();
    slots.push(value);
    json!(slot)
}

#[test]
fn a_selected_batch_charges_commas_only_between_siblings_before_requesting_entropy() {
    let mut calls = Vec::new();
    let decision = |max, second: &str| {
        json!({
            "events": [{"id":"same","bytes":2},{"id":second,"bytes":3}],
            "records": [{"id":"same","bytes":4}], "envelope":10, "maxBytes":max,
        })
    };
    let mut select = |input| {
        dispatch("deliveryBatch", &input, &mut |kind, arg| {
            calls.push((kind.to_owned(), arg));
            Ok(json!("a".repeat(32)))
        })
    };
    assert!(select(decision(19, "other")).is_err());
    assert!(select(decision(20, "same")).is_err());
    assert_eq!(select(decision(20, "other")), Ok(json!("a".repeat(32))));
    assert_eq!(calls, [("random".to_owned(), json!(16))]);
}

#[test]
fn event_and_run_acknowledgments_use_separate_identity_sets() {
    let group = |accepted| json!({"allowed":["a","b"],"accepted":accepted});
    let accept = |events, records| {
        let input = json!([group(events), group(records)]);
        dispatch("deliveryAck", &input, &mut |_, _| Err(json!("unexpected effect")))
    };
    assert!(accept(json!(["b", "a"]), json!(["a"])).is_ok());
    assert!(accept(json!(["b", "b"]), json!([])).is_err());
    assert!(accept(json!(["b"]), json!(["c"])).is_err());
}
