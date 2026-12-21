//! Rust admission for a prepared tool, including suspendable user continuations.
mod callback;
mod lifecycle;
use super::lifecycle_hooks::{dispatch, tools::Hooks};
pub(super) use callback::Callback;

use super::{
    authorization::{self, Authorization, Before, BrokerAnswer, Permission, PolicyId, Source},
    continuation::{self, Chain, ContinuationId, InvocationId, Stage},
    tool_batch::HostValueId,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Epoch(u32);

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Verdict {
    Decision { value: Before },
    InvalidArguments,
    Failure { error: u32 },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApprovalRequest {
    approval_request_id: String,
    provider_call_id: String,
    run_id: String,
    conversation_id: String,
    call_id: String,
    tool_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "approval_args")]
    args: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    turn: u32,
    step: u32,
}

impl ApprovalRequest {
    pub(super) fn observation_identity(&self) -> (&str, &str) {
        (&self.call_id, &self.tool_name)
    }
}

fn approval_args<'de, D: serde::Deserializer<'de>>(decoder: D) -> Result<Option<serde_json::Value>, D::Error> {
    serde_json::Value::deserialize(decoder).map(Some)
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
    },
    Denied,
    Failure {
        error: u32,
    },
    InvalidArguments,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Effect {
    Hook {
        wave: dispatch::Wave,
        args: HostValueId,
        reason: Option<String>,
        by: Option<Source>,
    },
    ParseHook {
        handle: u32,
    },
    Invoke {
        epoch: Epoch,
        invocation: InvocationId,
        policy: PolicyId,
        args: HostValueId,
        review: bool,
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
    InvalidApproval {
        code: String,
        message: String,
    },
    InvalidArguments,
    Failure {
        error: u32,
    },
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
            Receipt::Broker { answer } => self.owner.broker(answer)?,
            Receipt::Hook { .. } | Receipt::HookParsed { .. } | Receipt::BrokerStarted { .. } => {
                return Err(Fault::Authorization(authorization::Fault::UnexpectedCompletion));
            }
            Receipt::Denied => self.owner.notified()?,
            Receipt::Failure { error } => return Ok(self.finish(Effect::Failure { error })),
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
            Next::Broker { args, reason } => Effect::Broker { args, reason },
            Next::NotifyDenied { args, reason, by } => self.inspect_denied(args, reason, by),
            Next::Allowed { args } => self.finish(Effect::Dispatch { args }),
            Next::Declined { reason } => self.finish(Effect::Declined { reason }),
            Next::Withdrawn { reason } => self.finish(Effect::Withdrawn { reason }),
            Next::InvalidApproval => self.finish(Effect::InvalidApproval {
                code: "INVALID_APPROVAL_DECISION".into(),
                message: "invalid approval decision".into(),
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
                ..
            } => Ok(Effect::Invoke {
                epoch: self.epoch,
                invocation,
                policy: interceptor,
                args: self.owner.arguments(),
                review: self.review,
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
            Verdict::Failure { error } => Ok(self.finish(Effect::Failure { error })),
        }
    }

    fn finish(&mut self, result: Effect) -> Effect {
        self.finished = true;
        result
    }
}

#[cfg(test)]
mod tests;
