use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_loop::stream::{Limits, run},
        io::{AbortController, AbortSignal, HostError, Value},
        protocol::{Admission, StreamAdmission},
    },
};
use serde_json::json;
use std::{cell::RefCell, collections::VecDeque, error::Error, future::pending, rc::Rc};

#[derive(Default)]
struct Replay {
    source: VecDeque<Value>,
    read_stop: AbortController,
    opened: bool,
    blocked: bool,
    max_request_bytes: Option<u64>,
    pulls: usize,
    pumps: usize,
    abort_message: Option<String>,
    deltas: Vec<Value>,
    reason: Option<Value>,
}

impl Replay {
    fn call(&mut self, operation: &str, value: Value) -> Result<Value, HostError> {
        match operation {
            "requestSize" => Ok(json!(self.max_request_bytes.map_or(160, |limit| limit + 1))),
            "openStream" => {
                self.opened = true;
                Ok(Value::Null)
            }
            "finishChunk" => {
                self.reason = Some(value);
                Ok(Value::Null)
            }
            "abortStream" => {
                if self.abort_message.is_none() {
                    self.abort_message = value.as_str().map(str::to_owned);
                    self.read_stop.abort(value);
                }
                Ok(Value::Null)
            }
            "recordReport" | "closeStream" => Ok(Value::Null),
            _ => Err(HostError::Other(format!("Unknown effect {operation}"))),
        }
    }

    fn drain(&mut self, limits: &Value) -> Result<Option<Value>, HostError> {
        let mut admission = StreamAdmission::new(
            limits.get("maxEvents").and_then(Value::as_f64).unwrap_or(f64::INFINITY),
            limits.get("maxBytes").and_then(Value::as_f64).unwrap_or(f64::INFINITY),
        );
        while let Some(chunk) = self.source.pop_front() {
            self.pulls += 1;
            let bytes = serde_json::to_vec(&chunk)
                .map_err(|error| HostError::Other(error.to_string()))?
                .len();
            let count = u32::try_from(bytes).map_err(|error| HostError::Other(error.to_string()))?;
            let decision = admission.check(f64::from(count));
            if decision != Admission::Publish {
                return Ok(Some(json!({ "rejection": decision as u32 })));
            }
            match chunk.get("type").and_then(Value::as_str) {
                Some("finish") => {
                    self.reason = chunk.get("reason").cloned();
                    admission.observe(ai_agent_sdk::core::protocol::ChunkKind::Finish, None);
                }
                Some("text-delta") => self.deltas.push(json!({ "type": "text-delta",
                    "text": chunk.get("text"), "phase": "unknown" })),
                _ => {}
            }
        }
        Ok((!self.blocked).then_some(Value::Null))
    }
}

fn host(replay: &Rc<RefCell<Replay>>) -> Result<TokioHost, HostError> {
    let mut host = TokioHost::new()?;
    for operation in [
        "requestSize",
        "openStream",
        "finishChunk",
        "abortStream",
        "recordReport",
    ] {
        let state = Rc::clone(replay);
        host = host.with_callback(operation, async move |value, _| {
            state.borrow_mut().call(operation, value)
        });
    }
    let state = Rc::clone(replay);
    host = host.with_callback("closeStream", async move |_, _| {
        let blocked = state.borrow().blocked;
        if blocked { pending().await } else { Ok(Value::Null) }
    });
    let state = Rc::clone(replay);
    host = host.with_callback("idleElapsed", async move |_, _| {
        Ok(if state.borrow().blocked { json!(10) } else { json!(0) })
    });
    let state = Rc::clone(replay);
    Ok(host.with_callback("pumpStream", async move |limits, _| {
        let signal = {
            let mut state = state.borrow_mut();
            state.pumps += 1;
            if let Some(result) = state.drain(&limits)? {
                return Ok(result);
            }
            state.pulls += 1;
            state.read_stop.signal()
        };
        Ok(json!({ "interrupted": signal.aborted().await }))
    }))
}

#[tokio::test]
async fn replays_turn_stream_admission_and_deadlines() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/turn-stream/typescript.json"
    ))?;
    for row in rows {
        let name = row.get("name").and_then(Value::as_str).unwrap_or_default();
        let max_request_bytes = row.get("maxModelRequestBytes").and_then(Value::as_u64);
        let limits: Limits = serde_json::from_value(json!({
            "modelTimeoutMs": row.get("modelTimeoutMs"),
            "modelIdleTimeoutMs": row.get("modelIdleTimeoutMs").and_then(Value::as_u64).unwrap_or(600_000),
            "maxRequestBytes": max_request_bytes.unwrap_or(32 * 1024 * 1024),
            "maxResponseBytes": row.get("maxModelResponseBytes").and_then(Value::as_u64).unwrap_or(32 * 1024 * 1024),
            "maxStreamEvents": row.get("maxModelStreamEvents"),
            "teardownTimeoutMs": 10,
        }))?;
        let replay = Rc::new(RefCell::new(Replay {
            source: serde_json::from_value(row.get("chunks").cloned().unwrap_or_default())?,
            blocked: row.get("block") == Some(&Value::Bool(true)),
            max_request_bytes,
            ..Replay::default()
        }));
        let result = run(&host(&replay)?, &AbortSignal::default(), limits).await;
        assert_eq!(result, Ok(Value::Null), "{name}");
        let actual = replay.borrow();
        assert_eq!(Some(&json!(actual.opened)), row.get("opened"), "{name}");
        assert_eq!(actual.pumps, usize::from(actual.opened), "{name}");
        assert_eq!(Some(&json!(actual.pulls)), row.get("pulls"), "{name}");
        assert_eq!(
            actual.abort_message.as_deref(),
            row.get("abortMessage")
                .and_then(Value::as_str)
                .filter(|message| *message != "turn event consumer stopped"),
            "{name}"
        );
        let events = row.get("events").and_then(Value::as_array).ok_or("missing events")?;
        let deltas: Vec<_> = events
            .iter()
            .filter(|event| event.get("type") == Some(&json!("text-delta")))
            .cloned()
            .collect();
        assert_eq!(actual.deltas, deltas, "{name}");
        if let Some(error) = actual.reason.as_ref().and_then(|reason| reason.get("failure")) {
            let expected = events.iter().find_map(|event| event.pointer("/reason/failure"));
            assert_eq!(Some(error), expected, "{name}");
        } else {
            assert_eq!(
                row.pointer("/events/1/reason/kind"),
                Some(&json!("completed")),
                "{name}"
            );
            assert_eq!(
                actual.reason.as_ref().and_then(|reason| reason.get("kind")),
                Some(&json!("stop")),
                "{name}"
            );
        }
    }
    Ok(())
}
