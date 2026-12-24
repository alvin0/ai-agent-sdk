//! Bridge lifecycle decisions into the same argument-revision gate as user policies.
use super::{Effect, Fault, Gate, Hooks, HostValueId, Receipt, Source};
use crate::run_engine::lifecycle_hooks::tools::{Intent, Next};

impl Gate {
    pub(in crate::run_engine) fn attach_hooks(&mut self, hooks: Box<Hooks>) {
        self.owner.register_hooks(hooks.permissions());
        self.hooks = Some(hooks);
    }

    pub(super) fn inspect_before(&mut self, args: HostValueId, review: bool) -> Result<Effect, Fault> {
        if let Some(hooks) = self.hooks.as_mut()
            && let Some(effect) = hooks.start(Intent::Before { review }, args, (None, None))
        {
            return Ok(effect);
        }
        self.begin_chain(review)
    }

    pub(super) fn inspect_permission(&mut self, args: HostValueId, reason: Option<String>) -> Result<Effect, Fault> {
        self.hooks
            .as_mut()
            .and_then(|hooks| hooks.start(Intent::Permission, args, (reason, None)))
            .ok_or(Fault::HookOrder)
    }

    pub(super) fn inspect_denied(&mut self, args: HostValueId, reason: String, by: Source) -> Effect {
        let policies = self
            .callbacks
            .iter()
            .filter(|policy| policy.denied)
            .map(|policy| policy.id)
            .collect();
        let notify = Effect::NotifyDenial {
            policies,
            args,
            reason,
            by,
        };
        if let Some(hooks) = self.hooks.as_mut()
            && hooks.permissions().1
            && let Effect::NotifyDenial { reason, .. } = &notify
            && let Some(effect) = hooks.start(Intent::Denied(notify.clone()), args, (Some(reason.clone()), Some(by)))
        {
            return effect;
        }
        notify
    }

    pub(super) fn inspect_broker(&mut self, args: HostValueId, reason: Option<String>) -> Effect {
        let ask = Effect::Broker { args, reason };
        self.hooks
            .as_mut()
            .and_then(|hooks| hooks.start(Intent::Approval(ask.clone()), args, (None, None)))
            .unwrap_or(ask)
    }

    pub(super) fn resume_hook(&mut self, receipt: Receipt) -> Result<Effect, Fault> {
        let hooks = self.hooks.as_mut().ok_or(Fault::HookOrder)?;
        let next = match receipt {
            Receipt::Hook { reply } => hooks.settle(reply)?,
            Receipt::HookParsed { args } => hooks.parsed(args)?,
            Receipt::Failure(thrown) => return Ok(self.finish(Effect::Failure(thrown))),
            _ => return Err(Fault::HookOrder),
        };
        let action = match next {
            Next::InvalidArguments => return Ok(self.finish(Effect::InvalidArguments)),
            Next::Parse(effect) => return Ok(effect),
            Next::Begin { review, replacement } => {
                if let Some(args) = replacement {
                    self.owner.replace_from_before(args)?;
                }
                return self.begin_chain(review);
            }
            Next::Deny(decision) => self.owner.before(decision)?,
            Next::Permission(answer) => self.owner.permission(answer)?,
            Next::Resume(Effect::NotifyDenial { policies, .. }) if policies.is_empty() => self.owner.notified()?,
            Next::Resume(effect) => return Ok(effect),
            Next::Stop(reason) => return Ok(self.finish(Effect::LifecycleStopped { reason })),
        };
        self.apply(action)
    }
}
