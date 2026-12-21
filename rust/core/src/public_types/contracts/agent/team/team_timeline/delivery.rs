literals! {
    internal inline TeamTimelineDataMemberStartedKindValue {
        MemberStarted => "member-started",
    }
}

record! {
    internal inline data TeamTimelineDataMemberStartedShape {
        readonly kind: TeamTimelineDataMemberStartedKindValue => "kind";
        readonly member: String => "member";
        readonly run_id: String => "runId";
        readonly conversation_id: String => "conversationId", "Option::is_none";
        readonly activation: TeamActivation => "activation";
    }
}

literals! {
    internal inline TeamTimelineDataMemberSettledKindValue {
        MemberSettled => "member-settled",
    }
}

record! {
    internal inline data TeamTimelineDataMemberSettledShape {
        readonly kind: TeamTimelineDataMemberSettledKindValue => "kind";
        readonly member: String => "member";
        readonly run_id: String => "runId";
        readonly status: OperationStatus => "status";
        readonly duration_ms: f64 => "durationMs";
        readonly usage: RunUsageReport => "usage";
    }
}

literals! {
    internal inline TeamTimelineDataWorkerSettledKindValue {
        WorkerSettled => "worker-settled",
    }
}

record! {
    internal inline data TeamTimelineDataWorkerSettledShape {
        readonly kind: TeamTimelineDataWorkerSettledKindValue => "kind";
        readonly member: String => "member";
        readonly status: TeamSettlementStatus => "status";
        readonly run_id: String => "runId", "Option::is_none";
        readonly usage: RunUsageReport => "usage", "Option::is_none";
    }
}

literals! {
    internal inline TeamTimelineDataModelRequestedKindValue {
        ModelRequested => "model-requested",
    }
}

record! {
    internal inline data TeamTimelineDataModelRequestedShape {
        readonly kind: TeamTimelineDataModelRequestedKindValue => "kind";
        readonly member: String => "member";
        readonly run_id: String => "runId";
        readonly conversation_id: String => "conversationId", "Option::is_none";
    }
}

literals! {
    internal inline TeamTimelineDataLeadYieldedKindValue {
        LeadYielded => "lead-yielded",
    }
}

literals! {
    internal inline TeamTimelineDataLeadYieldedReasonValue {
        Host => "host",
        Workers => "workers",
        Capacity => "capacity",
    }
}

record! {
    internal inline data TeamTimelineDataLeadYieldedShape {
        readonly kind: TeamTimelineDataLeadYieldedKindValue => "kind";
        readonly member: String => "member";
        readonly reason: TeamTimelineDataLeadYieldedReasonValue => "reason";
    }
}

literals! {
    internal inline TeamTimelineDataLeadWokenKindValue {
        LeadWoken => "lead-woken",
    }
}

record! {
    internal inline data TeamTimelineDataLeadWokenShape {
        readonly kind: TeamTimelineDataLeadWokenKindValue => "kind";
        readonly member: String => "member";
        readonly reason: TeamWakeReason => "reason";
    }
}

literals! {
    internal inline TeamTimelineDataWastedWakeKindValue {
        WastedWake => "wasted-wake",
    }
}

literals! {
    internal inline TeamTimelineDataWastedWakeReasonValue {
        NoNewTeamInformation => "no-new-team-information",
    }
}

record! {
    internal inline data TeamTimelineDataWastedWakeShape {
        readonly kind: TeamTimelineDataWastedWakeKindValue => "kind";
        readonly member: String => "member";
        readonly reason: TeamTimelineDataWastedWakeReasonValue => "reason";
    }
}

literals! {
    internal inline TeamTimelineDataNoticeDeliveredKindValue {
        NoticeDelivered => "notice-delivered",
    }
}

literals! {
    internal inline TeamTimelineDataNoticeDeliveredDeliveryValue {
        Mailbox => "mailbox",
        Injection => "injection",
    }
}

record! {
    internal inline data TeamTimelineDataNoticeDeliveredShape {
        readonly kind: TeamTimelineDataNoticeDeliveredKindValue => "kind";
        readonly member: String => "member";
        readonly workers: ReadonlyArray<String> => "workers";
        readonly delivery: TeamTimelineDataNoticeDeliveredDeliveryValue => "delivery";
    }
}

literals! {
    internal inline TeamTimelineDataBudgetKindValue {
        Budget => "budget",
    }
}

literals! {
    internal inline TeamTimelineDataBudgetBudgetWorkersValue {
        Workers => "workers",
    }
}

literals! {
    internal inline TeamTimelineDataBudgetBudgetPeerTurnsValue {
        PeerTurns => "peer-turns",
    }
}

literals! {
    internal inline TeamTimelineDataBudgetBudgetSynthesisValue {
        Synthesis => "synthesis",
    }
}

literals! {
    internal inline TeamTimelineDataBudgetBudgetPendingInputsValue {
        PendingInputs => "pending-inputs",
    }
}

literals! {
    internal inline TeamTimelineDataBudgetBudgetCollaborationJoinValue {
        CollaborationJoin => "collaboration-join",
    }
}

union! {
    internal inline data TeamTimelineDataBudgetBudgetUnion {
        ExhaustedBudget(Box<ExhaustedBudget>),
        Workers(TeamTimelineDataBudgetBudgetWorkersValue),
        PeerTurns(TeamTimelineDataBudgetBudgetPeerTurnsValue),
        Synthesis(TeamTimelineDataBudgetBudgetSynthesisValue),
        PendingInputs(TeamTimelineDataBudgetBudgetPendingInputsValue),
        CollaborationJoin(TeamTimelineDataBudgetBudgetCollaborationJoinValue),
    }
}

literals! {
    internal inline TeamTimelineDataBudgetActionValue {
        Exhausted => "exhausted",
        Consumed => "consumed",
    }
}

record! {
    internal inline data TeamTimelineDataBudgetShape {
        readonly kind: TeamTimelineDataBudgetKindValue => "kind";
        readonly member: String => "member";
        readonly budget: TeamTimelineDataBudgetBudgetUnion => "budget";
        readonly action: TeamTimelineDataBudgetActionValue => "action";
        readonly used: f64 => "used", "Option::is_none";
        readonly limit: f64 => "limit", "Option::is_none";
    }
}

literals! {
    internal inline TeamTimelineDataBoardOperationKindValue {
        BoardOperation => "board-operation",
    }
}

literals! {
    internal inline TeamTimelineDataBoardOperationOperationValue {
        Create => "create",
        Claim => "claim",
        Release => "release",
        Complete => "complete",
        Reopen => "reopen",
        Annotate => "annotate",
    }
}

literals! {
    internal inline TeamTimelineDataBoardOperationStatusValue {
        Pending => "pending",
        Claimed => "claimed",
        Completed => "completed",
    }
}

record! {
    internal inline data TeamTimelineDataBoardOperationShape {
        readonly kind: TeamTimelineDataBoardOperationKindValue => "kind";
        readonly member: String => "member";
        readonly task_id: String => "taskId";
        readonly operation: TeamTimelineDataBoardOperationOperationValue => "operation";
        readonly revision: f64 => "revision";
        readonly status: TeamTimelineDataBoardOperationStatusValue => "status";
    }
}

union! {
    exported named data TeamTimelineData {
        SpawnRequested(Box<TeamTimelineDataSpawnRequestedShape>),
        SpawnAccepted(Box<TeamTimelineDataSpawnAcceptedShape>),
        SpawnRejected(Box<TeamTimelineDataSpawnRejectedShape>),
        SpawnFailed(Box<TeamTimelineDataSpawnFailedShape>),
        MemberReleased(Box<TeamTimelineDataMemberReleasedShape>),
        TeamReturned(Box<TeamTimelineDataTeamReturnedShape>),
        MemberStarted(Box<TeamTimelineDataMemberStartedShape>),
        MemberSettled(Box<TeamTimelineDataMemberSettledShape>),
        WorkerSettled(Box<TeamTimelineDataWorkerSettledShape>),
        ModelRequested(Box<TeamTimelineDataModelRequestedShape>),
        LeadYielded(Box<TeamTimelineDataLeadYieldedShape>),
        LeadWoken(Box<TeamTimelineDataLeadWokenShape>),
        WastedWake(Box<TeamTimelineDataWastedWakeShape>),
        NoticeDelivered(Box<TeamTimelineDataNoticeDeliveredShape>),
        Budget(Box<TeamTimelineDataBudgetShape>),
        BoardOperation(Box<TeamTimelineDataBoardOperationShape>),
    }
}
