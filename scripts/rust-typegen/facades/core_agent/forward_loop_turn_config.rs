use super::super::{Module, Parameter, Signature, Type, applied, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_const_forward, emit_forward};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[ResolvedTurnBounds], [TurnBounds]] from "../types.ts");
    ts_link!(module, type_only [[RunTurnOptions]] from "./types.ts");
    ts_link!(module, mixed [[captureRunImageRetention]] from "../../history/image-retention.ts");
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    emit_table(
        module,
        "hooks",
        false,
        TableForm::Record,
        vec![Capability::Binding("captureRunImageRetention")],
    );
    emit_forward(
        module,
        Forward {
            name: "resolveBounds",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required(
                    "input",
                    Type::Union(vec![applied("Partial", vec![named("TurnBounds")]), named("undefined")]),
                )],
                generic: vec![],
                result: named("ResolvedTurnBounds"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("turnConfig"),
                Slot::Packet(&[Slot::Label("bounds"), Slot::Value("input")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_const_forward(
        module,
        Forward {
            name: "positiveFinite",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("value", named("number")),
                    Parameter::required("name", named("string")),
                ],
                generic: vec![],
                result: named("number"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("turnConfig"),
                Slot::Packet(&[Slot::Label("finite"), Slot::Value("value"), Slot::Value("name")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_const_forward(
        module,
        Forward {
            name: "timerMs",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("value", named("number")),
                    Parameter::required("name", named("string")),
                ],
                generic: vec![],
                result: named("number"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("turnConfig"),
                Slot::Packet(&[Slot::Label("timer"), Slot::Value("value"), Slot::Value("name")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_const_forward(
        module,
        Forward {
            name: "positiveSafeInteger",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("value", named("number")),
                    Parameter::required("name", named("string")),
                ],
                generic: vec![],
                result: named("number"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("turnConfig"),
                Slot::Packet(&[Slot::Label("integer"), Slot::Value("value"), Slot::Value("name")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "snapshotRunTurnOptions",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("options", named("RunTurnOptions"))],
                generic: vec![],
                result: named("RunTurnOptions"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("turnConfig"),
                Slot::Packet(&[Slot::Label("snapshot"), Slot::Value("options")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
}
