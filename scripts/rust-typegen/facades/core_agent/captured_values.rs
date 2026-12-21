use crate::render::Syntax;

use super::super::{DefaultValue, Module, Parameter, Signature, Type, applied, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, capture_intrinsics, emit_forward};

pub(super) fn compaction(module: &mut Module) {
    ts_link!(module, mixed [[requireRustRuntime]] from "../../internal/rust-runtime/index.ts");
    ts_link!(module, type_only [[AgentCompactionConfig], [AgentCompactionOptions]] from "./compaction-config.ts");
    capture_intrinsics(
        module,
        "intrinsics",
        &[
            ("number", "Number", None),
            ("descriptor", "Reflect", Some("getOwnPropertyDescriptor")),
            ("isFinite", "Number", Some("isFinite")),
            ("isSafeInteger", "Number", Some("isSafeInteger")),
        ],
    );
    let input = || {
        Parameter::required(
            "input",
            Type::Union(vec![named("AgentCompactionOptions"), named("undefined")]),
        )
    };
    for (name, params, packet) in [
        (
            "rustCompactionConfig",
            vec![input()],
            &[
                Slot::Label("compactionConfig"),
                Slot::Packet(&[Slot::Value("input"), Slot::Value("intrinsics")]),
            ][..],
        ),
        (
            "captureCompactionConfig",
            vec![
                input(),
                Parameter::required("captured", applied("WeakSet", vec![named("AgentCompactionConfig")])),
            ],
            &[
                Slot::Label("compactionConfig"),
                Slot::Packet(&[Slot::Value("input"), Slot::Value("intrinsics"), Slot::Value("captured")]),
            ][..],
        ),
    ] {
        emit_forward(
            module,
            Forward {
                name,
                docs: &[],
                signature: Signature::new(params, named("AgentCompactionConfig")),
                exported: true,
                asynchronous: false,
                endpoint: Endpoint::Runtime("requireRustRuntime", "coreJsGlue"),
                arguments: packet,
                result: ResultMode::CastResult,
                construct: false,
            },
        );
    }
}

pub(super) fn spill_store(module: &mut Module) {
    ts_link!(module, mixed [[utf16Units]] from "../../../primitives/utf16.ts");
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, mixed [[requireToolRuntime]] from "../rust-tool.ts");
    ts_link!(module, type_only [[SpillStore], [MemorySpillStoreLimits]] from "./types.ts");
    let text = || Parameter::required("text", named("string"));
    emit_forward(
        module,
        Forward {
            name: "characters",
            docs: &[],
            signature: Signature::new(vec![text()], named("number")),
            exported: false,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireToolRuntime", "toolSpillCharacters"),
            arguments: &[Slot::Capture("utf16Units", &["text"])],
            result: ResultMode::Return,
            construct: false,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "window",
            docs: &[],
            signature: Signature::new(
                vec![
                    text(),
                    Parameter::required("count", named("number")),
                    Parameter::required(
                        "range",
                        Type::Syntax(Syntax::Tuple(vec![named("number"), named("number")], false)),
                    ),
                ],
                named("Float64Array"),
            ),
            exported: false,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireToolRuntime", "toolSpillWindow"),
            arguments: &[
                Slot::Capture("utf16Units", &["text"]),
                Slot::Value("count"),
                Slot::Float64ArrayFrom("range"),
            ],
            result: ResultMode::Return,
            construct: false,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "createMemorySpillStore",
            docs: &["A process-local spill store for universal runtimes."],
            signature: Signature::new(
                vec![Parameter::defaulted(
                    "limits",
                    named("MemorySpillStoreLimits"),
                    DefaultValue::EmptyObject,
                )],
                named("SpillStore"),
            ),
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            arguments: &[
                Slot::Label("memorySpillStore"),
                Slot::Packet(&[Slot::Value("limits")]),
                Slot::Record(&["characters", "window"]),
            ],
            result: ResultMode::Return,
            construct: false,
        },
    );
}
