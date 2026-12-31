//! Transfer a roster result to the caller without its delivery receipts.
use super::{HostOutcome, MemberOutcome, MemberStatus, MemberView, PublicOutcome};

impl MemberView<'_> {
    pub(in crate::run_engine::session) fn named(&self, name: &str) -> bool {
        self.name == name
    }

    pub(in crate::run_engine::session) fn status(&self) -> MemberStatus {
        self.status
    }

    pub(in crate::run_engine::session) fn into_result(self) -> Option<HostOutcome> {
        Some(match self.outcome? {
            PublicOutcome::Host(outcome) => outcome.detached(),
            PublicOutcome::Lead(outcome) => outcome,
            PublicOutcome::Runtime(MemberOutcome::Completed { text, structured }) => {
                let mut outcome = HostOutcome::completed(text);
                outcome.structured = structured.cloned();
                outcome
            }
            PublicOutcome::Runtime(MemberOutcome::Failed {
                message,
                status,
                structured,
                text,
            }) => {
                let mut outcome = HostOutcome::failed(message);
                if let Some(text) = text {
                    outcome = outcome.with_text(text);
                }
                if let Some(status) = status {
                    outcome = outcome.with_status(status);
                }
                outcome.structured = structured.cloned();
                outcome
            }
        })
    }
}
