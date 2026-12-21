use super::super::{Docs, Module, Parameter, Type, applied, named};
use super::delegate_shape::{Delegate, DelegatedClass, Factory};
use crate::render::{Declaration, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[CallConfig], [ModelToolSchema]] from "../../contract/index.ts");
    ts_link!(module, mixed [
        [createCompactionHost], [type CompactionHost]
    ] from "../../internal/rust-host/compaction-host.ts");
    ts_link!(module, type_only [[Message]] from "../../message/index.ts");
    ts_link!(module, type_only [[ModelRegistry]] from "../../runtime/index.ts");
    ts_link!(module, type_only [[TokenUsage]] from "../../stream/index.ts");
    ts_link!(module, type_only [[RunReport]] from "../accounting/delivery-types.ts");
    ts_link!(module, type_only [[History]] from "../history/history.ts");
    ts_link!(module, type_only [[LifecycleScope]] from "../../internal/rust-host/agent-hook-registry.ts");
    ts_link!(module, type_only [
        [BeforeStepContext], [CompactionBackoffReason], [CompactionTrigger], [RequestErrorContext]
    ] from "../loop/event-types.ts");
    ts_link!(module, type_only [[AgentCompactionConfig]] from "./compaction-config.ts");
    ts_link!(module, mixed_export [[COMPACTION_INSTRUCTION]] from "./compaction-content.ts");
    struct CompactionResult;
    impl Declaration for CompactionResult {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "CompactionResult",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "compactionId",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "trigger",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("CompactionTrigger"),
                        docs: &[],
                    },
                    Member {
                        name: "summary",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "shadowedSeqs",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Array(Box::new(named("number")), true),
                        docs: &[],
                    },
                    Member {
                        name: "estimatedTokensBefore",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "estimatedTokensAfter",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "thresholdTokens",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "estimatedNonCompactableTokens",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "backoffReason",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: named("CompactionBackoffReason"),
                        docs: &[],
                    },
                    Member {
                        name: "cooldownSteps",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "provider",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "model",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "usage",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: named("TokenUsage"),
                        docs: &[],
                    },
                    Member {
                        name: "status",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: crate::render::literal("completed"),
                        docs: &["Additive runtime projection; absent on the preserved low-level compactor path."],
                    },
                    Member {
                        name: "report",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: named("RunReport"),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<CompactionResult>();
    struct ContextCompactorOptions;
    impl Declaration for ContextCompactorOptions {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "ContextCompactorOptions",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "lifecycle",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: Type::Callback(
                            vec![],
                            Box::new(Type::Union(vec![named("LifecycleScope"), named("undefined")])),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "registry",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("ModelRegistry"),
                        docs: &[],
                    },
                    Member {
                        name: "config",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Callback(vec![], Box::new(named("CallConfig"))),
                        docs: &[
                            "The call configuration in force RIGHT NOW, not when the compactor was built.",
                            "",
                            "A supplier rather than a value because a run may target a different model",
                            "than the session it belongs to: the context window a checkpoint is budgeted",
                            "against, and the model a summary is written by, both have to follow that",
                            "override or compaction would reason about a window nobody is calling.",
                        ],
                    },
                    Member {
                        name: "history",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Callback(vec![], Box::new(named("History"))),
                        docs: &[],
                    },
                    Member {
                        name: "system",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Callback(vec![], Box::new(named("string"))),
                        docs: &[],
                    },
                    Member {
                        name: "pinnedMessages",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: Type::Callback(vec![], Box::new(Type::Array(Box::new(named("Message")), true))),
                        docs: &[],
                    },
                    Member {
                        name: "tools",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Callback(vec![], Box::new(Type::Array(Box::new(named("ModelToolSchema")), true))),
                        docs: &[],
                    },
                    Member {
                        name: "policy",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("AgentCompactionConfig"),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<ContextCompactorOptions>();

    DelegatedClass {
        name: "ContextCompactor",
        type_parameter: None,
        implements: None,
        comments: &[],
        fields: vec![],
        binding: "host",
        binding_type: named("CompactionHost"),
        factory: Factory::FunctionWithOwnedParameter("createCompactionHost", "input"),
        initializer: vec![Parameter::required("input", named("ContextCompactorOptions"))],
        restore: None,
        delegates: vec![
            (
                "beforeStep",
                action(
                    Parameter::required("context", named("BeforeStepContext")),
                    named("void"),
                    &["Fail-open pressure maintenance for a pre-step hook."],
                ),
            ),
            (
                "onRequestError",
                action(
                    Parameter::required("context", named("RequestErrorContext")),
                    Type::Union(vec![crate::render::literal("retry"), named("undefined")]),
                    &["Compact and retry only when a provider confirmed context overflow."],
                ),
            ),
            (
                "compactNow",
                action(
                    Parameter::optional("signal", named("AbortSignal")),
                    Type::Union(vec![named("CompactionResult"), named("null")]),
                    &["Explicit idle-session checkpoint even below automatic pressure."],
                ),
            ),
        ],
    }
    .emit(module);
}

fn action(param: Parameter, result: Type, comments: Docs) -> Delegate {
    Delegate::Method {
        params: vec![param],
        result: Some(applied("Promise", vec![result])),
        returns: true,
        comments,
        trailing_default: None,
    }
}
