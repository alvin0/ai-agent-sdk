//! Core contract schema for `composition/team/types.ts`.

use crate::public_types::RuntimeAgent;
use crate::public_types::RuntimeAgentSessionOptions;
use crate::public_types::contracts::agent::team::contracts::TeamToolAccess;
use crate::public_types::*;
native_use!(crate::public_types::contracts::agent::team::team_progress::TeamProgressEvent as TeamProgressEventContract);
use crate::public_types::LinkAgentOptions;
use crate::public_types::RuntimeAgentInvocationOptions;
use crate::public_types::RuntimeAgentResponse;
use crate::public_types::RuntimeAgentSession;
use crate::public_types::SendAgentMessageRequest;
use crate::public_types::SendAgentMessageResult;
use crate::public_types::contracts::agent::mode::run_agent_contract::AgentRunEvent;
use crate::public_types::contracts::composition::common::errors::RuntimeComponentCloseReport;
use crate::public_types::contracts::support_safe::error::SupportSafeError;
projected_ref!(ImportedTeamProgressEvent => "TeamProgressEvent" from "../../agent/team/team-progress.ts" =
    TeamProgressEventContract);

literals! {
    internal inline AgentTeamMemberInputRoleValue {
        Lead => "lead",
        Peer => "peer",
    }
}

union! {
    internal inline data AgentTeamMemberInputToolsUnion {
        Boolean(bool),
        TeamToolAccess(Box<TeamToolAccess>),
    }
}

record! {
    exported named host AgentTeamMemberInput {
        readonly name: String => "name";
        readonly agent: RuntimeAgent => "agent";
        readonly description: String => "description", "Option::is_none";
        readonly instructions: String => "instructions", "Option::is_none";
        readonly role: AgentTeamMemberInputRoleValue => "role", "Option::is_none";
        readonly tools: AgentTeamMemberInputToolsUnion => "tools", "Option::is_none";
        readonly session: RuntimeAgentSessionOptions => "session", "Option::is_none";
    }
}

literals! {
    internal inline RuntimeAgentTeamEventMemberAttachedTypeValue {
        MemberAttached => "member-attached",
    }
}

record! {
    internal inline data RuntimeAgentTeamEventMemberAttachedShape {
        readonly r#type: RuntimeAgentTeamEventMemberAttachedTypeValue => "type";
        readonly member: String => "member";
    }
}

literals! {
    internal inline RuntimeAgentTeamEventMemberLinkedTypeValue {
        MemberLinked => "member-linked",
    }
}

record! {
    internal inline data RuntimeAgentTeamEventMemberLinkedShape {
        readonly r#type: RuntimeAgentTeamEventMemberLinkedTypeValue => "type";
        readonly member: String => "member";
        readonly protocol: String => "protocol";
    }
}

literals! {
    internal inline RuntimeAgentTeamEventMessageAcceptedTypeValue {
        MessageAccepted => "message-accepted",
    }
}

record! {
    internal inline data RuntimeAgentTeamEventMessageAcceptedShape {
        readonly r#type: RuntimeAgentTeamEventMessageAcceptedTypeValue => "type";
        readonly message_id: String => "messageId";
        readonly target: String => "target";
    }
}

literals! {
    internal inline RuntimeAgentTeamEventMemberRunStartTypeValue {
        MemberRunStart => "member-run-start",
    }
}

record! {
    internal inline data RuntimeAgentTeamEventMemberRunStartShape {
        readonly r#type: RuntimeAgentTeamEventMemberRunStartTypeValue => "type";
        readonly member: String => "member";
    }
}

literals! {
    internal inline RuntimeAgentTeamEventMemberRunEndTypeValue {
        MemberRunEnd => "member-run-end",
    }
}

record! {
    internal inline data RuntimeAgentTeamEventMemberRunEndShape {
        readonly r#type: RuntimeAgentTeamEventMemberRunEndTypeValue => "type";
        readonly member: String => "member";
    }
}

literals! {
    internal inline RuntimeAgentTeamEventMemberRunErrorTypeValue {
        MemberRunError => "member-run-error",
    }
}

record! {
    internal inline data RuntimeAgentTeamEventMemberRunErrorShape {
        readonly r#type: RuntimeAgentTeamEventMemberRunErrorTypeValue => "type";
        readonly member: String => "member";
        readonly error: SupportSafeError => "error";
    }
}

literals! {
    internal inline RuntimeAgentTeamEventTeamClosedTypeValue {
        TeamClosed => "team-closed",
    }
}

record! {
    internal inline data RuntimeAgentTeamEventTeamClosedShape {
        readonly r#type: RuntimeAgentTeamEventTeamClosedTypeValue => "type";
        readonly team_id: String => "teamId";
    }
}

union! {
    exported named data RuntimeAgentTeamEvent {
        LastTypeNode(Box<ImportedTeamProgressEvent>),
        MemberAttached(Box<RuntimeAgentTeamEventMemberAttachedShape>),
        MemberLinked(Box<RuntimeAgentTeamEventMemberLinkedShape>),
        MessageAccepted(Box<RuntimeAgentTeamEventMessageAcceptedShape>),
        MemberRunStart(Box<RuntimeAgentTeamEventMemberRunStartShape>),
        MemberRunEnd(Box<RuntimeAgentTeamEventMemberRunEndShape>),
        MemberRunError(Box<RuntimeAgentTeamEventMemberRunErrorShape>),
        TeamClosed(Box<RuntimeAgentTeamEventTeamClosedShape>),
    }
}

union! {
    internal inline host RuntimeAgentTeamOptionsOnAgentEventResultUnion {
        Void(Void),
        Promise(Promise<Void>),
    }
}

record! {
    exported named host RuntimeAgentTeamOptions {
        readonly id: String => "id";
        readonly members: ReadonlyArray<AgentTeamMemberInput> => "members";
        readonly max_messages: f64 => "maxMessages", "Option::is_none";
        readonly max_message_bytes: f64 => "maxMessageBytes", "Option::is_none";
        readonly operation_timeout_ms: f64 => "operationTimeoutMs", "Option::is_none";
        readonly observer_timeout_ms: f64 => "observerTimeoutMs", "Option::is_none";
        readonly on_event: JsFn<(Arg<symbols::Event, RuntimeAgentTeamEvent>,), Void> => "onEvent", "Option::is_none";
        #[doc = "Observe raw model, tool and span events from member wake-up runs."]
        readonly on_agent_event: JsFn<(Arg<symbols::Member, String>, Arg<symbols::Event, AgentRunEvent>,),
            RuntimeAgentTeamOptionsOnAgentEventResultUnion> => "onAgentEvent", "Option::is_none";
    }
}

record! {
    internal inline host RuntimeAgentTeamCloseOptionsShape {
        readonly signal: AbortSignal => "signal", "Option::is_none";
    }
}

record! {
    exported named host RuntimeAgentTeam {
        readonly id: String => "id";
        readonly member_names: ReadonlyArray<String> => "memberNames";
        method link_agent: JsFn<(Arg<symbols::Options, LinkAgentOptions>,), JsFn<(), Void>> => "linkAgent";
        method send_message: JsFn<(Arg<symbols::Request, SendAgentMessageRequest>,),
            Promise<SendAgentMessageResult>> => "sendMessage";
        method session: JsFn<(Arg<symbols::Name, String>,), RuntimeAgentSession> => "session";
        method run: JsFn<(Arg<symbols::Name, String>, Arg<symbols::Input, String>, OptArg<symbols::Options,
            RuntimeAgentInvocationOptions>,), Promise<RuntimeAgentResponse>> => "run";
        #[doc = "Cancels owned work and waits up to 30 seconds. Aborting the wait does not stop cleanup."]
        method close: JsFn<(OptArg<symbols::Options, RuntimeAgentTeamCloseOptionsShape>,), Promise<Void>> => "close";
    }
}

record! {
    exported named host RuntimeTeamRegistration {
        readonly id: String => "id";
        readonly view: RuntimeAgentTeam => "view";
        method close_for_runtime: JsFn<(Arg<symbols::DeadlineAt, f64>,),
            Promise<RuntimeComponentCloseReport>> => "closeForRuntime";
    }
}

publish_schema! {
    emit {
        link(type_only [[RuntimeAgent], [RuntimeAgentInvocationOptions], [RuntimeAgentResponse],
            [RuntimeAgentSession], [RuntimeAgentSessionOptions]] from "../agent/types.ts");
        link(type_only [[LinkAgentOptions], [SendAgentMessageRequest], [SendAgentMessageResult]] from
            "../../agent/team/types.ts");
        link(type_only [[TeamToolAccess]] from "../../agent/team/contracts.ts");
        link(type_only [[AgentRunEvent]] from "../../agent/mode/run-agent.ts");
        link(type_only [[SupportSafeError]] from "../../support-safe/error.ts");
        link(type_only [[RuntimeComponentCloseReport]] from "../common/errors.ts");
        item(AgentTeamMemberInput);
        item(RuntimeAgentTeamEvent);
        item(RuntimeAgentTeamOptions);
        item(RuntimeAgentTeam);
        item(RuntimeTeamRegistration);
    }
}
