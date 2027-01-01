//! Tool lifecycle deliveries resume the same suspended policy, review or batch as a wire receipt.
use super::{
    Event,
    data::{HookBatchItem, HookData, HookErrorInfo, HookTool},
    dispatch::{Reply, Wave},
    results::Position,
    typed::{HookBatch, HookInput},
};
use crate::run_engine::{
    Completion, EffectId, SlotId, ToolResult,
    agent::{BatchItem, Error, ToolReview},
    authorization::Source,
    tool_after::Review,
    tool_policy::{Effect, Receipt},
};
use std::time::Duration;

pub(super) enum Resume {
    Admission,
    Policy,
    Review(Box<Review>),
    Batch,
}

impl Resume {
    pub(super) fn complete(self, id: EffectId, reply: Reply) -> Completion {
        match self {
            Self::Admission => Completion::LifecycleAdmission { id, reply },
            Self::Policy => Completion::policy_reply(id, Receipt::Hook { reply }),
            Self::Review(review) => Completion::ToolAfter {
                id,
                hook: Some(reply),
                review: *review,
            },
            Self::Batch => Completion::HookComplete { id, hook: Some(reply) },
        }
    }
}

/// A lifecycle wave waiting for the latest validated arguments.
pub struct ToolHooks {
    id: EffectId,
    wave: Wave,
    reason: Option<String>,
    by: Option<Source>,
    notice: Option<super::admission::Payload>,
}

impl ToolHooks {
    pub(in crate::run_engine) fn new(id: EffectId, action: Effect) -> Result<Self, Error> {
        let Effect::Hook {
            wave,
            reason,
            by,
            notice,
            ..
        } = action
        else {
            return Err(Error::host("expected a tool lifecycle request"));
        };
        let notice = notice.map(|n| super::admission::Payload::Notification {
            notification_type: n.notification_type,
            message: n.message,
        });
        Ok(Self {
            id,
            wave,
            reason,
            by,
            notice,
        })
    }

    /// Bind the current call before scheduling this wave. The original raw arguments survive later rewrites.
    pub fn batch(self, call: &ToolReview, original: &str) -> Result<HookBatch, Error> {
        if let Some(notice) = self.notice {
            let mut input = HookInput::from_request(notice)?;
            input.turn = Some(call.context.turn);
            input.step = Some(call.context.step);
            return HookBatch::tool(self.id, self.wave, input, Resume::Policy);
        }
        let tool = HookTool::from(call);
        let data = match self.wave.event {
            Event::PreToolUse => HookData::PreToolUse {
                tool,
                raw_arguments: original.to_owned(),
            },
            Event::PermissionRequest => HookData::PermissionRequest {
                tool,
                reason: self.reason,
            },
            Event::PermissionDenied => HookData::PermissionDenied {
                tool,
                reason: self.reason.ok_or_else(|| Error::host("missing denial reason"))?,
                by: self.by.ok_or_else(|| Error::host("missing denial source"))?,
            },
            _ => return Err(Error::host("unexpected tool lifecycle request")),
        };
        HookBatch::tool(self.id, self.wave, HookInput::call(data, call), Resume::Policy)
    }
}

impl From<&ToolReview> for HookTool {
    fn from(call: &ToolReview) -> Self {
        Self {
            tool_name: call.tool_name.clone(),
            tool_call_id: call.context.call_id.clone(),
            args: call.args.clone(),
            parent_call_id: call.context.parent_call_id.clone(),
        }
    }
}

impl HookInput {
    fn call(data: HookData, call: &ToolReview) -> Self {
        let mut input = Self::new(data);
        input.turn = Some(call.context.turn);
        input.step = Some(call.context.step);
        input
    }
}

impl HookBatch {
    /// Supply the enclosing session identity when known. Existing identity has priority.
    pub fn identify(&mut self, conversation: Option<&str>, run: Option<&str>) {
        for call in &mut self.calls {
            if call.input.conversation_id.is_none() {
                call.input.conversation_id = conversation.map(str::to_owned);
            }
            if call.input.run_id.is_none() {
                call.input.run_id = run.map(str::to_owned);
            }
        }
    }

    fn tool(id: EffectId, wave: Wave, input: HookInput, resume: Resume) -> Result<Self, Error> {
        let mut batch = Self::wave(id, wave, input)?;
        batch.resume = resume;
        Ok(batch)
    }

    pub(in crate::run_engine) fn after(
        id: EffectId,
        wave: Wave,
        (call, result, elapsed): (&ToolReview, &ToolResult, Option<Duration>),
        review: Review,
    ) -> Result<Self, Error> {
        let tool = HookTool::from(call);
        let duration_ms = elapsed;
        let data = if let Some((code, message)) = result.failure() {
            let error = HookErrorInfo {
                code: Some(code.into()),
                message: message.into(),
            };
            HookData::PostToolUseFailure {
                tool,
                result: Box::new(result.clone()),
                duration_ms,
                error,
            }
        } else {
            HookData::PostToolUse {
                tool,
                result: Box::new(result.clone()),
                duration_ms,
            }
        };
        Self::tool(id, wave, HookInput::call(data, call), Resume::Review(Box::new(review)))
    }

    pub(in crate::run_engine) fn after_batch(
        id: EffectId,
        wave: Wave,
        calls: &[BatchItem],
        position: Option<Position>,
    ) -> Result<Self, Error> {
        let calls = calls
            .iter()
            .map(|call| HookBatchItem {
                tool_name: call.tool_name.clone(),
                tool_call_id: call.call_id.clone(),
                is_error: call.is_error,
            })
            .collect();
        let mut input = HookInput::new(HookData::PostToolBatch { calls });
        if let Some(position) = position {
            input.turn = Some(position.turn);
            input.step = Some(position.step);
        }
        Self::tool(id, wave, input, Resume::Batch)
    }
}

impl Completion {
    /// Receipt for a rewritten tool call. Only a successful validation replaces the prepared body.
    pub fn hook_parsed(id: EffectId, slot: SlotId, valid: bool) -> Self {
        let args = valid.then(|| slot.into());
        Self::policy_reply(id, Receipt::HookParsed { args })
    }
}
