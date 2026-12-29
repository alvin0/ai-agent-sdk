//! Capture the same public frames before the wire encoder takes ownership.
use super::{Delivery, Event, Frame, Marker, Span, StreamDelivery, WireFault, spans::ToolFrame};
use crate::run_engine::{Fault, agent};

impl StreamDelivery {
    pub(super) fn deliver(
        &self,
        frames: &[Frame<'_>],
        closing: bool,
        answer: Option<&str>,
    ) -> Result<Delivery, WireFault> {
        if !self.typed {
            if answer.is_none() {
                return self.queue.publish(frames, closing, self.batch_mode());
            }
            return self.queue.publish_batch(frames, (closing, self.batch_mode()), answer);
        }
        Ok(Delivery {
            typed: frames.iter().map(project).collect::<Result<_, _>>()?,
            ready: !frames.is_empty() || closing,
            ..Delivery::default()
        })
    }
}

fn project(frame: &Frame<'_>) -> Result<agent::Event, WireFault> {
    use agent::Event::*;
    Ok(match frame {
        Frame::Core { event, .. } | Frame::Untraced(event) => return core_event(event),
        Frame::Lifecycle(Marker::AgentStart { .. }) => AgentStart,
        Frame::Lifecycle(Marker::AgentEnd { .. }) => AgentEnd,
        Frame::Lifecycle(Marker::TurnEnd { .. }) => TurnEnd,
        Frame::Span(Span::SpanStart { name, .. }) | Frame::Tool(ToolFrame::SpanStart { name, .. }) => {
            SpanStart { name: name.clone() }
        }
        Frame::Span(Span::SpanEnd { .. }) | Frame::Tool(ToolFrame::SpanEnd { .. }) => SpanEnd,
        Frame::Maintenance { .. } => return Err(WireFault::Run(Fault::InvalidConfig)),
    })
}

fn core_event(event: &Event) -> Result<agent::Event, WireFault> {
    use agent::Event::*;
    Ok(match event {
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
        },
        Event::ToolResult { call, result, .. } => ToolResult {
            id: call.call_id.clone(),
            result: result.clone(),
        },
        _ => return Err(WireFault::Run(Fault::InvalidConfig)),
    })
}
