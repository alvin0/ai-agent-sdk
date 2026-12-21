use super::super::{Hook, Module, Parameter, Signature, Type, applied, emit_hooks, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Generic, Item, Member, MemberFormat};

pub(super) fn skill_catalog_discovery(module: &mut Module) {
    ts_link!(module, mixed [[requireRustRuntime]] from "../../internal/rust-runtime/index.ts");
    ts_link!(module, mixed [[agentTask]] from "../../internal/rust-host/agent-task.ts");
    ts_link!(module, mixed [[capabilityIdentityError]] from "../../errors/capability-identity.ts");
    ts_link!(module, mixed [
        [MAX_SKILL_CANDIDATES], [skillSummary], [validateCandidate], [SkillCandidateValidationError], [type
       SkillLookupOptions], [type SkillProviderListOptions]
    ] from "./definition.ts");
    ts_link!(module, mixed [
        [emitSkillCandidateDiagnostic], [type SkillDiagnosticObserver]
    ] from "./catalog-diagnostics.ts");
    ts_link!(module, mixed [[captureSkillCatalogSnapshot]] from "./provider/snapshot.ts");
    ts_link!(module, type_only [[RuntimeSkillLookupOptions], [RuntimeSkillSource]] from "./provider/types.ts");
    ts_link!(module, mixed [[SKILL_PROVIDER_API_VERSION]] from "./provider/config.ts");
    ts_link!(module, type_only [[CatalogEntry]] from "./catalog-entries.ts");
    struct Collection;
    impl Declaration for Collection {
        fn declaration() -> Item {
            Item::Interface {
                exported: false,
                name: "Collection",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "entries",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: applied("Map", vec![named("string"), named("CatalogEntry")]),
                        docs: &[],
                    },
                    Member {
                        name: "maxSkills",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxCatalogBytes",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "strictCandidates",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("boolean"),
                        docs: &[],
                    },
                    Member {
                        name: "onDiagnostic",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Union(vec![named("SkillDiagnosticObserver"), named("undefined")]),
                        docs: &[],
                    },
                    Member {
                        name: "isAllowed",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "id",
                                optional: false,
                                rest: false,
                                ty: named("string"),
                            }],
                            Box::new(named("boolean")),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "legacyOptions",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("SkillProviderListOptions"),
                        docs: &[],
                    },
                    Member {
                        name: "runtimeOptions",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Intersection(vec![
                            named("RuntimeSkillLookupOptions"),
                            Type::Object(vec![Member {
                                name: "allowedSkillIds",
                                optional: true,
                                format: MemberFormat::Readonly,
                                ty: Type::Array(Box::new(named("string")), true),
                                docs: &[],
                            }]),
                        ]),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<Collection>();
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Alias("version", "SKILL_PROVIDER_API_VERSION"),
            Hook::Alias("maxCandidates", "MAX_SKILL_CANDIDATES"),
            Hook::Value("agentTask"),
            Hook::Value("skillSummary"),
            Hook::Value("validateCandidate"),
            Hook::Value("SkillCandidateValidationError"),
            Hook::Value("emitSkillCandidateDiagnostic"),
            Hook::Value("captureSkillCatalogSnapshot"),
            Hook::Value("capabilityIdentityError"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "collectCatalogEntries",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("sources", Type::Array(Box::new(named("RuntimeSkillSource")), true)),
                    Parameter::required("config", Type::Callback(vec![], Box::new(named("Collection")))),
                    Parameter::required(
                        "signal",
                        Type::Indexed(
                            Box::new(named("SkillLookupOptions")),
                            Box::new(crate::render::literal("signal")),
                        ),
                    ),
                    Parameter::required("commit", Type::Callback(vec![], Box::new(named("void")))),
                    Parameter::required(
                        "empty",
                        Type::Union(vec![
                            Type::Callback(vec![], Box::new(named("void"))),
                            named("undefined"),
                        ]),
                    ),
                ],
                generic: vec![],
                result: applied("Promise", vec![named("void")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("skillCatalogDiscovery"),
                Slot::Packet(&[
                    Slot::Value("sources"),
                    Slot::Value("config"),
                    Slot::Value("signal"),
                    Slot::Value("commit"),
                    Slot::Value("empty"),
                    Slot::Value("hooks"),
                ]),
            ],
            result: ResultMode::CastResult,
        },
    );
}

pub(super) fn skill_definition_policy(module: &mut Module) {
    ts_link!(module, mixed [[runRustPolicy]] from "../../internal/rust-host/policy.ts");
    ts_link!(module, mixed [[requireRustRuntime]] from "../../internal/rust-runtime/index.ts");
    emit_forward(
        module,
        Forward {
            name: "skillPolicy",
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
                Slot::Capability("requireRustRuntime", "skillPolicy"),
                Slot::Value("operation"),
                Slot::Value("input"),
                Slot::Value("effect"),
            ],
            result: ResultMode::Return,
        },
    );
}

pub(super) fn skill_validation_export(module: &mut Module) {
    module.module_docs(&["Narrow support surface for capability packages that load external skill data."]);
    ts_link!(module, mixed_export [[validateCandidate], [validateSkillResourcePath]] from "./definition.ts");
}
