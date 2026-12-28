use super::*;

mod workers;
pub use workers::*;
mod options;
pub use options::*;

publish! {
    emit_managed_team
    imports [
        type_only [[MemoryBinding]] from "../memory/persistence-types.ts";
        type_only [[TeamProgressOptions]]
            from "./team-progress.ts";
        type_only [[JsonValue]]
            from "../../primitives/index.ts";
        type_only [[ManagedTeamCollaborationOptions]]
            from "../../contract/collaboration-types.ts";
        type_only [[ModelRegistry]]
            from "../../runtime/index.ts";
        type_only [[AgentRunEvent]]
            from "../mode/run-agent.ts";
        type_only [[DefinedAgent]]
            from "../define/definition.ts";
        type_only [[AgentSession], [AgentSessionOptions]]
            from "../define/session.ts";
        type_only [[ToolDefinition]]
            from "../tool/definition.ts";
        type_only [[ToolCatalog]]
            from "../tool/registry.ts";
        type_only [[AgentTeam]]
            from "./team.ts";
        type_only [[AgentTeamOptions]]
            from "./types.ts";
    ]
    items [
        DetachedSessionOptions,
        WorkerSessionOptions,
        ScopedWorkerSessionOptions,
        ManagedAgentSpawnContext,
        ManagedAgentDelegationMode,
        ManagedBoardChannel,ManagedMessageBoardOptions,
        ManagedMemoryNote,ManagedMemoryEntry,ManagedTeamMemoryOptions,
        ManagedAgentRole,
        WriteScopeConflictPolicy,
        ManagedAgentSpawnRequest,
        ResolvedManagedAgentSpawnRequest,
        ManagedAgentWorkerResult,
        ManagedAgentWorkerStatus,
        ManagedAgentWorker,
        ManagedAgentTeamOptions,
        WorkerRuntime,
    ]
}
