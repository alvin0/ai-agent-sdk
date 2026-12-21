use super::super::{Module, Parameter, Signature, Type, named};
use super::capability_tables::{Capability, TableForm, emit as emit_table};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::Generic;

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [[agentPolicy]] from "../../../internal/rust-host/agent-policy.ts");
    ts_link!(module, mixed [[detachedFrozen]] from "../../../primitives/index.ts");
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, mixed [[modelToolSchemas]] from "../../tool/program-exposure.ts");
    ts_link!(module, mixed [[normalizeToolPairing]] from "../../history/normalize.ts");
    ts_link!(module, mixed [[createSpanId]] from "../../trace/trace.ts");
    ts_link!(module, mixed [[messageOf], [now]] from "./common.ts");
    ts_link!(module, mixed [[runOptionalHook]] from "./hooks.ts");
    ts_link!(module, mixed [[hasPendingPrompts], [inspectPendingPrompts]] from "../../hooks/adapters.ts");
    ts_link!(module, mixed [[stepProjectionSources]] from "./step-projection.ts");
    ts_link!(module, mixed [[observeModelRequestBoundary]] from "./model-request-boundary.ts");
    ts_link!(module, mixed [[accountingUsageStop]] from "./usage-stop.ts");
    ts_link!(module, mixed [[recentToolResultIds], [contentTiming], [systemText], [textOf]] from "./content.ts");
    ts_link!(module, mixed [
        [imageRetentionForRun], [retainLatestImagesInMessages]
    ] from "../../history/image-retention.ts");
    emit_table(
        module,
        "roundRequestHost",
        false,
        TableForm::Factory,
        vec![
            Capability::Binding("agentPolicy"),
            Capability::Binding("detachedFrozen"),
            Capability::Binding("modelToolSchemas"),
            Capability::Binding("normalizeToolPairing"),
            Capability::Binding("createSpanId"),
            Capability::Binding("messageOf"),
            Capability::Binding("now"),
            Capability::Binding("runOptionalHook"),
            Capability::Binding("hasPendingPrompts"),
            Capability::Binding("inspectPendingPrompts"),
            Capability::Binding("stepProjectionSources"),
            Capability::Binding("observeModelRequestBoundary"),
            Capability::Binding("accountingUsageStop"),
            Capability::Binding("recentToolResultIds"),
            Capability::Binding("contentTiming"),
            Capability::Binding("systemText"),
            Capability::Binding("textOf"),
            Capability::Binding("imageRetentionForRun"),
            Capability::Binding("retainLatestImagesInMessages"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "roundRequestBridge",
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
                Slot::Label("modelRoundRequest"),
                Slot::Packet(&[Slot::Value("method"), Slot::Rest("args")]),
                Slot::Capture("roundRequestHost", &[]),
            ],
            result: ResultMode::Return,
        },
    );
}
