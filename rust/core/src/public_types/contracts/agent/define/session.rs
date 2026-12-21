//! Core contract schema for `agent/define/session.ts`.

use crate::public_types::AgentRuntimeLimits;
use crate::public_types::AgentSessionOptions;
use crate::public_types::contracts::agent::context::types::ContextSection;
use crate::public_types::contracts::agent::define::definition::AgentDefinition;
use crate::public_types::*;
schema_ref!(host SessionLifecycle => "SessionLifecycle");
schema_ref!(host History => "History");

record! {
    internal inline host AgentSessionFields {
        #[doc = "@internal Lifecycle state shared with the session and team drivers."]
        readonly lifecycle: SessionLifecycle => "lifecycle";
    }
}

union! {
    internal inline host AgentSessionFields2ContextSectionsUnion {
        TypeOperator(ReadonlyArray<ContextSection>),
        Undefined(Undefined),
    }
}

record! {
    internal inline host AgentSessionFields2 {
        readonly definition: AgentDefinition => "definition";
        readonly options: AgentSessionOptions => "options";
        readonly runtime_limits: Readonly<AgentRuntimeLimits> => "runtimeLimits";
        readonly context_sections: AgentSessionFields2ContextSectionsUnion => "contextSections";
        mutable current_history: History => "currentHistory";
        mutable current_conversation_id: String => "currentConversationId";
    }
}

publish_schema! {
    emit {
        link(type_only [[SessionLifecycle]] from "../hooks/session.ts");
        link(type_only [[ToolCatalog]] from "../tool/registry.ts");
        link(type_only [[History]] from "../history/history.ts");
        link(type_only [[TurnHooks]] from "../loop/types.ts");
        link(type_only [[CompactionResult], [ContextCompactor]] from "../memory/compaction.ts");
        link(type_only [[AgentMemory]] from "../memory/memory.ts");
        link(type_only [[ContextSection]] from "../context/types.ts");
        link(type_only [[AgentRunEvent], [AgentRunOutcome]] from "../mode/run-agent.ts");
        link(type_only [[RunAccountingPort]] from "../accounting/contracts.ts");
        link(type_only [[SkillCatalog]] from "../skill/index.ts");
        link(type_only [[AgentDefinition]] from "./definition.ts");
        link(type_only [[AgentInput], [AgentInvocationOptions], [AgentResponse], [AgentResumeSessionOptions],
            [AgentRunHandle], [AgentRuntimeLimits], [AgentSessionOptions], [AgentSessionSnapshot]] from
            "../session-contract.ts");
        section();
        fields(AgentSessionFields);
        section();
        fields(AgentSessionFields2);
        section();
        link(type_export [[AgentInput], [AgentRuntimeLimits], [AgentSessionOptions],
            [AgentTeamMemberOptions], [AgentSessionSnapshot], [AgentSessionActivatedSkillSnapshot],
            [AgentResumeSessionOptions], [AgentInvocationOptions], [AgentResponse], [AgentRunHandle]] from
            "../session-contract.ts");
    }
}
