use super::*;
record! {
    exported named data ManagedBoardChannel {
        readonly name:String=>"name";
        #[doc="Allow only these absolute member paths to read. Omit for all members."]
        readonly read:ReadonlyArray<String> =>"read","Option::is_none";
        #[doc="Readers allowed to start threads. Omit for all readers."]
        readonly post:ReadonlyArray<String> =>"post","Option::is_none";
        #[doc="Readers allowed to reply. Omit for all readers."]
        readonly reply:ReadonlyArray<String> =>"reply","Option::is_none";
    }
}
record! {
    exported named host ManagedMessageBoardOptions {
        readonly channels:ReadonlyArray<ManagedBoardChannel> =>"channels";
        #[doc="Optional team-scoped CAS store. Board and team memory keys are isolated."]
        readonly binding:MemoryBinding=>"binding","Option::is_none";
    }
}
literals! {
    internal inline TeamMemoryKind {
        Objective=>"objective",Constraint=>"constraint",Decision=>"decision",Fact=>"fact",
        Progress=>"progress",NextStep=>"next-step",
    }
}
literals! {
    internal inline TeamRoleMemory { On=>"on",Off=>"off", }
}
literals! {
    internal inline TeamFork { All=>"all",None=>"none",Memory=>"memory", }
}
record! {
    exported named data ManagedMemoryNote {
        readonly kind:TeamMemoryKind=>"kind";
        readonly text:String=>"text";
        readonly id:String=>"id","Option::is_none";
    }
}
record! {
    exported named data ManagedMemoryEntry {
        readonly id:String=>"id";
        readonly kind:TeamMemoryKind=>"kind";
        readonly text:String=>"text";
        readonly author:String=>"author";
        readonly pinned:bool=>"pinned";
        readonly created_at:String=>"createdAt";
        readonly updated_at:String=>"updatedAt";
    }
}
record! {
    exported named host ManagedTeamMemoryOptions {
        readonly seed:ReadonlyArray<ManagedMemoryNote> =>"seed","Option::is_none";
        readonly max_items:f64=>"maxItems","Option::is_none";
        readonly max_item_chars:f64=>"maxItemChars","Option::is_none";
        readonly max_stored_chars:f64=>"maxStoredChars","Option::is_none";
        readonly max_injected_chars:f64=>"maxInjectedChars","Option::is_none";
        #[doc="Use a team scope and stable team id for shared persistence."]
        readonly binding:MemoryBinding=>"binding","Option::is_none";
    }
}

literals! {
    internal inline DetachedSessionOptionsArgument2 {
        Registry => "registry",
        Team => "team",
        Tools => "tools",
    }
}

alias! {
    internal DetachedSessionOptions = Omit<AgentSessionOptions, DetachedSessionOptionsArgument2>;
}

union! {
    internal inline host WorkerSessionOptionsPart2Tools {
        ToolCatalog(ToolCatalog),
        Array(ReadonlyArray<ToolDefinitionOf<Any>>),
    }
}

record! {
    internal inline host WorkerSessionOptionsPart2 {
        readonly tools: WorkerSessionOptionsPart2Tools => "tools", "Option::is_none";
    }
}

alias! {
    internal WorkerSessionOptions = And<DetachedSessionOptions, WorkerSessionOptionsPart2>;
}

exception! {
    internal ScopedWorkerSessionOptions = JsRef<symbols::ScopedWorkerSessionOptions>;
    mapped => r#"{
  readonly [Key in keyof WorkerSessionOptions]: WorkerSessionOptions[Key] | undefined
}"#
}

literals! {
    #[doc = "`fresh` starts from the task; `fork` copies the lead's completed conversation."]
    exported named ManagedAgentSpawnContext {
        Fresh => "fresh",
        Fork => "fork",
    }
}

literals! {
    #[doc = "How freely the lead should delegate. This is guidance, not an authorization boundary."]
    exported named ManagedAgentDelegationMode {
        Explicit => "explicit",
        Proactive => "proactive",
    }
}

record! {
    #[doc = "Optional host-defined worker roles, including opt-in SDK presets."]
    exported named data ManagedAgentRole {
        #[doc="Off withholds team records and both memory tools."]
        readonly memory:TeamRoleMemory=>"memory","Option::is_none";
        #[doc = "Referred to by `spawn_agent`; the enum the lead chooses from."]
        readonly name: String => "name";
        #[doc = "What this role is for. Shown to the lead in the spawn tool schema."]
        readonly description: String => "description";
        #[doc = "When choosing it is correct — and when it is premature."]
        readonly when_to_use: String => "whenToUse", "Option::is_none";
        #[doc = "Added to the worker's own instructions; defaults to `description`."]
        readonly instructions: String => "instructions", "Option::is_none";
        #[doc = "Host-tool names to retain from the worker's available tools. Never grants new tools."]
        #[doc = "A restricted role disables native tools, skills and `experimentalPrograms`, and caps team tools at \
            reporting."]
        #[doc = "A definition with `experimentalCodeMode` keeps code mode when the role lists the code tool name."]
        readonly tools: ReadonlyArray<String> => "tools", "Option::is_none";
        #[doc = "Force a context mode, e.g. fresh for an independent review."]
        readonly context: ManagedAgentSpawnContext => "context", "Option::is_none";
    }
}

literals! {
    #[doc = "What to do about two workers that would write the same files at once."]
    exported named WriteScopeConflictPolicy {
        Reject => "reject",
        Warn => "warn",
        Off => "off",
    }
}

record! {
    exported named data ManagedAgentSpawnRequest {
        #[doc="With team memory enabled, choose instead of context. Memory skips lead history."]
        readonly fork:TeamFork=>"fork","Option::is_none";
        #[doc = "Optional stable team address; generated as worker_N when omitted."]
        readonly name: String => "name", "Option::is_none";
        readonly task: String => "task";
        #[doc = "Short specialization added to the generated worker's instructions."]
        readonly specialty: String => "specialty", "Option::is_none";
        #[doc = "Context the worker starts from; defaults to"]
        #[doc = "{@link ManagedAgentTeamOptions.defaultSpawnContext}."]
        readonly context: ManagedAgentSpawnContext => "context", "Option::is_none";
        #[doc = "One of {@link ManagedAgentTeamOptions.roles}, when the host declared any."]
        readonly role: String => "role", "Option::is_none";
        #[doc = "Registered producers that must settle before dispatch; failures also release dependents."]
        readonly depends_on: ReadonlyArray<String> => "dependsOn", "Option::is_none";
        #[doc = "Workspace-relative scheduling declarations, not filesystem authorization."]
        readonly writes: ReadonlyArray<String> => "writes", "Option::is_none";
    }
}

literals! {
    internal inline ResolvedSpawnOwnKeys {
        Name => "name",
        Context => "context",
        DependsOn => "dependsOn",
        Writes => "writes",
    }
}

record! {
    exported named data ResolvedManagedAgentSpawnRequest
        extends [ManagedAgentSpawnRequest]
        flatten [base: Omit<ManagedAgentSpawnRequest, ResolvedSpawnOwnKeys>] {
        readonly name: String => "name";
        readonly context: ManagedAgentSpawnContext => "context";
        readonly depends_on: ReadonlyArray<String> => "dependsOn";
        readonly writes: ReadonlyArray<String> => "writes";
    }
}

record! {
    exported named data ManagedAgentWorkerResult {
        readonly worker: String => "worker";
        readonly agent_id: String => "agentId";
        readonly conversation_id: String => "conversationId";
        readonly text: String => "text";
        readonly structured: JsonValue => "structured", "Option::is_none";
        readonly succeeded: bool => "succeeded";
    }
}

literals! {
    #[doc = "Where a generated worker is in its life."]
    #[doc = ""]
    #[doc = "Finished workers remain addressable, but automatically release concurrency slots."]
    exported named ManagedAgentWorkerStatus {
        Pending => "pending",
        Running => "running",
        Completed => "completed",
        Failed => "failed",
        Closed => "closed",
    }
}

record! {
    exported named data ManagedAgentWorker {
        readonly name: String => "name";
        readonly agent_id: String => "agentId";
        readonly conversation_id: String => "conversationId";
        readonly task: String => "task";
        readonly specialty: String => "specialty", "Option::is_none";
        #[doc = "Context this worker was started from."]
        readonly context: ManagedAgentSpawnContext => "context";
        readonly role: String => "role", "Option::is_none";
        #[doc = "Workers that had to settle before this one could start."]
        readonly depends_on: ReadonlyArray<String> => "dependsOn";
        #[doc = "Files this worker declared it would write."]
        readonly writes: ReadonlyArray<String> => "writes";
        readonly status: ManagedAgentWorkerStatus => "status";
        #[doc = "Non-fatal problems with the division of work, e.g. an accepted overlap."]
        readonly warnings: ReadonlyArray<String> => "warnings", "Option::is_none";
        readonly result: ManagedAgentWorkerResult => "result", "Option::is_none";
        readonly error: String => "error", "Option::is_none";
    }
}

literals! {
    internal inline ManagedAgentTeamOptionsLifecycleHooksKey {
        LifecycleHooks => "lifecycleHooks",
    }
}

union! {
    internal inline host ManagedAgentTeamOptionsTeam {
        AgentTeam(AgentTeam),
        AgentTeamOptions(Box<AgentTeamOptions>),
    }
}

union! {
    internal inline data ManagedAgentTeamOptionsProgressUpdates {
        False(Bool<false>),
        TeamProgressOptions(TeamProgressOptions),
    }
}

literals! {
    internal inline ManagedAgentTeamOptionsModelToolSurface {
        Lean => "lean",
        Legacy => "legacy",
    }
}

union! {
    internal inline data ManagedAgentTeamOptionsCollaboration {
        Boolean(bool),
        ManagedTeamCollaborationOptions(ManagedTeamCollaborationOptions),
    }
}

literals! {
    internal inline ManagedAgentTeamOptionsWorkerTeamToolsReporting {
        Reporting => "reporting",
    }
}

literals! {
    internal inline ManagedAgentTeamOptionsWorkerTeamToolsFull {
        Full => "full",
    }
}

union! {
    internal inline data ManagedAgentTeamOptionsWorkerTeamTools {
        False(Bool<false>),
        Reporting(ManagedAgentTeamOptionsWorkerTeamToolsReporting),
        Full(ManagedAgentTeamOptionsWorkerTeamToolsFull),
    }
}

union! {
    internal inline host ManagedAgentTeamOptionsWorkerFactoryResult {
        DefinedAgent(DefinedAgent),
        Promise(Promise<DefinedAgent>),
    }
}

union! {
    internal inline host ManagedAgentTeamOptionsLeadSessionOptionsPart2Tools {
        ToolCatalog(ToolCatalog),
        Array(ReadonlyArray<ToolDefinitionOf<Any>>),
    }
}

record! {
    internal inline host ManagedAgentTeamOptionsLeadSessionOptionsPart2 {
        readonly tools: ManagedAgentTeamOptionsLeadSessionOptionsPart2Tools => "tools", "Option::is_none";
    }
}

union! {
    internal inline host ManagedAgentTeamOptionsWorkerSessionOptionsFactoryResult {
        ScopedWorkerSessionOptions(ScopedWorkerSessionOptions),
        Promise(Promise<ScopedWorkerSessionOptions>),
    }
}

union! {
    internal inline host ManagedAgentTeamOptionsOnWorkerEventResult {
        Void(Void),
        Promise(Promise<Void>),
    }
}
