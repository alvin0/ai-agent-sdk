use ai_agent_sdk::{
    TokioHost,
    core::{
        agent_loop::{request_summary, round},
        io::{AbortSignal, HostError, Value},
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, rc::Rc};

#[derive(Default)]
struct Replay {
    actions: Vec<Value>,
    checkpoints: u32,
    request: Value,
}

impl Replay {
    fn effect(&mut self, name: &str) -> Result<Value, HostError> {
        match name {
            "beforeStep" => self.actions.push(json!(["before", "standard", ["original"]])),
            "project" => self.request = json!(["additional", "original"]),
            "checkpoint" => {
                self.actions.push(json!(["checkpoint", self.request]));
                self.checkpoints += 1;
                if self.checkpoints == 1 {
                    self.actions.push(json!([
                        "retry",
                        "CHECKPOINT_FAILED",
                        "history checkpoint failed: first checkpoint failed"
                    ]));
                    return Ok(json!(true));
                }
            }
            "startRound" => self.actions.push(json!(["span", self.summary()?])),
            "streamRound" => self.actions.push(json!(["stream", self.request])),
            "stopped" | "finishRound" => {}
            _ => return Err(HostError::Callback(json!({ "unexpected": name }))),
        }
        Ok(json!(false))
    }

    fn summary(&self) -> Result<Value, HostError> {
        let count = self.request.as_array().map_or(0, Vec::len);
        request_summary(&json!(count), &mut |effect, index| {
            Ok(match effect {
                "last" => self
                    .request
                    .as_array()
                    .and_then(|messages| messages.last())
                    .cloned()
                    .unwrap_or_default(),
                "system" => json!(concat!(
                    "Work as a bounded tool-using agent. Use available tools proactively when they materially ",
                    "improve correctness. Stay within the configured iteration budget, then give the best ",
                    "final answer supported by the gathered results."
                )),
                "message" => {
                    let text = index
                        .as_u64()
                        .and_then(|index| usize::try_from(index).ok())
                        .and_then(|index| self.request.get(index));
                    json!({ "role": "user", "producer": "user", "blocks": [{ "type": "text", "text": text }] })
                }
                _ => Value::Null,
            })
        })
        .map_err(|error| HostError::Callback(json!({ "message": error.message })))
    }
}

#[tokio::test]
async fn replays_checkpoint_and_request_preview() -> Result<(), Box<dyn Error>> {
    let fixture: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/agent-loop/model-round-request.json"
    ))?;
    let replay = Rc::new(RefCell::new(Replay::default()));
    let mut host = TokioHost::new()?;
    for effect in [
        "stopped",
        "beforeStep",
        "project",
        "checkpoint",
        "startRound",
        "streamRound",
        "finishRound",
    ] {
        let replay = Rc::clone(&replay);
        host = host.with_callback(effect, async move |_, _| replay.borrow_mut().effect(effect));
    }
    let signal = AbortSignal::default();
    for _ in 0..2 {
        round::run(&host, &signal).await.map_err(|error| error.to_string())?;
    }
    assert_eq!(replay.borrow().actions, fixture);
    Ok(())
}
