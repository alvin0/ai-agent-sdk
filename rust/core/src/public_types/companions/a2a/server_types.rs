use super::super::super::session::AgentSessionOptions;
use super::super::super::*;

external! { host AgentSession => TypeAgentSession }
external! { host DefinedAgent => TypeDefinedAgent }
external! { host ModelRegistry => TypeModelRegistry }
external! { host RequestContext => TypeRequestContext }
external! { host SdkLogger => TypeSdkLogger }
external! { data SupportSafeError => TypeSupportSafeError }

literals! {
    internal inline DefinedAgentA2AExecutorOptionsSessionOptionsArgument2 {
        ConversationId => "conversationId",
        Registry => "registry",
    }
}

record! {
    exported named host DefinedAgentA2AExecutorOptions {
        readonly agent: DefinedAgent => "agent";
        readonly logger: SdkLogger => "logger", "Option::is_none";
        #[doc = "Required unless createSession supplies a fully configured session."]
        readonly registry: ModelRegistry => "registry", "Option::is_none";
        readonly session_options:
            Omit<
                AgentSessionOptions,
                DefinedAgentA2AExecutorOptionsSessionOptionsArgument2,
            > => "sessionOptions", "Option::is_none";
        #[doc = "Customize session construction for request-specific registries, tools, or policy."]
        readonly create_session:
            JsFn<
                (
                    Arg<symbols::Context, RequestContext>,
                    OptArg<symbols::Signal, AbortSignal>,
                ),
                Either<AgentSession, Promise<AgentSession>>,
            > => "createSession", "Option::is_none";
        #[doc = "Opt-in host policy: reject calls without an authenticated A2A principal."]
        readonly require_authenticated: bool => "requireAuthenticated", "Option::is_none";
        #[doc = "Map a request to the host's ownership boundary (user, device, workspace,"]
        #[doc = "API client, etc.). Defaults to the authenticated A2A principal."]
        readonly session_owner:
            JsFn<
                (
                    Arg<symbols::Context, RequestContext>,
                    OptArg<symbols::Signal, AbortSignal>,
                ),
                Either<String, Promise<String>>,
            > => "sessionOwner", "Option::is_none";
        #[doc = "Maximum retained context sessions. Defaults to 1,000."]
        readonly max_sessions: f64 => "maxSessions", "Option::is_none";
        #[doc = "Maximum tasks executing or queued across the executor. Defaults to 1,000."]
        readonly max_running_tasks: f64 => "maxRunningTasks", "Option::is_none";
        #[doc = "Maximum tasks executing or queued against one retained session. Defaults to 16."]
        readonly max_tasks_per_session: f64 => "maxTasksPerSession", "Option::is_none";
        #[doc = "Idle session retention. Defaults to 30 minutes."]
        readonly session_ttl_ms: f64 => "sessionTtlMs", "Option::is_none";
        #[doc = "Maximum serialized inbound A2A message size. Defaults to 1 MiB."]
        readonly max_input_bytes: f64 => "maxInputBytes", "Option::is_none";
        #[doc = "Maximum UTF-8 response size published to A2A. Defaults to 1 MiB."]
        readonly max_output_bytes: f64 => "maxOutputBytes", "Option::is_none";
        #[doc = "Maximum time dispose waits for cooperative providers. Defaults to 30 seconds."]
        readonly dispose_timeout_ms: f64 => "disposeTimeoutMs", "Option::is_none";
        #[doc = "Opt-in end-to-end bound for session creation, queueing, and agent execution; none by default."]
        readonly task_timeout_ms: f64 => "taskTimeoutMs", "Option::is_none";
        #[doc = "Maximum wait for the private error observer. Defaults to 5 seconds."]
        readonly observer_timeout_ms: f64 => "observerTimeoutMs", "Option::is_none";
        #[doc = "Return raw internal error text to callers. Unsafe and disabled by default."]
        readonly expose_internal_errors: bool => "exposeInternalErrors", "Option::is_none";
        #[doc = "Receives the original error for private logging/telemetry."]
        readonly on_error:
            JsFn<
                (Arg<symbols::Error, Unknown>, Arg<symbols::Context, RequestContext>),
                Either<Void, Promise<Void>>,
            > => "onError", "Option::is_none";
    }
}

literals! {
    internal inline A2ADisposeReportStatus {
        Disposed => "disposed",
        Failed => "failed",
        TimedOut => "timed-out",
    }
}

record! {
    exported named data A2ADisposeReport {
        readonly status: A2ADisposeReportStatus => "status";
        readonly already_disposed: bool => "alreadyDisposed";
        readonly error: SupportSafeError => "error", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        DefinedAgentA2AExecutorOptions,
        A2ADisposeReport,
    ]
}

pub mod symbols {
    symbols! {
        Context => "context",
        Error => "error",
        Signal => "signal",
        TypeAgentSession => "AgentSession",
        TypeDefinedAgent => "DefinedAgent",
        TypeModelRegistry => "ModelRegistry",
        TypeRequestContext => "RequestContext",
        TypeSdkLogger => "SdkLogger",
        TypeSupportSafeError => "SupportSafeError",
    }
}
