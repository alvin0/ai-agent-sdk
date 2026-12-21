use super::super::{Module, Parameter, Signature, Type, applied, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Declaration, Item, Member, MemberFormat};

pub(super) fn history_index(module: &mut Module) {
    ts_link!(module, mixed_export [
        [History], [type HistoryEntry], [type HistoryEvent], [type HistoryLimits], [type HistorySnapshot], [type
       SurfaceOp]
    ] from "./history.ts");
    ts_link!(module, mixed_export [[normalizeToolPairing]] from "./normalize.ts");
    ts_link!(module, mixed_export [
        [projectHistorySurface], [projectMessages], [type HistorySurfaceNode]
    ] from "./project.ts");
    ts_link!(module, mixed_export [
        [DEFAULT_IMAGE_RETENTION_PLACEHOLDER], [MAX_IMAGE_RETENTION_KEEP_LATEST],
       [MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS], [type ImageRetentionInfo], [type ImageRetentionMetrics], [type
       ImageRetentionOptions], [type ImageRetentionPlaceholder], [type ImageRetentionPlaceholderFactory], [type
       ImageRetentionSnapshot]
    ] from "./image-retention.ts");
}

pub(super) fn history_normalize_metadata(module: &mut Module) {
    ts_link!(module, mixed [[requireRustRuntime]] from "../../internal/rust-runtime/index.ts");
    ts_link!(module, type_only [[Message]] from "../../message/index.ts");
    emit_forward(
        module,
        Forward {
            name: "encodeToolPairing",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required(
                    "messages",
                    Type::Array(Box::new(named("Message")), true),
                )],
                generic: vec![],
                result: Type::Array(Box::new(named("number")), true),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("encodeToolPairing"),
                Slot::Packet(&[Slot::Value("messages")]),
            ],
            result: ResultMode::CastResult,
        },
    );
}

pub(super) fn history_normalize(module: &mut Module) {
    ts_link!(module, mixed [[freezeMessage], [type Message]] from "../../message/index.ts");
    ts_link!(module, mixed [[requireRustRuntime]] from "../../internal/rust-runtime/index.ts");
    ts_link!(module, mixed [[isStoredHistoryMessages]] from "./project.ts");
    emit_forward(
        module,
        Forward {
            name: "normalizeToolPairing",
            docs: &["Repair provider-invalid tool pairing without mutating persisted history."],
            signature: Signature {
                params: vec![Parameter::required(
                    "messages",
                    Type::Array(Box::new(named("Message")), true),
                )],
                generic: vec![],
                result: Type::Array(Box::new(named("Message")), true),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("normalizeToolPairing"),
                Slot::Packet(&[
                    Slot::Value("messages"),
                    Slot::Capture("isStoredHistoryMessages", &["messages"]),
                    Slot::Value("freezeMessage"),
                ]),
            ],
            result: ResultMode::CastResult,
        },
    );
}

pub(super) fn history_validation_events(module: &mut Module) {
    ts_link!(module, mixed [[requireRustRuntime]] from "../../internal/rust-runtime/index.ts");
    ts_link!(module, type_only [[HistoryEvent]] from "./types.ts");
    ts_link!(module, type_only [[HistoryMetadataValidator]] from "./event-metadata.ts");
    ts_link!(module, type_only [[SnapshotValidationState]] from "./validation-primitives.ts");
    ts_link!(module, mixed [[usesNativeHistoryClone]] from "./journal-indexes.ts");
    emit_forward(
        module,
        Forward {
            name: "validateHistoryEvent",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("event", named("HistoryEvent")),
                    Parameter::required("seq", named("number")),
                    Parameter::required("state", named("SnapshotValidationState")),
                    Parameter::required("_metadata", named("HistoryMetadataValidator")),
                ],
                generic: vec![],
                result: named("void"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("historyValidation"),
                Slot::Packet(&[
                    Slot::Label("event"),
                    Slot::Value("event"),
                    Slot::Value("seq"),
                    Slot::Value("state"),
                    Slot::Capture("usesNativeHistoryClone", &[]),
                ]),
            ],
            result: ResultMode::Ignore,
        },
    );
}

pub(super) fn history_validation_primitives(module: &mut Module) {
    ts_link!(module, type_only [[HistoryAdmissionIndex]] from "./validation-index.ts");
    struct ContentValidationState;
    impl Declaration for ContentValidationState {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "ContentValidationState",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "messageIds",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: applied("Set", vec![named("string")]),
                        docs: &[],
                    },
                    Member {
                        name: "toolCallIds",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: applied("Set", vec![named("string")]),
                        docs: &[],
                    },
                    Member {
                        name: "nativeToolIds",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: applied("Set", vec![named("string")]),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<ContentValidationState>();
    struct SnapshotValidationState;
    impl Declaration for SnapshotValidationState {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "SnapshotValidationState",
                docs: &[],
                generic: vec![],
                bases: vec![named("ContentValidationState")],
                members: vec![
                    Member {
                        name: "toolCallEventIds",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: applied("Set", vec![named("string")]),
                        docs: &[],
                    },
                    Member {
                        name: "index",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("HistoryAdmissionIndex"),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<SnapshotValidationState>();
}
