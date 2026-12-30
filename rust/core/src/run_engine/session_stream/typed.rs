//! Capture the same public frames before the wire encoder takes ownership.
use super::{Delivery, Event, Frame, Marker, Span, StreamDelivery, WireFault, spans::ToolFrame};
use crate::run_engine::{agent, protocol::Maintenance};

impl StreamDelivery {
    pub(super) fn deliver(
        &self,
        frames: &[Frame<'_>],
        closing: bool,
        answer: Option<&str>,
    ) -> Result<Delivery, WireFault> {
        if !self.typed {
            let mut delivery = if answer.is_none() {
                self.queue.publish(frames, closing, self.batch_mode())?
            } else {
                self.queue.publish_batch(frames, (closing, self.batch_mode()), answer)?
            };
            if self.surface == super::Surface::AgentInline && !closing && delivery.batch.is_some() {
                delivery.inline = super::handoff::Grant::frames(frames);
            }
            return Ok(delivery);
        }
        Ok(Delivery {
            typed: frames.iter().map(project).collect(),
            ready: !frames.is_empty() || closing,
            ..Delivery::default()
        })
    }
}

fn project(frame: &Frame<'_>) -> agent::Event {
    use agent::Event::*;
    match frame {
        Frame::Core { event, .. } | Frame::Untraced(event) => core_event(event),
        Frame::Lifecycle(Marker::AgentStart { .. }) => AgentStart,
        Frame::Lifecycle(Marker::AgentEnd { .. }) => AgentEnd,
        Frame::Lifecycle(Marker::TurnEnd { .. }) => TurnEnd,
        Frame::Span(Span::SpanStart { name, .. }) | Frame::Tool(ToolFrame::SpanStart { name, .. }) => {
            SpanStart { name: name.clone() }
        }
        Frame::Span(Span::SpanEnd { .. }) | Frame::Tool(ToolFrame::SpanEnd { .. }) => SpanEnd,
        Frame::Maintenance { event, .. } => match event {
            Maintenance::CompactionStart {
                compaction_id, trigger, ..
            } => CompactionStart {
                trigger: *trigger,
                id: compaction_id.clone(),
            },
            Maintenance::CompactionEnd {
                compaction_id,
                summary,
                error,
                backoff_reason,
                cooldown_steps,
                ..
            } => CompactionEnd {
                summary: summary.clone(),
                error: error.clone(),
                backoff: *backoff_reason,
                cooldown_steps: *cooldown_steps,
                id: compaction_id.clone(),
            },
        },
    }
}

pub(in crate::run_engine) fn admission(events: &[Event], closing: bool) -> Delivery {
    Delivery {
        typed: events.iter().map(core_event).collect(),
        ready: !events.is_empty() || closing,
        ..Delivery::default()
    }
}

fn core_event(event: &Event) -> agent::Event {
    use agent::Event::*;
    match event {
        Event::TurnStart { turn } => TurnStart { turn: *turn },
        Event::StepStart { step, forced_final, .. } => StepStart {
            step: *step,
            forced_final: forced_final.unwrap_or_default(),
        },
        Event::StepEnd { step, .. } => StepEnd { step: *step },
        Event::Usage { usage } => Usage(agent::Usage::from(usage.as_ref())),
        Event::TextDelta { index, text, .. } => TextDelta {
            index: *index,
            text: text.clone(),
        },
        Event::TextEnd { index, text, .. } => TextEnd {
            index: *index,
            text: text.to_string(),
        },
        Event::AssistantMessage { message, .. } => AssistantMessage(message.clone()),
        Event::AssistantText { body, .. } => AssistantText(body.text.to_string()),
        Event::ToolCall { call, .. } => ToolCall {
            id: call.call_id.clone(),
            name: call.tool_name.clone(),
            arguments: crate::run_engine::arguments::read(&call.raw_arguments).map_err(|e| e.message),
        },
        Event::ToolResult { call, result, .. } => ToolResult {
            id: call.call_id.clone(),
            result: result.clone(),
        },
        Event::HookSystemMessage { message, .. } => HookSystemMessage(message.clone()),
        Event::UserInputRequest { .. } => UserInputRequest,
        Event::UserInputResponse { .. } => UserInputResponse,
        Event::ApprovalRequest { .. } => ApprovalRequest,
        Event::UsageProgress { usage, .. } => UsageProgress(agent::Usage::from(usage.as_ref())),
        Event::ReasoningDelta { index, text, kind } => ReasoningDelta {
            kind: *kind,
            index: *index,
            text: text.clone(),
        },
        Event::ImageDelta {
            item_id,
            data,
            media_type,
            ..
        } => ImageDelta {
            item_id: item_id.clone(),
            media_type: media_type.clone(),
            data: data.clone(),
        },
        Event::AssistantReplacement { message, .. } => AssistantReplacement(message.clone().into()),
        Event::AssistantReasoning { body, reasoning_kind } => AssistantReasoning {
            text: body.text.to_string(),
            kind: *reasoning_kind,
        },
        Event::AssistantNativeTool { call, .. } => AssistantNativeTool(call.clone()),
    }
}

#[cfg(test)]
mod tests;
