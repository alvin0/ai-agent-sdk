use super::*;

union! {
    internal inline host RuntimeAgentSessionImageRetentionStatsResult {
        ImageRetentionSnapshot(ImageRetentionSnapshot),
        Undefined(Undefined),
    }
}

union! {
    internal inline data RuntimeAgentSessionCompactResultArgument {
        CompactionResult(CompactionResult),
        Null(Null),
    }
}

record! {
    exported named host RuntimeAgentSession {
        readonly conversation_id: String => "conversationId";
        readonly is_running: bool => "isRunning";
        method run:
            JsFn<(Arg<symbols::Input,
            AgentInput>,
            OptArg<symbols::Options,
            RuntimeAgentInvocationOptions>),
            Promise<RuntimeAgentResponse>>
            => "run";
        method stream:
            JsFn<(Arg<symbols::Input,
            AgentInput>,
            OptArg<symbols::Options,
            RuntimeAgentInvocationOptions>),
            RuntimeAgentRunHandle>
            => "stream";
        method inject: JsFn<(Arg<symbols::Input, AgentInput>,), f64> => "inject";
        method has_unanswered_input: JsFn<(), bool> => "hasUnansweredInput";
        #[doc = "Request and persisted-history image retention counters, when configured."]
        method image_retention_stats: JsFn<(), RuntimeAgentSessionImageRetentionStatsResult> => "imageRetentionStats";
        method run_pending:
            JsFn<(OptArg<symbols::Options, RuntimeAgentInvocationOptions>,), Promise<RuntimeAgentResponse>>
            => "runPending";
        method snapshot: JsFn<(), RuntimeAgentSessionSnapshot> => "snapshot";
        method compact:
            JsFn<(OptArg<symbols::Options,
            RuntimeAgentInvocationOptions>,),
            Promise<RuntimeAgentSessionCompactResultArgument>>
            => "compact";
        method reset: JsFn<(), Void> => "reset";
        #[doc = "Permanently closes the session and ends its started lifecycle with reason `close`."]
        #[doc = "Like `AgentSession.close()`, rejects while work is active. Await `whenIdle()` before retrying."]
        #[doc = "Repeated calls are safe. Team member views must be closed through their owning team."]
        method close: JsFn<(), Promise<Void>> => "close";
        method when_idle: JsFn<(OptArg<symbols::Signal, AbortSignal>,), Promise<Void>> => "whenIdle";
    }
}

record! {
    exported named host RuntimeAgent {
        readonly model: ModelTarget => "model";
        method generate:
            JsFn<(Arg<symbols::Input,
            AgentInput>,
            OptArg<symbols::Options,
            RuntimeAgentInvocationOptions>),
            Promise<RuntimeAgentResponse>>
            => "generate";
        method stream:
            JsFn<(Arg<symbols::Input,
            AgentInput>,
            OptArg<symbols::Options,
            RuntimeAgentInvocationOptions>),
            RuntimeAgentRunHandle>
            => "stream";
        method create_session:
            JsFn<(OptArg<symbols::Options, RuntimeAgentSessionOptions>,), RuntimeAgentSession>
            => "createSession";
        method resume_session:
            JsFn<(Arg<symbols::Snapshot,
            RuntimeAgentSessionSnapshot>,
            OptArg<symbols::Options,
            RuntimeAgentSessionOptions>),
            RuntimeAgentSession>
            => "resumeSession";
    }
}

alias! {
    exported LegacyAgentEvent = AgentRunEvent;
}
