//! Observe the lifetime of an issued approval request without retaining its arguments.
use super::{
    Action, Data, Event, Fault, Name, Observation, PendingCapture, SpanHandle, Stamp, Status, Step, Transition, Wave,
    fields,
};
use serde_json::json;

impl Wave {
    pub(super) fn enqueue_approval(&mut self, step: &Step) {
        if let Some(status) = step.approval_end {
            self.next.push_back(Transition::CloseApproval(status));
        }
        for event in &step.events {
            if let Event::ApprovalRequest { request } = event {
                let (call_id, tool_name) = request.observation_identity();
                self.next.push_back(Transition::OpenApproval {
                    call_id: call_id.into(),
                    tool_name: tool_name.into(),
                });
            }
        }
    }

    pub(super) fn open_approval(
        &mut self,
        observer: &mut Observation,
        (root, call_id, tool_name): (SpanHandle, String, String),
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        if self.approval.is_some() {
            return Err(Fault::InvalidSpanHandle);
        }
        let context = fields(json!({ "toolCallId": call_id }));
        let (span, open) = observer.open(Name::UserInput, (Some(root), context), stamp)?;
        self.approval = Some(span);
        self.awaiting.push(PendingCapture {
            span,
            data: fields(json!({ "action": "approval", "toolName": tool_name })),
        });
        actions.push(open);
        Ok(())
    }

    pub(super) fn close_approval(
        &mut self,
        observer: &mut Observation,
        status: Status,
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        let span = self.approval.take().ok_or(Fault::InvalidSpanHandle)?;
        observer.close_batch(vec![(span, status, Data::new(), false)], stamp, actions)
    }
}
