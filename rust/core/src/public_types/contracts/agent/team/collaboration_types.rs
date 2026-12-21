//! Core contract schema for `agent/team/collaboration-types.ts`.

use crate::public_types::*;

record! {
    #[doc = "Opt-in, local managed-team collaboration. Storage and filesystem policy remain host-owned."]
    exported named data ManagedTeamCollaborationOptions {
        #[doc = "Accepted message-triggered turn credits per unordered pair, for this team's lifetime. Default 8."]
        #[doc = "Every message consumes a credit, including steering into a busy turn. Credits never reset \
            automatically."]
        readonly max_peer_turns_per_pair: f64 => "maxPeerTurnsPerPair", "Option::is_none";
        #[doc = "Per-join deadline before active (running, pending or preparing) members are cancelled."]
        #[doc = "Re-armed on each onLeadEnd; not a total run cap. Defaults to workerTimeoutMs (none unless \
            configured)."]
        #[doc = "Use the invocation signal for a total cap. The join runs inside the lead's onTurnEnd hook, so when \
            the"]
        #[doc = "lead sets `runtimeLimits.hookTimeoutMs` the effective deadline is clamped below it by"]
        #[doc = "min(30 s, hookTimeoutMs / 5)."]
        readonly join_timeout_ms: f64 => "joinTimeoutMs", "Option::is_none";
        #[doc = "Maximum retained tasks, including completed tasks. Default 128."]
        readonly max_tasks: f64 => "maxTasks", "Option::is_none";
        #[doc = "Maximum serialized UTF-8 bytes per task, including notes/results. Default 16 KiB."]
        readonly max_task_bytes: f64 => "maxTaskBytes", "Option::is_none";
        #[doc = "Maximum serialized UTF-8 board bytes. Default 1 MiB."]
        readonly max_board_bytes: f64 => "maxBoardBytes", "Option::is_none";
    }
}

literals! {
    internal inline CollaborationTaskStatusValue {
        Pending => "pending",
        Claimed => "claimed",
        Completed => "completed",
    }
}

record! {
    exported named data CollaborationTask {
        readonly id: String => "id";
        readonly revision: f64 => "revision";
        readonly title: String => "title";
        readonly status: CollaborationTaskStatusValue => "status";
        readonly owner: String => "owner", "Option::is_none";
        readonly blocked_by: ReadonlyArray<String> => "blockedBy";
        #[doc = "Shared scratchpad for this task. Replace with a revision CAS to preserve concurrent findings."]
        readonly notes: String => "notes";
        readonly result: String => "result";
    }
}

record! {
    exported named data CollaborationTaskView extends [CollaborationTask] flatten [base: CollaborationTask] {
        readonly ready: bool => "ready";
    }
}

record! {
    exported named data CollaborationBoardSnapshot {
        readonly tasks: ReadonlyArray<CollaborationTask> => "tasks";
    }
}

record! {
    exported named data CreateCollaborationTask {
        readonly id: String => "id";
        readonly title: String => "title";
        readonly blocked_by: ReadonlyArray<String> => "blockedBy", "Option::is_none";
        readonly notes: String => "notes", "Option::is_none";
    }
}

literals! {
    internal inline UpdateCollaborationTaskActionValue {
        Claim => "claim",
        Release => "release",
        Complete => "complete",
        Reopen => "reopen",
        Annotate => "annotate",
    }
}

record! {
    exported named data UpdateCollaborationTask {
        readonly id: String => "id";
        readonly expected_revision: f64 => "expectedRevision";
        readonly action: UpdateCollaborationTaskActionValue => "action";
        readonly notes: String => "notes", "Option::is_none";
        readonly result: String => "result", "Option::is_none";
    }
}

publish_schema! {
    emit {
        item(ManagedTeamCollaborationOptions);
        item(CollaborationTask);
        item(CollaborationTaskView);
        item(CollaborationBoardSnapshot);
        item(CreateCollaborationTask);
        item(UpdateCollaborationTask);
    }
}
