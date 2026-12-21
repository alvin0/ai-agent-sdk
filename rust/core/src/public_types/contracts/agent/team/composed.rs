//! Core contract schema for `agent/team/composed.ts`.

use crate::public_types::AgentSessionOptions;
use crate::public_types::AgentTeamOptions;
use crate::public_types::contracts::agent::define::definition::DefinedAgent;
use crate::public_types::*;
schema_ref!(host ModelRegistry => "ModelRegistry");
schema_ref!(host AgentTeam => "AgentTeam");

literals! {
    internal inline DetachedSessionOptionsArgument2Value {
        Registry => "registry",
        Team => "team",
    }
}

alias! {
    internal DetachedSessionOptions = Omit<AgentSessionOptions, DetachedSessionOptionsArgument2Value>;
}

literals! {
    internal inline DefinedAgentTeamMemberInputRoleValue {
        Lead => "lead",
        Peer => "peer",
    }
}

record! {
    exported named host DefinedAgentTeamMemberInput {
        readonly agent: DefinedAgent => "agent";
        #[doc = "Model-facing team address; defaults to agent.id."]
        readonly name: String => "name", "Option::is_none";
        readonly description: String => "description", "Option::is_none";
        readonly collaboration_instructions: String => "collaborationInstructions", "Option::is_none";
        readonly role: DefinedAgentTeamMemberInputRoleValue => "role", "Option::is_none";
        readonly tools: bool => "tools", "Option::is_none";
        #[doc = "Override the shared registry for this member."]
        readonly registry: ModelRegistry => "registry", "Option::is_none";
        readonly session_options: DetachedSessionOptions => "sessionOptions", "Option::is_none";
    }
}

union! {
    internal inline host DefinedAgentTeamOptionsTeamUnion {
        AgentTeam(Box<AgentTeam>),
        AgentTeamOptions(Box<AgentTeamOptions>),
    }
}

record! {
    exported named host DefinedAgentTeamOptions {
        readonly registry: ModelRegistry => "registry";
        readonly members: ReadonlyArray<DefinedAgentTeamMemberInput> => "members";
        readonly team: DefinedAgentTeamOptionsTeamUnion => "team", "Option::is_none";
        readonly session_options: DetachedSessionOptions => "sessionOptions", "Option::is_none";
    }
}

publish_schema! {
    emit {
        comment("Composition root for teams made from pre-defined, long-lived agents.");
        link(type_only [[ModelRegistry]] from "../../runtime/index.ts");
        link(type_only [[DefinedAgent]] from "../define/definition.ts");
        link(type_only [[AgentInput], [AgentInvocationOptions], [AgentResponse], [AgentSession],
            [AgentSessionOptions]] from "../define/session.ts");
        section();
        link(type_only [[AgentTeam]] from "./team.ts");
        link(type_only [[AgentTeamOptions]] from "./types.ts");
        item(DetachedSessionOptions);
        item(DefinedAgentTeamMemberInput);
        item(DefinedAgentTeamOptions);
    }
}
