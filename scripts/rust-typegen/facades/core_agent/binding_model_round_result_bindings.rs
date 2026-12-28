use super::super::{Module, Parameter, Signature, Type, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::Generic;

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [[agentPolicy]] from "../../../internal/rust-host/agent-policy.ts");
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    emit_table(
        module,
        "roundResultHost",
        false,
        TableForm::Factory,
        vec![
            Capability::Binding("agentPolicy"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "roundResultBridge",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("method", named("string")),
                    Parameter::rest("args", Type::Array(Box::new(named("unknown")), false)),
                ],
                generic: vec![Generic {
                    name: "Result",
                    constraint: None,
                    default: None,
                }],
                result: named("Result"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("modelRoundResult"),
                Slot::Packet(&[Slot::Value("method"), Slot::Rest("args")]),
                Slot::Capture("roundResultHost", &[]),
            ],
            result: ResultMode::Return,
        },
    );
}
