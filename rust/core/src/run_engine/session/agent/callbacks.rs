//! Native views of the same hook and policy requests used by the wire carrier.
use super::{Error, Message, SessionConfig, ToolContext};
use crate::memory::archive::{Projection, ProjectionInput};
use crate::run_engine::{
    Completion, Effect, EffectId, SlotId, StepDecision,
    authorization::{Before, BrokerAnswer, PolicyId},
    continuation::InvocationId,
    tool_policy::{self, Epoch, Receipt, Verdict},
};
use serde_json::Value;
use std::sync::Arc;

/// Callbacks bound by the embedding application.
#[derive(Clone, Copy, Debug, Default)]
pub struct Callbacks {
    /// Capture journal context for an optimizer. Disabled by default.
    pub projection: Projection,
    /// Checkpoint the final request before starting the stream. Off by default.
    pub before_model_request: bool,
    /// Run the pre-request hook.
    pub before_step: bool,
    /// Notify the application after each tool batch.
    pub after_tool_batch: bool,
    /// Intercept prepared calls before execution.
    pub before_tool: bool,
    /// The host can answer approval requests.
    pub approve: bool,
}

impl Callbacks {
    pub(super) fn configure(self, config: &mut SessionConfig) {
        let optimize = self.projection != Projection::Disabled;
        config.hooks.projection = self.projection;
        config.hooks.before_step = self.before_step || optimize;
        config.hooks.before_model = self.before_model_request || optimize;
        config.hooks.after_tool_batch = self.after_tool_batch;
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
    }
}

/// Context at a model step.
pub struct BeforeStep {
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
    /// Stop before the model request.
    Reject(String),
    /// Replace the messages of this request.
    Replace(Vec<Arc<Message>>),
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
    /// Admit the call unchanged.
    Allow,
    /// Decline the call with a reason visible to the model.
    Deny(String),
    /// Validate replacement arguments and use them for execution.
    Replace(Value),
    /// Consult the configured approver.
    Ask(String),
}

/// Approval asked for by an interceptor.
pub struct Approval {
    /// Stable ID of this request.
    pub id: String,
    /// Call under review.
    pub call: ToolReview,
    /// Reason given to the approval broker.
    pub reason: Option<String>,
}

/// Application response to an approval request.
pub enum ApprovalAnswer {
    /// Run the tool body.
    Allow,
    /// Report a denial to the model.
    Deny(String),
    /// Withdraw the request and stop.
    Abort(String),
}

/// A single native callback, selected by the session continuation.
pub enum Callback {
    /// Decide the next request.
    Step(EffectId, BeforeStep, Option<Arc<ProjectionInput>>),
    /// Notify the caller after the batch.
    Batch(EffectId, Vec<BatchItem>),
    /// Review an invocation.
    Review(SlotId, Interception),
    /// Open an approval request before announcing the event.
    Approve(EffectId, SlotId, Option<String>),
    /// Collect an already started approval.
    Await(EffectId, SlotId),
}

/// Correlates a review with its outstanding invocation.
pub struct Interception {
    slot: SlotId,
    id: EffectId,
    epoch: Epoch,
    invocation: InvocationId,
}

impl Effect {
    /// Project a scheduled callback into its native argument types.
    pub fn callback(self) -> Result<Callback, Error> {
        match self {
            Self::BeforeStep {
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
                    turn,
                    step,
                    work_step,
                    messages,
                },
                projection,
            )),
            Self::AfterToolBatch {
                id,
                invoke: true,
                calls,
                ..
            } => {
                let batch = calls
                    .into_iter()
                    .map(|call| BatchItem {
                        tool_name: call.tool_name,
                        call_id: call.tool_call_id,
                        is_error: call.is_error,
                    })
                    .collect();
                Ok(Callback::Batch(id, batch))
            }
            Self::ToolPolicy { id, slot, mut actions } if actions.len() == 1 => match actions.pop() {
                Some(tool_policy::Effect::Invoke { epoch, invocation, .. }) => Ok(Callback::Review(
                    slot,
                    Interception {
                        slot,
                        id,
                        epoch,
                        invocation,
                    },
                )),
                Some(tool_policy::Effect::Broker { reason, .. }) => Ok(Callback::Approve(id, slot, reason)),
                Some(tool_policy::Effect::AwaitBroker) => Ok(Callback::Await(id, slot)),
                _ => Err(Error::host("unsupported tool callback")),
            },
            _ => Err(Error::host("unsupported session effect")),
        }
    }
}

impl Interception {
    /// Resume the interceptor that requested this review.
    pub fn answer(&self, decision: ToolDecision, revise: impl FnOnce(Value) -> bool) -> Completion {
        let mut updated = None;
        let value = match decision {
            ToolDecision::Replace(args) => {
                if !revise(args) {
                    return self.reply(None, Verdict::InvalidArguments);
                }
                updated = Some(self.slot.into());
                Before::Allow
            }
            ToolDecision::Allow => Before::Allow,
            ToolDecision::Ask(reason) => Before::Ask {
                reason: Some(reason),
                kept: false,
            },
            ToolDecision::Deny(reason) => Before::Deny { reason, by: None },
        };
        self.reply(updated, Verdict::Decision { value })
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
    fn policy_reply(id: EffectId, receipt: Receipt) -> Self {
        Self::ToolPolicy {
            id,
            receipts: vec![receipt],
        }
    }

    /// Submit the pre-request decision.
    pub fn step_answer(id: EffectId, answer: StepAction) -> Self {
        let decision = match answer {
            StepAction::Proceed => None,
            StepAction::Reject(reason) => Some(StepDecision::Reject { reason }),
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
            ApprovalAnswer::Allow => (BrokerAnswer::Allow, None),
            ApprovalAnswer::Deny(reason) => (BrokerAnswer::Deny, Some(reason)),
            ApprovalAnswer::Abort(reason) => (BrokerAnswer::Abort, Some(reason)),
        };
        Self::policy_reply(id, Receipt::Broker { answer, reason })
    }
}

impl StepAction {
    /// Continue a successful application hook using the edited messages when supplied.
    pub async fn projected<F, Fut>(self, id: EffectId, original: Vec<Arc<Message>>, optimize: F) -> Completion
    where
        F: FnOnce(Vec<Arc<Message>>) -> Fut,
        Fut: Future<Output = Result<Vec<Arc<Message>>, Error>>,
    {
        let result = crate::memory::optimizer_policy::after_application(
            Ok(self),
            |answer| Ok(matches!(answer, Self::Reject(_))),
            move |answer| async move {
                let messages = if let Self::Replace(list) = answer {
                    list
                } else {
                    original
                };
                optimize(messages).await.map(Self::Replace)
            },
        )
        .await;
        Completion::step_answer(id, result.unwrap_or_else(|error| Self::Reject(error.to_string())))
    }
}

impl Completion {
    /// Acknowledge only persisted requests. A failed checkpoint is reported before dispatch.
    pub async fn model_checkpoint(id: EffectId, result: Result<(), Error>, expose: impl FnOnce()) -> Self {
        let answer = crate::memory::optimizer_policy::after_application(
            result,
            |_| Ok(false),
            |()| async move {
                expose();
                Ok(())
            },
        )
        .await;
        Self::CheckpointModel {
            id,
            failure: answer.err().map(|error| error.to_string()),
            diagnostic: None,
        }
    }
}
