//! Keep the operations of a publication in the order in which an observer hears them.
use super::{
    Event, Name, Operation, Status, Transition, Wave,
    details::{tool_data, tool_status},
};

impl Wave {
    pub(super) fn enqueue_hook(&mut self, operation: Operation) {
        let holds_tools = operation.kind.holds_completed_tools();
        if operation.kind.opens_after_callback() {
            self.hook = Some((operation, None));
        } else {
            self.next.push_back(Transition::OpenHook(operation));
        }
        if holds_tools {
            self.enqueue_completed_tools();
        }
    }

    pub(super) fn enqueue_memory_render(&mut self) {
        self.next.push_back(Transition::OpenPreparation {
            name: Name::Memory,
            action: "render",
            ended: Status::Success.into(),
        });
    }

    pub(super) fn enqueue_completed_tools(&mut self) {
        if !self.tool_finish.is_empty() {
            self.next
                .push_back(Transition::EndTools(std::mem::take(&mut self.tool_finish)));
        }
    }

    pub(super) fn hold_completed_tools(&mut self, events: &[Event]) {
        self.tool_finish.extend(events.iter().filter_map(|event| match event {
            Event::ToolResult { call, result, .. } => {
                let data = tool_data(result.error.as_ref());
                Some((call.call_id.clone(), tool_status(result), data))
            }
            _ => None,
        }));
    }

    pub(super) fn enqueue_tool_events(&mut self, events: &[Event]) {
        let started = events.iter().filter_map(|event| match event {
            Event::ToolCall { call, .. } => Some((call.call_id.clone(), call.tool_name.clone())),
            _ => None,
        });
        let started: Vec<_> = started.collect();
        // The run publishes a tool phase in registration order. A wave never sorts
        // operations by callback settlement time.
        if !started.is_empty() {
            self.next.push_back(Transition::OpenTools(started));
        }
        if !self.after_tool_batch {
            self.enqueue_completed_tools();
        }
    }
}
