publish_schema! {
    emit {
        link(type_export [[ExperimentalCodeModeConfig], [ExperimentalCodeModeProvider],
            [ExperimentalCodeModeScope]] from "./agent/tool/code-mode.ts");
        section();
        binding([type FailoverProviderMember] ",");
        binding([type FailoverProviderOptions] ",");
        section();
        binding([type PublicRuntimeAgentRunEvent] "");
        section();
        link(type_export [[AgentDefinition], [AgentDefinitionInput], [AgentDefinitionOverrides],
            [CloneAgentOverrides], [DefinedAgent]] from "./agent/define/definition.ts");
        link(type_export [[AgentRuntime], [AgentRuntimeOptions], [DiagnosticSnapshot], [RuntimeCloseReport],
            [RuntimeObservationResourceInput], [RuntimeOwnerObservabilityOptions]] from
            "./composition/runtime/types.ts");
        link(type_export [[RuntimeAgent], [RuntimeAgentBindingInput], [RuntimeAgentDefinition],
            [RuntimeAgentDefinitionInput], [RuntimeAgentInvocationOptions], [RuntimeAgentLimits],
            [RuntimeAgentResponse], [RuntimeAgentRunEvent], [RuntimeAgentRunEventContext],
            [RuntimeAgentRunHandle], [RuntimeAgentSession], [RuntimeAgentSessionOptions],
            [RuntimeAgentSessionSnapshot]] from "./composition/agent/types.ts");
        link(type_export [[LifecycleHooksConfig]] from "./internal/rust-host/agent-hook-registry.ts");
        link(type_export [[RuntimeProviderInfo]] from "./composition/provider/types.ts");
        link(type_export [[RuntimeModelCatalogSnapshot]] from "./composition/model-catalog/types.ts");
        link(type_export [[AgentTeamMemberInput], [RuntimeAgentTeam], [RuntimeAgentTeamEvent],
            [RuntimeAgentTeamOptions]] from "./composition/team/types.ts");
        link(type_export [[SupportSafeError]] from "./support-safe/error.ts");
        link(type_export [[CapabilityIdentityConflict]] from "./composition/common/errors.ts");
        link(type_export [[ObservationDeliveryAck], [ObservationDeliveryBatch], [ObservationExportItem],
            [RunReport], [RunTerminalRecord]] from "./composition/exporter/delivery-types.ts");
        section();
        link(type_export [[ObservationExporterPlugin], [ObservationExporterPluginDefinition],
            [RuntimeObservationExporterRegistration]] from "./composition/exporter/types.ts");
        link(type_export [[LogLevel], [SdkLogger]] from "./observability/types.ts");
        line_comment("Embedding: root carries ONLY the type surface of `AgentRuntime.embeddingModel()`,",
            "because that method is declared here. The rest of `Embedding_Contract` — adapter,",
            "batch request/result, profile, catalog, limits, errors, validation — is reached",
            "through the `./embedding` entry point.");
        link(type_export [[EmbeddingManyResult], [EmbeddingModelHandle], [EmbeddingModelOptions],
            [EmbeddingResult], [EmbeddingUsageReport]] from "./embedding/index.ts");
        section();
        link(type_export [[ToolDefinition], [ToolRunContext]] from "./agent/tool/definition.ts");
        section();
        link(type_export [[ApprovalBroker], [ApprovalDecision], [ApprovalRequest],
            [InteractiveApprovalBroker], [InteractiveApprovalBrokerOptions]] from "./agent/tool/approval.ts");
        section();
        link(type_export [[InteractiveUserInputBroker], [InteractiveUserInputBrokerOptions],
            [UserInputAnswer], [UserInputBroker], [UserInputDecision], [UserInputOption],
            [UserInputQuestion], [UserInputRequest], [UserInputResponse]] from "./agent/mode/user-input.ts");
        section();
        binding([type RuntimeSchema] "");
        section();
        binding([type ToolExecutionBackend] ",");
        binding([type ToolExecutionCapabilities] ",");
        binding([type ToolExecutionRequest] ",");
        binding([type ToolExecutionStore] ",");
        binding([type ToolOperation] ",");
        binding([type ToolOperationClaim] ",");
        section();
        binding([type ApprovalStateStore] "");
        section();
        link(type_export [[AgentInput]] from "./agent/define/session-contract.ts");
        section();
        link(type_export [[ContextSection], [ContextSectionResolveInput], [ContextSectionScope],
            [ContextSectionState], [ContextToolTouch]] from "./agent/context/index.ts");
    }
}
