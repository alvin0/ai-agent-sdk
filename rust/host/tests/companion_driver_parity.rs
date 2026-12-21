use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError},
        observability::companion::{commit, deliver, dispatch, recover, run_generation},
        team::send_remote,
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, rc::Rc};

type TestResult = Result<(), Box<dyn Error>>;

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

#[tokio::test(flavor = "current_thread")]
async fn generation_check_order_matches_typescript() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/testkit/schedule.json"))?;
    let host = TokioHost::new()?
        .with_callback("testkit.generationCheck", async |_, _| Ok(json!({"failed": true})))
        .with_callback("testkit.embeddingChecks", async |_, _| Ok(json!([])));
    let report = run_generation(&host, &AbortSignal::default()).await?;
    assert_eq!(report, *field(&fixture, "report"));
    Ok(())
}

#[test]
fn delegation_matches_typescript() -> TestResult {
    let fixtures: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/delegation.json"))?;
    for row in fixtures {
        let input = field(&row, "inputs");
        let result =
            ai_agent_sdk::core::team::dispatch("teamDelivery", input, &mut |kind, _| Ok(field(input, kind).clone()));
        let result = result.unwrap_or_else(|error| json!({"name": error.name, "message": error.message}));
        assert_eq!(result, *field(&row, "expected"));
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn runtime_journal_delivery_matches_typescript() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/observability-companions/journal-delivery.json"
    ))?;
    let items = field(field(&fixture, "batch"), "events")
        .as_array()
        .ok_or("events missing")?;
    let keys: Vec<_> = items
        .iter()
        .filter_map(|item| item.get("eventId").and_then(Value::as_str))
        .map(|id| format!("event:{id}"))
        .collect();
    let accepted = Rc::new(RefCell::new(Vec::new()));
    let persisted = Rc::new(RefCell::new(Value::Null));
    let commit_host = Rc::new(
        TokioHost::new()?
            .with_callback("journal.sync", async |_, _| Ok(Value::Null))
            .with_callback("journal.accept", {
                let accepted = Rc::clone(&accepted);
                async move |_, _| {
                    accepted.replace(keys.clone());
                    Ok(Value::Null)
                }
            })
            .with_callback("journal.persist", {
                let persisted = Rc::clone(&persisted);
                async move |_, _| {
                    persisted.replace(json!({"schemaVersion": 1, "acceptedItemKeys": *accepted.borrow()}));
                    Ok(Value::Null)
                }
            })
            .with_callback("journal.cleanup", async |_, _| Ok(Value::Null)),
    );
    let host = TokioHost::new()?
        .with_callback("journal.stage", async |_, _| Ok(Value::Null))
        .with_callback("journal.checkAbort", async |_, _| Ok(Value::Null))
        .with_callback("journal.enqueue", async move |_, signal| {
            commit(&*commit_host, &signal).await
        });
    deliver(&host, &AbortSignal::default()).await?;
    assert_eq!(*persisted.borrow(), *field(&fixture, "cursor"));
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn journal_recovery_matches_typescript() -> TestResult {
    let fixtures: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/observability-companions/recovery.json"
    ))?;
    for fixture in fixtures {
        let runtime = field(&fixture, "runtime").as_bool().ok_or("runtime missing")?;
        let layout = field(&fixture, "layout").as_object().ok_or("layout missing")?;
        let names: Vec<_> = layout.keys().cloned().collect();
        let layout = layout.clone();
        let host = TokioHost::new()?
            .with_callback("journal.list", async move |_, _| Ok(json!(names)))
            .with_callback("journal.read", async move |name, _| {
                let content = name.as_str().and_then(|name| layout.get(name)).and_then(Value::as_str);
                let content = content.ok_or_else(|| HostError::Other("unknown segment".into()))?;
                let (complete, suffix) = content.rsplit_once('\n').unwrap_or(("", content));
                let lines: Vec<_> = complete.lines().map(|text| journal_frame(text, runtime)).collect();
                Ok(json!({ "lines": lines, "truncated": !suffix.is_empty() }))
            })
            .with_callback("journal.quarantine", async |fault, _| Ok(field(&fault, "name").clone()))
            .with_callback("journal.corrupt", async move |fault, _| {
                Err(journal_corruption(&fault, runtime))
            });
        let result = recover(&host, runtime, &AbortSignal::default()).await;
        let expected = field(&fixture, "expected");
        if let Some(message) = expected.get("message").and_then(Value::as_str) {
            assert_eq!(result, Err(HostError::Other(message.into())));
        } else {
            assert_eq!(result?, *expected);
        }
    }
    Ok(())
}

fn journal_frame(text: &str, runtime: bool) -> Value {
    let Ok(envelope) = serde_json::from_str::<Value>(text) else {
        return Value::Null;
    };
    let frame = json!({ "envelope": envelope, "runtime": runtime });
    let mut date = |_: &str, timestamp: Value| Ok(json!(timestamp == "2026-12-04T03:00:00.000Z"));
    if !matches!(dispatch("journal.envelope", &frame, &mut date), Ok(Value::Bool(true))) {
        return Value::Null;
    }
    let id = field(&envelope, if runtime { "itemId" } else { "eventId" });
    let payload = field(&envelope, "payloadJson");
    let event = payload
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok());
    if !matches!(
        dispatch("journal.event", &json!({ "event": event, "eventId": id }), &mut date),
        Ok(Value::Bool(true))
    ) {
        return Value::Null;
    }
    let id = id.as_str().unwrap_or_default();
    let key = if runtime { format!("event:{id}") } else { id.to_owned() };
    json!({ "key": key, "payload": payload })
}

fn journal_corruption(fault: &Value, runtime: bool) -> HostError {
    let label = if runtime {
        "runtime journal segment"
    } else {
        "journal segment"
    };
    let name = field(fault, "name").as_str().unwrap_or_default();
    HostError::Other(format!("{label} {name} has mid-file corruption"))
}

#[tokio::test(flavor = "current_thread")]
async fn remote_dispatch_effects_match_seeded_typescript_schedules() -> TestResult {
    let fixtures: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/remote.json"))?;
    for fixture in fixtures {
        let expected = field(&fixture, "expected");
        let steps = field(expected, "steps").as_array().ok_or("remote steps missing")?;
        let trace = Rc::new(RefCell::new(Vec::new()));
        let replies = replay_remote_steps(steps, &trace).await?;
        assert_eq!(json!(*trace.borrow()), *field(expected, "trace"));
        assert_eq!(json!(replies), *field(expected, "replies"));
    }
    Ok(())
}

async fn replay_remote_steps(steps: &[Value], trace: &Rc<RefCell<Vec<String>>>) -> Result<Vec<String>, Box<dyn Error>> {
    let mut replies = Vec::new();
    for (index, step) in steps.iter().enumerate() {
        let admitted = ai_agent_sdk::core::team::dispatch(
            "teamRemoteAdmit",
            &json!({
                "pending": index, "limit": 6,
            }),
            &mut |_, _| Ok(Value::Null),
        )
        .map_err(|error| error.message)?;
        if admitted == Value::Bool(false) {
            replies.push("Remote member has too many unsettled sends".to_owned());
            continue;
        }
        let outcome = field(step, "outcome").as_str().ok_or("outcome missing")?;
        replies.push(remote_step(index, outcome, Rc::clone(trace)).await?);
    }
    Ok(replies)
}

async fn remote_step(index: usize, outcome: &str, trace: Rc<RefCell<Vec<String>>>) -> Result<String, Box<dyn Error>> {
    let host = TokioHost::new()?
        .with_callback("remote.ready", {
            let abort = outcome == "abort" && index != 0;
            async move |_, _| {
                if abort {
                    Err(HostError::Other(format!("abort:{index}")))
                } else {
                    Ok(Value::Null)
                }
            }
        })
        .with_callback("remote.start", record_effect(&trace, "member-run-start".into()))
        .with_callback("remote.send", {
            let trace = Rc::clone(&trace);
            let outcome = outcome.to_owned();
            async move |_, _| {
                trace.borrow_mut().push(format!("send:{index}"));
                match outcome.as_str() {
                    "failure" => Err(HostError::Other("transport rejected".into())),
                    "abort" => Err(HostError::Other(format!("abort:{index}"))),
                    "oversize" => Ok(json!({"bytes": 256})),
                    _ => Ok(json!({"bytes": 96})),
                }
            }
        })
        .with_callback("remote.oversize", async |_, _| {
            Err(HostError::Other("linked A2A result exceeds the 128-byte limit".into()))
        })
        .with_callback("remote.succeeded", async |_, _| Ok(json!(true)))
        .with_callback("remote.finish", record_effect(&trace, "member-run-end".into()));
    match send_remote(&host, 128.0, &AbortSignal::default()).await {
        Ok(_) => Ok("response".into()),
        Err(HostError::Other(message)) => {
            if outcome != "abort" || index == 0 {
                trace.borrow_mut().push("member-run-error".into());
            }
            Ok(message)
        }
        Err(error) => Err(error.into()),
    }
}

fn record_effect(
    trace: &Rc<RefCell<Vec<String>>>,
    label: String,
) -> impl AsyncFn(Value, AbortSignal) -> Result<Value, HostError> + 'static {
    let trace = Rc::clone(trace);
    async move |_, _| {
        trace.borrow_mut().push(label.clone());
        Ok(Value::Null)
    }
}

#[test]
fn managed_worker_and_progress_decisions_match_typescript() -> TestResult {
    let fixtures: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/lifecycle.json"))?;
    for row in field(&fixtures, "workers")
        .as_array()
        .ok_or("worker recordings missing")?
    {
        let input = field(row, "input");
        let mut trace = Vec::new();
        ai_agent_sdk::core::team::dispatch("teamBeginWorker", &Value::Null, &mut |kind, _| {
            match kind {
                "unhold" => trace.extend(["start", "unhold"]),
                "run" => trace.extend(["status:running", "run", "watch"]),
                "status" => trace.push("status"),
                "owns" => trace.push("owns"),
                "closing" => trace.push("closing"),
                "aborted" => trace.push("aborted"),
                "registered" => trace.push("registered"),
                _ => {
                    return Err(ai_agent_sdk::core::io::bridge::policy::Fault::new(
                        "Error",
                        "unknown fixture effect",
                    ));
                }
            }
            Ok(if kind == "registered" {
                json!(input.get("stale") != Some(&Value::Bool(true)))
            } else {
                field(input, kind).clone()
            })
        })
        .map_err(|error| error.message)?;
        assert_eq!(json!(trace), *field(row, "expected"));
    }
    for row in field(&fixtures, "progress")
        .as_array()
        .ok_or("progress recordings missing")?
    {
        let observed = replay_progress(field(row, "input"));
        assert_eq!(observed, *field(row, "expected"));
    }
    Ok(())
}

fn replay_progress(input: &Value) -> Value {
    let flag = |field_name| field(input, field_name).as_bool().unwrap_or_default();
    let mut trace = Vec::new();
    let mut count = if flag("maxed") { 4 } else { 0 };
    let result = ai_agent_sdk::core::team::dispatch("teamProgressReport", &Value::Null, &mut |kind, payload| {
        Ok(match kind {
            "action" => {
                trace.extend(["targets".into(), "busy".into()]);
                let elapsed = if flag("stalled") { 1e9 } else { 0.0 };
                json!(ai_agent_sdk::core::interop::team_progress_report_action(
                    flag("busy"),
                    elapsed,
                    1_000.0
                ))
            }
            "stop" => {
                trace.push(format!("stop:{}", payload.as_str().unwrap_or_default()));
                Value::Null
            }
            "deliver" => {
                trace.push(kind.into());
                json!(field(input, "delivery").as_bool().unwrap_or(true))
            }
            "current" => json!(!flag("replaced")),
            "record" => {
                trace.push("retry".into());
                count += 1;
                Value::Null
            }
            "maxed" => json!(count >= 5),
            _ => {
                trace.push(kind.into());
                field(input, kind).clone()
            }
        })
    });
    json!({ "trace": trace, "count": count, "error": result.err().map(|error| error.message) })
}
