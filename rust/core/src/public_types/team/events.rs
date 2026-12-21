use super::*;

record! {
    internal inline data AgentTeamEventTeamDisposed {
        readonly r#type: AgentTeamEventTeamDisposedType => "type";
        readonly team_id: String => "teamId";
    }
}

union! {
    exported named data AgentTeamEvent
        fallback [External(DataRef<(TeamTimelineEvent, TeamProgressEvent)>)
            as Either<TeamTimelineEvent, TeamProgressEvent>] {
        MemberAttached(AgentTeamEventMemberAttached),
        MemberLinked(AgentTeamEventMemberLinked),
        MessageAccepted(AgentTeamEventMessageAccepted),
        MemberRunStart(AgentTeamEventMemberRunStart),
        MemberRunEnd(AgentTeamEventMemberRunEnd),
        MemberRunCancelled(AgentTeamEventMemberRunCancelled),
        MemberRunError(AgentTeamEventMemberRunError),
        TeamDisposed(AgentTeamEventTeamDisposed),
    }
}

literals! {
    internal inline AgentTeamOptionsMailboxOverflow {
        Reject => "reject",
        EvictOldest => "evict-oldest",
    }
}

union! {
    internal inline host AgentTeamOptionsOnAgentEventResult {
        Void(Void),
        Promise(Promise<Void>),
    }
}

record! {
    exported named host AgentTeamOptions {
        #[doc = "Host-supplied ancestry for nested teams; managed sessions infer it from inherited observation."]
        readonly parent_team_id: String => "parentTeamId", "Option::is_none";
        readonly depth: f64 => "depth", "Option::is_none";
        readonly id: String => "id", "Option::is_none";
        readonly max_members: f64 => "maxMembers", "Option::is_none";
        #[doc = "Maximum number of accepted messages retained for audit. Defaults to 10,000."]
        readonly max_messages: f64 => "maxMessages", "Option::is_none";
        readonly max_message_bytes: f64 => "maxMessageBytes", "Option::is_none";
        #[doc = "Maximum serialized result retained from one linked transport. Defaults to 1 MiB."]
        readonly max_linked_result_bytes: f64 => "maxLinkedResultBytes", "Option::is_none";
        #[doc = "Maximum cumulative serialized content/result bytes retained by the mailbox. Defaults to 64 MiB."]
        readonly max_mailbox_bytes: f64 => "maxMailboxBytes", "Option::is_none";
        #[doc = "What a full audit mailbox does with a new message. `reject` (default for AgentTeam) refuses it;"]
        #[doc = "`evict-oldest` drops the oldest accepted records first. Managed teams default to `evict-oldest`"]
        #[doc = "so a long-lived team keeps spawning after it has exchanged `maxMessages` messages."]
        readonly mailbox_overflow: AgentTeamOptionsMailboxOverflow => "mailboxOverflow", "Option::is_none";
        #[doc = "Maximum serialized bytes for descriptions and collaboration instructions. Defaults to 8 KiB."]
        readonly max_metadata_bytes: f64 => "maxMetadataBytes", "Option::is_none";
        #[doc = "Maximum time dispose waits for cooperative transports/providers. Defaults to 30 seconds."]
        readonly dispose_timeout_ms: f64 => "disposeTimeoutMs", "Option::is_none";
        #[doc = "Opt-in end-to-end bound for one remote dispatch or local wake-up batch; none by default."]
        readonly operation_timeout_ms: f64 => "operationTimeoutMs", "Option::is_none";
        #[doc = "Maximum wait per asynchronous agent-event observer. Defaults to 1 second."]
        readonly observer_timeout_ms: f64 => "observerTimeoutMs", "Option::is_none";
        #[doc = "Opt-in default for how long `wait_agents` waits before reporting back. None by default: the"]
        #[doc = "wait ends when its targets settle, when the caller is steered by new input, or on cancellation."]
        #[doc = "The tool call can still ask for a bounded wait."]
        readonly wait_timeout_ms: f64 => "waitTimeoutMs", "Option::is_none";
        #[doc = "Shortest wait one `wait_agents` call may ask for. Defaults to 10 seconds."]
        #[doc = ""]
        #[doc = "A lead that asks for a second gets the roster back unchanged and has spent"]
        #[doc = "a model round learning nothing. A request below the floor is raised to it,"]
        #[doc = "not rejected, and the response reports the budget actually used."]
        readonly min_wait_timeout_ms: f64 => "minWaitTimeoutMs", "Option::is_none";
        readonly on_event: JsFn<(Arg<symbols::Event, AgentTeamEvent>,), Void> => "onEvent", "Option::is_none";
        #[doc = "Observe model/tool/compaction events from local wake-up runs."]
        readonly on_agent_event:
            JsFn<(Arg<symbols::Member,
            String>,
            Arg<symbols::Event,
            AgentRunEvent>),
            AgentTeamOptionsOnAgentEventResult>
            => "onAgentEvent", "Option::is_none";
    }
}
