//! Native answers and deliveries for the tool policy continuation.
use super::{Completion, EffectId, Error, Receipt, SlotId, ToolReview};
pub use crate::run_engine::authorization::Source as DenialSource;
use crate::run_engine::authorization::{Answer, Permission, PolicyId};
use serde_json::Value;

/// Access to the tool arguments for the current before handler.
#[derive(Clone, Copy)]
pub struct ArgumentAccess(bool);

impl ArgumentAccess {
    pub(super) fn initial(revision: bool) -> Self {
        Self(!revision)
    }

    /// Apply the policy's optional write predicate. A second review never permits another edit.
    pub fn check(&mut self, test: impl FnOnce() -> Option<bool>) {
        self.0 = self.0 && test().unwrap_or(true);
    }

    pub(super) fn writable(&self) -> bool {
        self.0
    }
}

/// The call under review and the original reason for requesting permission.
pub struct PermissionRequest {
    /// Current validated arguments and execution context.
    pub call: ToolReview,
    /// Omitted if the initial policy supplied no reason.
    pub reason: Option<String>,
}

/// The answer to a request for permission. Each later handler can still veto it.
#[derive(Default)]
pub enum PermissionDecision {
    /// Leave earlier decisions in effect. The default.
    #[default]
    Abstain,
    /// Grant the current arguments.
    Allow,
    /// Replace the arguments, clear earlier grants and repeat pre-tool review.
    Revise(Value),
    /// As for `Revise`, granting the replacement if it passes pre-tool review.
    Approve(Value),
    /// Deny as an interceptor. The default explanation is "permission denied".
    Deny(Option<String>),
    /// Deny on behalf of a hook. The default explanation is "permission denied by hook".
    DenyByHook(Option<String>),
    /// Withdraw the turn. The default explanation is "permission aborted by hook".
    Abort(Option<String>),
}

/// Delivery to a denial handler. All registered handlers see the same decision.
#[derive(Clone)]
pub struct PermissionDenied {
    /// Arguments current when the call was declined.
    pub call: ToolReview,
    /// Explanation returned to the model.
    pub reason: String,
    /// The actor who declined permission.
    pub by: DenialSource,
}

/// A pending permission review selected by the scheduler.
pub struct PermissionReview {
    /// Index in session registration order.
    pub index: usize,
    /// Optional original reason for the request.
    pub reason: Option<String>,
    pub(super) slot: SlotId,
    pub(super) id: EffectId,
}

fn index(policy: PolicyId) -> Result<usize, Error> {
    policy
        .interceptor_index()?
        .ok_or_else(|| Error::host("missing permission policy"))
}

impl PermissionReview {
    pub(super) fn new(id: EffectId, slot: SlotId, policy: PolicyId, reason: Option<String>) -> Result<Self, Error> {
        Ok(Self {
            id,
            slot,
            index: index(policy)?,
            reason,
        })
    }

    /// Validate replacement arguments through the tool before returning an answer.
    pub fn answer(&self, reply: PermissionDecision, revise: impl FnOnce(Value) -> bool) -> Completion {
        let mut answer = Permission {
            decision: Answer::Abstain,
            reason: None,
            by: None,
            updated_args: None,
            deferred: false,
        };
        let grant = matches!(reply, PermissionDecision::Approve(_));
        match reply {
            PermissionDecision::Abstain => {}
            PermissionDecision::Allow => answer.decision = Answer::Allow,
            PermissionDecision::Deny(reason) => {
                answer.decision = Answer::Deny;
                answer.reason = reason;
            }
            PermissionDecision::DenyByHook(reason) => {
                answer.decision = Answer::Deny;
                answer.reason = reason;
                answer.by = Some(DenialSource::Hook);
            }
            PermissionDecision::Abort(reason) => {
                answer.decision = Answer::Abort;
                answer.reason = reason;
            }
            PermissionDecision::Revise(args) | PermissionDecision::Approve(args) => {
                if !revise(args) {
                    return Completion::policy_reply(self.id, Receipt::InvalidArguments);
                }
                if grant {
                    answer.decision = Answer::Allow;
                }
                answer.updated_args = Some(self.slot.into());
            }
        }
        Completion::policy_reply(self.id, Receipt::Permission { answer })
    }
}

/// Recipients of a single denial in registration order.
pub struct DenialNotice {
    /// Registered handler slots, possibly empty.
    pub handlers: Vec<usize>,
    /// Explanation returned to the model.
    pub reason: String,
    /// The actor who declined permission.
    pub by: DenialSource,
    id: EffectId,
}

impl DenialNotice {
    pub(super) fn new(id: EffectId, policies: Vec<PolicyId>, reason: String, by: DenialSource) -> Result<Self, Error> {
        Ok(Self {
            id,
            handlers: policies.into_iter().map(index).collect::<Result<_, _>>()?,
            reason,
            by,
        })
    }

    /// Confirm delivery after all handlers return.
    pub fn delivered(&self) -> Completion {
        Completion::policy_reply(self.id, Receipt::Denied)
    }
}
