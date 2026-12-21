use super::super::{Hook, Module, Parameter, Signature, Type, applied, emit_hooks, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Generic, Item, Member, MemberFormat};

pub(super) fn memory_compaction_prefix(module: &mut Module) {
    ts_link!(module, mixed [[requireRustRuntime]] from "../../internal/rust-runtime/index.ts");
    ts_link!(module, type_only [[HistorySurfaceNode]] from "../history/project.ts");
    ts_link!(module, mixed [[estimateBlockTokens]] from "./token-estimator.ts");
    emit_forward(
        module,
        Forward {
            name: "selectMeasuredCompactablePrefix",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("surface", Type::Array(Box::new(named("HistorySurfaceNode")), true)),
                    Parameter::required("retainTokens", named("number")),
                    Parameter::optional("measured", named("Float64Array")),
                ],
                generic: vec![],
                result: Type::Array(Box::new(named("HistorySurfaceNode")), true),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("compactablePrefix"),
                Slot::Packet(&[
                    Slot::Value("surface"),
                    Slot::Value("retainTokens"),
                    Slot::Value("measured"),
                    Slot::Value("estimateBlockTokens"),
                ]),
            ],
            result: ResultMode::CastResult,
        },
    );
}

pub(super) fn memory_context_optimizer(module: &mut Module) {
    ts_link!(module, mixed [[requireRustRuntime]] from "../../internal/rust-runtime/index.ts");
    ts_link!(module, type_only [[TurnHooks]] from "../loop/event-types.ts");
    ts_link!(module, type_only [[ToolDefinition]] from "../tool/definition.ts");
    ts_link!(module, mixed [[readSpillTool]] from "../tool/output-budget.ts");
    ts_link!(module, mixed [[estimateMessageTokens]] from "./token-estimator.ts");
    ts_link!(module, mixed [[ObservationProjector]] from "./context-observations.ts");
    ts_link!(module, mixed [[MilestoneProjector]] from "../../internal/rust-host/milestones.ts");
    ts_link!(module, mixed [[optimizerConfig]] from "./context-optimizer-support.ts");
    ts_link!(module, type_only [
        [ContextMilestone], [ContextOptimizerOptions], [ContextOptimizationMetrics]
    ] from "./context-optimizer-types.ts");
    ts_link!(module, type_export [
        [ContextMilestone], [ContextOptimizerOptions], [ContextOptimizationMetrics]
    ] from "./context-optimizer-types.ts");
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("readSpillTool"),
            Hook::Value("estimateMessageTokens"),
            Hook::Value("ObservationProjector"),
            Hook::Value("MilestoneProjector"),
            Hook::Value("optimizerConfig"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "createContextOptimizer",
            docs: &["Creates a session-scoped request projection and its retrieval tool."],
            signature: Signature {
                params: vec![Parameter::required("options", named("ContextOptimizerOptions"))],
                generic: vec![],
                result: applied(
                    "Readonly",
                    vec![Type::Object(vec![
                        Member {
                            name: "hooks",
                            optional: false,
                            format: MemberFormat::Mutable,
                            ty: named("TurnHooks"),
                            docs: &[],
                        },
                        Member {
                            name: "retrievalTool",
                            optional: false,
                            format: MemberFormat::Mutable,
                            ty: applied("ToolDefinition", vec![named("unknown")]),
                            docs: &[],
                        },
                        Member {
                            name: "completeMilestone",
                            optional: false,
                            format: MemberFormat::Method,
                            ty: Type::Callback(
                                vec![Argument {
                                    name: "milestone",
                                    optional: false,
                                    rest: false,
                                    ty: named("ContextMilestone"),
                                }],
                                Box::new(named("void")),
                            ),
                            docs: &[],
                        },
                        Member {
                            name: "wrapHooks",
                            optional: false,
                            format: MemberFormat::Method,
                            ty: Type::Callback(
                                vec![Argument {
                                    name: "application",
                                    optional: true,
                                    rest: false,
                                    ty: named("TurnHooks"),
                                }],
                                Box::new(named("TurnHooks")),
                            ),
                            docs: &[],
                        },
                        Member {
                            name: "metrics",
                            optional: false,
                            format: MemberFormat::Method,
                            ty: Type::Callback(vec![], Box::new(named("ContextOptimizationMetrics"))),
                            docs: &[],
                        },
                        Member {
                            name: "dispose",
                            optional: false,
                            format: MemberFormat::Method,
                            ty: Type::Callback(vec![], Box::new(named("void"))),
                            docs: &[],
                        },
                    ])],
                ),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("contextOptimizer"),
                Slot::Packet(&[Slot::Value("options"), Slot::Value("hooks")]),
            ],
            result: ResultMode::Cast(applied("ReturnType", vec![Type::Query("createContextOptimizer")])),
        },
    );
}

pub(super) fn memory_index(module: &mut Module) {
    ts_link!(module, mixed_export [
        [AgentMemory], [resolveMemoryConfig], [type AgentMemoryConfig], [type AgentMemoryConfigInput], [type
       AgentMemoryItem], [type AgentMemoryKind], [type AgentMemorySeed], [type AgentMemorySnapshot]
    ] from "./memory.ts");
    ts_link!(module, mixed_export [
        [COMPACTION_INSTRUCTION], [ContextCompactor], [type CompactionResult], [type ContextCompactorOptions]
    ] from "./compaction.ts");
    ts_link!(module, mixed_export [
        [resolveCompactionConfig], [type AgentCompactionConfig], [type AgentCompactionOptions]
    ] from "./compaction-config.ts");
    ts_link!(module, mixed_export [[estimateContextTokens], [estimateMessageTokens]] from "./token-estimator.ts");
    ts_link!(module, mixed_export [[selectCompactablePrefix]] from "./surface-compaction.ts");
    ts_link!(module, mixed_export [
        [createContextOptimizer], [type ContextOptimizerOptions], [type ContextMilestone], [type
       ContextOptimizationMetrics]
    ] from "./context-optimizer.ts");
}

pub(super) fn memory_memory_capacity(module: &mut Module) {
    struct MemoryLimits;
    impl Declaration for MemoryLimits {
        fn declaration() -> Item {
            Item::Alias {
                exported: true,
                name: "MemoryLimits",
                docs: &[],
                generic: vec![],
                ty: Type::Object(vec![
                    Member {
                        name: "maxItems",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxItemChars",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxStoredChars",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                ]),
            }
        }
    }
    module.item::<MemoryLimits>();
}

pub(super) fn memory_memory_config_policy(module: &mut Module) {
    ts_link!(module, mixed [[runRustPolicy]] from "../../internal/rust-host/policy.ts");
    ts_link!(module, mixed [[requireRustRuntime]] from "../../internal/rust-runtime/index.ts");
    emit_forward(
        module,
        Forward {
            name: "memoryConfigPolicy",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("operation", named("string")),
                    Parameter::required("input", named("unknown")),
                    Parameter::optional(
                        "effect",
                        Type::Callback(
                            vec![
                                Argument {
                                    name: "kind",
                                    optional: false,
                                    rest: false,
                                    ty: named("string"),
                                },
                                Argument {
                                    name: "payload",
                                    optional: false,
                                    rest: false,
                                    ty: named("unknown"),
                                },
                            ],
                            Box::new(named("unknown")),
                        ),
                    ),
                ],
                generic: vec![Generic {
                    name: "T",
                    constraint: None,
                    default: Some(named("null")),
                }],
                result: named("T"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("runRustPolicy"),
            construct: false,
            arguments: &[
                Slot::Capability("requireRustRuntime", "memoryConfigPolicy"),
                Slot::Value("operation"),
                Slot::Value("input"),
                Slot::Value("effect"),
            ],
            result: ResultMode::Return,
        },
    );
}
