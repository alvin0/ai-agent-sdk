literals! {
    internal inline TeamTimelineEventPart2TypeValue {
        TeamTimeline => "team-timeline",
    }
}

record! {
    internal inline data TeamTimelineEventPart2Shape {
        readonly r#type: TeamTimelineEventPart2TypeValue => "type";
        readonly schema_version: Int<1> => "schemaVersion";
        readonly team_id: String => "teamId";
        readonly parent_team_id: String => "parentTeamId", "Option::is_none";
        readonly depth: f64 => "depth";
        #[doc = "Monotonic within this team instance. Consumers must sort by sequence; observers may reenter."]
        readonly sequence: f64 => "sequence";
        readonly occurred_at: String => "occurredAt";
        readonly elapsed_ms: f64 => "elapsedMs";
    }
}

alias! {
    exported TeamTimelineEvent = And<TeamTimelineData, TeamTimelineEventPart2Shape>;
}

literals! {
    internal inline TeamMemberSnapshotRoleValue {
        Lead => "lead",
        Peer => "peer",
    }
}

literals! {
    internal inline TeamMemberSnapshotStatusPendingValue {
        Pending => "pending",
    }
}

literals! {
    internal inline TeamMemberSnapshotStatusRunningValue {
        Running => "running",
    }
}

literals! {
    internal inline TeamMemberSnapshotStatusIdleValue {
        Idle => "idle",
    }
}

literals! {
    internal inline TeamMemberSnapshotStatusUnknownValue {
        Unknown => "unknown",
    }
}

union! {
    internal inline data TeamMemberSnapshotStatusUnion {
        Pending(TeamMemberSnapshotStatusPendingValue),
        Running(TeamMemberSnapshotStatusRunningValue),
        Idle(TeamMemberSnapshotStatusIdleValue),
        TeamSettlementStatus(Box<TeamSettlementStatus>),
        Unknown(TeamMemberSnapshotStatusUnknownValue),
    }
}

record! {
    exported named data TeamMemberSnapshot {
        readonly name: String => "name";
        readonly agent_id: String => "agentId";
        readonly conversation_id: String => "conversationId", "Option::is_none";
        readonly role: TeamMemberSnapshotRoleValue => "role";
        readonly attached: bool => "attached";
        readonly status: TeamMemberSnapshotStatusUnion => "status";
        readonly attached_at: String => "attachedAt";
        readonly started_at: String => "startedAt", "Option::is_none";
        readonly settled_at: String => "settledAt", "Option::is_none";
        readonly duration_ms: f64 => "durationMs";
        readonly model_calls: f64 => "modelCalls";
        readonly runs: f64 => "runs";
        readonly active_runs: f64 => "activeRuns";
        #[doc = "Completed-run ledger aggregates; active usage remains provisional and is excluded."]
        readonly usage: RunUsageReport => "usage", "Option::is_none";
    }
}

record! {
    exported named data TeamSnapshot {
        readonly schema_version: Int<1> => "schemaVersion";
        readonly team_id: String => "teamId";
        readonly parent_team_id: String => "parentTeamId", "Option::is_none";
        readonly depth: f64 => "depth";
        readonly sequence: f64 => "sequence";
        readonly occurred_at: String => "occurredAt";
        readonly elapsed_ms: f64 => "elapsedMs";
        readonly members: ReadonlyArray<TeamMemberSnapshot> => "members";
    }
}
