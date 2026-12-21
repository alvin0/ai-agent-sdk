use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_loop::{config, hooks},
        io::{AbortController, HostError},
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, future::pending, rc::Rc};

fn entries<'a>(recording: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    recording.get(key).and_then(Value::as_array).into_iter().flatten()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

type Events = Rc<RefCell<Vec<Value>>>;

fn hook_host(kind: &str, value: Value, caller: AbortController, events: &Events) -> Result<TokioHost, HostError> {
    let started = events.clone();
    let called = events.clone();
    let cancelled = events.clone();
    let ended = events.clone();
    let timeout = matches!(kind, "timeout" | "teardown").then_some(1);
    let hangs = kind == "teardown";
    let kind = kind.to_owned();
    Ok(TokioHost::new()?
        .with_callback("start", async move |_, _| {
            started.borrow_mut().push(json!("start"));
            Ok(json!({ "timeout": timeout, "teardown": 20 }))
        })
        .with_callback("await", async move |_, _| {
            called.borrow_mut().push(json!("callback"));
            match kind.as_str() {
                "success" => Ok(value.clone()),
                "throw" => Err(HostError::Callback(json!({ "handle": 42 }))),
                "abort" => {
                    caller.abort(json!({ "handle": 42 }));
                    pending().await
                }
                _ => pending().await,
            }
        })
        .with_callback("cancel", async move |deadline, _| {
            let reason = if deadline == true { "TimeoutError" } else { "caller" };
            cancelled.borrow_mut().push(json!(reason));
            Ok(json!({ "cancelled": true, "deadline": deadline }))
        })
        .with_callback(
            "settle",
            async move |_, _| {
                if hangs { pending().await } else { Ok(Value::Null) }
            },
        )
        .with_callback("end", async move |value, _| {
            ended
                .borrow_mut()
                .push(value.get("status").cloned().unwrap_or_default());
            Ok(Value::Null)
        })
        .with_callback("reject", async |value, _| Err(HostError::Callback(value))))
}

fn replay_limits(recording: &Value) -> Result<(), Box<dyn Error>> {
    for row in entries(recording, "limits") {
        let value = text(row, "value").parse::<f64>()?;
        let rule = match text(row, "kind") {
            "positiveFinite" => "finite",
            "positiveSafeInteger" => "integer",
            _ => "timer",
        };
        let result = config::dispatch(
            "turnPositive",
            &json!({ "value": value, "name": "limit", "rule": rule }),
            &mut |_, _| Ok(Value::Null),
        );
        if let Some(error) = row.get("error") {
            assert_eq!(json!(result.err().map(|fault| fault.message)), *error);
        } else {
            assert!(result.is_ok());
            assert_eq!(Some(value), row.get("output").and_then(Value::as_f64));
        }
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn seeded_typescript_turn_policies() -> Result<(), Box<dyn Error>> {
    let recording: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/turn-policy/typescript.json"
    ))?;
    replay_limits(&recording)?;
    for row in entries(&recording, "hooks") {
        let kind = text(row, "kind");
        let value = row.get("index").cloned().unwrap_or_default();
        let caller = AbortController::new();
        let events = Rc::new(RefCell::new(Vec::new()));
        let host = hook_host(kind, value, caller.clone(), &events)?;
        let outcome = hooks::run(&host, &json!({"name": "fixture"}), &caller.signal()).await;
        assert_eq!(row.get("events"), Some(&json!(*events.borrow())), "{row}");
        match kind {
            "success" => assert_eq!(outcome.ok().as_ref(), row.get("value")),
            "throw" => assert_eq!(outcome, Err(json!({ "handle": 42 }))),
            "abort" => assert_eq!(outcome, Err(json!({ "cancelled": true, "deadline": false }))),
            _ => {
                let fault = outcome.err().unwrap_or_default();
                assert_eq!(fault.get("code"), row.get("code"));
                assert_eq!(fault.get("message"), row.get("message"));
            }
        }
    }
    Ok(())
}

#[test]
fn seeded_typescript_dispatch_plans() -> Result<(), Box<dyn Error>> {
    use ai_agent_sdk::core::agent_loop::dispatch;
    let recording: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/turn-policy/dispatch.json"))?;
    for row in entries(&recording, "cases") {
        let host = row.get("host").unwrap_or(&Value::Null);
        let result = dispatch::prepare(row.get("input").unwrap_or(&Value::Null), &mut |effect, payload| {
            let output = match effect {
                "tokens" | "time" => host.get(effect),
                "exempt" => payload
                    .as_u64()
                    .and_then(|at| usize::try_from(at).ok())
                    .and_then(|at| host.get("exempt")?.get(at)),
                _ => None,
            };
            Ok(output.cloned().unwrap_or_default())
        })?;
        let mut expected = row.get("output").cloned().unwrap_or_default();
        for key in ["remaining", "dispatchLimit", "admissionLimit"] {
            if let Some(field) = expected.get_mut(key)
                && let Some(number) = field.as_f64()
            {
                *field = json!(number);
            }
        }
        assert_eq!(result, expected);
    }
    Ok(())
}
