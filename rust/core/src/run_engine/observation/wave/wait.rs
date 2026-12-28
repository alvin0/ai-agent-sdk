//! Observe how long the run waits for a person, without the arguments or the questions.
use super::{
    Action, Data, Ended, Event, Fault, Name, Observation, PendingCapture, SpanHandle, Stamp, Step, Transition, Wave,
    fields,
};
use serde_json::json;

/// What an observer hears of a request for an approval.
fn approval(tool_name: &str) -> Data {
    fields(json!({ "action": "approval", "toolName": tool_name }))
}

fn asked(event: &Event) -> Option<(String, Data)> {
    match event {
        Event::ApprovalRequest { request } => {
            let (call_id, tool_name) = request.observation_identity();
            Some((call_id.into(), approval(tool_name)))
        }
        Event::UserInputRequest { request } => {
            let (call_id, questions) = request.observation_identity();
            Some((call_id.into(), fields(json!({ "questionCount": questions }))))
        }
        _ => None,
    }
}

impl Wave {
    pub(super) fn enqueue_wait_end(&mut self, step: &Step) {
        self.next.extend(step.wait_end.clone().map(Transition::CloseWait));
    }

    pub(super) fn enqueue_wait(&mut self, step: &Step) {
        let waits = step.events.iter().filter_map(asked);
        self.next
            .extend(waits.map(|(call_id, data)| Transition::OpenWait { call_id, data }));
    }

    pub(super) fn open_wait(
        &mut self,
        observer: &mut Observation,
        wait: (SpanHandle, String, Data),
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        if self.wait.is_some() {
            return Err(Fault::InvalidSpanHandle);
        }
        let (span, open) = self.start_wait(observer, wait, stamp)?;
        self.wait = Some(span);
        actions.push(open);
        Ok(())
    }

    fn start_wait(
        &mut self,
        observer: &mut Observation,
        (root, call_id, data): (SpanHandle, String, Data),
        stamp: &Stamp,
    ) -> Result<(SpanHandle, Action), Fault> {
        let context = fields(json!({ "toolCallId": call_id }));
        let (span, open) = observer.open(Name::UserInput, (Some(root), context), stamp)?;
        self.awaiting.push(PendingCapture { span, data });
        Ok((span, open))
    }

    /// A nested call waits under the run, as a call of the model does. The
    /// program can end during the wait, and then a later child asks again.
    pub(in crate::run_engine) fn open_program_wait(
        &mut self,
        observer: &mut Observation,
        event: &Event,
        stamp: &Stamp,
    ) -> Result<Vec<Action>, Fault> {
        let (Some(root), Some((call_id, data))) = (self.root, asked(event)) else {
            return Ok(Vec::new());
        };
        let (span, open) = self.start_wait(observer, (root, call_id, data), stamp)?;
        self.program_wait = Some(span);
        Ok(vec![open])
    }

    pub(super) fn close_wait(
        &mut self,
        observer: &mut Observation,
        ended: Ended,
        (stamp, actions): (&Stamp, &mut Vec<Action>),
    ) -> Result<(), Fault> {
        let span = self.wait.take().ok_or(Fault::InvalidSpanHandle)?;
        observer.close_batch(vec![(span, ended.status, ended.data(), false)], stamp, actions)
    }
}
