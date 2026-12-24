//! The wait of a child for its approval. The run shows it as a public event and
//! counts it as one of its operations.
use super::{Completion, Effect, Status};
use crate::run_engine::{tool_policy::ApprovalRequest, tool_policy_driver::broker_status};

/// What changed since the last packet of the child.
#[derive(Default)]
pub(in crate::run_engine) struct Approval {
    pub(in crate::run_engine) asked: Option<Box<ApprovalRequest>>,
    pub(in crate::run_engine) answered: Option<Status>,
}

#[derive(Default)]
pub(in crate::run_engine::program) struct Wait {
    open: bool,
    change: Approval,
}

impl Wait {
    pub(super) fn receive(&mut self, reply: &Completion) {
        if self.open
            && let Completion::Authorized { replies } = reply
            && let Some(status) = broker_status(replies)
        {
            self.open = false;
            self.change.answered = Some(status);
        }
    }

    pub(super) fn issue(&mut self, effect: Option<&mut Effect<'_>>) {
        if let Some(Effect::Authorize { approval, .. }) = effect
            && let Some(request) = approval.take()
        {
            self.open = true;
            self.change.asked = Some(request);
        }
    }

    pub(in crate::run_engine::program) fn take(&mut self) -> Approval {
        std::mem::take(&mut self.change)
    }
}
