publish_schema! {
    emit {
        link(type_export [[TeamMemberAttachmentOptions], [TeamPort], [TeamSessionPort], [TeamToolAccess]]
            from "./contracts.ts");
        section();
        binding([type DefinedAgentTeamMemberInput] ",");
        binding([type DefinedAgentTeamOptions] ",");
        section();
        binding([type ManagedBoardChannel] ",");
        binding([type ManagedMessageBoardOptions] ",");
        binding([type ManagedMemoryNote] ",");
        binding([type ManagedMemoryEntry] ",");
        binding([type ManagedTeamMemoryOptions] ",");
        binding([type ManagedAgentRole] ",");
        binding([type ManagedAgentSpawnContext] ",");
        binding([type ManagedAgentSpawnRequest] ",");
        binding([type ManagedAgentTeamOptions] ",");
        binding([type ManagedAgentWorker] ",");
        binding([type ManagedAgentWorkerStatus] ",");
        binding([type ManagedAgentWorkerResult] ",");
        binding([type ResolvedManagedAgentSpawnRequest] ",");
        binding([type WriteScopeConflictPolicy] ",");
        section();
        link(type_export [[AgentMessageDelivery], [AgentMessageRecord], [AgentMessageSource],
            [AgentTeamEvent], [AgentMemberOutcome], [AgentTeamMember], [AgentTeamMemberOptions],
            [AgentTeamOptions], [LinkedAgentResult], [LinkedAgentSendInput], [LinkedAgentTransport],
            [LinkAgentOptions], [SendAgentMessageRequest], [SendAgentMessageResult]] from "./types.ts");
        section();
        link(type_export [[ManagedAgentDelegationMode]] from "./managed-types.ts");
        link(type_export [[ManagedTeamCollaborationOptions], [CollaborationTask], [CollaborationTaskView],
            [CollaborationBoardSnapshot], [CreateCollaborationTask], [UpdateCollaborationTask]] from
            "../../contract/collaboration-types.ts");
        link(type_export [[TeamTimelineData], [TeamTimelineEvent], [TeamWakeReason], [TeamSettlementStatus],
            [TeamActivation], [TeamSpawnRejection], [TeamMemberSnapshot], [TeamSnapshot]] from "./team-timeline.ts");
        link(type_export [[TeamSettlementUsage]] from "./team-observation.ts");
        link(type_export [[TeamProgressOptions], [TeamProgressState], [TeamProgressStopReason],
            [TeamProgressHostStopReason], [TeamProgressEvent], [TeamProgressMember]] from "./team-progress.ts");
    }
}
