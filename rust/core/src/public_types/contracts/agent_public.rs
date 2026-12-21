publish_schema! {
    emit {
        link(type_export [[RunReport], [RunTerminalRecord]] from "./composition/exporter/delivery-types.ts");
        link(type_export [[CapabilityIdentityConflict]] from "./composition/common/errors.ts");
        section();
        link(type_export [[AgentRuntime], [AgentRuntimeOptions], [RuntimeCloseReport]] from
            "./composition/runtime/types.ts");
        link(type_export [[RuntimeAgent], [RuntimeAgentBindingInput], [RuntimeAgentDefinition],
            [RuntimeAgentDefinitionInput], [RuntimeAgentInvocationOptions], [RuntimeAgentLimits],
            [RuntimeAgentResponse], [RuntimeAgentRunEvent], [RuntimeAgentRunHandle], [RuntimeAgentSession],
            [RuntimeAgentSessionOptions], [RuntimeAgentSessionSnapshot]] from "./composition/agent/types.ts");
        link(type_export [[AgentTeamMemberInput], [RuntimeAgentTeam], [RuntimeAgentTeamEvent],
            [RuntimeAgentTeamOptions]] from "./composition/team/types.ts");
        link(type_export [[SdkLogger]] from "./observability/types.ts");
        link(type_export [[SupportSafeError]] from "./support-safe/error.ts");
    }
}
