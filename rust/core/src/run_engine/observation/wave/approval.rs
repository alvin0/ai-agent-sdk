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
        let (span, open) = self.approval_wait(observer, (root, &call_id, &tool_name), stamp)?;
        self.approval = Some(span);
        actions.push(open);
        Ok(())
    }

    fn approval_wait(
        &mut self,
        observer: &mut Observation,
        (root, call_id, tool_name): (SpanHandle, &str, &str),
        stamp: &Stamp,
    ) -> Result<(SpanHandle, Action), Fault> {
        let context = fields(json!({ "toolCallId": call_id }));
        let (span, open) = observer.open(Name::UserInput, (Some(root), context), stamp)?;
        self.awaiting.push(PendingCapture {
            span,
            data: fields(json!({ "action": "approval", "toolName": tool_name })),
        });
        Ok((span, open))
    }

    /// A nested call waits under the run, as a call of the model does. The
    /// program can end during the wait, and then a later child asks again.
    pub(in crate::run_engine) fn open_program_approval(
        &mut self,
        observer: &mut Observation,
        (call_id, tool_name): (&str, &str),
        stamp: &Stamp,
    ) -> Result<Vec<Action>, Fault> {
        let Some(root) = self.root else {
            return Ok(Vec::new());
        };
        let (span, open) = self.approval_wait(observer, (root, call_id, tool_name), stamp)?;
        self.program_approval = Some(span);
        Ok(vec![open])
    }

    pub(in crate::run_engine) fn close_program_approval(
        &mut self,
        observer: &mut Observation,
        status: Status,
        stamp: &Stamp,
    ) -> Result<Vec<Action>, Fault> {
        let mut actions = Vec::new();
        if let Some(span) = self.program_approval.take() {
            observer.close_batch(vec![(span, status, Data::new(), false)], stamp, &mut actions)?;
        }
        Ok(actions)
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
