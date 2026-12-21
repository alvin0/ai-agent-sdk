use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_loop::round,
        agent_mode::answer::marker,
        io::{HostError, Value, bridge::policy::Fault},
        mode::draft,
        team,
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, rc::Rc};

type TestResult = Result<(), Box<dyn Error>>;

fn fixture() -> Result<Value, serde_json::Error> {
    let json = include_str!("../../../tests/fixtures/parity/agent-continuation/typescript.json");
    // serde_json does not accept an isolated surrogate. Normalize this recorded
    // preview boundary on both sides without changing the JavaScript fixture.
    serde_json::from_str(&json.replace("\\ud83d", "<split-surrogate>"))
}

fn rows<'a>(fixture: &'a Value, name: &str) -> Result<&'a [Value], Box<dyn Error>> {
    Ok(fixture
        .get(name)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or("missing parity section")?)
}

fn slot(value: &Value) -> Option<usize> {
    usize::try_from(value.as_u64()?).ok()
}

fn value<'a>(input: &'a Value, key: &str) -> &'a Value {
    input.get(key).unwrap_or(&Value::Null)
}

fn policy_error(fault: Fault) -> Box<dyn Error> {
    fault.message.into()
}

#[test]
fn replays_request_projection_and_finish() -> TestResult {
    let fixture = fixture()?;
    for record in rows(&fixture, "projection")? {
        let proposed = rows(record, "proposed")?;
        let input = json!({
            "original": value(record, "original"),
            "current": value(record, "current"),
            "proposed": proposed.iter().map(|item| value(item, "id")).collect::<Vec<_>>(),
        });
        let plan = round::project(&input, &mut |_, index| {
            Ok(slot(&index)
                .and_then(|i| proposed.get(i))
                .map(|row| value(row, "app").clone())
                .unwrap_or_default())
        })
        .map_err(policy_error)?;
        let mut actual = rows(record, "prepend")?.to_vec();
        for step in plan.as_array().ok_or("expected projection plan")? {
            let index = step.get(1).and_then(slot).ok_or("missing projection index")?;
            let id = match step.get(0).and_then(Value::as_str) {
                Some("proposed") => proposed.get(index).map(|row| value(row, "id")),
                Some("current") => value(record, "current").get(index),
                _ => None,
            }
            .ok_or("missing projected message")?;
            actual.push(id.clone());
        }
        assert_eq!(json!(actual), *value(record, "result"));
    }
    for record in rows(&fixture, "finish")? {
        let action = round::finish(record);
        let native = match action.as_str() {
            Some("provider") => value(record, "kind").clone(),
            Some("invalid") => json!("error"),
            _ => json!("stop"),
        };
        assert_eq!(native, *value(record, "result"));
        assert_eq!(json!(action == "provider"), *value(record, "same"));
    }
    Ok(())
}

fn summary_effect(request: &Value, name: &str, argument: &Value) -> Value {
    let messages = value(request, "messages");
    match name {
        "last" => messages
            .as_array()
            .and_then(|list| list.last())
            .map(|message| value(message, "id"))
            .cloned()
            .unwrap_or_default(),
        "system" => value(request, "system").clone(),
        "tools" => value(request, "tools")
            .as_array()
            .map(|tools| json!(tools.iter().map(|tool| value(tool, "name")).collect::<Vec<_>>()))
            .unwrap_or_default(),
        _ => {
            let message = slot(argument)
                .and_then(|index| messages.get(index))
                .unwrap_or(&Value::Null);
            let blocks: Vec<_> = value(message, "content")
                .as_array()
                .into_iter()
                .flatten()
                .map(|chunk| {
                    if chunk.get("type") == Some(&json!("tool-result")) {
                        return json!({ "type": "tool-result", "text": chunk.pointer("/content/0/text") });
                    }
                    chunk.clone()
                })
                .collect();
            json!({ "role": value(message, "role"), "producer": message.pointer("/source/kind"), "blocks": blocks })
        }
    }
}

#[test]
fn replays_request_summary() -> TestResult {
    let fixture = fixture()?;
    for record in rows(&fixture, "summary")? {
        let request = value(record, "request");
        let count = value(request, "messages").as_array().map_or(0, Vec::len);
        let mut expected = value(record, "result").clone();
        if let Some(object) = expected.as_object_mut() {
            object.remove("toolChoice");
        }
        // The policy binding owns the reversible UTF-16 transport used by npm.
        let actual = ai_agent_sdk::core::agent_policy::binding(
            "turnRequestSummary",
            &json!(count).to_string(),
            |kind, payload| {
                let input = serde_json::from_str(&payload).map_err(|err| err.to_string())?;
                Ok(json!({ "value": summary_effect(request, kind, &input) }).to_string())
            },
        )?;
        let actual: Value = serde_json::from_str(&actual.replace("\\ud83d", "<split-surrogate>"))?;
        assert_eq!(actual, json!({ "value": expected }));
    }
    Ok(())
}

#[test]
fn replays_draft_reconciliation() -> TestResult {
    let fixture = fixture()?;
    for row in rows(&fixture, "draft")? {
        let input = value(row, "input");
        let action = draft::reconcile(&mut |name, _| {
            Ok(match name {
                "hasCompletion" => value(input, "completion").clone(),
                "hasResolved" => json!(!value(input, "resolved").is_null()),
                _ => value(input, name).clone(),
            })
        })
        .map_err(policy_error)?;
        let output = match action.as_str() {
            Some("resolved") => value(input, "resolved").clone(),
            Some("draft") => value(input, "draft").clone(),
            Some("empty") => json!(""),
            Some("strip") => {
                let units: Vec<_> = value(input, "text")
                    .as_str()
                    .unwrap_or_default()
                    .encode_utf16()
                    .collect();
                let edited = marker::project(&units, 1);
                json!(String::from_utf16(edited.get(1..).unwrap_or_default())?)
            }
            _ => value(input, "text").clone(),
        };
        assert_eq!(output, *value(row, "text"));
        assert_eq!(json!(action.is_null()), *value(row, "same"));
    }
    for row in rows(&fixture, "steering")? {
        let changed = matches!(
            value(row, "kind").as_str(),
            Some("user" | "agent-message" | "a2a-message")
        );
        let (mut completion, mut draft_answer) = (true, true);
        draft::invalidate(&mut |name, _| {
            Ok(match name {
                "hasCompletion" => json!(completion),
                "hasDraft" => json!(draft_answer),
                "clearCompletion" => {
                    completion = false;
                    Value::Null
                }
                "clearDraft" => {
                    draft_answer = false;
                    Value::Null
                }
                _ => json!(changed),
            })
        })
        .map_err(policy_error)?;
        assert_eq!(json!(completion), *value(row, "retainedCompletion"));
        assert_eq!(json!(draft_answer), *value(row, "retainedDraft"));
    }
    Ok(())
}

#[test]
fn replays_fifo_drains() -> TestResult {
    let fixture = fixture()?;
    let mut trace = Vec::new();
    let mut order = std::collections::VecDeque::from([0, 2]);
    let mut free = 0;
    trace.push("cancel:two");
    for next_capacity in [0, 1, 1] {
        free += next_capacity;
        team::dispatch("teamDrainQueue", &Value::Null, &mut |effect, index| {
            Ok(match effect {
                "open" => json!(!order.is_empty()),
                "shift" if free == 0 => json!(-1),
                "shift" => json!(order.pop_front()),
                _ => {
                    trace.push(match index.as_i64() {
                        Some(0) => "start:one:false",
                        _ => "start:three:false",
                    });
                    free -= 1;
                    Value::Null
                }
            })
        })
        .map_err(policy_error)?;
    }
    assert_eq!(
        json!({ "trace": trace, "size": order.len() }),
        *value(&fixture, "queue")
    );
    Ok(())
}

struct Spawn {
    scenario: String,
    trace: Vec<&'static str>,
}

impl Spawn {
    fn call(&mut self, name: &'static str) -> Result<Value, HostError> {
        match name {
            "define" => {
                if self.scenario != "held" {
                    self.trace.push("scopes");
                }
                self.trace.push("definition");
                if self.scenario == "fail" {
                    return Err(HostError::Callback(json!({ "handle": 7 })));
                }
            }
            "sessionOptions" => self.trace.push("options"),
            "register" => self.trace.extend(["session", "runtime", "registered"]),
            "objective" => self.trace.push("objective"),
            "held" => {
                self.trace.push("hold");
                return Ok(json!(self.scenario == "held"));
            }
            "accepted" => self.trace.push("accept"),
            "startWorker" => self.trace.push("start"),
            "spawnFailed" => {
                self.trace.push("fail");
                return Ok(json!(false));
            }
            "finishPreparing" => self.trace.push("finish"),
            _ => self.trace.push(name),
        }
        Ok(Value::Null)
    }
}

#[tokio::test]
async fn replays_managed_spawn_sequence() -> TestResult {
    let fixture = fixture()?;
    for row in rows(&fixture, "spawns")? {
        let scenario = value(row, "scenario").as_str().ok_or("missing scenario")?;
        let trace = if scenario == "held" {
            vec!["request"]
        } else {
            Vec::new()
        };
        let state = Rc::new(RefCell::new(Spawn {
            scenario: scenario.to_owned(),
            trace,
        }));
        let mut host = TokioHost::new()?;
        for effect in [
            "define",
            "sessionOptions",
            "register",
            "deliver",
            "objective",
            "held",
            "startWorker",
            "accepted",
            "spawnFailed",
            "finishPreparing",
            "drain",
        ] {
            let state = Rc::clone(&state);
            host = host.with_callback(effect, async move |_, _| state.borrow_mut().call(effect));
        }
        let run = team::worker::run(&host, "spawn").await;
        if let Err(error) = &run {
            assert_eq!(error, &json!({ "handle": 7 }));
        }
        assert_eq!(json!(state.borrow().trace), *value(row, "trace"));
        assert_eq!(json!(run.is_err()), *value(row, "rejected"));
    }
    Ok(())
}
