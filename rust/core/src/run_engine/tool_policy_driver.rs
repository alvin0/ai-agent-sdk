//! Batch all ready policy receipts for one admitted tool slot.
use super::{
    AgentRun, Fault, SlotId, Step,
    authorization::BrokerAnswer,
    failure_span::BatchEnd,
    observation::record::Ended,
    protocol::{Effect as RunEffect, ToolFailure},
    report::Status,
    thrown::Thrown,
    tool_batch::{HostValueId, Mode},
    tool_policy::{ApprovalRequest, Callback, Effect, Gate, Receipt},
};

pub(super) struct ToolPolicy {
    slot: SlotId,
    gate: Gate,
    broker: BrokerStage,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BrokerStage {
    Idle,
    Starting,
    Waiting,
    MaterializingError,
}

pub(super) enum Transition {
    AnnounceApproval(Box<ApprovalRequest>),
    Wait(Vec<Effect>),
    Allowed(HostValueId),
    Declined { code: &'static str, message: String },
    LifecycleStopped(String),
    Withdrawn(String),
    Failed(Thrown),
}

impl ToolPolicy {
    pub(super) const fn slot(&self) -> SlotId {
        self.slot
    }

    pub(super) fn waits_for(&self) -> Option<&super::lifecycle_hooks::dispatch::Wave> {
        self.gate.hooks.as_ref().and_then(|hooks| hooks.running())
    }

    pub(super) fn take_hook_delivery(&mut self) -> Option<super::lifecycle_hooks::admission::Delivery> {
        self.gate.hooks.as_mut().and_then(|hooks| hooks.take_delivery())
    }

    pub(super) fn start(
        (slot, args): (SlotId, HostValueId),
        name: String,
        (callbacks, broker): (&[Callback], bool),
        hooks: Option<Box<super::lifecycle_hooks::tools::Hooks>>,
    ) -> Result<(Self, Transition), Fault> {
        let mut gate = Gate::new(name, args, callbacks.to_vec(), broker);
        if let Some(hooks) = hooks {
            gate.attach_hooks(hooks);
        }
        let first = gate.start().map_err(|_| Fault::CompletionKind)?;
        let transition = classify(first);
        let mut policy = Self {
            slot,
            gate,
            broker: BrokerStage::Idle,
        };
        policy.begin_broker(&transition);
        Ok((policy, transition))
    }

    pub(super) fn advance(&mut self, slot: SlotId, receipts: Vec<Receipt>) -> Result<Transition, Fault> {
        if slot != self.slot || receipts.is_empty() {
            return Err(Fault::CompletionOrder);
        }
        let mut wave = Vec::new();
        for receipt in receipts {
            let transition = self.resume(receipt)?;
            self.begin_broker(&transition);
            match transition {
                Transition::Wait(mut effects) => wave.append(&mut effects),
                terminal => {
                    // Discard replies for detached children after the outer callback has settled.
                    return Ok(terminal);
                }
            }
        }
        // Lifecycle payload and replacement handles belong to a single
        // invocation. Never expose them alongside sibling callback work.
        if wave.len() > 1
            && wave
                .iter()
                .any(|effect| matches!(effect, Effect::Hook { .. } | Effect::ParseHook { .. }))
        {
            return Err(Fault::CompletionOrder);
        }
        Ok(Transition::Wait(wave))
    }

    fn resume(&mut self, receipt: Receipt) -> Result<Transition, Fault> {
        if self.broker == BrokerStage::MaterializingError {
            return match receipt {
                Receipt::Failure(thrown) => Ok(Transition::Failed(thrown)),
                _ => Err(Fault::CompletionOrder),
            };
        }
        match receipt {
            Receipt::BrokerStarted { request } if self.broker == BrokerStage::Starting => {
                self.broker = BrokerStage::Waiting;
                Ok(Transition::AnnounceApproval(request))
            }
            Receipt::BrokerStarted { .. } => Err(Fault::CompletionOrder),
            Receipt::Broker { .. } if self.broker != BrokerStage::Waiting => Err(Fault::CompletionOrder),
            receipt => self
                .gate
                .resume(receipt)
                .map(classify)
                .map_err(|_| Fault::CompletionKind),
        }
    }

    /// The turn ends with a tool error that the host has to create.
    pub(super) fn withdraw(&mut self, message: String) -> Effect {
        self.broker = BrokerStage::MaterializingError;
        Effect::Fatal {
            code: "TOOL_ABORTED",
            message,
        }
    }

    fn begin_broker(&mut self, transition: &Transition) {
        if let Transition::Wait(actions) = transition
            && actions.iter().any(|action| matches!(action, Effect::Broker { .. }))
        {
            self.broker = BrokerStage::Starting;
        } else if let Transition::Wait(actions) = transition
            && matches!(actions.as_slice(), [Effect::Fatal { .. }])
        {
            self.broker = BrokerStage::MaterializingError;
        }
    }
}

fn classify(action: Effect) -> Transition {
    match action {
        Effect::Dispatch { args } => Transition::Allowed(args),
        Effect::Declined { reason } => Transition::Declined {
            code: "TOOL_DENIED",
            message: reason,
        },
        Effect::LifecycleStopped { reason } => Transition::LifecycleStopped(reason),
        Effect::Withdrawn { reason } => Transition::Withdrawn(reason),
        Effect::Failure(thrown) => Transition::Failed(thrown),
        Effect::InvalidArguments => Transition::Declined {
            code: "INVALID_ARGUMENTS",
            message: "invalid arguments: a policy supplied invalid replacement arguments".into(),
        },
        Effect::Fatal { .. }
        | Effect::Hook { .. }
        | Effect::ParseHook { .. }
        | Effect::Invoke { .. }
        | Effect::Resolve { .. }
        | Effect::Permission { .. }
        | Effect::ConfirmPermission
        | Effect::Explain
        | Effect::Broker { .. }
        | Effect::AwaitBroker
        | Effect::NotifyDenial { .. } => Transition::Wait(vec![action]),
    }
}

/// How the wait for the broker ended, if one of these receipts ends it. An
/// answer that is no decision fails the call, not the wait.
pub(super) fn broker_end(receipts: &[Receipt]) -> Option<Ended> {
    receipts.iter().find_map(|receipt| match receipt {
        Receipt::Broker {
            answer: BrokerAnswer::Abort,
            ..
        } => Some(Status::Aborted.into()),
        Receipt::Broker { .. } => Some(Status::Success.into()),
        Receipt::Failure(thrown) => Some(Ended::thrown(thrown.diagnostic.as_ref())),
        _ => None,
    })
}

impl AgentRun {
    pub(super) fn close_pending_approval(&mut self, step: &mut Step, aborted: bool) {
        if std::mem::take(&mut self.approval_pending) {
            let status = if aborted { Status::Aborted } else { Status::Unknown };
            self.end_wait(step, status.into());
        }
    }

    /// The run waits for no person any more.
    pub(super) fn end_wait(&mut self, step: &mut Step, ended: Ended) {
        self.count_wait(&ended);
        step.wait_end = Some(ended);
    }

    pub(super) fn count_wait(&mut self, ended: &Ended) {
        self.tallies.approvals.record(ended.status);
        if matches!(ended.status, Status::Error) || ended.error.is_some() {
            self.ledger.fail(ended.code());
        }
    }

    pub(super) fn start_authorization(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        (args, mode): (HostValueId, Mode),
    ) -> Result<(), Fault> {
        let name = self.policy_name(slot)?;
        let hooks = self.lifecycle.as_ref().and_then(|run| run.tool_hooks(&name));
        let callbacks = if self.is_control(&name) {
            &[][..]
        } else {
            &self.config.tool_policy
        };
        let (policy, transition) =
            ToolPolicy::start((slot, args), name, (callbacks, self.config.approval_broker), hooks)?;
        self.scheduled()?.authorization = Some((policy, mode));
        self.advance_authorization(step, slot, transition)
    }

    pub(super) fn continue_authorization(
        &mut self,
        step: &mut Step,
        slot: SlotId,
        receipts: Vec<Receipt>,
    ) -> Result<(), Fault> {
        if self.approval_pending
            && let Some(ended) = broker_end(&receipts)
        {
            self.approval_pending = false;
            self.end_wait(step, ended);
        }
        let (policy, _) = self.scheduled()?.authorization.as_mut().ok_or(Fault::CompletionKind)?;
        let transition = policy.advance(slot, receipts)?;
        if let Some(delivery) = policy.take_hook_delivery() {
            self.accept_tool_hooks(step, delivery)?;
        }
        self.advance_authorization(step, slot, transition)
    }

    /// A hook that saw an earlier result of the batch stops the run behind the hooks of this call.
    fn unless_stopped(&self, transition: Transition) -> Transition {
        let in_hook = matches!(&transition, Transition::Wait(actions)
            if actions.iter().any(|action| matches!(action, Effect::Hook { wave, .. } if wave.opens_call())));
        match self.lifecycle_stopped() {
            Some(message) if !in_hook => Transition::LifecycleStopped(message),
            _ => transition,
        }
    }

    fn advance_authorization(&mut self, step: &mut Step, slot: SlotId, transition: Transition) -> Result<(), Fault> {
        match self.unless_stopped(transition) {
            Transition::AnnounceApproval(request) => {
                self.approval_pending = true;
                if self.config.emit_events {
                    step.events.push(super::Event::ApprovalRequest { request });
                }
                step.effects.push(RunEffect::ToolPolicy {
                    id: self.next_id()?,
                    slot,
                    actions: vec![Effect::AwaitBroker],
                });
            }
            Transition::Wait(actions) => {
                if self.lifecycle.is_some() && actions.iter().any(|item| matches!(item, Effect::Broker { .. })) {
                    let name = self.policy_name(slot)?;
                    self.queue_notice("approval-pending", || format!("Awaiting approval for {name}"));
                }
                step.effects.push(RunEffect::ToolPolicy {
                    id: self.next_id()?,
                    slot,
                    actions,
                });
            }
            Transition::Allowed(args) => {
                let (_, mode) = self.scheduled()?.authorization.take().ok_or(Fault::CompletionKind)?;
                self.apply_authorization(step, slot, Ok((args, mode)))?;
            }
            Transition::Declined { code, message } => {
                let (_, mode) = self.scheduled()?.authorization.take().ok_or(Fault::CompletionKind)?;
                let code = code.into();
                self.apply_authorization(
                    step,
                    slot,
                    Err((
                        ToolFailure {
                            extra: Default::default(),
                            code,
                            message,
                        },
                        mode,
                    )),
                )?;
            }
            Transition::Withdrawn(message) => step.effects.push(RunEffect::ToolPolicyAbort {
                code: "TOOL_ABORTED",
                id: self.next_id()?,
                slot,
                message,
            }),
            Transition::LifecycleStopped(message) => self.end_started(step, BatchEnd::Halted(message))?,
            Transition::Failed(thrown) => self.end_started(step, BatchEnd::Host(thrown.ends_run(None)))?,
        }
        Ok(())
    }
}
