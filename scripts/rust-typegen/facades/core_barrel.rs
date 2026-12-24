use super::{
    Binding::{Type, Value},
    Module, link,
};

pub(super) fn core(module: &mut Module) {
    module.module_docs(&[
        "The provider-neutral core. Adapters are the only layer that knows a provider's",
        "wire format; everything else in this package speaks what is exported here.",
        "",
        "Read the folders in dependency order to understand the design:",
        "",
        "- `primitives/` — branded ids, deep freeze, exhaustiveness. No dependencies.",
        "- `async/`      — inward bounded-settlement primitives shared by outer layers.",
        "- `observation/` — Web-standard correlation, usage, and telemetry ports.",
        "- `plugin/`      — transactional provider extension contracts.",
        "- `errors/`     — the `code`-routed taxonomy and its serializable twin.",
        "- `message/`    — content blocks, immutable messages, content projection.",
        "- `stream/`     — the chunk protocol, its assembler, SSE and idle bounds.",
        "- `contract/`   — what an adapter implements and what it receives.",
        "- `runtime/`    — the registry that routes calls, and retry.",
        "- `http/`       — credential and attribution concerns adapters share.",
        "",
        "@module ai-agent-sdk/core",
    ]);
    link(module, true, &[], "./primitives/index.ts");
    link(module, true, &[], "./async/index.ts");
    link(module, true, &[], "./observation/index.ts");
    link(module, true, &[], "./plugin/index.ts");
    link(module, true, &[], "./errors/index.ts");
    link(module, true, &[], "./message/index.ts");
    link(module, true, &[], "./stream/index.ts");
    link(module, true, &[], "./contract/index.ts");
    link(module, true, &[], "./runtime/index.ts");
    link(module, true, &[], "./http/index.ts");
    link(
        module,
        true,
        &[
            Type("ExperimentalCodeModeConfig"),
            Type("ExperimentalCodeModeProvider"),
            Type("ExperimentalCodeModeScope"),
        ],
        "./agent/tool/code-mode.ts",
    );
    link(module, true, &[], "./memory.ts");
    link(module, true, &[], "./skills.ts");
    link(
        module,
        true,
        &[Value("createAgentRuntime")],
        "./composition/runtime/public.ts",
    );
    link(
        module,
        true,
        &[
            Value("failoverProviderPlugin"),
            Type("FailoverProviderMember"),
            Type("FailoverProviderOptions"),
        ],
        "./composition/provider/failover.ts",
    );
    link(
        module,
        true,
        &[Value("withoutRunReport"), Type("PublicRuntimeAgentRunEvent")],
        "./composition/agent/public-event.ts",
    );
    link(
        module,
        true,
        &[Value("defineAgent"), Value("cloneAgent")],
        "./composition/agent/author.ts",
    );
    link(
        module,
        true,
        &[
            Type("AgentDefinition"),
            Type("AgentDefinitionInput"),
            Type("AgentDefinitionOverrides"),
            Type("CloneAgentOverrides"),
            Type("DefinedAgent"),
        ],
        "./agent/define/definition.ts",
    );
    link(
        module,
        true,
        &[
            Type("AgentRuntime"),
            Type("AgentRuntimeOptions"),
            Type("DiagnosticSnapshot"),
            Type("RuntimeCloseReport"),
            Type("RuntimeObservationResourceInput"),
            Type("RuntimeOwnerObservabilityOptions"),
        ],
        "./composition/runtime/types.ts",
    );
    link(
        module,
        true,
        &[
            Type("RuntimeAgent"),
            Type("RuntimeAgentBindingInput"),
            Type("RuntimeAgentDefinition"),
            Type("RuntimeAgentDefinitionInput"),
            Type("RuntimeAgentInvocationOptions"),
            Type("RuntimeAgentLimits"),
            Type("RuntimeAgentResponse"),
            Type("RuntimeAgentRunEvent"),
            Type("RuntimeAgentRunEventContext"),
            Type("RuntimeAgentRunHandle"),
            Type("RuntimeAgentSession"),
            Type("RuntimeAgentSessionOptions"),
            Type("RuntimeAgentSessionSnapshot"),
        ],
        "./composition/agent/types.ts",
    );
    link(
        module,
        true,
        &[Type("LifecycleHooksConfig")],
        "./internal/rust-host/agent-hook-registry.ts",
    );
    link(
        module,
        true,
        &[Type("RuntimeProviderInfo")],
        "./composition/provider/types.ts",
    );
    link(
        module,
        true,
        &[Type("RuntimeModelCatalogSnapshot")],
        "./composition/model-catalog/types.ts",
    );
    link(
        module,
        true,
        &[
            Type("AgentTeamMemberInput"),
            Type("RuntimeAgentTeam"),
            Type("RuntimeAgentTeamEvent"),
            Type("RuntimeAgentTeamOptions"),
        ],
        "./composition/team/types.ts",
    );
    link(module, true, &[Type("SupportSafeError")], "./support-safe/error.ts");
    link(
        module,
        true,
        &[Type("CapabilityIdentityConflict")],
        "./composition/common/errors.ts",
    );
    link(
        module,
        true,
        &[
            Type("ObservationDeliveryAck"),
            Type("ObservationDeliveryBatch"),
            Type("ObservationExportItem"),
            Type("RunReport"),
            Type("RunTerminalRecord"),
        ],
        "./composition/exporter/delivery-types.ts",
    );
    link(
        module,
        true,
        &[Value("defineObservationExporter")],
        "./composition/exporter/definition.ts",
    );
    link(
        module,
        true,
        &[Value("OBSERVATION_EXPORTER_API_VERSION")],
        "./composition/exporter/types.ts",
    );
    link(
        module,
        true,
        &[
            Type("ObservationExporterPlugin"),
            Type("ObservationExporterPluginDefinition"),
            Type("RuntimeObservationExporterRegistration"),
        ],
        "./composition/exporter/types.ts",
    );
    link(
        module,
        true,
        &[Type("LogLevel"), Type("SdkLogger")],
        "./observability/types.ts",
    );
    link(
        module,
        true,
        &[
            Type("EmbeddingManyResult"),
            Type("EmbeddingModelHandle"),
            Type("EmbeddingModelOptions"),
            Type("EmbeddingResult"),
            Type("EmbeddingUsageReport"),
        ],
        "./embedding/index.ts",
    );
    link(module, true, &[Value("defineTool")], "./agent/tool/definition.ts");
    link(
        module,
        true,
        &[Type("ToolDefinition"), Type("ToolRunContext")],
        "./agent/tool/definition.ts",
    );
    link(
        module,
        true,
        &[
            Value("createApprovalRequest"),
            Value("createApprovalBroker"),
            Value("fixedApprovalBroker"),
        ],
        "./agent/tool/approval.ts",
    );
    link(
        module,
        true,
        &[
            Type("ApprovalBroker"),
            Type("ApprovalDecision"),
            Type("ApprovalRequest"),
            Type("InteractiveApprovalBroker"),
            Type("InteractiveApprovalBrokerOptions"),
        ],
        "./agent/tool/approval.ts",
    );
    link(
        module,
        true,
        &[Value("createUserInputBroker"), Value("fixedUserInputBroker")],
        "./agent/mode/user-input.ts",
    );
    link(
        module,
        true,
        &[
            Type("InteractiveUserInputBroker"),
            Type("InteractiveUserInputBrokerOptions"),
            Type("UserInputAnswer"),
            Type("UserInputBroker"),
            Type("UserInputDecision"),
            Type("UserInputOption"),
            Type("UserInputQuestion"),
            Type("UserInputRequest"),
            Type("UserInputResponse"),
        ],
        "./agent/mode/user-input.ts",
    );
    link(
        module,
        true,
        &[Value("defineToolFromSchema"), Type("RuntimeSchema")],
        "./agent/tool/schema.ts",
    );
    link(
        module,
        true,
        &[
            Value("createToolExecutionInterceptor"),
            Value("localToolExecutionBackend"),
            Type("ToolExecutionBackend"),
            Type("ToolExecutionCapabilities"),
            Type("ToolExecutionRequest"),
            Type("ToolExecutionStore"),
            Type("ToolOperation"),
            Type("ToolOperationClaim"),
        ],
        "./agent/tool/execution.ts",
    );
    link(
        module,
        true,
        &[Value("withApprovalPersistence"), Type("ApprovalStateStore")],
        "./agent/tool/approval.ts",
    );
    link(
        module,
        true,
        &[Type("AgentInput")],
        "./agent/define/session-contract.ts",
    );
    link(
        module,
        true,
        &[
            Value("CONTEXT_SECTION_ID_PATTERN"),
            Value("CONTEXT_SECTION_INVALID"),
            Value("MAX_CONTEXT_SECTION_TEXT_BYTES"),
            Value("defineContextSection"),
        ],
        "./agent/context/index.ts",
    );
    link(
        module,
        true,
        &[
            Type("ContextSection"),
            Type("ContextSectionResolveInput"),
            Type("ContextSectionScope"),
            Type("ContextSectionState"),
            Type("ContextToolTouch"),
        ],
        "./agent/context/index.ts",
    );
}
