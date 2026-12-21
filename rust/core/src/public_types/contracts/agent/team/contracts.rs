//! Core contract schema for `agent/team/contracts.ts`.

use crate::public_types::contracts::message::value::UserMessage;
use crate::public_types::*;
native_use!(
    crate::public_types::contracts::agent::mode::run_agent_contract::AgentRunOutcome as AgentRunOutcomeContract
);
use crate::public_types::contracts::agent::mode::run_agent_contract::AgentRunEvent;
use crate::public_types::contracts::agent::tool::definition::ToolDefinition;
projected_ref!(ImportedAgentRunOutcome => "AgentRunOutcome" from "../mode/run-agent.ts" = AgentRunOutcomeContract);
schema_ref!(host ToolCatalog => "ToolCatalog");

literals! {
    #[doc = "How much of the team tool set one member may use."]
    #[doc = ""]
    #[doc = "`full` is every verb. `reporting` withholds the two that BLOCK or DELEGATE —"]
    #[doc = "`wait_agents` and `followup_task` — leaving discovery, result reads and quiet messaging."]
    #[doc = ""]
    #[doc = "The distinction exists because an agent created to carry out one bounded task"]
    #[doc = "needs a stopping point, and the coordination verbs take it away: given them,"]
    #[doc = "a worker that wants guidance messages a peer and then waits, so its run ends"]
    #[doc = "only when something cancels it. Whoever is orchestrating keeps those verbs."]
    exported named TeamToolAccess {
        Full => "full",
        Reporting => "reporting",
    }
}

literals! {
    internal inline TeamMemberAttachmentOptionsRoleValue {
        Lead => "lead",
        Peer => "peer",
    }
}

union! {
    internal inline data TeamMemberAttachmentOptionsToolsUnion {
        Boolean(bool),
        TeamToolAccess(Box<TeamToolAccess>),
    }
}

record! {
    #[doc = "Team-owned metadata applied while attaching one local session."]
    exported named data TeamMemberAttachmentOptions {
        readonly name: String => "name", "Option::is_none";
        readonly description: String => "description", "Option::is_none";
        readonly instructions: String => "instructions", "Option::is_none";
        readonly role: TeamMemberAttachmentOptionsRoleValue => "role", "Option::is_none";
        #[doc = "`false` attaches no team tools; a {@link TeamToolAccess} narrows them."]
        readonly tools: TeamMemberAttachmentOptionsToolsUnion => "tools", "Option::is_none";
    }
}

record! {
    internal inline data TeamSessionPortDefinitionShape {
        readonly id: String => "id";
    }
}

union! {
    internal inline data TeamSessionPortLastOutcomeResultUnion {
        LastTypeNode(Box<ImportedAgentRunOutcome>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host TeamSessionPortRunPendingInvocationOnEventResultUnion {
        Void(Void),
        Promise(Promise<Void>),
    }
}

record! {
    internal inline host TeamSessionPortRunPendingInvocationShape {
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly on_event: JsFn<(Arg<symbols::Event, AgentRunEvent>,),
            TeamSessionPortRunPendingInvocationOnEventResultUnion> => "onEvent", "Option::is_none";
    }
}

record! {
    #[doc = "The smallest session surface required by local team orchestration."]
    #[doc = ""]
    #[doc = "`AgentSession` satisfies this interface structurally. Keeping the concrete"]
    #[doc = "class out of the control plane prevents definition/session ownership from"]
    #[doc = "pointing back out to the team implementation."]
    exported named host TeamSessionPort {
        readonly definition: TeamSessionPortDefinitionShape => "definition";
        readonly conversation_id: String => "conversationId";
        readonly is_running: bool => "isRunning";
        method inject: JsFn<(Arg<symbols::Input, UserMessage>,), f64> => "inject";
        method when_idle: JsFn<(OptArg<symbols::Signal, AbortSignal>,), Promise<Void>> => "whenIdle";
        #[doc = "Optional: whether anything still awaits an answer. A session that answers"]
        #[doc = "input queued during its own run reports false, and the wake-up skips it."]
        method has_unanswered_input: JsFn<(), bool> => "hasUnansweredInput", "Option::is_none";
        #[doc = "Terminal result of a host-owned run that may already have answered a wake."]
        method last_outcome: JsFn<(), TeamSessionPortLastOutcomeResultUnion> => "lastOutcome", "Option::is_none";
        method run_pending: JsFn<(OptArg<symbols::Invocation, TeamSessionPortRunPendingInvocationShape>,),
            Promise<Unknown>> => "runPending";
    }
}

record! {
    #[doc = "Session-facing surface of a team control plane."]
    exported named host TeamPort {
        #[doc = "Runtime invocation lifetime, including consumer cancellation; never the shorter step signal."]
        method observe_invocation: JsFn<(Arg<symbols::Sender, String>, Arg<symbols::Signal, AbortSignal>,),
            Void> => "observeInvocation", "Option::is_none";
        method attach: JsFn<(Arg<symbols::Session, TeamSessionPort>, OptArg<symbols::Options,
            TeamMemberAttachmentOptions>,), Void> => "attach";
        method tools_for: JsFn<(Arg<symbols::Sender, String>, OptArg<symbols::Access, TeamToolAccess>,),
            ReadonlyArray<ToolDefinition<Any>>> => "toolsFor";
        method instructions_for: JsFn<(Arg<symbols::Name, String>,), String> => "instructionsFor";
        #[doc = "Optional live projection; must apply the same visibility to schemas and dispatch."]
        method filter_catalog: JsFn<(Arg<symbols::Sender, String>, Arg<symbols::Catalog, ToolCatalog>,),
            ToolCatalog> => "filterCatalog", "Option::is_none";
    }
}

publish_schema! {
    emit {
        comment("Inward structural contracts shared by sessions and the team control plane.");
        link(type_only [[UserMessage]] from "../../message/index.ts");
        link(type_only [[AgentRunEvent]] from "../mode/run-agent.ts");
        link(type_only [[ToolDefinition]] from "../tool/definition.ts");
        link(type_only [[ToolCatalog]] from "../tool/registry.ts");
        item(TeamToolAccess);
        item(TeamMemberAttachmentOptions);
        item(TeamSessionPort);
        item(TeamPort);
    }
}
