//! A program asks a person. The body of the control only gives its arguments back. Then the child
//! waits for the answer, as a call of the model does.
use super::{
    Child, Completion, Effect, HostValueId, Phase, PolicyEffect, PolicyReceipt, Step, ToolOutcome,
    ToolSettlementOutcome,
};
use crate::run_engine::{
    Event, Fault,
    deep::clarification::{ASK, Policy, Request},
    lifecycle_hooks::dispatch::Wave,
    program::work::Answered,
    protocol::{ModelFailure, ToolFailure},
};

/// How long a question of a program waits, and the turn and the step that it belongs to.
#[derive(Clone, Copy)]
pub(in crate::run_engine) struct Asks {
    pub(in crate::run_engine) policy: Policy,
    pub(in crate::run_engine) place: (u32, u32),
}

pub(super) struct Question {
    args: HostValueId,
    request: Request,
    stage: Stage,
}

enum Stage {
    /// The broker gets the question first. A consumer of the events may answer at once.
    Opening,
    Telling(Wave),
    Waiting,
}

impl Question {
    pub(super) const fn args(&self) -> HostValueId {
        self.args
    }

    pub(super) const fn accepts(&self, receipt: &Completion) -> bool {
        matches!(
            (&self.stage, receipt),
            (Stage::Opening, Completion::Asked {})
                | (Stage::Telling(_), Completion::Authorized { .. })
                | (Stage::Waiting, Completion::Answered { .. })
        )
    }
}

impl super::Config {
    /// The hooks of the application around tools do not see a control.
    pub(super) fn of_tool(mut self, name: &str) -> Self {
        if name != ASK {
            self.asks = None;
        } else if self.asks.is_some() {
            self.callbacks.clear();
        }
        self
    }
}

impl Child {
    /// The question that this result of the control holds.
    pub(super) fn question(
        &self,
        args: Option<HostValueId>,
        outcome: &ToolSettlementOutcome,
    ) -> std::result::Result<Option<Question>, Fault> {
        let (Some(args), Some(asks), ToolSettlementOutcome::Result { result }) = (args, self.config.asks, outcome)
        else {
            return Ok(None);
        };
        let Some(input) = result.value.as_ref().filter(|_| result.error.is_none()) else {
            return Ok(None);
        };
        let request =
            Request::from_args(self.call.call_id.clone(), asks.place, input).map_err(|_| Fault::CompletionKind)?;
        Ok(Some(Question {
            args,
            request,
            stage: Stage::Opening,
        }))
    }

    pub(super) fn ask(&mut self, question: Question) -> std::result::Result<Step<'_>, Fault> {
        self.wait_for(question, |child, request| Effect::Ask {
            request,
            timeout_ms: child.config.asks.and_then(|asks| asks.policy.timeout_ms),
        })
    }

    /// Everybody knows the question now.
    fn wait(&mut self, question: Question) -> std::result::Result<Step<'_>, Fault> {
        self.wait_for(question, |_, request| Effect::Answer { request, waits: true })
    }

    fn wait_for(
        &mut self,
        question: Question,
        effect: impl for<'a> FnOnce(&Self, &'a Request) -> Effect<'a>,
    ) -> std::result::Result<Step<'_>, Fault> {
        self.phase = Phase::Asking(Box::new(question));
        let Phase::Asking(question) = &self.phase else {
            return Err(Fault::CompletionKind);
        };
        Ok(self.effect(effect(self, &question.request)))
    }

    /// The control failed. The callbacks behind it hear that before the run stops.
    fn halt(&mut self, args: HostValueId, message: String) -> std::result::Result<Step<'_>, Fault> {
        self.halted = Some(message.clone());
        let answered = Answered::stopped(ModelFailure::HOOK_STOP, &message);
        let failed = ToolOutcome {
            error: Some(ToolFailure {
                extra: Default::default(),
                code: "TOOL_FAILED".into(),
                message,
            }),
            ..ToolOutcome::default()
        };
        let mut step = self.settled(Some(args), failed.into())?;
        step.answered = Some(answered);
        Ok(step)
    }

    pub(super) fn questioned(
        &mut self,
        mut question: Question,
        reply: Completion,
    ) -> std::result::Result<Step<'_>, Fault> {
        match (std::mem::replace(&mut question.stage, Stage::Waiting), reply) {
            (Stage::Opening, Completion::Asked {}) => {
                let hooks = self.config.lifecycle.as_ref();
                let Some((wave, notice)) = hooks.and_then(|registry| registry.child_question()) else {
                    return self.wait(question);
                };
                let tell = PolicyEffect::Hook {
                    wave: wave.clone(),
                    args: question.args,
                    reason: None,
                    by: None,
                    notice: Some(notice),
                };
                question.stage = Stage::Telling(wave);
                self.phase = Phase::Asking(Box::new(question));
                Ok(self.effect(Effect::Authorize {
                    actions: vec![tell],
                    approval: None,
                    waits: true,
                }))
            }
            (Stage::Telling(wave), Completion::Authorized { mut replies }) => {
                let (Some(PolicyReceipt::Hook { reply }), true) = (replies.pop(), replies.is_empty()) else {
                    return Err(Fault::CompletionKind);
                };
                let registry = self.config.lifecycle.as_ref().ok_or(Fault::CompletionKind)?;
                let Some(message) = registry.child_told(wave, reply)? else {
                    return self.wait(question);
                };
                self.halt(question.args, message)
            }
            (Stage::Waiting, Completion::Answered { answer }) => {
                let timeout_ms = self.config.asks.and_then(|asks| asks.policy.timeout_ms);
                let reply = question.request.settle(answer, timeout_ms)?;
                let request = Box::new(question.request);
                let event = reply
                    .response
                    .map(|response| Event::UserInputResponse { request, response });
                // The control failed like the body of any other tool.
                let outcome = match reply.outcome {
                    ToolSettlementOutcome::Fault(thrown) if !thrown.is_fatal() => thrown.outcome().into(),
                    outcome => outcome,
                };
                let mut step = self.settled(Some(question.args), outcome)?;
                step.answered = Some(Answered {
                    ended: reply.ended,
                    event,
                    left: reply.left,
                });
                Ok(step)
            }
            _ => Err(Fault::CompletionKind),
        }
    }
}
