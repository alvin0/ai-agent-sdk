//! A program's explicit clarification grant retains one validated request
//! until its broker replies. The host cannot substitute another call's answer.
use super::clarification::{Answer, Fault as AnswerFault, Policy, Request, Settlement};
use crate::run_engine::{
    Fault, WireFault,
    wire::{decode, encode},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    turn: u32,
    step: u32,
    call_id: String,
    args: Value,
    timeout_ms: Option<u32>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Completion {
    Answer { value: Value },
    Conclude { value: Value },
    Failed { message: String },
}

pub struct ProgramQuestion {
    request: Option<Request>,
    timeout_ms: Option<u32>,
}

impl ProgramQuestion {
    pub fn new(packet: &str) -> Result<Self, String> {
        let Input {
            turn,
            step,
            call_id,
            args,
            timeout_ms,
        } = decode(packet).map_err(|error| error.to_string())?;
        if call_id.is_empty() || !(Policy { timeout_ms }).valid() {
            return Err("Invalid user input call identity or timeout".into());
        }
        let request = Request::from_args(call_id, (turn, step), &args)?;
        Ok(Self {
            request: Some(request),
            timeout_ms,
        })
    }

    pub fn request(&self) -> Result<String, WireFault> {
        encode(self.request.as_ref().ok_or(WireFault::Run(Fault::Finished))?)
    }

    pub fn receive(&mut self, packet: &str) -> Result<String, WireFault> {
        let answer: Answer = decode(packet)?;
        let request = self.request.as_ref().ok_or(WireFault::Run(Fault::Finished))?;
        let reply = match request.receive(answer, self.timeout_ms) {
            Ok(Settlement::Answered { result, .. } | Settlement::Unanswered { result }) => {
                Completion::Answer { value: result }
            }
            Ok(Settlement::Aborted) => Completion::Conclude {
                value: json!({"aborted": true}),
            },
            Ok(Settlement::Failed(thrown)) => Completion::Failed {
                message: thrown.failure().message,
            },
            Err(AnswerFault::InvalidAnswer { message, .. }) => Completion::Failed { message },
            Err(AnswerFault::WrongRequest) => return Err(WireFault::Run(Fault::CompletionOrder)),
        };
        let result = encode(&reply)?;
        self.request = None;
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unrelated_and_duplicate_answers() -> Result<(), String> {
        let mut question = ProgramQuestion::new(
            &json!({
                "turn":1, "step":1, "callId":"nested:1",
                "args":{"questions":[{"id":"pick","header":"Pick","question":"Choose",
                "options":[{"label":"A","description":"First"},{"label":"B","description":"Second"}]}]}
            })
            .to_string(),
        )?;
        assert!(question.receive(r#"{"kind":"aborted","requestId":"other"}"#).is_err());
        let answer = r#"{"kind":"aborted","requestId":"nested:1"}"#;
        let reply = question.receive(answer).map_err(|error| error.to_string())?;
        assert_eq!(reply, r#"{"kind":"conclude","value":{"aborted":true}}"#);
        assert!(question.request().is_err());
        assert!(question.receive(answer).is_err());
        Ok(())
    }
}
