//! Preserve the managed roster errors at the public boundary.
use super::{RosterFault, WireFault};
use crate::run_engine::session::managed_request::Invalid;

#[derive(Debug)]
pub enum ManagedFault {
    Wire(WireFault),
    Roster { code: &'static str, message: String },
    Argument { code: &'static str, message: String },
}

impl std::fmt::Display for ManagedFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Wire(error) => error.fmt(f),
            Self::Roster { message, .. } | Self::Argument { message, .. } => f.write_str(message),
        }
    }
}

impl std::error::Error for ManagedFault {}

impl From<WireFault> for ManagedFault {
    fn from(error: WireFault) -> Self {
        Self::Wire(error)
    }
}

impl From<RosterFault> for ManagedFault {
    fn from(error: RosterFault) -> Self {
        let (code, message) = match error {
            RosterFault::InvalidLimit => (
                "TEAM_INVALID_LIMIT",
                "managed worker limit must be a positive integer".into(),
            ),
            RosterFault::Duplicate(name) => (
                "TEAM_DUPLICATE_WORKER",
                format!("managed worker '{name}' already exists"),
            ),
            RosterFault::UnknownDependency(name) => (
                "TEAM_UNKNOWN_DEPENDENCY",
                format!("unknown dependency '{name}'; a worker can only depend on one that already exists"),
            ),
            RosterFault::UnknownWorker => ("TEAM_UNKNOWN_WORKER", "unknown managed worker".into()),
            RosterFault::Capacity { limit, queue_ahead } => {
                let fifo = if queue_ahead {
                    "; queued batch items are ahead of this spawn in FIFO order"
                } else {
                    ""
                };
                (
                    "TEAM_CAPACITY",
                    format!("managed agent team reached its {limit}-worker limit{fifo}"),
                )
            }
            RosterFault::BatchCapacity {
                free,
                queued,
                active_limit,
                queue_limit,
                requested,
            } => (
                "TEAM_BATCH_QUEUE_LIMIT",
                format!(
                    concat!(
                        "spawn_agents queue overflow: {} free slots, {} queued ",
                        "(maxWorkers={}, maxQueued={}); requested {}"
                    ),
                    free, queued, active_limit, queue_limit, requested,
                ),
            ),
            RosterFault::BatchDuplicate(name) => {
                ("TEAM_WORKER_ALREADY_EXISTS", format!("duplicate batch worker '{name}'"))
            }
            RosterFault::WriteScopeConflict(message) => ("TEAM_WRITE_SCOPE_CONFLICT", message),
            RosterFault::InvalidTransition => ("TEAM_INVALID_TRANSITION", "invalid managed worker state".into()),
            RosterFault::IdExhausted => ("TEAM_ID_EXHAUSTED", "managed worker identity limit reached".into()),
        };
        Self::Roster { code, message }
    }
}

impl From<Invalid> for ManagedFault {
    fn from(error: Invalid) -> Self {
        let (code, message) = match error {
            Invalid::Name(message) => ("TEAM_INVALID_WORKER", message),
            Invalid::Task(message) => ("TEAM_INVALID_TASK", message),
            Invalid::Specialty(message) => ("TEAM_INVALID_SPECIALTY", message),
            Invalid::Role(message) => ("TEAM_INVALID_ROLE", message),
            Invalid::Dependency(message) => ("TEAM_INVALID_DEPENDENCY", message),
            Invalid::WriteScope(message) => ("TEAM_INVALID_SCOPE", message),
        };
        Self::Argument { code, message }
    }
}
