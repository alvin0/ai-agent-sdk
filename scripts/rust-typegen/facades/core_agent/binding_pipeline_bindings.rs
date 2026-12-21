use super::super::{Module, Parameter, Signature, Type, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::Generic;

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [[waitForSettlement]] from "../../async/index.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    ts_link!(module, mixed [[renderJsonValue]] from "./definition.ts");
    ts_link!(module, mixed [[publicToolException], [ToolError]] from "./errors.ts");
    ts_link!(module, mixed [[createApprovalRequest]] from "./approval.ts");
    ts_link!(module, mixed [[isJsonValue]] from "../../primitives/index.ts");
    ts_link!(module, mixed [[AGENT_CONTROL_TOOLS]] from "../mode/control-tools.ts");
    ts_link!(module, mixed [[bindChildWaits], [startChildWait]] from "./program-waits.ts");
    ts_link!(module, mixed [[bindNestedToolPort]] from "./nested.ts");
    ts_link!(module, mixed [[positiveSafeInteger], [toolFailure]] from "./pipeline-support.ts");
    ts_link!(module, mixed [[matchesPostToolDecision]] from "./permission.ts");
    ts_link!(module, mixed [[requireToolRuntime], [toolCallback], [toolPolicy]] from "./rust-tool.ts");
    ts_link!(module, mixed [[startToolTimer]] from "./rust-tool-timer.ts");
    ts_link!(module, mixed [[utf16Units]] from "../../primitives/utf16.ts");
    ts_link!(module, mixed [[materializeToolArgument]] from "./argument-input.ts");
    ts_link!(module, mixed [[prepareToolEffects]] from "./preparation-effects.ts");
    emit_table(
        module,
        "pipelineHost",
        false,
        TableForm::Record,
        vec![
            Capability::Binding("prepareToolEffects"),
            Capability::Binding("waitForSettlement"),
            Capability::Binding("publicToolException"),
            Capability::Binding("ToolError"),
            Capability::Binding("createApprovalRequest"),
            Capability::Binding("isJsonValue"),
            Capability::Binding("renderJsonValue"),
            Capability::Binding("bindChildWaits"),
            Capability::Binding("startChildWait"),
            Capability::Binding("bindNestedToolPort"),
            Capability::Property("requestUserInputName", "AGENT_CONTROL_TOOLS", "requestUserInput"),
            Capability::Binding("requireToolRuntime"),
            Capability::Binding("utf16Units"),
            Capability::Binding("materializeToolArgument"),
            Capability::Binding("positiveSafeInteger"),
            Capability::Binding("toolFailure"),
            Capability::Binding("matchesPostToolDecision"),
            Capability::Binding("toolCallback"),
            Capability::Binding("toolPolicy"),
            Capability::Binding("startToolTimer"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "toolPipelineBridge",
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
                Slot::Label("toolPipeline"),
                Slot::Packet(&[Slot::Value("method"), Slot::Rest("args")]),
                Slot::Value("pipelineHost"),
            ],
            result: ResultMode::Return,
        },
    );
}
