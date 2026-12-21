use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError, Value},
        runtime::{StreamPlan, cooldown, run_call, run_stream},
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, io, rc::Rc};

#[derive(Default)]
struct Recording {
    requests: Vec<Value>,
    retries: Vec<Value>,
    switches: Vec<Value>,
    chunks: Vec<Value>,
}

impl Recording {
    fn request(&mut self, provider: &str, model: &str) {
        self.requests
            .push(json!({ "provider": provider, "model": model, "messages": [] }));
    }

    fn progress(&mut self) {
        self.chunks
            .push(json!({ "type": "usage-progress", "usage": { "inputTokens": 3 } }));
    }

    fn snapshot(&self) -> Value {
        json!({ "requests": self.requests, "retries": self.retries, "switches": self.switches, "chunks": self.chunks })
    }
}

#[derive(Default)]
struct Primary {
    attempt: u32,
    read: u32,
}

fn primary_plan() -> StreamPlan {
    StreamPlan::Retry {
        always: false,
        has_signal: false,
        cap: 4096.0,
        max_retries: 1.0,
        initial_delay_ms: 1.0,
        max_delay_ms: 10_000.0,
        jitter_ratio: 0.0,
        retryable_codes: vec!["SERVER".into()],
    }
}

async fn primary(recording: Rc<RefCell<Recording>>) -> Result<(), Value> {
    let state = Rc::new(RefCell::new(Primary::default()));
    let open = Rc::clone(&state);
    let read = Rc::clone(&state);
    let open_record = Rc::clone(&recording);
    let retry_record = Rc::clone(&recording);
    let host = TokioHost::new()
        .map_err(|error| json!(error.to_string()))?
        .with_callback("open", async move |_, _| {
            let mut state = open.borrow_mut();
            state.attempt += 1;
            state.read = 0;
            open_record.borrow_mut().request("first", "sample");
            Ok(Value::Null)
        })
        .with_callback("read", async move |inspect_prefix, _| {
            assert_eq!(inspect_prefix, json!(true));
            let mut state = read.borrow_mut();
            state.read += 1;
            match state.read {
                1 => Ok(json!({ "kind": "progress", "id": 1 })),
                2 => Ok(json!({
                    "kind": "chunk", "id": 2,
                    "prefix": { "delta": true, "start": false, "end": false, "endsReasoning": false, "block": 0 },
                })),
                _ => Err(HostError::Callback(
                    json!({ "code": if state.attempt == 1 { "SERVER" } else { "AUTH" } }),
                )),
            }
        })
        .with_callback("close", async |_, _| Ok(Value::Null))
        .with_callback("failure", async |payload, _| {
            let code = payload.pointer("/cause/code");
            Ok(json!({ "id": 1, "code": code }))
        })
        .with_callback("random", async |_, _| Ok(json!(0.5)))
        .with_callback("retry", async move |event, _| {
            assert_eq!(event.get("attempt").and_then(Value::as_f64), Some(1.0));
            assert_eq!(event.get("delayMs").and_then(Value::as_f64), Some(1.0));
            retry_record.borrow_mut().retries.push(json!({
                "attempt": 1, "delayMs": 1,
                "code": "SERVER",
            }));
            Ok(Value::Null)
        });
    run_stream(&host, primary_plan(), &AbortSignal::default(), async |event| {
        match event.get("kind").and_then(Value::as_str) {
            Some("progress") => recording.borrow_mut().progress(),
            Some("terminal") if event.get("reason") == Some(&json!("error")) => {}
            _ => return Err(json!({ "unexpectedPrimaryEvent": event })),
        }
        Ok(())
    })
    .await
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_retry_and_failover() -> Result<(), Box<dyn Error>> {
    let expected: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/runtime/generation.json"))?;
    let recording = Rc::new(RefCell::new(Recording::default()));
    let open_record = Rc::clone(&recording);
    let trip_record = Rc::clone(&recording);
    let member = Rc::new(RefCell::new(0));
    let opened = Rc::clone(&member);
    let host = TokioHost::new()?
        .with_callback("open", async move |value, _| {
            let next = value
                .as_u64()
                .ok_or_else(|| HostError::Other("missing member".into()))?;
            *opened.borrow_mut() = next;
            if next == 0 {
                primary(Rc::clone(&open_record)).await.map_err(HostError::Callback)?;
            } else {
                open_record.borrow_mut().request("second", "alternate");
            }
            Ok(Value::Null)
        })
        .with_callback("read", async move |inspect_prefix, _| {
            assert_eq!(inspect_prefix, json!(false));
            if *member.borrow() == 0 {
                Ok(json!({ "kind": "error", "id": 1 }))
            } else {
                Ok(json!({ "kind": "chunk", "id": 2 }))
            }
        })
        .with_callback("close", async |_, _| Ok(Value::Null))
        .with_callback("failure", async |payload, _| {
            Ok(json!({ "id": payload.get("id"), "code": "AUTH" }))
        })
        .with_callback("generation", async |_, _| Ok(json!(0)))
        .with_callback("succeed", async |_, _| Ok(Value::Null))
        .with_callback("eligible", async |_, _| Ok(json!(true)))
        .with_callback("trip", async move |step, _| {
            assert_eq!(step.get("member"), Some(&json!(0)));
            assert_eq!(step.get("next"), Some(&json!(1)));
            assert_eq!(cooldown("AUTH", f64::NAN), 300_000.0);
            trip_record.borrow_mut().switches.push(json!({
                "from": "first", "to": "second", "cooldownMs": 300_000
            }));
            Ok(Value::Null)
        });
    run_stream(
        &host,
        StreamPlan::Failover { order: vec![0, 1] },
        &AbortSignal::default(),
        async |event| {
            assert_eq!(event, json!({ "kind": "forward", "ids": [2], "member": 1 }));
            recording.borrow_mut().chunks.extend([
                json!({ "type": "text-delta", "index": 0, "text": "recovered" }),
                json!({ "type": "finish", "reason": { "kind": "stop" } }),
            ]);
            Ok(())
        },
    )
    .await
    .map_err(|error| io::Error::other(error.to_string()))?;
    assert_eq!(recording.borrow().snapshot(), expected);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn finalizes_after_a_middleware_exception() -> Result<(), Box<dyn Error>> {
    let effects = Rc::new(RefCell::new(Vec::new()));
    let begin = Rc::clone(&effects);
    let terminal = Rc::clone(&effects);
    let thrown = json!({ "handle": 27 });
    let middleware_error = thrown.clone();
    let host = TokioHost::new()?
        .with_callback("begin", async move |_, _| {
            begin.borrow_mut().push("begin");
            Err(HostError::Callback(middleware_error.clone()))
        })
        .with_callback("complete", async move |result, _| {
            assert_eq!(result, json!({ "failed": true }));
            terminal.borrow_mut().push("complete");
            Ok(Value::Null)
        });
    let result = run_call(&host, &AbortSignal::default(), async |_| {
        Err(json!({ "unexpected": "pump after failed initialization" }))
    })
    .await;
    assert_eq!(result, Err(thrown));
    assert_eq!(*effects.borrow(), ["begin", "complete"]);
    Ok(())
}
