use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_definition::{policy, run},
        io::{AbortSignal, HostError, Value, bridge::policy::Fault},
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, io, rc::Rc};

fn recording() -> Result<Value, serde_json::Error> {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/agent-definition/recording.json"
    ))
}

fn host_failure(value: Value) -> io::Error {
    io::Error::other(value.to_string())
}

#[test]
fn definition_and_context_validation_match_typescript() -> Result<(), Box<dyn Error>> {
    let recording = recording()?;
    let invalid = policy("define", &Value::Null, &mut |_, _| Ok(json!("9bad"))).err();
    assert_eq!(
        invalid
            .as_ref()
            .map(|fault| json!({"name": fault.name, "message": fault.message})),
        recording.get("invalidDefinition").cloned(),
    );
    let duplicate = policy("contextCapture", &Value::Bool(true), &mut |_, _| Ok(json!("notes"))).err();
    assert_eq!(
        duplicate
            .as_ref()
            .map(|fault| json!({"name": "AgentSdkError", "message": fault.message, "code": fault.name})),
        recording.get("duplicateContext").cloned(),
    );
    Ok(())
}

fn fields(value: &Value) -> Value {
    Value::Object(
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|field| Some((field.get(0)?.as_str()?.to_owned(), field.get(1)?.clone())))
            .collect(),
    )
}

fn reference(value: Option<&Value>) -> Value {
    json!({"id": value, "nullish": value.is_none_or(Value::is_null), "missing": value.is_none()})
}

fn definition_effect(input: &Value, name: &str, payload: Value) -> Value {
    let key = payload.as_str().unwrap_or_default();
    match name {
        "read" => input.get(key).cloned().unwrap_or_default(),
        "identity" => json!([
            input.get("name").is_some(),
            false,
            input.get("provider").is_some(),
            true,
            false
        ]),
        "identityRead" => match payload.as_u64() {
            Some(0) => input.get("name").cloned().unwrap_or_default(),
            Some(2) => input.get("provider").cloned().unwrap_or_default(),
            _ => input.get("model").cloned().unwrap_or_default(),
        },
        "limits" => json!(0),
        "next" | "hasSkills" => Value::Bool(false),
        "ref" => reference(input.get(key)),
        "captureValue" => {
            let name = payload.get(0).and_then(Value::as_str).unwrap_or_default();
            if name == "experimentalCodeMode" {
                Value::Null
            } else {
                reference(input.get(name))
            }
        }
        "literal" => payload,
        "object" => fields(&payload),
        _ => Value::Null,
    }
}

fn define(input: &Value) -> Result<Value, io::Error> {
    policy("define", &Value::Null, &mut |effect, payload| {
        Ok(definition_effect(input, effect, payload))
    })
    .map_err(|fault| io::Error::other(fault.message))
}

#[test]
fn definition_defaults_and_clone_match_typescript() -> Result<(), Box<dyn Error>> {
    let source = define(&json!({"id": "test", "instructions": "Keep exact spacing. ", "model": "gpt-6-luna"}))?;
    let overrides = json!({"id": "cloned", "maxTurns": 3});
    let merged = policy("definitionMerge", &Value::Null, &mut |effect, payload| {
        Ok(match effect {
            "inherited" => {
                let key = payload.as_str().unwrap_or_default();
                reference(
                    overrides
                        .get(key)
                        .or_else(|| source.get(key))
                        .filter(|value| !value.is_null()),
                )
            }
            "mergeCompaction" => reference(None),
            "object" => fields(&payload),
            _ => Value::Null,
        })
    })
    .map_err(|fault| io::Error::other(fault.message))?;
    let value = define(&merged)?;
    let expected = recording()?;
    if let Some(expected) = expected.get("definition").and_then(Value::as_object) {
        for (key, expected) in expected {
            assert_eq!(value.get(key), Some(expected), "{key}");
        }
    }
    Ok(())
}

#[derive(Default)]
struct Context {
    step: usize,
    seq: u64,
    adopted: bool,
    live: Value,
    pending: String,
    text: String,
}

impl Context {
    fn effect(&mut self, name: &str, payload: Value) -> Result<Value, HostError> {
        match name {
            "aborted" => Ok(json!(false)),
            "sectionId" => Ok(json!("notes")),
            "generation" => Ok(json!(self.seq)),
            "tracked" => Ok(json!({"adopted": self.adopted, "live": self.live})),
            "adopt" => {
                self.adopted = true;
                Ok(Value::Null)
            }
            "save" => {
                self.live = payload.get(1).cloned().unwrap_or_default();
                Ok(Value::Null)
            }
            "surface" => Ok(json!([])),
            "resolve" => Ok(json!(self.step < 3)),
            "field" => Ok(match (payload.as_str(), self.step) {
                (Some("revision"), 0 | 1) => json!("a"),
                (Some("revision"), 2) => json!("b"),
                (Some("text"), 0) => json!("First"),
                (Some("text"), 1) => json!("Ignored"),
                (Some("text"), 2) => json!("Second"),
                _ => Value::Null,
            }),
            "retraction" => Ok(Value::Null),
            "message" => {
                self.pending = payload
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                Ok(Value::Null)
            }
            "append" => {
                self.seq += 1;
                self.text = std::mem::take(&mut self.pending);
                Ok(json!(self.seq))
            }
            _ => Err(HostError::Other(format!("Unexpected context effect {name}"))),
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn context_replay_uses_tokio_host() -> Result<(), Box<dyn Error>> {
    let state = Rc::new(RefCell::new(Context::default()));
    let mut host = TokioHost::new()?;
    for name in [
        "aborted",
        "sectionId",
        "generation",
        "tracked",
        "adopt",
        "save",
        "surface",
        "resolve",
        "field",
        "retraction",
        "message",
        "append",
    ] {
        let state = Rc::clone(&state);
        host = host.with_callback(name, async move |payload, _| state.borrow_mut().effect(name, payload));
    }
    let mut surface = Vec::new();
    for step in 0..5 {
        state.borrow_mut().step = step;
        run(
            &host,
            &AbortSignal::default(),
            json!({"operation": "contextReconcile", "count": 1}),
        )
        .await
        .map_err(host_failure)?;
        surface.push(json!([[{"type": "text", "text": state.borrow().text}]]));
    }
    assert_eq!(Some(&json!(surface)), recording()?.get("surface"));
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn hook_replay_uses_tokio_host() -> Result<(), Box<dyn Error>> {
    let emitted = Rc::new(RefCell::new(Vec::new()));
    let publish = Rc::clone(&emitted);
    let host = TokioHost::new()?
        .with_callback("select", async |_, _| Ok(json!([{"index": 0}, {"index": 1}])))
        .with_callback("copyInput", async |_, _| Ok(Value::Null))
        .with_callback("invoke", async |payload, _| {
            Ok(match payload.get("index").and_then(Value::as_u64) {
                Some(0) => json!({"id": 0, "output": {"decision": "allow", "systemMessage": "allowed"}}),
                Some(1) => {
                    json!({"id": 1, "output": {"decision": "deny", "reason": "policy", "systemMessage": "denied"}})
                }
                _ => Value::Null,
            })
        })
        .with_callback("finalize", async |_, _| Ok(Value::Null))
        .with_callback("publish", async move |payload, _| {
            publish
                .borrow_mut()
                .push(payload.get("systemMessage").cloned().unwrap_or_default());
            Ok(Value::Null)
        });
    let decision = run(
        &host,
        &AbortSignal::default(),
        json!({"operation": "hookFire", "event": "PreToolUse"}),
    )
    .await
    .map_err(host_failure)?;
    let expected = recording()?;
    assert_eq!(Some(&decision), expected.get("hook"));
    assert_eq!(Some(&json!(*emitted.borrow())), expected.get("emissions"));
    Ok(())
}

#[test]
fn trace_order_and_duration_match_typescript() -> Result<(), Box<dyn Error>> {
    let expected = recording()?;
    let mut cursor = 0;
    let mut opened = Vec::new();
    let mut durations = Vec::new();
    let trace = policy("traceTree", &Value::Null, &mut |name, payload| {
        Ok(match name {
            "next" => {
                cursor += 1;
                match cursor {
                    1 | 2 => json!({"start": true}),
                    3 => json!({"id": 2}),
                    4 => json!({"id": 1}),
                    _ => Value::Null,
                }
            }
            "readStart" if cursor == 1 => json!({"id": 1, "parent": null, "at": 0}),
            "readStart" => json!({"id": 2, "parent": 1, "at": 12}),
            "open" => {
                opened.push(payload.get("parent").cloned().unwrap_or_default());
                Value::Null
            }
            "readEndField" if payload == "at" && cursor == 3 => json!(42),
            "readEndField" if payload == "at" => json!(1000),
            "readEndField" | "assign" | "readEndOptional" | "finish" => Value::Null,
            "date" => payload,
            "duration" => {
                durations.push(payload.get(1).cloned().unwrap_or_default());
                Value::Null
            }
            _ => return Err(Fault::new("Error", format!("Unexpected trace effect {name}"))),
        })
    })
    .map_err(|fault| io::Error::other(fault.message))?;
    assert!(trace.is_null());
    assert_eq!(opened, [Value::Null, json!(1)]);
    assert_eq!(
        durations.first().and_then(Value::as_f64),
        expected
            .pointer("/trace/0/children/0/durationMs")
            .and_then(Value::as_f64),
    );
    assert_eq!(
        durations.get(1).and_then(Value::as_f64),
        expected.pointer("/trace/0/durationMs").and_then(Value::as_f64),
    );
    Ok(())
}

const SESSION_EFFECTS: &[&str] = &[
    "loadRuntime",
    "reportTools",
    "hasLifecycle",
    "beginLifecycle",
    "prepareSkills",
    "hasLifecycle",
    "appendLifecycleInput",
    "checkModality",
    "checkModality",
    "pumpEvents",
    "verifyEnd",
    "facts",
    "finishLifecycle",
    "drain",
    "terminalOpen",
];

fn session_effect(effect: &str, payload: Value) -> Value {
    match effect {
        "hasLifecycle" => json!(true),
        "facts" => json!({"reason": "completed"}),
        "finishLifecycle" => {
            assert_eq!(payload, json!({"threw": false, "failed": false, "oneShot": false}));
            Value::Null
        }
        _ => Value::Null,
    }
}

#[tokio::test(flavor = "current_thread")]
async fn session_work_admits_and_finishes_through_tokio_host() -> Result<(), Box<dyn Error>> {
    let expected: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/agent-definition/session.json"
    ))?;
    let effects = Rc::new(RefCell::new(Vec::new()));
    let mut host = TokioHost::new()?;
    for &effect in SESSION_EFFECTS {
        let effects = Rc::clone(&effects);
        host = host.with_callback(effect, async move |payload, _| {
            effects.borrow_mut().push(effect);
            Ok(session_effect(effect, payload))
        });
    }
    let report = Rc::new(RefCell::new(Value::Null));
    let completed = Rc::clone(&report);
    host = host.with_callback("report", async move |_, _| {
        *completed.borrow_mut() = json!({"status": "success"});
        Ok(Value::Null)
    });
    run(&host, &AbortSignal::default(), json!({"operation": "sessionRun"}))
        .await
        .map_err(host_failure)?;
    assert_eq!(report.borrow().get("status"), expected.get("status"));
    assert_eq!(*effects.borrow(), SESSION_EFFECTS);
    Ok(())
}
