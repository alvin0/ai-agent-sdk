//! Native views of the same hook and policy requests used by the wire carrier.
use super::{Error, Message, SessionConfig, ToolContext};
use crate::memory::archive::{Projection, ProjectionInput};
use crate::run_engine::{
    Completion, Effect, EffectId, SlotId, StepDecision,
    authorization::{Before, BrokerAnswer, PolicyId},
    continuation::InvocationId,
    tool_policy::{self, Epoch, Receipt, Verdict},
};
pub mod pending;
mod permission;
pub use permission::{
    ArgumentAccess, DenialNotice, DenialSource, PermissionDecision, PermissionDenied, PermissionRequest,
    PermissionReview,
};
mod post;
pub use post::{InterceptorProfile, NextReview, PostToolDecision, PostToolReview, ResultReview};
use serde_json::Value;
use std::sync::Arc;

/// Callbacks bound by the embedding application.
#[derive(Clone, Debug, Default)]
pub struct Callbacks {
    /// How to render standard tool failures. Defaults to the code and safe message.
    pub tool_rendering: crate::run_engine::ToolRendering,
    /// Preserve hook message identity in event readers. Off by default for text-only readers.
    pub hook_message_events: bool,
    /// Format partial results on an incomplete run. Disabled by default.
    pub terminal_recovery: bool,
    /// Per-invocation deadline, unlimited by default.
    pub hook_timeout: Option<std::time::Duration>,
    /// Maximum time to settle after cancellation. Defaults to thirty seconds.
    pub hook_teardown: Option<std::time::Duration>,
    /// Persist pending tool calls before dispatch. Off by default.
    pub checkpoint_tools: bool,
    /// A question handler is installed. Disabled by default.
    pub user_input: bool,
    /// Broker timeout. No deadline when omitted.
    pub user_input_timeout: Option<std::time::Duration>,
    /// Additional pre- and post-tool handlers in registration order. Empty by default.
    pub interceptors: Vec<InterceptorProfile>,
    /// Capture journal context for an optimizer. Disabled by default.
    pub projection: Projection,
    /// Checkpoint the final request before starting the stream. Off by default.
    pub before_model_request: bool,
    /// Run the pre-request hook.
    pub before_step: bool,
    /// Inspect a candidate when another step is still possible. Off by default.
    pub before_completion: bool,
    /// Inspect a candidate as the turn is ending. Off by default.
    pub on_turn_end: bool,
    /// Notify the application after each tool batch.
    pub after_tool_batch: bool,
    /// Intercept prepared calls before execution.
    pub before_tool: bool,
    /// The host can answer approval requests.
    pub approve: bool,
}

impl Callbacks {
    pub(super) fn configure(&self, config: &mut SessionConfig) -> Result<(), Error> {
        config.hook_timing = Some(
            super::super::hook_timing::Limits::native(self.hook_timeout, self.hook_teardown).map_err(Error::config)?,
        );
        config.hooks.checkpoint = self.checkpoint_tools;
        config.hooks.terminal_recovery = self.terminal_recovery;
        config.hooks.projection = self.projection;
        config.hooks.before_step = self.before_step;
        config.hooks.before_model = self.before_model_request;
        config.hooks.after_tool_batch = self.after_tool_batch;
        config.hooks.before_completion = self.before_completion;
        config.hooks.on_turn_end = self.on_turn_end;
        config.approval_broker = self.approve;
        if self.before_tool {
            config.tool_policy.push(tool_policy::Callback {
                id: PolicyId(0),
                before: true,
                permission: false,
                denied: false,
                after: false,
                around: false,
            });
        }
        for (index, entry) in self.interceptors.iter().enumerate() {
            config.tool_policy.push(entry.policy(index)?);
        }
        Ok(())
    }
}

/// Context at a model step.
pub struct BeforeStep {
    /// Logger supplied by the caller. Absent by default.
    pub logger: Option<super::ToolLogger>,
    /// Notifications to deliver with the decision. Empty by default.
    pub events: super::HookEvents,
    /// Request stage, standard by default.
    pub phase: crate::run_engine::ModelStage,
    /// Whether the request is in the confirmation window. False by default.
    pub finalizing: bool,
    /// Journal before projection into the request.
    pub snapshot: super::HookSnapshot,
    /// Cancelled when this invocation ends.
    pub cancel: super::Cancel,
    /// Current turn number.
    pub turn: u32,
    /// Model step within this turn.
    pub step: u32,
    /// Work step within the current budget.
    pub work_step: u32,
    /// Input messages in conversation order.
    pub messages: Vec<Arc<Message>>,
}

/// Answer of the pre-request hook.
#[derive(Default)]
pub enum StepAction {
    /// Continue with the original messages.
    #[default]
    Proceed,
    /// Prepend messages to this request. History retains the original messages.
    Prepend(Vec<Arc<Message>>),
    /// Stop before the model request.
    Reject(String),
    /// Replace the messages of this request.
    Replace(Vec<Arc<Message>>),
    /// Replace the request messages, then prefix them. Neither list changes the journal.
    Project {
        /// Content before the replacement. Empty by default.
        prepend: Vec<Arc<Message>>,
        /// Replacement projection. An empty list drops all projected messages.
        messages: Vec<Arc<Message>>,
    },
}

/// A completed call in a batch.
pub struct BatchItem {
    /// Registered name.
    pub tool_name: String,
    /// ID from the model.
    pub call_id: String,
    /// Whether the result describes an error.
    pub is_error: bool,
}

/// A validated tool invocation awaiting admission.
#[derive(Clone)]
pub struct ToolReview {
    /// Registered name.
    pub tool_name: String,
    /// Parsed arguments.
    pub args: Value,
    /// Identity and cancellation of this call.
    pub context: ToolContext,
}

/// Interceptor decision before running a tool body.
pub enum ToolDecision {
    /// Forward to the next interceptor, allowing the call at the end of the chain.
    Continue,
    /// Validate replacement arguments before forwarding to the next interceptor.
    ContinueWith(Value),
    /// Admit the call unchanged.
    Allow,
    /// Decline the call with a reason visible to the model.
    Deny(String),
    /// Validate replacement arguments and use them for execution.
    Replace(Value),
    /// Ask all permission policies and then the broker if needed. No reason supplied.
    RequestApproval,
    /// Ask permission with the given reason.
    Ask(String),
}

pub use pending::{Approval, ApprovalAnswer};

/// A single native callback, selected by the session continuation.
pub enum Callback {
    /// Register a prompt before the request event.
    Ask(EffectId, SlotId, Box<super::controls::UserInputRequest>, Option<u32>),
    /// Wait for a reply after publishing the request.
    Answer(EffectId, SlotId),
    /// The receipt of a linear continuation. No application work remains at this layer.
    Forward(Box<Completion>),
    /// Resume the corresponding outer invocation with the inner decision.
    Resume(SlotId, Interception, ToolDecision),
    /// Review a settled body before publication.
    After(SlotId, ResultReview),
    /// A terminal decision at one of the two gates.
    Turn(EffectId, crate::run_engine::TerminalHook, Box<super::TurnEndContext>),
    /// Lifecycle handlers ready to run concurrently.
    Lifecycle(super::HookBatch),
    /// Decide the next request.
    Step(EffectId, BeforeStep, Option<Arc<ProjectionInput>>),
    /// Notify the caller after the batch.
    Batch(EffectId, Vec<BatchItem>, Option<Box<super::HookBatch>>),
    /// Run lifecycle handlers against the current validated arguments.
    ToolHooks(SlotId, Box<super::ToolHooks>),
    /// Validate the one replacement selected by the policy.
    ParseHook(EffectId, SlotId, Value),
    /// Review an invocation.
    Review(SlotId, Interception),
    /// Consult a registered permission handler.
    Permission(SlotId, PermissionReview),
    /// Deliver the denial to the registered handlers before reporting the failure.
    Denied(SlotId, DenialNotice),
    /// Open an approval request before announcing the event.
    Approve(EffectId, SlotId, Option<String>),
    /// Collect an already started approval.
    Await(EffectId, SlotId),
}

/// Correlates a review with its outstanding invocation.
pub struct Interception {
    /// Write authority saved while awaiting the next policy.
    pub arguments: ArgumentAccess,
    /// The selected interceptor. None means the session's initial before_tool hook.
    pub index: Option<usize>,
    slot: SlotId,
    id: EffectId,
    epoch: Epoch,
    invocation: InvocationId,
}

impl Effect {
    /// Project a scheduled callback into its native argument types.
    pub fn callback(self) -> Result<Callback, Error> {
        match self {
            Self::UserInput {
                id,
                slot,
                request,
                timeout_ms,
            } => Ok(Callback::Ask(id, slot, request, timeout_ms)),
            Self::UserInputWait { id, slot } => Ok(Callback::Answer(id, slot)),
            effect @ Self::LifecycleAdmission { .. } => Ok(Callback::Lifecycle(super::HookBatch::admission(effect)?)),
            Self::TerminalHook {
                id,
                hook,
                candidate: Some(candidate),
                ..
            } => Ok(Callback::Turn(id, hook, candidate)),
            Self::ToolPolicyAbort { code, message, .. } => Err(Error::Tool {
                code: code.into(),
                message,
            }),
            Self::BeforeStep {
                stage,
                projection,
                id,
                turn,
                step,
                work_step,
                messages,
                ..
            } => Ok(Callback::Step(
                id,
                BeforeStep {
                    logger: None,
                    events: Default::default(),
                    phase: stage,
                    finalizing: false,
                    snapshot: Default::default(),
                    cancel: Default::default(),
                    turn,
                    step,
                    work_step,
                    messages,
                },
                projection,
            )),
            _ => self.tool_callback(),
        }
    }
}

impl Interception {
    /// The key of this suspended invocation inside its tool call.
    pub fn key(&self) -> InvocationId {
        self.invocation
    }
    /// Resume the interceptor that requested this review.
    pub fn answer(&self, decision: ToolDecision, revise: impl FnOnce(Value) -> bool) -> Completion {
        if !self.arguments.writable() && matches!(decision, ToolDecision::ContinueWith(_) | ToolDecision::Replace(_)) {
            return self.reply(None, Verdict::InvalidArguments);
        }
        let mut updated = None;
        let value = match decision {
            ToolDecision::Continue => return self.forward(None),
            ToolDecision::ContinueWith(args) => {
                if !revise(args) {
                    return self.reply(None, Verdict::InvalidArguments);
                }
                return self.forward(Some(self.slot.into()));
            }
            ToolDecision::Replace(args) => {
                if !revise(args) {
                    return self.reply(None, Verdict::InvalidArguments);
                }
                updated = Some(self.slot.into());
                Before::Allow
            }
            ToolDecision::Allow => Before::Allow,
            ToolDecision::RequestApproval => Before::Ask {
                reason: None,
                kept: false,
            },
            ToolDecision::Ask(reason) => Before::Ask {
                reason: Some(reason),
                kept: false,
            },
            ToolDecision::Deny(reason) => Before::Deny { reason, by: None },
        };
        self.reply(updated, Verdict::Decision { value })
    }

    fn forward(&self, updated: Option<crate::run_engine::tool_batch::HostValueId>) -> Completion {
        Completion::policy_reply(
            self.id,
            Receipt::Enter {
                epoch: self.epoch,
                invocation: self.invocation,
                request: crate::run_engine::continuation::ContinuationId::forward(self.invocation),
                updated,
            },
        )
    }

    fn reply(&self, updated: Option<crate::run_engine::tool_batch::HostValueId>, verdict: Verdict) -> Completion {
        Completion::policy_reply(
            self.id,
            Receipt::Return {
                epoch: self.epoch,
                invocation: self.invocation,
                updated,
                verdict,
            },
        )
    }
}

impl Completion {
    pub(in crate::run_engine) fn policy_reply(id: EffectId, receipt: Receipt) -> Self {
        Self::ToolPolicy {
            id,
            receipts: vec![receipt],
        }
    }

    /// Submit the pre-request decision.
    pub fn step_answer(id: EffectId, answer: StepAction) -> Self {
        let decision = match answer {
            StepAction::Proceed => None,
            StepAction::Prepend(messages) => Some(StepDecision::Proceed {
                messages: None,
                prepend: messages.into(),
            }),
            StepAction::Reject(reason) => Some(StepDecision::Reject { reason }),
            StepAction::Project { messages, prepend } => Some(StepDecision::Proceed {
                messages: Some(messages),
                prepend: prepend.into(),
            }),
            StepAction::Replace(messages) => Some(StepDecision::Proceed {
                messages: Some(messages),
                prepend: Default::default(),
            }),
        };
        Self::StepDecision {
            id,
            decision,
            events: Vec::new(),
        }
    }

    /// Record the approval request before collecting its answer.
    pub fn requested(id: EffectId, approval: &Approval) -> Self {
        let request = Box::new(tool_policy::ApprovalRequest::from(approval));
        Self::policy_reply(id, Receipt::BrokerStarted { request })
    }

    /// Submit the broker's response.
    pub fn approved(id: EffectId, decision: ApprovalAnswer) -> Self {
        let (answer, reason) = match decision {
            ApprovalAnswer::Decline => (BrokerAnswer::Deny, None),
            ApprovalAnswer::Allow => (BrokerAnswer::Allow, None),
            ApprovalAnswer::Deny(reason) => (BrokerAnswer::Deny, Some(reason)),
            ApprovalAnswer::Abort(reason) => (BrokerAnswer::Abort, Some(reason)),
        };
        Self::policy_reply(id, Receipt::Broker { answer, reason })
    }
}

mod step;
