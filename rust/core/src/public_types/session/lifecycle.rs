use super::*;

record! {
    exported named host AgentSessionTeamPort {
        #[doc = "Runtime-owned invocation lifetime, including consumer cancellation."]
        method observe_invocation:
            JsFn<(Arg<symbols::Sender, String>, Arg<symbols::Signal, AbortSignal>), Void>
            => "observeInvocation", "Option::is_none";
        method attach:
            JsFn<(Arg<symbols::Session,
            AgentSession>,
            OptArg<symbols::Options,
            AgentSessionTeamAttachmentOptions>),
            Void>
            => "attach";
        method tools_for:
            JsFn<(Arg<symbols::Sender,
            String>,
            OptArg<symbols::Access,
            AgentSessionTeamPortToolsForAccess>),
            ReadonlyArray<ToolDefinitionOf<Any>>>
            => "toolsFor";
        method instructions_for: JsFn<(Arg<symbols::Name, String>,), String> => "instructionsFor";
        #[doc = "Optional live projection, applied after runtime tools are composed."]
        method filter_catalog:
            JsFn<(Arg<symbols::Sender, String>, Arg<symbols::Catalog, ToolCatalog>), ToolCatalog>
            => "filterCatalog", "Option::is_none";
    }
}

literals! {
    internal inline AgentSessionTeamAttachmentOptionsRole {
        Lead => "lead",
        Peer => "peer",
    }
}

literals! {
    internal inline AgentSessionTeamAttachmentOptionsToolsFull {
        Full => "full",
    }
}

literals! {
    internal inline AgentSessionTeamAttachmentOptionsToolsReporting {
        Reporting => "reporting",
    }
}

union! {
    internal inline data AgentSessionTeamAttachmentOptionsTools {
        Boolean(bool),
        Full(AgentSessionTeamAttachmentOptionsToolsFull),
        Reporting(AgentSessionTeamAttachmentOptionsToolsReporting),
    }
}

record! {
    exported named data AgentSessionTeamAttachmentOptions {
        readonly name: String => "name", "Option::is_none";
        readonly description: String => "description", "Option::is_none";
        readonly instructions: String => "instructions", "Option::is_none";
        readonly role: AgentSessionTeamAttachmentOptionsRole => "role", "Option::is_none";
        readonly agent_type: String => "agentType", "Option::is_none";
        #[doc = "@internal Initial managed-worker assignment."]
        readonly lifecycle_task: String => "lifecycleTask", "Option::is_none";
        #[doc = "`false` attaches no team tools; `'reporting'` withholds the blocking verbs"]
        #[doc = "(`wait_agents`, `followup_task`), which is what an agent created for one"]
        #[doc = "bounded task needs in order to have a stopping point."]
        #[doc = ""]
        #[doc = "Spelled out rather than imported as `TeamToolAccess`: definition/session"]
        #[doc = "ownership must not point back out at the team control plane, and the"]
        #[doc = "repository's agent-boundary check enforces that."]
        readonly tools: AgentSessionTeamAttachmentOptionsTools => "tools", "Option::is_none";
    }
}

record! {
    #[doc = "Attach a session to one shared local/remote agent control plane."]
    exported named host AgentTeamMemberOptions
        extends [AgentSessionTeamAttachmentOptions]
        flatten [base: AgentSessionTeamAttachmentOptions] {
        readonly team: AgentSessionTeamPort => "team";
    }
}

record! {
    internal inline data AgentSessionSnapshotSkills {
        #[doc = "Bodies/resources are never persisted here; current providers rehydrate them lazily."]
        readonly activated: ReadonlyArray<AgentSessionActivatedSkillSnapshot> => "activated";
    }
}

record! {
    #[doc = "One JSON-safe envelope containing everything needed to resume a conversation."]
    exported named data AgentSessionSnapshot {
        readonly version: Int<1> => "version";
        readonly conversation_id: String => "conversationId";
        readonly agent_id: String => "agentId";
        readonly history: HistorySnapshot => "history";
        readonly memory: AgentMemorySnapshot => "memory";
        #[doc = "Optional in v1 so snapshots written before skill support remain valid."]
        readonly skills: AgentSessionSnapshotSkills => "skills", "Option::is_none";
    }
}

record! {
    exported named data AgentSessionActivatedSkillSnapshot {
        readonly id: String => "id";
        readonly provider: String => "provider";
        readonly source: String => "source";
        readonly catalog_revision: String => "catalogRevision", "Option::is_none";
        readonly locator: JsonValue => "locator", "Option::is_none";
        #[doc = "Prevent a resumed session from silently switching scoped resource bundles."]
        readonly resource_base: SkillResourceBase => "resourceBase", "Option::is_none";
    }
}

literals! {
    internal inline AgentResumeSessionOptionsBaseArgument2 {
        ConversationId => "conversationId",
        History => "history",
        Memory => "memory",
    }
}

record! {
    #[doc = "Runtime dependencies used when opening a persisted conversation."]
    exported named host AgentResumeSessionOptions
        extends [Omit<AgentSessionOptions, AgentResumeSessionOptionsBaseArgument2>]
        flatten [base: Omit<AgentSessionOptions, AgentResumeSessionOptionsBaseArgument2>] {
        readonly snapshot: AgentSessionSnapshot => "snapshot";
    }
}

record! {
    internal inline data AgentInvocationOptionsModel {
        readonly provider: String => "provider";
        readonly model: String => "model";
    }
}

literals! {
    internal inline AgentInvocationOptionsImagePolicy {
        Strict => "strict",
        Project => "project",
    }
}

literals! {
    internal inline AgentInvocationOptionsDocumentPolicy {
        Strict => "strict",
        Project => "project",
    }
}

union! {
    internal inline host AgentInvocationOptionsOnEventResult {
        Void(Void),
        Promise(Promise<Void>),
    }
}

record! {
    exported named host AgentInvocationOptions {
        #[doc = "Model for THIS run only; the session binding is untouched and the next run"]
        #[doc = "without an override returns to it."]
        #[doc = ""]
        #[doc = "Resolved and validated before the run acquires anything, and frozen for the"]
        #[doc = "duration of that run: every step of one turn reaches the same model, so a"]
        #[doc = "mid-turn tool result is never answered by a model that did not see the"]
        #[doc = "request that produced it. Switching model drops an inherited effort and"]
        #[doc = "output ceiling — see `sessionCallConfig`."]
        readonly model: AgentInvocationOptionsModel => "model", "Option::is_none";
        #[doc = "Output ceiling for this run only."]
        readonly max_tokens: f64 => "maxTokens", "Option::is_none";
        readonly output_format: SessionImportedModelOutputFormat => "outputFormat", "Option::is_none";
        readonly validate_output: JsFn<(Arg<symbols::Value, Unknown>,), Void> => "validateOutput", "Option::is_none";
        #[doc = "strict rejects text-only models with images; project permits lossy conversion."]
        readonly image_policy: AgentInvocationOptionsImagePolicy => "imagePolicy", "Option::is_none";
        #[doc = "strict rejects document-incompatible models; project permits lossy conversion."]
        readonly document_policy: AgentInvocationOptionsDocumentPolicy => "documentPolicy", "Option::is_none";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        #[doc = "Observe events when using run()/runPending(); stream() already exposes them directly."]
        readonly on_event:
            JsFn<(Arg<symbols::Event, AgentRunEvent>,), AgentInvocationOptionsOnEventResult>
            => "onEvent", "Option::is_none";
    }
}

record! {
    exported named data AgentResponse {
        readonly text: String => "text";
        readonly outcome: AgentRunOutcome => "outcome";
        readonly report: RunReport => "report";
        readonly message: Message => "message", "Option::is_none";
    }
}

record! {
    #[doc = "Eager single-consumer event stream with independently awaitable terminal artifacts."]
    exported named host AgentRunHandle
        extends [AsyncIterable<AgentRunEvent>] {
        readonly run_id: String => "runId";
        readonly result: Promise<AgentResponse> => "result";
        readonly report: Promise<RunReport> => "report";
    }
}
