//! Drive typed pre-tool continuations and the ordered result review.
use super::{Callback, Error, ToolReview};
use crate::model::ContentBlock;
use crate::run_engine::{
    Completion, EffectId, SlotId, ToolResult,
    authorization::PolicyId,
    continuation::ContinuationId,
    tool_after::Review,
    tool_policy::{Effect, Epoch, Receipt, Verdict},
    tool_post::Decision,
};
use std::sync::Arc;

/// Available handlers of a registered interceptor. All are absent by default.
#[derive(Clone, Copy, Debug, Default)]
pub struct InterceptorProfile {
    /// Review arguments before the body runs. Defaults to false.
    pub before: bool,
    /// Review the result before error rendering and publication. Defaults to false.
    pub after: bool,
    /// Wrap the authorized operation in an execution backend. Defaults to false.
    pub around: bool,
    /// Answer requests for permission. Defaults to false.
    pub permission: bool,
    /// Observe denials. Defaults to false.
    pub denied: bool,
}

impl InterceptorProfile {
    pub(super) fn policy(&self, index: usize) -> Result<crate::run_engine::tool_policy::Callback, Error> {
        let index = u32::try_from(index)
            .ok()
            .and_then(|index| index.checked_add(1))
            .ok_or_else(|| Error::config("too many tool interceptors"))?;
        Ok(crate::run_engine::tool_policy::Callback {
            id: PolicyId(index),
            before: self.before,
            after: self.after,
            permission: self.permission,
            denied: self.denied,
            around: self.around,
        })
    }
}

impl PolicyId {
    pub(in crate::run_engine) fn interceptor_index(self) -> Result<Option<usize>, Error> {
        self.0
            .checked_sub(1)
            .map(usize::try_from)
            .transpose()
            .map_err(|_| Error::host("invalid interceptor slot"))
    }
}

impl From<crate::run_engine::authorization::Before> for super::ToolDecision {
    fn from(value: crate::run_engine::authorization::Before) -> Self {
        use crate::run_engine::authorization::Before;
        match value {
            Before::Allow => Self::Allow,
            Before::Deny { reason, .. } => Self::Deny(reason),
            Before::Ask { reason, .. } => reason.map_or(Self::RequestApproval, Self::Ask),
        }
    }
}

impl Callback {
    fn resolved((id, slot): (EffectId, SlotId), epoch: Epoch, request: ContinuationId, verdict: Verdict) -> Self {
        let invocation = ContinuationId::forwarded(request);
        if let Verdict::Decision { value } = verdict {
            let inner = super::ToolDecision::from(value);
            let request = super::Interception {
                slot,
                id,
                epoch,
                invocation,
                index: None,
                arguments: super::ArgumentAccess::initial(false),
            };
            return Self::Resume(slot, request, inner);
        }
        let receipt = Receipt::Return {
            epoch,
            invocation,
            updated: None,
            verdict,
        };
        Self::Forward(Box::new(Completion::policy_reply(id, receipt)))
    }

    pub(super) fn review(id: EffectId, slot: SlotId, action: Option<Effect>) -> Result<Self, Error> {
        match action {
            Some(action @ Effect::Hook { .. }) => Ok(Self::ToolHooks(
                slot,
                Box::new(super::super::ToolHooks::new(id, action)?),
            )),
            Some(Effect::ParseHook {
                arguments: Some(args), ..
            }) => Ok(Self::ParseHook(id, slot, args)),
            Some(Effect::Invoke {
                epoch,
                invocation,
                policy,
                review,
                ..
            }) => Ok(Self::Review(
                slot,
                super::Interception {
                    id,
                    slot,
                    epoch,
                    invocation,
                    index: policy.interceptor_index()?,
                    arguments: super::ArgumentAccess::initial(review),
                },
            )),
            Some(Effect::Permission { policy, reason, .. }) => Ok(Self::Permission(
                slot,
                super::PermissionReview::new(id, slot, policy, reason)?,
            )),
            Some(Effect::NotifyDenial {
                policies, reason, by, ..
            }) => Ok(Self::Denied(slot, super::DenialNotice::new(id, policies, reason, by)?)),
            Some(Effect::Broker { reason, .. }) => Ok(Self::Approve(id, slot, reason)),
            Some(Effect::AwaitBroker) => Ok(Self::Await(id, slot)),
            Some(Effect::Resolve {
                epoch,
                request,
                verdict,
            }) => Ok(Self::resolved((id, slot), epoch, request, verdict)),
            _ => Err(Error::host("unsupported tool callback")),
        }
    }
}

/// The arguments accepted for execution and the original result, before error rendering.
#[non_exhaustive]
pub struct PostToolReview {
    /// Tool identity, final arguments and execution context.
    pub call: ToolReview,
    /// Unmodified output. Shared with all matching handlers.
    pub result: Arc<ToolResult>,
}

/// What to publish after the body finishes. The default visits the next handler.
#[derive(Default)]
pub enum PostToolDecision {
    /// Defer to the next interceptor or accept the result if none remain.
    #[default]
    Continue,
    /// Keep the current output without calling more interceptors.
    Accept,
    /// Replace the content, preserving whether the tool failed.
    Replace(Vec<ContentBlock>),
    /// Publish failure feedback instead of the original content.
    Block {
        /// Content the model should receive.
        feedback: Vec<ContentBlock>,
        /// Optional failure code. The normal blocked-result code is used when omitted.
        code: Option<String>,
    },
}

impl PostToolDecision {
    /// Replace the model-visible result with a single text block.
    pub fn replace(text: impl Into<String>) -> Self {
        Self::Replace(vec![crate::run_engine::tool_result::text_block(text.into())])
    }

    /// Block the result with a text explanation and a stable error code.
    pub fn block(feedback: impl Into<String>, code: impl Into<String>) -> Self {
        Self::Block {
            feedback: vec![crate::run_engine::tool_result::text_block(feedback.into())],
            code: Some(code.into()),
        }
    }
}

impl ToolResult {
    /// Whether this call failed or the result was blocked.
    pub fn is_error(&self) -> bool {
        self.is_error
    }
    /// Ordered output blocks. May be empty for a tool without content.
    pub fn content(&self) -> &[ContentBlock] {
        &self.content
    }
}

/// Remaining interceptor slots for a single tool result.
pub struct ResultReview {
    hook: Option<crate::run_engine::lifecycle_hooks::dispatch::Wave>,
    elapsed: Option<std::time::Duration>,
    pub(super) suspended: usize,
    pub(super) id: EffectId,
    pub(super) result: Arc<ToolResult>,
    pub(super) policies: std::vec::IntoIter<PolicyId>,
}

/// The next application callback, or the receipt for the scheduler.
pub enum NextReview {
    /// All result interceptors settled. The registry now reviews the original output.
    Lifecycle(Box<super::super::HookBatch>),
    /// Resume the last suspended handler with the inner decision.
    Return(PostToolDecision),
    /// Zero-based slot and its input.
    Call(usize, PostToolReview),
    /// No more callbacks are needed for this result.
    Complete(Box<Completion>),
}

impl ResultReview {
    /// Record the observed tool duration if the host timed its execution.
    pub fn elapsed(&mut self, duration: Option<std::time::Duration>) {
        self.elapsed = duration;
    }
    /// Await this layer's inner decision. The outer handler resumes after all inner handlers.
    pub fn suspend(&mut self) -> PostToolDecision {
        self.suspended = self.suspended.saturating_add(1);
        PostToolDecision::Continue
    }
    /// Supply the previous decision. Use Continue initially to start the review.
    pub fn advance(&mut self, call: &ToolReview, decision: PostToolDecision) -> Result<NextReview, Error> {
        let decision = match decision {
            PostToolDecision::Continue => {
                if let Some(policy) = self.policies.next() {
                    let slot = policy
                        .interceptor_index()?
                        .ok_or_else(|| Error::host("unknown result interceptor"))?;
                    let input = PostToolReview {
                        call: call.clone(),
                        result: self.result.clone(),
                    };
                    return Ok(NextReview::Call(slot, input));
                }
                PostToolDecision::Accept
            }
            answer => answer,
        };
        if self.suspended > 0 {
            self.suspended = self.suspended.saturating_sub(1);
            return Ok(NextReview::Return(decision));
        }
        let value = match decision {
            PostToolDecision::Continue | PostToolDecision::Accept => Decision::Accept,
            PostToolDecision::Replace(content) => Decision::Replace {
                message_text: None,
                content,
                meta: None,
            },
            PostToolDecision::Block { feedback, code } => Decision::Block {
                message_text: None,
                feedback,
                code,
            },
        };
        let review = Review::Return { value };
        if let Some(wave) = self.hook.take() {
            let batch = super::super::HookBatch::after(self.id, wave, (call, &self.result, self.elapsed), review)?;
            return Ok(NextReview::Lifecycle(Box::new(batch)));
        }
        Ok(NextReview::Complete(Box::new(Completion::ToolAfter {
            id: self.id,
            hook: None,
            review,
        })))
    }
}

impl crate::run_engine::Effect {
    pub(super) fn tool_callback(self) -> Result<Callback, Error> {
        match self {
            Self::AfterToolBatch {
                id,
                invoke,
                hook,
                position,
                calls,
                ..
            } => {
                let batch: Vec<_> = calls
                    .into_iter()
                    .map(|call| super::BatchItem {
                        tool_name: call.tool_name,
                        call_id: call.tool_call_id,
                        is_error: call.is_error,
                    })
                    .collect();
                let hooks = hook
                    .map(|wave| super::super::HookBatch::after_batch(id, wave, &batch, position))
                    .transpose()?;
                if invoke {
                    return Ok(Callback::Batch(id, batch, hooks.map(Box::new)));
                }
                // An activation-only checkpoint has no application batch handler.
                Ok(hooks.map_or_else(
                    || Callback::Forward(Box::new(Completion::HookComplete { id, hook: None })),
                    Callback::Lifecycle,
                ))
            }
            Self::ToolPolicy { id, slot, mut actions } if actions.len() == 1 => {
                Callback::review(id, slot, actions.pop())
            }
            Self::ToolAfter {
                id,
                slot,
                policies,
                result,
                hook,
                ..
            } => Ok(Callback::After(
                slot,
                ResultReview {
                    id,
                    hook,
                    elapsed: None,
                    suspended: 0,
                    result: Arc::from(result),
                    policies: policies.into_iter(),
                },
            )),
            _ => Err(Error::host("unsupported session effect")),
        }
    }
}
