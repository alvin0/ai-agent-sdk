use super::*;

external!(json TeamImportedJsonValue => JsonValue from "../../primitives/index.ts");

literals! {
    #[doc = "A quiet delivery adds context; a wakeup delivery also schedules a turn."]
    exported named AgentMessageDelivery {
        Quiet => "quiet",
        Wakeup => "wakeup",
    }
}

literals! {
    internal inline AgentMemberOutcomePart1Status {
        Completed => "completed",
        Failed => "failed",
        Timeout => "timeout",
        Cancelled => "cancelled",
    }
}

record! {
    internal inline data AgentMemberOutcomePart1 {
        readonly status: AgentMemberOutcomePart1Status => "status", "Option::is_none";
        readonly structured: TeamImportedJsonValue => "structured", "Option::is_none";
    }
}

literals! {
    internal inline AgentMemberOutcomePart2CompletedKind {
        Completed => "completed",
    }
}

record! {
    internal inline data AgentMemberOutcomePart2Completed {
        readonly kind: AgentMemberOutcomePart2CompletedKind => "kind";
        readonly text: String => "text";
    }
}

literals! {
    internal inline AgentMemberOutcomePart2FailedKind {
        Failed => "failed",
    }
}

record! {
    internal inline data AgentMemberOutcomePart2Failed {
        readonly kind: AgentMemberOutcomePart2FailedKind => "kind";
        readonly message: String => "message";
        readonly text: String => "text", "Option::is_none";
    }
}

union! {
    internal inline data AgentMemberOutcomePart2 {
        Completed(AgentMemberOutcomePart2Completed),
        Failed(AgentMemberOutcomePart2Failed),
    }
}

alias! {
    #[doc = "How a member's last run ended."]
    #[doc = ""]
    #[doc = "Carries the member's own answer, which is what a coordinator needs once it no"]
    #[doc = "longer receives that answer as a tool return value: an agent started"]
    #[doc = "concurrently reports here instead."]
    exported AgentMemberOutcome = And<AgentMemberOutcomePart1, AgentMemberOutcomePart2>;
}

literals! {
    internal inline AgentTeamMemberKind {
        Local => "local",
        Remote => "remote",
    }
}

literals! {
    internal inline AgentTeamMemberRole {
        Lead => "lead",
        Peer => "peer",
    }
}

literals! {
    internal inline AgentTeamMemberStatus {
        Pending => "pending",
        Running => "running",
        Idle => "idle",
        Failed => "failed",
    }
}

record! {
    #[doc = "Detached runtime view of one addressable member."]
    exported named data AgentTeamMember {
        readonly name: String => "name";
        readonly agent_id: String => "agentId";
        readonly kind: AgentTeamMemberKind => "kind";
        readonly conversation_id: String => "conversationId", "Option::is_none";
        readonly role: AgentTeamMemberRole => "role";
        #[doc = "`pending` is a member the host has created but deliberately not started"]
        #[doc = "yet — it is waiting on another member. Reporting it as `idle` would tell a"]
        #[doc = "coordinator its work was over before it had begun."]
        readonly status: AgentTeamMemberStatus => "status";
        readonly protocol: String => "protocol", "Option::is_none";
        readonly deliveries: ReadonlyArray<AgentMessageDelivery> => "deliveries";
        readonly description: String => "description", "Option::is_none";
        readonly error: String => "error", "Option::is_none";
        #[doc = "Absent until the member has finished a run at least once."]
        readonly outcome: AgentMemberOutcome => "outcome", "Option::is_none";
    }
}

literals! {
    internal inline LinkedAgentResultKind {
        Message => "message",
        Task => "task",
    }
}

record! {
    #[doc = "Transport-neutral result returned by an externally linked agent."]
    exported named data LinkedAgentResult {
        readonly kind: LinkedAgentResultKind => "kind";
        readonly succeeded: bool => "succeeded";
        readonly text: String => "text";
        readonly context_id: String => "contextId";
        readonly task_id: String => "taskId", "Option::is_none";
        readonly state: String => "state", "Option::is_none";
    }
}

record! {
    exported named host LinkedAgentSendInput {
        readonly team_id: String => "teamId";
        readonly message_id: String => "messageId";
        readonly sender: String => "sender";
        readonly sender_agent_id: String => "senderAgentId";
        readonly content: ReadonlyArray<ContentBlock> => "content";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        #[doc = "Runtime-bound integration logger when the link is used through AgentRuntime."]
        readonly logger: SdkLogger => "logger", "Option::is_none";
    }
}

record! {
    #[doc = "A remote protocol transport that can be linked into an AgentTeam roster."]
    exported named host LinkedAgentTransport {
        readonly protocol: String => "protocol";
        readonly agent_id: String => "agentId";
        method send: JsFn<(Arg<symbols::Input, LinkedAgentSendInput>,), Promise<LinkedAgentResult>> => "send";
    }
}

record! {
    exported named host LinkAgentOptions {
        readonly name: String => "name";
        readonly description: String => "description", "Option::is_none";
        readonly transport: LinkedAgentTransport => "transport";
    }
}

union! {
    internal inline data SendAgentMessageRequestMessage {
        Text(String),
        Array(ReadonlyArray<ContentBlock>),
    }
}

record! {
    exported named host SendAgentMessageRequest {
        #[doc = "Sender name registered in the same team."]
        readonly from: String => "from";
        #[doc = "Target member name."]
        readonly target: String => "target";
        readonly message: SendAgentMessageRequestMessage => "message";
        readonly delivery: AgentMessageDelivery => "delivery", "Option::is_none";
        readonly signal: AbortSignal => "signal", "Option::is_none";
    }
}

literals! {
    internal inline AgentMessageRecordStatus {
        Accepted => "accepted",
    }
}

record! {
    #[doc = "Immutable mailbox record retained by the control plane."]
    exported named data AgentMessageRecord {
        readonly id: String => "id";
        readonly team_id: String => "teamId";
        readonly sender: String => "sender";
        readonly sender_agent_id: String => "senderAgentId";
        readonly target: String => "target";
        readonly target_agent_id: String => "targetAgentId";
        readonly delivery: AgentMessageDelivery => "delivery";
        readonly content: ReadonlyArray<ContentBlock> => "content";
        readonly status: AgentMessageRecordStatus => "status";
        readonly created_at: String => "createdAt";
        readonly result: LinkedAgentResult => "result", "Option::is_none";
    }
}

literals! {
    internal inline SendAgentMessageResultStatus {
        Accepted => "accepted",
    }
}

record! {
    exported named data SendAgentMessageResult {
        readonly message_id: String => "messageId";
        #[doc = "Local history owns the message, or the remote protocol call returned successfully."]
        readonly status: SendAgentMessageResultStatus => "status";
        readonly delivery: AgentMessageDelivery => "delivery";
        readonly target: String => "target";
        readonly result: LinkedAgentResult => "result", "Option::is_none";
    }
}

literals! {
    internal inline AgentTeamEventMemberAttachedType {
        MemberAttached => "member-attached",
    }
}

record! {
    internal inline data AgentTeamEventMemberAttached {
        readonly r#type: AgentTeamEventMemberAttachedType => "type";
        readonly member: AgentTeamMember => "member";
    }
}

literals! {
    internal inline AgentTeamEventMemberLinkedType {
        MemberLinked => "member-linked",
    }
}

record! {
    internal inline data AgentTeamEventMemberLinked {
        readonly r#type: AgentTeamEventMemberLinkedType => "type";
        readonly member: AgentTeamMember => "member";
    }
}

literals! {
    internal inline AgentTeamEventMessageAcceptedType {
        MessageAccepted => "message-accepted",
    }
}

record! {
    internal inline data AgentTeamEventMessageAccepted {
        readonly r#type: AgentTeamEventMessageAcceptedType => "type";
        readonly message: AgentMessageRecord => "message";
    }
}

literals! {
    internal inline AgentTeamEventMemberRunStartType {
        MemberRunStart => "member-run-start",
    }
}

record! {
    internal inline data AgentTeamEventMemberRunStart {
        readonly r#type: AgentTeamEventMemberRunStartType => "type";
        readonly member: String => "member";
    }
}

literals! {
    internal inline AgentTeamEventMemberRunEndType {
        MemberRunEnd => "member-run-end",
    }
}

record! {
    internal inline data AgentTeamEventMemberRunEnd {
        readonly r#type: AgentTeamEventMemberRunEndType => "type";
        readonly member: String => "member";
        readonly response: Unknown => "response", "Option::is_none";
    }
}

literals! {
    internal inline AgentTeamEventMemberRunCancelledType {
        MemberRunCancelled => "member-run-cancelled",
    }
}

record! {
    internal inline data AgentTeamEventMemberRunCancelled {
        readonly r#type: AgentTeamEventMemberRunCancelledType => "type";
        readonly member: String => "member";
    }
}

literals! {
    internal inline AgentTeamEventMemberRunErrorType {
        MemberRunError => "member-run-error",
    }
}

record! {
    internal inline data AgentTeamEventMemberRunError {
        readonly r#type: AgentTeamEventMemberRunErrorType => "type";
        readonly member: String => "member";
        readonly error: String => "error";
        readonly response: Unknown => "response", "Option::is_none";
    }
}

literals! {
    internal inline AgentTeamEventTeamDisposedType {
        TeamDisposed => "team-disposed",
    }
}
