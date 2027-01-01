//! Run a child tool's authorization and result policy without a model or transcript.
use super::port::ChildId;
use crate::run_engine::{
    Fault, SlotId, ToolCall, ToolId, ToolOutcome, ToolResult,
    authorization::PolicyId,
    lifecycle_hooks::dispatch::{Reply as HookReply, Wave as HookWave},
    protocol::{ModelFailure, ToolFailure, ToolPreparation, ToolSettlementOutcome},
    thrown::Thrown,
    tool_after::Review,
    tool_batch::HostValueId,
    tool_deadline::ToolDeadline,
    tool_policy::{ApprovalRequest, Effect as PolicyEffect, Receipt as PolicyReceipt},
    tool_policy_driver::{ToolPolicy, Transition},
    tool_post::Decision,
};
use std::ops::ControlFlow;
mod cut_off;
mod protocol;
mod question;
pub(super) use protocol::{Completion, Config, Effect, Result, Step, Ticket};
pub(in crate::run_engine) use question::Asks;

enum Phase {
    New,
    Preparing,
    Authorizing(Box<ToolPolicy>),
    Checkpointing(HostValueId),
    Executing(Option<HostValueId>),
    Asking(Box<question::Question>),
    Reviewing(Box<ToolResult>, Option<HookWave>),
    Done,
}

impl Phase {
    fn accepts(&self, receipt: &Completion) -> bool {
        if let Self::Asking(question) = self {
            return question.accepts(receipt);
        }
        matches!(
            (self, receipt),
            (Self::Preparing, Completion::Prepared { .. })
                | (Self::Authorizing(_), Completion::Authorized { .. })
                | (Self::Checkpointing(_), Completion::Checkpointed { .. })
                | (Self::Executing(_), Completion::Executed { .. })
                | (Self::Reviewing(..), Completion::Reviewed { .. })
        )
    }
}

pub(super) struct Child {
    identity: ChildId,
    slot: SlotId,
    tool: ToolId,
    ticket: Ticket,
    pub(super) call: ToolCall,
    phase: Phase,
    config: Config,
    after: Vec<PolicyId>,
    around: Vec<PolicyId>,
    /// Why the program cannot read the result. A review can still replace it.
    unshared: Option<Box<Thrown>>,
    /// A hook stopped the run while a person had the question. The callbacks behind the control still hear it.
    halted: Option<String>,
}

/// A person answers an announced approval. The clock of the program stops until then.
fn authorize(actions: Vec<PolicyEffect>, approval: Option<Box<ApprovalRequest>>) -> Effect<'static> {
    Effect::Authorize {
        waits: approval.is_some(),
        actions,
        approval,
    }
}

impl Child {
    pub(super) fn new(identity: ChildId, (slot, tool): (SlotId, ToolId), call: ToolCall, config: Config) -> Self {
        let config = config.of_tool(&call.tool_name);
        let after = config
            .callbacks
            .iter()
            .filter(|callback| callback.after)
            .map(|callback| callback.id)
            .collect();
        let around = config
            .callbacks
            .iter()
            .filter(|callback| callback.around)
            .map(|callback| callback.id)
            .collect();
        Self {
            identity,
            slot,
            tool,
            ticket: Ticket(0),
            call,
            phase: Phase::New,
            config,
            after,
            around,
            unshared: None,
            halted: None,
        }
    }

    pub(super) const fn identity(&self) -> ChildId {
        self.identity
    }

    pub(super) fn start<'a>(
        &'a mut self,
        plain: Option<&'a serde_json::value::RawValue>,
    ) -> std::result::Result<Step<'a>, Fault> {
        if !matches!(self.phase, Phase::New) {
            return Err(Fault::AlreadyStarted);
        }
        if let Some(args) = plain {
            self.phase = Phase::Executing(None);
            return Ok(self.effect(Effect::ExecutePlain {
                tool: self.tool,
                call: protocol::PlainCall {
                    call_id: &self.call.call_id,
                    tool_name: &self.call.tool_name,
                    args,
                },
                timeout: self.config.timeout,
            }));
        }
        self.phase = Phase::Preparing;
        Ok(self.effect(Effect::Prepare {
            tool: self.tool,
            call: &self.call,
        }))
    }

    pub(super) fn accepts(&self, ticket: Ticket, reply: Option<&Completion>) -> bool {
        self.ticket == ticket && reply.is_none_or(|reply| self.phase.accepts(reply))
    }

    pub(super) const fn at_checkpoint(&self) -> bool {
        matches!(self.phase, Phase::Checkpointing(_))
    }

    pub(super) fn resume(&mut self, ticket: Ticket, reply: Completion) -> std::result::Result<Step<'_>, Fault> {
        if !self.accepts(ticket, Some(&reply)) {
            return Err(Fault::CompletionOrder);
        }
        self.ticket = Ticket(self.ticket.0.checked_add(1).ok_or(Fault::IdExhausted)?);
        match (std::mem::replace(&mut self.phase, Phase::Done), reply) {
            (Phase::Preparing, Completion::Prepared { prepared }) => self.prepared(prepared),
            (Phase::Authorizing(mut policy), Completion::Authorized { replies }) => {
                let transition = policy.advance(self.slot, replies)?;
                self.authorization(policy, transition)
            }
            (Phase::Checkpointing(args), Completion::Checkpointed { failure }) => {
                if let Some(message) = failure {
                    self.failed(ToolFailure {
                        extra: Default::default(),
                        code: "CHECKPOINT_FAILED".into(),
                        message: format!("history checkpoint failed: {message}"),
                    })
                } else {
                    self.dispatch(args)
                }
            }
            (Phase::Executing(args), Completion::Executed { outcome }) => {
                let outcome = outcome.accept(true)?;
                match self.question(args, &outcome)? {
                    Some(question) => self.ask(question),
                    None => self.settled(args, outcome),
                }
            }
            (Phase::Asking(question), reply) => self.questioned(*question, reply),
            (Phase::Reviewing(result, wave), Completion::Reviewed { review, hook }) => {
                let review = match (&self.config.lifecycle, wave, hook, review) {
                    (Some(registry), Some(wave), Some(reply), Review::Return { value }) => {
                        match registry.child_review(wave, reply, value)? {
                            ControlFlow::Continue(review) => review,
                            ControlFlow::Break(message) => return Ok(self.finish(Result::Stopped { message })),
                        }
                    }
                    (_, _, None, review @ Review::Throw(_)) | (_, None, None, review) => review,
                    _ => return Err(Fault::CompletionKind),
                };
                self.reviewed(*result, review)
            }
            _ => Err(Fault::CompletionKind),
        }
    }

    fn prepared(&mut self, prepared: ToolPreparation) -> std::result::Result<Step<'_>, Fault> {
        let args = match prepared {
            ToolPreparation::Ready { args, .. } => args,
            ToolPreparation::Failed { error } => return self.failed(error),
        };
        let hooks = self
            .config
            .lifecycle
            .as_ref()
            .and_then(|registry| registry.policy_hooks(&self.call.tool_name, self.config.broker));
        if self.config.callbacks.is_empty() && !self.config.broker && hooks.is_none() {
            return self.allowed(args);
        }
        let (policy, transition) = ToolPolicy::start(
            (self.slot, args),
            self.call.tool_name.clone(),
            (&self.config.callbacks, self.config.broker),
            hooks,
        )?;
        self.authorization(Box::new(policy), transition)
    }

    fn authorization(
        &mut self,
        mut policy: Box<ToolPolicy>,
        transition: Transition,
    ) -> std::result::Result<Step<'_>, Fault> {
        if let (Some(registry), Some(delivery)) = (&self.config.lifecycle, policy.take_hook_delivery()) {
            registry.keep_child_delivery(delivery)?;
        }
        match transition {
            Transition::AnnounceApproval(request) => {
                self.phase = Phase::Authorizing(policy);
                Ok(self.effect(authorize(vec![PolicyEffect::AwaitBroker], Some(request))))
            }
            Transition::Wait(actions) => {
                self.phase = Phase::Authorizing(policy);
                Ok(self.effect(authorize(actions, None)))
            }
            Transition::Allowed(args) => self.allowed(args),
            Transition::Declined { code, message } => self.failed(ToolFailure {
                extra: Default::default(),
                code: code.into(),
                message,
            }),
            Transition::LifecycleStopped(message) => Ok(self.finish(Result::Stopped { message })),
            Transition::Withdrawn(message) => {
                let actions = vec![policy.withdraw(message)];
                self.phase = Phase::Authorizing(policy);
                Ok(self.effect(authorize(actions, None)))
            }
            Transition::Failed(thrown) => self.threw(thrown),
        }
    }

    fn allowed(&mut self, args: HostValueId) -> std::result::Result<Step<'_>, Fault> {
        if self.config.checkpoint {
            self.phase = Phase::Checkpointing(args);
            Ok(self.effect(Effect::Checkpoint { args, call: &self.call }))
        } else {
            self.dispatch(args)
        }
    }

    fn dispatch(&mut self, args: HostValueId) -> std::result::Result<Step<'_>, Fault> {
        self.phase = Phase::Executing(Some(args));
        Ok(self.effect(Effect::Execute {
            waits: self.config.awaits_person,
            args,
            timeout: self.config.timeout,
            around: &self.around,
        }))
    }

    fn settled(
        &mut self,
        args: Option<HostValueId>,
        outcome: ToolSettlementOutcome,
    ) -> std::result::Result<Step<'_>, Fault> {
        let outcome = if args.is_some() { outcome } else { outcome.unreviewed() };
        let mut result = match outcome {
            ToolSettlementOutcome::Result { result } => *result,
            ToolSettlementOutcome::TimedOut { meta, unshared } => self
                .config
                .timeout
                .ok_or(Fault::CompletionKind)?
                .expired(meta, unshared),
            ToolSettlementOutcome::PipelineTimedOut => ToolDeadline::pipeline_outcome(true),
            ToolSettlementOutcome::Fault(thrown) => return self.threw(thrown),
            ToolSettlementOutcome::Returned { .. } | ToolSettlementOutcome::Stopped(_) => {
                return Err(Fault::CompletionKind);
            }
        };
        self.unshared = result.unshared.take();
        // A callback reads the plain message. The text for the program comes after it.
        let plain = self.config.legacy_errors || args.is_some();
        let result = Box::new(result.project_nested(plain)?);
        match args {
            Some(id) => self.review_result(id, result),
            None => Ok(self.finish(Result::Completed { result })),
        }
    }

    fn review_result(&mut self, args: HostValueId, result: Box<ToolResult>) -> std::result::Result<Step<'_>, Fault> {
        let hook = self
            .config
            .lifecycle
            .as_ref()
            .and_then(|registry| registry.child_result_wave(&self.call.tool_name, result.is_error));
        if self.after.is_empty() && hook.is_none() {
            return match self.unshared.take() {
                Some(thrown) => self.threw(*thrown),
                None => Ok(self.finish_reviewed(*result)),
            };
        }
        self.phase = Phase::Reviewing(result, hook.clone());
        let Phase::Reviewing(result, _) = &self.phase else {
            return Err(Fault::CompletionKind);
        };
        Ok(self.effect(Effect::Review {
            hook,
            args,
            callbacks: &self.after,
            result,
        }))
    }

    fn reviewed(&mut self, result: ToolResult, review: Review) -> std::result::Result<Step<'_>, Fault> {
        match (review, self.unshared.take()) {
            (Review::Throw(thrown), _) => self.threw(thrown),
            (
                Review::Return {
                    value: Decision::Accept | Decision::Accepted { .. },
                },
                Some(thrown),
            ) => self.threw(*thrown),
            (Review::Stopped(message), _) => self.failed(ToolFailure {
                extra: Default::default(),
                code: ModelFailure::HOOK_STOP.into(),
                message,
            }),
            (Review::Return { value }, _) => Ok(self.finish_reviewed(value.apply_nested(result))),
        }
    }

    fn finish_reviewed(&self, mut result: ToolResult) -> Step<'_> {
        if !self.config.legacy_errors {
            result.accept_rendered_error(None);
        }
        let result = Box::new(result);
        self.finish(Result::Completed { result })
    }

    fn threw(&mut self, thrown: Thrown) -> std::result::Result<Step<'_>, Fault> {
        if thrown.answers_program() {
            return self.failed(thrown.failure());
        }
        Ok(self.finish(Result::Fatal(thrown.into_fatal())))
    }

    fn failed(&mut self, error: ToolFailure) -> std::result::Result<Step<'_>, Fault> {
        let outcome = ToolOutcome {
            error: Some(error),
            ..ToolOutcome::default()
        };
        let result = Box::new(outcome.project(self.config.legacy_errors)?);
        Ok(self.finish(Result::Completed { result }))
    }

    fn finish(&self, done: Result) -> Step<'_> {
        let done = match (&self.halted, done) {
            (Some(message), Result::Completed { .. }) => Result::Stopped {
                message: message.clone(),
            },
            (_, done) => done,
        };
        Step {
            child: self.identity,
            ticket: self.ticket,
            effect: None,
            done: Some(done),
            answered: None,
        }
    }

    fn effect<'a>(&'a self, effect: Effect<'a>) -> Step<'a> {
        Step {
            child: self.identity,
            ticket: self.ticket,
            effect: Some(effect),
            done: None,
            answered: None,
        }
    }
}
