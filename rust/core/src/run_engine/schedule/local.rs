use super::{Action, AgentRun, Effect, Fault, Pending, SlotId, Step, ToolFailure, ToolOutcome, Transition};
use crate::run_engine::deep::clarification::{self, Answer, PublicResponse, Request};
use crate::run_engine::{
    Event, FailureDiagnostic, ModelFailure, ToolSettlement, observation::record::Ended,
    protocol::ToolSettlementOutcome, report::Status,
};

fn refused(error: ToolFailure) -> ToolOutcome {
    ToolOutcome {
        error: Some(error),
        ..ToolOutcome::default()
    }
}

impl AgentRun {
    pub(super) fn complete_local_tool(&mut self, slot: SlotId) -> Result<Transition, Fault> {
        let place = (self.config.turn, self.steps);
        let call = self.scheduled()?.calls.get(&slot).ok_or(Fault::CompletionOrder)?;
        let result = if call.tool_name == clarification::ASK {
            match Request::admit(call, place) {
                Ok(request) => return self.ask_person(slot, request).map(Transition::host),
                Err(error) => refused(error),
            }
        } else {
            match crate::run_engine::arguments::read(&call.raw_arguments) {
                Ok(input) => self.execute_self_check(input)?,
                Err(error) => refused(error),
            }
        };
        self.finish_local_tool(slot, result).map(Transition::Rust)
    }

    /// The host ran the hooks around the controls and gave their arguments back. Returns whether
    /// each control has its result. A question first needs its answer.
    pub(super) fn answer_controls(&mut self, step: &mut Step, results: &mut [ToolSettlement]) -> Result<bool, Fault> {
        if self.deep.is_none() {
            return Ok(true);
        }
        for settled in results {
            let call = self.scheduled()?.calls.get(&settled.slot).cloned();
            let Some(call) = call.filter(|call| self.is_control(&call.tool_name)) else {
                continue;
            };
            let ToolSettlementOutcome::Result { result } = &mut settled.outcome else {
                continue;
            };
            if result.error.is_some() {
                continue;
            }
            let input = result.value.take().unwrap_or_default();
            if call.tool_name == clarification::ASK {
                let place = (self.config.turn, self.steps);
                let request = Request::from_args(call.call_id, place, &input).map_err(|_| Fault::CompletionKind)?;
                let effect = self.ask_person(settled.slot, request)?;
                step.effects.push(effect);
                return Ok(false);
            }
            **result = self.execute_self_check(input)?;
        }
        Ok(true)
    }

    /// Go on behind the answer of a person.
    fn finish_question(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        result: impl Into<ToolSettlementOutcome>,
    ) -> Result<(), Fault> {
        let next = if self.scheduled()?.started.contains(&slot) {
            let outcome = result.into();
            self.settle_answers(step, vec![ToolSettlement { slot, outcome }])?
        } else {
            Some(self.finish_local_tool(slot, result)?)
        };
        next.map_or(Ok(()), |next| self.issue_action(step, next))
    }

    fn finish_local_tool(&mut self, slot: SlotId, result: impl Into<ToolSettlementOutcome>) -> Result<Action, Fault> {
        let scheduled = self.scheduled()?;
        scheduled.ready_results.insert(slot, result.into());
        Ok(scheduled.queue.started(slot)?)
    }

    fn ask_person(&mut self, slot: SlotId, request: Request) -> Result<Effect, Fault> {
        let timeout_ms = self.config.user_input.ok_or(Fault::InvalidConfig)?.timeout_ms;
        let run = self.deep.as_mut().ok_or(Fault::InvalidConfig)?;
        run.clarification = Some(request.clone());
        Ok(Effect::UserInput {
            id: self.next_id()?,
            slot,
            request: Box::new(request),
            timeout_ms,
        })
    }

    /// Tell everybody about the question. A consumer of the events may answer at once, so the
    /// broker had the question before.
    pub(super) fn announce_question(&mut self, step: &mut Step, slot: SlotId) -> Result<(), Fault> {
        let run = self.deep.as_ref().ok_or(Fault::InvalidConfig)?;
        let request = run.clarification.clone().ok_or(Fault::CompletionOrder)?;
        self.queue_notice("user-input-requested", || "The agent requested user input".into());
        if self.config.emit_events {
            step.events.push(Event::UserInputRequest {
                request: Box::new(request),
            });
            // The hooks hear about the question before the consumer.
            step.closing_events = 1;
        }
        step.effects.push(Effect::UserInputWait {
            id: self.next_id()?,
            slot,
        });
        Ok(())
    }

    /// A hook that heard of the question stops the run. The question fails, and the batch ends
    /// as it does behind any other call.
    pub(in crate::run_engine) fn stop_question(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        message: String,
    ) -> Result<(), Fault> {
        self.deep.as_mut().ok_or(Fault::InvalidConfig)?.clarification = None;
        let failure = ModelFailure::local(ModelFailure::HOOK_STOP, message.clone());
        self.end_wait(step, Ended::thrown(Some(&FailureDiagnostic::stopped(&failure))));
        let code = ModelFailure::HOOK_STOP.into();
        let result = ToolOutcome {
            admitted: true,
            ..refused(ToolFailure {
                extra: Default::default(),
                code,
                message,
            })
        };
        self.finish_question(step, slot, result)
    }

    pub(super) fn receive_clarification(&mut self, step: &mut Step, slot: SlotId, answer: Answer) -> Result<(), Fault> {
        let timeout_ms = self.config.user_input.ok_or(Fault::InvalidConfig)?.timeout_ms;
        let run = self.deep.as_mut().ok_or(Fault::InvalidConfig)?;
        let request = run.clarification.take().ok_or(Fault::CompletionOrder)?;
        let reply = request.settle(answer, timeout_ms)?;
        if matches!(reply.response, Some(PublicResponse::Answered(_))) {
            run.answered_clarification();
        }
        run.left |= reply.left;
        self.end_wait(step, reply.ended);
        if self.config.emit_events
            && let Some(response) = reply.response
        {
            step.events.push(Event::UserInputResponse {
                request: Box::new(request),
                response,
            });
        }
        self.finish_question(step, slot, reply.outcome)
    }

    /// The broker can have the question although nobody else heard of it yet.
    pub(in crate::run_engine) fn abort_clarification(&mut self, step: &mut Step, performed: bool) {
        let Some(request) = self.deep.as_mut().and_then(|run| run.clarification.take()) else {
            return;
        };
        let unheard = matches!(self.pending.as_slice(), [Pending::UserInput(..)]);
        if unheard && !performed {
            return;
        }
        self.end_wait(step, Status::Aborted.into());
        if self.config.emit_events {
            if unheard {
                step.events.push(Event::UserInputRequest {
                    request: Box::new(request.clone()),
                });
            }
            step.events.push(Event::UserInputResponse {
                request: Box::new(request),
                response: PublicResponse::Abort(clarification::Abort::Abort),
            });
        }
    }
}
