//! Rust admission for a prepared tool, including suspendable user continuations.
mod callback;
mod lifecycle;
mod request;
use super::lifecycle_hooks::{dispatch, tools::Hooks};
pub(super) use callback::Callback;
pub use request::ApprovalRequest;

use super::{
    authorization::{self, Authorization, Before, BrokerAnswer, Permission, PolicyId, Source},
    continuation::{self, Chain, ContinuationId, InvocationId, Stage},
    thrown::Thrown,
    tool_batch::HostValueId,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Epoch(u32);

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Verdict {
    Decision {
        value: Before,
    },
    /// The answer of an inner hook. The host keeps the value and gives it to
    /// the outer hook, which can replace it. Nothing reads its terms before.
    Returned {
        handle: u32,
    },
    InvalidArguments,
    Failure(Thrown),
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Receipt {
    Hook {
        reply: dispatch::Reply,
    },
    HookParsed {
        args: Option<HostValueId>,
    },
    Enter {
        epoch: Epoch,
        invocation: InvocationId,
        request: ContinuationId,
        updated: Option<HostValueId>,
    },
    Return {
        epoch: Epoch,
        invocation: InvocationId,
        verdict: Verdict,
        updated: Option<HostValueId>,
    },
    Permission {
        answer: Permission,
    },
    BrokerStarted {
        request: Box<ApprovalRequest>,
    },
    Broker {
        answer: BrokerAnswer,
        reason: Option<String>,
    },
    /// The reason that the host keeps for the approval.
    Explained {
        reason: Option<String>,
    },
    Denied,
    Failure(Thrown),
    InvalidArguments,
}

/// The input of a `Notification` hook.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub(in crate::run_engine) notification_type: &'static str,
    pub(in crate::run_engine) message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Effect {
    Hook {
        wave: dispatch::Wave,
        args: HostValueId,
        reason: Option<String>,
        by: Option<Source>,
        #[serde(skip_serializing_if = "Option::is_none")]
        notice: Option<Notice>,
    },
    ParseHook {
        handle: u32,
        /// The replacement is owned locally on a typed host.
        #[serde(skip)]
        arguments: Option<serde_json::Value>,
    },
    Invoke {
        epoch: Epoch,
        invocation: InvocationId,
        policy: PolicyId,
        /// The `next` of another hook that waits for this one.
        #[serde(skip_serializing_if = "Option::is_none")]
        request: Option<ContinuationId>,
        args: HostValueId,
        review: bool,
        /// The answer of this hook is the decision of the whole chain.
        decides: bool,
        /// A lifecycle hook asked for an approval, so `allow` does not decide.
        #[serde(skip_serializing_if = "Option::is_none")]
        asks: Option<bool>,
        /// A lifecycle hook takes the reason of the approval.
        #[serde(skip_serializing_if = "Option::is_none")]
        heard: Option<bool>,
    },
    Resolve {
        epoch: Epoch,
        request: ContinuationId,
        verdict: Verdict,
    },
    Permission {
        policy: PolicyId,
        args: HostValueId,
        reason: Option<String>,
    },
    Broker {
        args: HostValueId,
        reason: Option<String>,
    },
    ConfirmPermission,
    Explain,
    AwaitBroker,
    NotifyDenial {
        policies: Vec<PolicyId>,
        args: HostValueId,
        reason: String,
        by: Source,
    },
    Dispatch {
        args: HostValueId,
    },
    Declined {
        reason: String,
    },
    LifecycleStopped {
        reason: String,
    },
    Withdrawn {
        reason: String,
    },
    Fatal {
        code: &'static str,
        message: String,
    },
    InvalidArguments,
    Failure(Thrown),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fault {
    Authorization(authorization::Fault),
    Continuation(continuation::Fault),
    HookOrder,
    MissingChain,
    StaleEpoch,
    ReadOnlyReview,
    Exhausted,
    Finished,
}

impl From<authorization::Fault> for Fault {
    fn from(value: authorization::Fault) -> Self {
        Self::Authorization(value)
    }
}

impl From<continuation::Fault> for Fault {
    fn from(value: continuation::Fault) -> Self {
        Self::Continuation(value)
    }
}

pub(super) struct Gate {
    owner: Authorization,
    pub(super) hooks: Option<Box<Hooks>>,
    callbacks: Vec<Callback>,
    chain: Option<Chain>,
    epoch: Epoch,
    review: bool,
    finished: bool,
}

impl Gate {
    pub(super) fn new(tool: String, args: HostValueId, callbacks: Vec<Callback>, broker: bool) -> Self {
        let policies = callbacks
            .iter()
            .filter(|policy| policy.permission)
            .map(|policy| policy.id)
            .collect();
        let deny = callbacks.iter().any(|policy| policy.denied);
        Self {
            hooks: None,
            owner: Authorization::new(tool, args, policies, (broker, deny)),
            callbacks,
            chain: None,
            epoch: Epoch(0),
            review: false,
            finished: false,
        }
    }

    pub(super) fn start(&mut self) -> Result<Effect, Fault> {
        let first = self.owner.start()?;
        self.apply(first)
    }

    pub(super) fn resume(&mut self, receipt: Receipt) -> Result<Effect, Fault> {
        if self.finished {
            return Err(Fault::Finished);
        }
        if self.hooks.as_ref().is_some_and(|hooks| hooks.waiting()) {
            return self.resume_hook(receipt);
        }
        match receipt {
            Receipt::Enter {
                epoch,
                invocation,
                request,
                updated,
            } => {
                self.validate_receipt(epoch, updated)?;
                let effect = self
                    .chain
                    .as_mut()
                    .ok_or(Fault::MissingChain)?
                    .enter(invocation, request)?;
                self.update_arguments(updated)?;
                self.advance(effect)
            }
            Receipt::Return {
                epoch,
                invocation,
                verdict,
                updated,
            } => {
                self.validate_receipt(epoch, updated)?;
                let effect = self
                    .chain
                    .as_mut()
                    .ok_or(Fault::MissingChain)?
                    .complete(invocation, verdict)?;
                self.update_arguments(updated)?;
                self.advance(effect)
            }
            other => self.decision(other),
        }
    }

    fn decision(&mut self, receipt: Receipt) -> Result<Effect, Fault> {
        let action = match receipt {
            Receipt::Permission { answer } => self.owner.permission(answer)?,
            Receipt::Broker { answer, reason } => self.owner.broker(answer, reason)?,
            Receipt::Explained { reason } => self.owner.explained(reason)?,
            Receipt::Hook { .. } | Receipt::HookParsed { .. } | Receipt::BrokerStarted { .. } => {
                return Err(Fault::Authorization(authorization::Fault::UnexpectedCompletion));
            }
            Receipt::Denied => self.owner.notified()?,
            Receipt::Failure(thrown) => return Ok(self.finish(Effect::Failure(thrown))),
            Receipt::InvalidArguments => return Ok(self.finish(Effect::InvalidArguments)),
            Receipt::Enter { .. } | Receipt::Return { .. } => return Err(Fault::MissingChain),
        };
        self.apply(action)
    }

    fn validate_receipt(&self, epoch: Epoch, updated: Option<HostValueId>) -> Result<(), Fault> {
        if self.epoch != epoch {
            return Err(Fault::StaleEpoch);
        }
        if self.review && updated.is_some() {
            return Err(Fault::ReadOnlyReview);
        }
        Ok(())
    }

    fn update_arguments(&mut self, updated: Option<HostValueId>) -> Result<(), Fault> {
        if let Some(args) = updated {
            self.owner.replace_from_before(args)?;
        }
        Ok(())
    }

    fn apply(&mut self, action: authorization::Effect) -> Result<Effect, Fault> {
        use authorization::Effect as Next;
        Ok(match action {
            Next::Before { args, revision } => return self.inspect_before(args, revision),
            Next::HookPermission { args, reason } => return self.inspect_permission(args, reason),
            Next::Permission { policy, args, reason } => Effect::Permission { policy, args, reason },
            Next::Confirm => Effect::ConfirmPermission,
            Next::Reason => Effect::Explain,
            Next::Broker { args, reason } => self.inspect_broker(args, reason),
            Next::NotifyDenied { args, reason, by } => self.inspect_denied(args, reason, by),
            Next::Allowed { args } => self.finish(Effect::Dispatch { args }),
            Next::Declined { reason } => self.finish(Effect::Declined { reason }),
            Next::Withdrawn { reason } => self.finish(Effect::Withdrawn { reason }),
            Next::InvalidApproval(message) => self.finish(Effect::Fatal {
                code: "INVALID_APPROVAL_DECISION",
                message: message.into(),
            }),
        })
    }

    fn begin_chain(&mut self, review: bool) -> Result<Effect, Fault> {
        self.review = review;
        self.epoch = Epoch(self.epoch.0.checked_add(1).ok_or(Fault::Exhausted)?);
        let order = self
            .callbacks
            .iter()
            .filter(|policy| policy.before)
            .map(|policy| policy.id)
            .collect();
        let mut chain = Chain::new(Stage::Before, order);
        let action = chain.start()?;
        self.chain = Some(chain);
        self.advance(action)
    }

    fn advance(&mut self, action: continuation::Effect<Verdict>) -> Result<Effect, Fault> {
        use continuation::Effect as Next;
        match action {
            Next::Invoke {
                invocation,
                interceptor,
                request,
                ..
            } => Ok(Effect::Invoke {
                epoch: self.epoch,
                invocation,
                policy: interceptor,
                request,
                args: self.owner.arguments(),
                review: self.review,
                decides: self.chain.as_ref().is_some_and(|chain| chain.is_outermost(invocation)),
                asks: self.hooks.as_ref().and_then(|hooks| hooks.asks().then_some(true)),
                heard: self
                    .hooks
                    .as_ref()
                    .and_then(|hooks| hooks.permissions().0.then_some(true)),
            }),
            Next::Resolve { request, result } => Ok(Effect::Resolve {
                epoch: self.epoch,
                request,
                verdict: result,
            }),
            Next::Terminal { invocation, .. } => {
                let chain = self.chain.as_mut().ok_or(Fault::MissingChain)?;
                let action = chain.complete(invocation, Verdict::Decision { value: Before::Allow })?;
                self.advance(action)
            }
            Next::Complete { result } => self.finish_before(result),
        }
    }

    fn finish_before(&mut self, verdict: Verdict) -> Result<Effect, Fault> {
        self.chain = None;
        match verdict {
            Verdict::Decision { value } => {
                let value = match self.hooks.as_mut() {
                    Some(hooks) => hooks.combine(value),
                    None => value,
                };
                let authorized = self.owner.before(value)?;
                self.apply(authorized)
            }
            Verdict::InvalidArguments => Ok(self.finish(Effect::InvalidArguments)),
            Verdict::Failure(thrown) => Ok(self.finish(Effect::Failure(thrown))),
            Verdict::Returned { .. } => Err(Fault::HookOrder),
        }
    }

    fn finish(&mut self, result: Effect) -> Effect {
        self.finished = true;
        result
    }
}

#[cfg(test)]
mod tests;
