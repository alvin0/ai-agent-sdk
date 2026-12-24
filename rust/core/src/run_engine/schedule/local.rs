use super::{Action, AgentRun, Effect, Fault, SlotId, Step, ToolOutcome, Transition};
use crate::run_engine::deep::clarification::{self, Answer, PublicResponse, Request, Settlement};
use crate::run_engine::{
    Event,
    protocol::{ToolFailure, ToolSettlementOutcome},
    report::Status,
};
use serde_json::json;

impl AgentRun {
    pub(super) fn complete_local_tool(&mut self, step: &mut Step, slot: SlotId) -> Result<Transition, Fault> {
        let call = self.scheduled()?.calls.get(&slot).ok_or(Fault::CompletionOrder)?;
        if call.tool_name == clarification::ASK {
            let call = call.clone();
            return self.request_clarification(step, slot, &call);
        }
        let raw = call.raw_arguments.clone();
        let result = self.execute_self_check(&raw)?;
        self.finish_local_tool(slot, result).map(Transition::Rust)
    }

    fn finish_local_tool(&mut self, slot: SlotId, result: impl Into<ToolSettlementOutcome>) -> Result<Action, Fault> {
        let scheduled = self.scheduled()?;
        scheduled.ready_results.insert(slot, result.into());
        Ok(scheduled.queue.started(slot)?)
    }

    fn request_clarification(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        call: &crate::run_engine::ToolCall,
    ) -> Result<Transition, Fault> {
        let timeout_ms = self.config.user_input.ok_or(Fault::InvalidConfig)?.timeout_ms;
        let request = match Request::admit(call, (self.config.turn, self.steps)) {
            Ok(request) => request,
            Err(message) => {
                let result = input_failure("INVALID_ARGUMENTS", format!("invalid arguments: {message}"));
                return self.finish_local_tool(slot, result).map(Transition::Rust);
            }
        };
        let run = self.deep.as_mut().ok_or(Fault::InvalidConfig)?;
        run.clarification = Some(request.clone());
        self.queue_notice("user-input-requested", || "The agent requested user input".into());
        if self.config.emit_events {
            step.events.push(Event::UserInputRequest {
                request: Box::new(request.clone()),
            });
        }
        Ok(Transition::Host(Effect::UserInput {
            id: self.next_id()?,
            slot,
            request: Box::new(request),
            timeout_ms,
        }))
    }

    pub(super) fn receive_clarification(&mut self, step: &mut Step, slot: SlotId, answer: Answer) -> Result<(), Fault> {
        let timeout_ms = self.config.user_input.ok_or(Fault::InvalidConfig)?.timeout_ms;
        let run = self.deep.as_mut().ok_or(Fault::InvalidConfig)?;
        let request = run.clarification.take().ok_or(Fault::CompletionOrder)?;
        let outcome = request.receive(answer, timeout_ms);
        let mut result = ToolOutcome {
            admitted: true,
            ..ToolOutcome::default()
        };
        let event = match outcome {
            Ok(Settlement::Answered {
                response,
                result: value,
            }) => {
                run.answered_clarification();
                self.approval_operations.record(Status::Success);
                result.value = Some(value);
                Some(PublicResponse::Answered(response))
            }
            Ok(Settlement::Unanswered { result: value }) => {
                self.approval_operations.record(Status::Aborted);
                result.value = Some(value);
                Some(PublicResponse::Abort(clarification::Abort::Abort))
            }
            Ok(Settlement::Aborted) => {
                self.approval_operations.record(Status::Aborted);
                result.value = Some(json!({"aborted": true}));
                result.concludes_turn = true;
                Some(PublicResponse::Abort(clarification::Abort::Abort))
            }
            Ok(Settlement::Failed(thrown)) => {
                self.approval_operations.record(Status::Error);
                let next = self.finish_local_tool(slot, ToolSettlementOutcome::Fault(thrown.of_body()))?;
                return self.issue_action(step, next);
            }
            Err(clarification::Fault::WrongRequest) => return Err(Fault::CompletionOrder),
            Err(clarification::Fault::InvalidAnswer { response, message }) => {
                self.approval_operations.record(Status::Success);
                result.error = Some(ToolFailure {
                    code: "TOOL_FAILED".into(),
                    message,
                });
                run.answered_clarification();
                Some(PublicResponse::Answered(response))
            }
        };
        if self.config.emit_events
            && let Some(response) = event
        {
            step.events.push(Event::UserInputResponse {
                request: Box::new(request),
                response,
            });
        }
        let next = self.finish_local_tool(slot, result)?;
        self.issue_action(step, next)
    }

    pub(in crate::run_engine) fn abort_clarification(&mut self, step: &mut Step) {
        let Some(request) = self.deep.as_mut().and_then(|run| run.clarification.take()) else {
            return;
        };
        self.approval_operations.record(Status::Aborted);
        if self.config.emit_events {
            step.events.push(Event::UserInputResponse {
                request: Box::new(request),
                response: PublicResponse::Abort(clarification::Abort::Abort),
            });
        }
    }
}

fn input_failure(code: &str, message: String) -> ToolOutcome {
    ToolOutcome {
        error: Some(ToolFailure {
            code: code.into(),
            message,
        }),
        ..ToolOutcome::default()
    }
}
