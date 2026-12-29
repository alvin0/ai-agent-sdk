//! Name why a memory store gave no usable answer.
use serde::Deserialize;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FailureFacts {
    pub(super) caller_aborted: bool,
    operation_aborted: bool,
    dispatched: bool,
}

impl FailureFacts {
    pub(in crate::run_engine::session) fn store(failure: super::super::agent::StoreFailure) -> Self {
        Self {
            caller_aborted: false,
            dispatched: true,
            operation_aborted: matches!(failure, super::super::agent::StoreFailure::Expired),
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::run_engine::session) enum Failure {
    Load,
    Commit,
    Aborted,
    LoadTimeout,
    CommitTimeout,
    CommitUnknown,
}

impl Failure {
    pub(in crate::run_engine::session) const fn information(self) -> (&'static str, &'static str) {
        match self {
            Self::Load => ("MEMORY_LOAD_FAILED", "Memory load did not complete"),
            Self::Commit => ("MEMORY_COMMIT_FAILED", "Memory commit did not complete"),
            Self::Aborted => ("RUNTIME_OPERATION_ABORTED", "Memory operation was aborted"),
            Self::LoadTimeout => ("MEMORY_LOAD_TIMEOUT", "Memory load exceeded its deadline"),
            Self::CommitTimeout => (
                "MEMORY_COMMIT_TIMEOUT",
                "Memory commit exceeded its deadline before dispatch",
            ),
            Self::CommitUnknown => (
                "MEMORY_COMMIT_OUTCOME_UNKNOWN",
                "Memory commit outcome is unknown after cancellation or deadline",
            ),
        }
    }

    pub(super) fn for_load(facts: FailureFacts) -> Self {
        match (facts.operation_aborted, facts.caller_aborted) {
            (false, _) => Self::Load,
            (true, false) => Self::LoadTimeout,
            (true, true) => Self::Aborted,
        }
    }

    pub(super) fn for_commit(facts: FailureFacts) -> Self {
        match (facts.operation_aborted, facts.dispatched, facts.caller_aborted) {
            (false, _, _) => Self::Commit,
            (true, true, _) => Self::CommitUnknown,
            (true, false, true) => Self::Aborted,
            (true, false, false) => Self::CommitTimeout,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Failure, FailureFacts};

    #[test]
    fn memory_cancellation_is_classified_at_the_actual_dispatch_boundary() {
        for caller in [false, true] {
            let before = FailureFacts {
                caller_aborted: caller,
                operation_aborted: true,
                dispatched: false,
            };
            let after = FailureFacts {
                dispatched: true,
                ..before
            };
            assert_eq!(
                Failure::for_commit(before).information().0,
                if caller {
                    "RUNTIME_OPERATION_ABORTED"
                } else {
                    "MEMORY_COMMIT_TIMEOUT"
                }
            );
            assert_eq!(
                Failure::for_commit(after).information().0,
                "MEMORY_COMMIT_OUTCOME_UNKNOWN"
            );
            assert_eq!(
                Failure::for_load(after).information().0,
                if caller {
                    "RUNTIME_OPERATION_ABORTED"
                } else {
                    "MEMORY_LOAD_TIMEOUT"
                }
            );
        }
    }
}
