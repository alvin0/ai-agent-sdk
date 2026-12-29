//! Plan a direct reader's next reaction while its typed frames are available.
//! A queued prefix or a terminal decision uses the complete batch at acknowledgement.
use super::{Event, Frame, Span, spans::ToolFrame};
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Default, Serialize)]
pub(in crate::run_engine) struct Grant {
    count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    reading: Option<bool>,
    handoff: Value,
    #[serde(rename = "whileReading", skip_serializing_if = "Option::is_none")]
    while_reading: Option<Value>,
    project: Vec<usize>,
    finished: bool,
}

impl Grant {
    pub(super) fn frames(frames: &[Frame<'_>]) -> Option<Self> {
        let mut grant = Self::default();
        for frame in frames {
            grant.push(tag(frame));
        }
        (!grant.handoff.is_null()).then_some(grant)
    }

    pub(in crate::run_engine) fn receipt(events: &[String], reading: &mut bool) -> (Value, Vec<usize>) {
        let mut grant = Self {
            reading: Some(*reading),
            handoff: Value::Bool(false),
            ..Self::default()
        };
        for event in events {
            grant.push(event)
        }
        *reading = grant.reading.unwrap_or_default();
        (grant.handoff, grant.project)
    }

    fn push(&mut self, event: &str) {
        self.while_reading = None;
        self.handoff = match event {
            "step-start" => {
                self.reading = Some(true);
                json!("opening")
            }
            "text-delta" => match self.reading {
                Some(true) => json!(10),
                Some(false) => Value::Bool(true),
                None => {
                    self.while_reading = Some(json!(10));
                    Value::Bool(true)
                }
            },
            "assistant-message" | "span-end" => Value::Bool(true),
            "tool-call" => json!(crate::run_engine::abort_moment::AGENT_CALL),
            "step-end" => {
                self.reading = Some(false);
                Value::Bool(false)
            }
            "hook-system-message" => {
                self.project.push(self.count);
                Value::Bool(false)
            }
            _ => Value::Bool(false),
        };
        self.count += 1;
    }
}

fn tag(frame: &Frame<'_>) -> &'static str {
    match frame {
        Frame::Core { event, .. } | Frame::Untraced(event) => match event {
            Event::StepStart { .. } => "step-start",
            Event::TextDelta { .. } => "text-delta",
            Event::AssistantMessage { .. } => "assistant-message",
            Event::ToolCall { .. } => "tool-call",
            Event::StepEnd { .. } => "step-end",
            Event::HookSystemMessage { .. } => "hook-system-message",
            _ => "",
        },
        Frame::Span(Span::SpanEnd { .. }) | Frame::Tool(ToolFrame::SpanEnd { .. }) => "span-end",
        _ => "",
    }
}
