//! The answer of a person, and the arguments of a control as its hooks and its body see them.
use super::clarification::{Abort, Answer, Fault as Refusal, PublicResponse, Request, Settlement};
use crate::run_engine::{
    Fault, ToolOutcome,
    observation::record::Ended,
    protocol::{ToolFailure, ToolSettlementOutcome},
    report::Status,
    wire::{decode, encode},
};
use serde::Serialize;
use serde_json::{Value, json};

/// What an answer means to the run.
pub(in crate::run_engine) struct Reply {
    pub(in crate::run_engine) ended: Ended,
    pub(in crate::run_engine) outcome: ToolSettlementOutcome,
    /// What the consumers of the events hear. A broker that threw gave no response.
    pub(in crate::run_engine) response: Option<PublicResponse>,
    /// The person left the question. A question out of time does not count.
    pub(in crate::run_engine) left: bool,
}

impl Request {
    pub(in crate::run_engine) fn settle(&self, answer: Answer, timeout_ms: Option<u32>) -> Result<Reply, Fault> {
        let mut result = ToolOutcome {
            admitted: true,
            ..ToolOutcome::default()
        };
        let abort = PublicResponse::Abort(Abort::Abort);
        let mut left = false;
        let (status, response) = match self.receive(answer, timeout_ms) {
            Ok(Settlement::Answered {
                response,
                result: value,
            }) => {
                result.value = Some(value);
                (Status::Success, PublicResponse::Answered(response))
            }
            Ok(Settlement::Unanswered { result: value }) => {
                result.value = Some(value);
                (Status::Aborted, abort)
            }
            Ok(Settlement::Aborted) => {
                result.value = Some(json!({"aborted": true}));
                result.concludes_turn = true;
                left = true;
                (Status::Aborted, abort)
            }
            Ok(Settlement::Failed(thrown)) => {
                let thrown = thrown.of_body();
                return Ok(Reply {
                    ended: Ended::thrown(thrown.diagnostic.as_ref()),
                    // The body of the call failed, so its hooks hear of the result. A fatal error ends the run.
                    outcome: if thrown.is_fatal() {
                        ToolSettlementOutcome::Fault(thrown)
                    } else {
                        thrown.outcome().into()
                    },
                    response: None,
                    left,
                });
            }
            Err(Refusal::InvalidAnswer { response, message }) => {
                result.error = Some(ToolFailure {
                    extra: Default::default(),
                    code: "TOOL_FAILED".into(),
                    message,
                });
                (Status::Success, PublicResponse::Answered(response))
            }
            Err(Refusal::WrongRequest) => return Err(Fault::CompletionOrder),
        };
        Ok(Reply {
            ended: status.into(),
            outcome: result.into(),
            response: Some(response),
            left,
        })
    }
}

/// The arguments of a control as its hooks and its body see them. `None` names no control.
pub fn control_arguments(name: &str, args: &str) -> Option<Result<String, String>> {
    let read = || decode::<Value>(args).map_err(|error| error.to_string());
    match name {
        super::SUBMIT => Some(read().and_then(|args| write(&super::Submission::parse(args)?))),
        super::clarification::ASK => Some(read().and_then(|args| {
            let request = Request::from_args(String::new(), (0, 0), &args)?;
            write(&json!({ "questions": request.questions() }))
        })),
        _ => None,
    }
}

fn write(value: &impl Serialize) -> Result<String, String> {
    encode(value).map_err(|error| error.to_string())
}
