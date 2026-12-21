use super::super::{Module, Parameter, Signature, Type, applied, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [[requireRustRuntime]] from "../../internal/rust-runtime/index.ts");
    ts_link!(module, mixed [[createMessage], [type Message]] from "../../message/index.ts");
    ts_link!(module, type_only [[History]] from "../history/history.ts");
    ts_link!(module, type_only [[HistorySurfaceNode]] from "../history/project.ts");
    ts_link!(module, mixed [[retainLatestImagesInMessages]] from "../history/image-retention.ts");
    ts_link!(module, mixed [[selectMeasuredCompactablePrefix]] from "./compaction-prefix.ts");
    emit_forward(
        module,
        Forward {
            name: "compactionModelView",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("history", named("History")),
                    Parameter::required("surface", Type::Array(Box::new(named("HistorySurfaceNode")), true)),
                    Parameter::required("pinned", Type::Array(Box::new(named("Message")), true)),
                ],
                generic: vec![],
                result: Type::Object(vec![
                    Member {
                        name: "pinned",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Array(Box::new(named("Message")), true),
                        docs: &[],
                    },
                    Member {
                        name: "surface",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Array(Box::new(named("HistorySurfaceNode")), true),
                        docs: &[],
                    },
                ]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("surfaceCompaction"),
                Slot::Packet(&[
                    Slot::Label("view"),
                    Slot::Value("history"),
                    Slot::Value("surface"),
                    Slot::Value("pinned"),
                    Slot::Value("retainLatestImagesInMessages"),
                ]),
            ],
            result: ResultMode::Cast(applied("ReturnType", vec![Type::Query("compactionModelView")])),
        },
    );
    emit_forward(
        module,
        Forward {
            name: "selectCompactablePrefix",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("surface", Type::Array(Box::new(named("HistorySurfaceNode")), true)),
                    Parameter::required("retainTokens", named("number")),
                ],
                generic: vec![],
                result: Type::Array(Box::new(named("HistorySurfaceNode")), true),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("selectMeasuredCompactablePrefix"),
            construct: false,
            arguments: &[Slot::Value("surface"), Slot::Value("retainTokens")],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "pruneToolResults",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("history", named("History")),
                    Parameter::required("surface", Type::Array(Box::new(named("HistorySurfaceNode")), true)),
                    Parameter::required("maxChars", named("number")),
                ],
                generic: vec![],
                result: named("number"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
            construct: false,
            arguments: &[
                Slot::Label("surfaceCompaction"),
                Slot::Packet(&[
                    Slot::Label("prune"),
                    Slot::Value("history"),
                    Slot::Value("surface"),
                    Slot::Value("maxChars"),
                    Slot::Value("createMessage"),
                ]),
            ],
            result: ResultMode::CastResult,
        },
    );
}
