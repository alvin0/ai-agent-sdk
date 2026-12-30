//! Public payloads shared with the wire timeline.
use super::{Activation, OperationStatus, OwnedUsageReport, TeamSettlementUsage, WakeReason};
use serde::Serialize;
#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
/// Last result of a worker. A timeout is distinct from cancellation.
pub enum WorkerStatus {
    /// Returned a result.
    Completed,
    /// Failed during execution.
    Failed,
    /// Exceeded the worker deadline.
    Timeout,
    /// Cancelled by the host or lead.
    Cancelled,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
/// Delivery of a settlement to the lead.
pub enum NoticeRoute {
    /// Delivered directly to an active run.
    Injection,
    /// Enqueued for later consumption.
    Mailbox,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
/// Why the lead yielded control.
pub enum YieldReason {
    /// Waiting for workers.
    Workers,
    /// Requested by the host.
    Host,
    /// Waiting for a free slot.
    Capacity,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
/// Why a worker could not start.
pub enum SpawnRejection {
    /// The parent operation was cancelled.
    Aborted,
    /// The team refused the worker because no slot was free.
    Capacity,
    /// A batch that does not fit into the free slots and the queue.
    #[serde(rename = "capacity")]
    Queue,
    /// The address is already in use.
    Duplicate,
    /// Invalid worker definition.
    Invalid,
    /// Worker initialization failed.
    Setup,
}

impl SpawnRejection {
    pub(in crate::run_engine::session::team_sessions::timeline) const fn code(self) -> &'static str {
        match self {
            Self::Aborted => "TEAM_SPAWN_ABORTED",
            Self::Capacity => "TEAM_WORKER_LIMIT",
            Self::Queue => "TEAM_BATCH_QUEUE_LIMIT",
            Self::Duplicate => "TEAM_WORKER_ALREADY_EXISTS",
            Self::Invalid => "TEAM_SPAWN_INVALID",
            Self::Setup => "TEAM_SPAWN_SETUP_FAILED",
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
/// One timeline payload, including the address of the affected member.
#[non_exhaustive]
pub enum Item {
    /// A member requested a worker.
    SpawnRequested {
        /// Member address.
        member: String,
        /// Initial history selection.
        context: crate::run_engine::session::managed_request::Context,
    },
    /// The coordinator admitted the worker.
    SpawnAccepted {
        /// Member address.
        member: String,
    },
    /// The coordinator refused the request before startup.
    SpawnRejected {
        /// Member address.
        member: String,
        /// Cause of this transition.
        reason: SpawnRejection,
        /// Stable SDK error code.
        code: &'static str,
        /// Occupied worker slots.
        busy: usize,
        /// Workers starting up.
        preparing: usize,
        /// Applicable bound.
        limit: usize,
    },
    #[serde(rename = "budget")]
    /// The worker admission limit was reached.
    WorkerBudgetExhausted {
        /// Member address.
        member: String,
        /// Budget being measured.
        budget: &'static str,
        /// Consumption or exhaustion.
        action: &'static str,
        /// Applicable bound.
        limit: usize,
    },
    #[serde(rename = "budget")]
    /// The member exhausted its run budget.
    RunBudgetExhausted {
        /// Member address.
        member: String,
        /// Budget being measured.
        budget: &'static str,
        /// Consumption or exhaustion.
        action: &'static str,
    },
    #[serde(rename = "budget")]
    /// The collaboration deadline expired.
    JoinBudgetExhausted {
        /// Member address.
        member: String,
        /// Budget being measured.
        budget: &'static str,
        /// Consumption or exhaustion.
        action: &'static str,
        /// Applicable bound.
        limit: u64,
    },
    #[serde(rename = "budget")]
    /// A peer consumed a turn or reached its limit.
    PeerBudget {
        /// Member address.
        member: String,
        /// Budget being measured.
        budget: &'static str,
        /// Consumption or exhaustion.
        action: &'static str,
        /// Consumption so far.
        used: u64,
        /// Applicable bound.
        limit: u64,
    },
    /// A task changed on the shared board.
    BoardOperation {
        /// Member address.
        member: String,
        /// Stable task ID.
        task_id: String,
        /// Change made to the task.
        operation: String,
        /// New task revision.
        revision: u64,
        /// Resulting status.
        status: String,
    },
    /// Worker setup failed.
    SpawnFailed {
        /// Member address.
        member: String,
        /// Cause of this transition.
        reason: &'static str,
        /// Stable SDK error code.
        code: &'static str,
    },
    /// A member started a run.
    MemberStarted {
        /// Member address.
        member: String,
        /// Identifier of this run, when available.
        run_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        /// Conversation, absent when unknown.
        conversation_id: Option<String>,
        /// What started the run.
        activation: Activation,
    },
    /// A member requested a model response.
    ModelRequested {
        /// Member address.
        member: String,
        /// Identifier of this run, when available.
        run_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        /// Conversation, absent when unknown.
        conversation_id: Option<String>,
    },
    /// The terminal report of one member run.
    MemberSettled {
        /// Member address.
        member: String,
        /// Identifier of this run, when available.
        run_id: String,
        /// Resulting status.
        status: OperationStatus,
        /// Run duration in milliseconds.
        duration_ms: f64,
        /// Usage for this run. A cancellation before startup may have no bill.
        usage: Box<OwnedUsageReport>,
    },
    /// The result of a worker, including its bill when a run started.
    WorkerSettled {
        /// Member address.
        member: String,
        /// Resulting status.
        status: WorkerStatus,
        #[serde(skip_serializing_if = "Option::is_none")]
        /// Identifier of this run, when available.
        run_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        /// Usage for this run. A cancellation before startup may have no bill.
        usage: Option<TeamSettlementUsage>,
    },
    /// The member closed.
    MemberClosed {
        /// Member address.
        member: String,
    },
    /// Capacity was released.
    SlotReleased {
        /// Member address.
        member: String,
    },
    /// The lead returned from a run.
    LeadReturned {
        /// Member address.
        member: String,
        /// Occupied worker slots.
        busy: usize,
        /// Workers starting up.
        preparing: usize,
    },
    /// Outstanding team work was joined.
    TeamJoined {
        /// Member address.
        member: String,
        /// Occupied worker slots.
        busy: usize,
        /// Workers starting up.
        preparing: usize,
    },
    /// The lead yielded to other work.
    LeadYielded {
        /// Member address.
        member: String,
        /// Cause of this transition.
        reason: YieldReason,
    },
    /// A wake supplied no new information.
    WastedWake {
        /// Member address.
        member: String,
        /// Cause of this transition.
        reason: &'static str,
    },
    /// The lead resumed.
    LeadWoken {
        /// Member address.
        member: String,
        /// Cause of this transition.
        reason: WakeReason,
    },
    /// The lead received worker results.
    NoticeDelivered {
        /// Member address.
        member: String,
        /// Workers in notice order.
        workers: Vec<String>,
        /// How the lead received the notice.
        delivery: NoticeRoute,
    },
}
