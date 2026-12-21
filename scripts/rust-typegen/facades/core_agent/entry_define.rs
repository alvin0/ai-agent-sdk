use super::super::{Module, Type, applied, link, named};
use crate::render::{Declaration, Item};

pub(super) fn define_index(module: &mut Module) {
    ts_link!(module, mixed_export [
        [cloneAgent], [defineAgent], [type AgentDefinition], [type AgentDefinitionInput], [type
       AgentDefinitionOverrides], [type CloneAgentOverrides], [type DefinedAgent]
    ] from "./definition.ts");
    ts_link!(module, mixed_export [
        [AgentSession], [type AgentInput], [type AgentInvocationOptions], [type AgentRuntimeLimits], [type
       AgentResumeSessionOptions], [type AgentResponse], [type AgentRunHandle], [type AgentSessionOptions], [type
       AgentSessionSnapshot]
    ] from "./session.ts");
}

pub(super) fn define_output_format(module: &mut Module) {
    ts_link!(module, mixed_export [
        [captureAgentOutputFormat as captureOutputFormat]
    ] from "../../internal/rust-host/agent-definition.ts");
}

pub(super) fn define_session_init(module: &mut Module) {
    ts_link!(module, mixed_export [
        [createSessionSkillCatalog], [createSessionToolCatalog], [sessionCodeMode], [sessionContextSections],
       [sessionSkillSources], [teamAttachmentOptions]
    ] from "../../internal/rust-host/agent-session-init.ts");
}

pub(super) fn define_session_run_definition(module: &mut Module) {
    ts_link!(module, mixed_export [
        [streamSessionDefinition as runSessionDefinition]
    ] from "../../internal/rust-host/agent-run-options.ts");
}

pub(super) fn define_session_common(module: &mut Module) {
    link(module, true, &[], "../../../internal/rust-host/agent-session-common.ts");
}

pub(super) fn define_session_config(module: &mut Module) {
    ts_link!(module, mixed_export [
        [captureRuntimeLimits as resolveRuntimeLimits], [captureSessionOptions as normalizeSessionOptions]
    ] from "../../../internal/rust-host/agent-session-options.ts");
}

pub(super) fn define_session_input_state(module: &mut Module) {
    link(
        module,
        true,
        &[],
        "../../../internal/rust-host/agent-session-input-state.ts",
    );
}

pub(super) fn define_session_model_config(module: &mut Module) {
    ts_link!(module, type_only [[CallConfig]] from "../../../contract/index.ts");
    struct SessionCallConfig;
    impl Declaration for SessionCallConfig {
        fn declaration() -> Item {
            Item::Alias {
                exported: true,
                name: "SessionCallConfig",
                docs: &[],
                generic: vec![],
                ty: applied(
                    "Pick",
                    vec![
                        named("CallConfig"),
                        Type::Union(vec![
                            crate::render::literal("provider"),
                            crate::render::literal("model"),
                            crate::render::literal("reasoningEffort"),
                            crate::render::literal("maxTokens"),
                            crate::render::literal("contextWindow"),
                            crate::render::literal("inputModalities"),
                        ]),
                    ],
                ),
            }
        }
    }
    module.item::<SessionCallConfig>();
    ts_link!(module, mixed_export [
        [resolveSessionCall as sessionCallConfig]
    ] from "../../../internal/rust-host/agent-session-options.ts");
}

pub(super) fn define_session_run_seal(module: &mut Module) {
    link(
        module,
        true,
        &[],
        "../../../internal/rust-host/agent-session-run-seal.ts",
    );
}

pub(super) fn define_session_runtime_binding(module: &mut Module) {
    link(
        module,
        true,
        &[],
        "../../../internal/rust-host/agent-session-runtime-binding.ts",
    );
}

pub(super) fn define_session_runtime_memory(module: &mut Module) {
    ts_link!(module, mixed_export [
        [captureResumedObjective], [commitRuntimeMemory], [loadRuntimeMemory], [renderRuntimeMemory], [type
       PreparedRuntimeMemory]
    ] from "../../../internal/rust-host/agent-session-memory.ts");
}

pub(super) fn define_session_skills(module: &mut Module) {
    ts_link!(module, mixed_export [
        [captureResumedSkillActivations], [prepareSkills]
    ] from "../../../internal/rust-host/agent-session-skills.ts");
}

pub(super) fn define_session_types(module: &mut Module) {
    module.star("../../session-contract.ts");
}

pub(super) fn define_session_validation(module: &mut Module) {
    ts_link!(module, mixed_export [
        [checkSessionSnapshot as validateSessionSnapshot]
    ] from "../../../internal/rust-host/agent-session-options.ts");
}
