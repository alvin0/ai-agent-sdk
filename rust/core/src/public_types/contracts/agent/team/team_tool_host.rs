//! Core contract schema for `agent/team/team-tool-host.ts`.

use crate::public_types::*;
native_use!(crate::public_types::AgentTeamMember as AgentTeamMemberContract);
use crate::public_types::contracts::agent::team::team_internal::TeamInternals;
use crate::public_types::contracts::agent::team::team_runtime_types::LocalMemberRuntime;
projected_ref!(ImportedAgentTeamMember => "AgentTeamMember" from "./types.ts" = AgentTeamMemberContract);
schema_ref!(host AgentTeam => "AgentTeam");

union! {
    internal inline data TeamToolsHostWaitTimeoutMsUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

union! {
    internal inline data TeamToolsHostRetainedResultResultUnion {
        LastTypeNode(Box<ImportedAgentTeamMember>),
        Undefined(Undefined),
    }
}

literals! {
    internal inline TeamToolsHostTakeResultsKeyValue {
        TakeResults => "takeResults",
    }
}

literals! {
    internal inline TeamToolsHostCaptureResultsKeyValue {
        CaptureResults => "captureResults",
    }
}

literals! {
    internal inline TeamToolsHostMembersKeyValue {
        Members => "members",
    }
}

literals! {
    internal inline TeamToolsHostSendMessageKeyValue {
        SendMessage => "sendMessage",
    }
}

literals! {
    internal inline TeamToolsHostFollowupKeyValue {
        Followup => "followup",
    }
}

literals! {
    internal inline TeamToolsHostBeginWaitKeyValue {
        BeginWait => "beginWait",
    }
}

literals! {
    internal inline TeamToolsHostWhenIdleKeyValue {
        WhenIdle => "whenIdle",
    }
}

union! {
    internal inline host TeamToolsHostMemberResultUnion {
        LocalMemberRuntime(Box<LocalMemberRuntime>),
        Undefined(Undefined),
    }
}

record! {
    exported named host TeamToolsHost {
        #[doc = "Default wait_agents budget; undefined waits until targets settle."]
        readonly wait_timeout_ms: TeamToolsHostWaitTimeoutMsUnion => "waitTimeoutMs";
        readonly min_wait_timeout_ms: f64 => "minWaitTimeoutMs";
        method assert_active: JsFn<(), Void> => "assertActive";
        method retained_result: JsFn<(Arg<symbols::Name, String>,), TeamToolsHostRetainedResultResultUnion>
            => "retainedResult";
        mutable take_results: Index<TeamInternals, TeamToolsHostTakeResultsKeyValue> => "takeResults";
        mutable capture_results: Index<TeamInternals, TeamToolsHostCaptureResultsKeyValue> => "captureResults";
        mutable members: Index<AgentTeam, TeamToolsHostMembersKeyValue> => "members";
        mutable send_message: Index<AgentTeam, TeamToolsHostSendMessageKeyValue> => "sendMessage";
        mutable followup: Index<AgentTeam, TeamToolsHostFollowupKeyValue> => "followup";
        mutable begin_wait: Index<AgentTeam, TeamToolsHostBeginWaitKeyValue> => "beginWait";
        mutable when_idle: Index<AgentTeam, TeamToolsHostWhenIdleKeyValue> => "whenIdle";
        method member: JsFn<(Arg<symbols::Name, String>,), TeamToolsHostMemberResultUnion> => "member";
    }
}

publish_schema! {
    emit {
        link(type_only [[AgentTeam]] from "./team.ts");
        link(type_only [[TeamInternals]] from "./team-internal.ts");
        link(type_only [[LocalMemberRuntime]] from "./team-runtime-types.ts");
        item(TeamToolsHost);
    }
}
