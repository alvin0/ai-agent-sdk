use super::*;

pub(in crate::facades) fn emit_agent_public(module: &mut Module) {
    link(module, true, &[], "./agent/index.ts");
    link(
        module,
        true,
        &[Val("defineAgent"), Val("cloneAgent")],
        "./composition/agent/author.ts",
    );
    link(
        module,
        true,
        &[Ty("RunReport"), Ty("RunTerminalRecord")],
        "./composition/exporter/delivery-types.ts",
    );
    link(
        module,
        true,
        &[Ty("CapabilityIdentityConflict")],
        "./composition/common/errors.ts",
    );
    link(
        module,
        true,
        &[Val("createAgentRuntime")],
        "./composition/runtime/public.ts",
    );
    link(
        module,
        true,
        &[Ty("AgentRuntime"), Ty("AgentRuntimeOptions"), Ty("RuntimeCloseReport")],
        "./composition/runtime/types.ts",
    );
    link(
        module,
        true,
        &[
            Ty("RuntimeAgent"),
            Ty("RuntimeAgentBindingInput"),
            Ty("RuntimeAgentDefinition"),
            Ty("RuntimeAgentDefinitionInput"),
            Ty("RuntimeAgentInvocationOptions"),
            Ty("RuntimeAgentLimits"),
            Ty("RuntimeAgentResponse"),
            Ty("RuntimeAgentRunEvent"),
            Ty("RuntimeAgentRunHandle"),
            Ty("RuntimeAgentSession"),
            Ty("RuntimeAgentSessionOptions"),
            Ty("RuntimeAgentSessionSnapshot"),
        ],
        "./composition/agent/types.ts",
    );
    link(
        module,
        true,
        &[
            Ty("AgentTeamMemberInput"),
            Ty("RuntimeAgentTeam"),
            Ty("RuntimeAgentTeamEvent"),
            Ty("RuntimeAgentTeamOptions"),
        ],
        "./composition/team/types.ts",
    );
    link(module, true, &[Ty("SdkLogger")], "./observability/types.ts");
    link(module, true, &[Ty("SupportSafeError")], "./support-safe/error.ts");
}

pub(in crate::facades) fn emit_memory(module: &mut Module) {
    link(module, true, &[], "./agent/memory/index.ts");
    link(
        module,
        true,
        &[Val("MEMORY_ERROR_CODES"), Val("MEMORY_STORE_API_VERSION")],
        "./composition/memory/config.ts",
    );
    link(
        module,
        true,
        &[Val("defineMemoryStore")],
        "./composition/memory/definition.ts",
    );
    link(
        module,
        true,
        &[
            Ty("MemoryBinding"),
            Ty("MemoryCommitInput"),
            Ty("MemoryCommitResult"),
            Ty("MemoryLoadResult"),
            Ty("MemoryScope"),
            Ty("MemoryStore"),
            Ty("MemoryStoreDefinition"),
            Ty("MemoryStoreOptions"),
        ],
        "./composition/memory/types.ts",
    );
    link(module, true, &[Ty("SdkLogger")], "./observability/types.ts");
}

pub(in crate::facades) fn emit_skills(module: &mut Module) {
    link(module, true, &[], "./agent/skill/index.ts");
    link(
        module,
        true,
        &[Val("SKILL_ERROR_CODES"), Val("SKILL_PROVIDER_API_VERSION")],
        "./composition/skill-provider/config.ts",
    );
    link(
        module,
        true,
        &[Val("defineSkillProviderPlugin")],
        "./composition/skill-provider/definition.ts",
    );
    link(
        module,
        true,
        &[
            Ty("ActivatedSkillSnapshot"),
            Ty("RuntimeSkillCandidate"),
            Ty("RuntimeSkillLookupOptions"),
            Ty("RuntimeSkillSource"),
            Ty("SkillCatalogSnapshot"),
            Ty("SkillProviderDefinition"),
            Ty("SkillProviderPlugin"),
            Ty("SkillProviderPluginDefinition"),
            Ty("SkillReference"),
        ],
        "./composition/skill-provider/types.ts",
    );
    link(module, true, &[Ty("SdkLogger")], "./observability/types.ts");
}

pub(in crate::facades) fn emit_tools(module: &mut Module) {
    link(module, true, &[], "./agent/tool/index.ts");
    link(
        module,
        true,
        &[Val("TOOL_SOURCE_API_VERSION")],
        "./composition/tool-source/config.ts",
    );
    link(
        module,
        true,
        &[Val("defineToolSource")],
        "./composition/tool-source/definition.ts",
    );
    link(
        module,
        true,
        &[
            Ty("ToolCatalogSnapshot"),
            Ty("ToolSource"),
            Ty("ToolSourceDefinition"),
            Ty("ToolSourceRunReference"),
            Ty("ToolSourceSnapshotOptions"),
        ],
        "./composition/tool-source/types.ts",
    );
    link(module, true, &[Ty("ToolSchema")], "./contract/tool.ts");
    link(
        module,
        true,
        &[Ty("JsonObject"), Ty("JsonValue")],
        "./primitives/index.ts",
    );
    link(module, true, &[Ty("SdkLogger")], "./observability/types.ts");
    link(
        module,
        true,
        &[
            Val("experimentalCreateProgramHost"),
            Ty("ExperimentalProgramHostOptions"),
        ],
        "./composition/tool-source/program-host.ts",
    );
}
