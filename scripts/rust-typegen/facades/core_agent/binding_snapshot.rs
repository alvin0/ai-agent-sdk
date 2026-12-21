use super::super::{Module, Parameter, Signature, Type, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Declaration, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [[requireRustRuntime]] from "../../../internal/rust-runtime/index.ts");
    ts_link!(module, mixed [[AgentSdkError]] from "../../../errors/agent-sdk-error.ts");
    ts_link!(module, mixed [[capabilityIdentityError]] from "../../../errors/capability-identity.ts");
    ts_link!(module, mixed [[snapshotJsonValue]] from "../../../primitives/json-snapshot.ts");
    ts_link!(module, mixed [[deepFreeze]] from "../../../primitives/index.ts");
    ts_link!(module, mixed [[objectValue], [ownData]] from "../../../capability/common/data.ts");
    ts_link!(module, mixed [[SKILL_PROVIDER_LIMITS as limits]] from "./config.ts");
    ts_link!(module, type_only [
        [ActivatedSkillSnapshot], [CapturedSkillProviderPlugin], [RuntimeSkillCandidate], [SkillReference]
    ] from "./types.ts");
    ts_link!(module, mixed [
        [emitSkillCandidateDiagnostic], [type SkillDiagnosticObserver]
    ] from "../catalog-diagnostics.ts");
    ts_link!(module, mixed [[markCapturedLocator]] from "../catalog-revision.ts");
    struct CapturedSkillCatalogSnapshot;
    impl Declaration for CapturedSkillCatalogSnapshot {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "CapturedSkillCatalogSnapshot",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "revision",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "candidates",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Array(Box::new(named("RuntimeSkillCandidate")), true),
                        docs: &[],
                    },
                    Member {
                        name: "references",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Array(Box::new(named("SkillReference")), true),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<CapturedSkillCatalogSnapshot>();
    struct SkillCatalogCaptureOptions;
    impl Declaration for SkillCatalogCaptureOptions {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "SkillCatalogCaptureOptions",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "maxSkills",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "maxBytes",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "onDiagnostic",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: named("SkillDiagnosticObserver"),
                        docs: &[],
                    },
                    Member {
                        name: "strictCandidates",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: named("boolean"),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<SkillCatalogCaptureOptions>();
    emit_table(
        module,
        "hooks",
        false,
        TableForm::Record,
        vec![
            Capability::Binding("AgentSdkError"),
            Capability::Binding("capabilityIdentityError"),
            Capability::Binding("snapshotJsonValue"),
            Capability::Binding("deepFreeze"),
            Capability::Binding("objectValue"),
            Capability::Binding("ownData"),
            Capability::Binding("emitSkillCandidateDiagnostic"),
            Capability::Binding("markCapturedLocator"),
            Capability::Record(
                "locatorLimits",
                vec![
                    Capability::Property("maxObjectFields", "limits", "locatorFields"),
                    Capability::Property("maxArrayItems", "limits", "locatorArrayItems"),
                    Capability::Property("maxDepth", "limits", "locatorDepth"),
                    Capability::Property("maxNodes", "limits", "locatorNodes"),
                    Capability::Property("maxKeyBytes", "limits", "locatorKeyBytes"),
                    Capability::Property("maxBytes", "limits", "locatorBytes"),
                ],
            ),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "captureSkillCatalogSnapshot",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("provider", named("CapturedSkillProviderPlugin")),
                    Parameter::required("value", named("unknown")),
                    Parameter::required("options", named("SkillCatalogCaptureOptions")),
                ],
                generic: vec![],
                result: named("CapturedSkillCatalogSnapshot"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("skillProviderSnapshot"),
                Slot::Packet(&[
                    Slot::Label("catalog"),
                    Slot::Value("hooks"),
                    Slot::Value("provider"),
                    Slot::Value("value"),
                    Slot::Value("options"),
                ]),
            ],
            result: ResultMode::CastResult,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "captureSkillReference",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("value", named("unknown"))],
                generic: vec![],
                result: named("ActivatedSkillSnapshot"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("skillProviderSnapshot"),
                Slot::Packet(&[
                    Slot::Label("reference"),
                    Slot::Value("hooks"),
                    Slot::Value("undefined"),
                    Slot::Value("value"),
                ]),
            ],
            result: ResultMode::CastResult,
        },
    );
}
