use super::super::{Hook, Module, Parameter, Signature, Type, applied, emit_hooks, link, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Member, MemberFormat};

pub(super) fn tool_pipeline_authorization(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    ts_link!(module, mixed [[createApprovalRequest]] from "./approval.ts");
    ts_link!(module, mixed [[ToolError]] from "./errors.ts");
    ts_link!(module, type_only [
        [AuthorizationOutcome], [PreparedToolCall], [PreToolDecision]
    ] from "./pipeline-contract.ts");
    ts_link!(module, mixed [[toolFailure]] from "./pipeline-support.ts");
    ts_link!(module, mixed [[toolCallback]] from "./rust-tool.ts");
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("createApprovalRequest"),
            Hook::Value("ToolError"),
            Hook::Value("toolFailure"),
            Hook::Value("toolCallback"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "approveToolCall",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("prepared", named("PreparedToolCall")),
                    Parameter::required(
                        "decision",
                        applied(
                            "Extract",
                            vec![
                                named("PreToolDecision"),
                                Type::Object(vec![Member {
                                    name: "kind",
                                    optional: false,
                                    format: MemberFormat::Mutable,
                                    ty: crate::render::literal("ask"),
                                    docs: &[],
                                }]),
                            ],
                        ),
                    ),
                ],
                generic: vec![],
                result: applied(
                    "Promise",
                    vec![Type::Union(vec![
                        applied(
                            "Extract",
                            vec![
                                named("AuthorizationOutcome"),
                                Type::Object(vec![Member {
                                    name: "kind",
                                    optional: false,
                                    format: MemberFormat::Mutable,
                                    ty: crate::render::literal("final"),
                                    docs: &[],
                                }]),
                            ],
                        ),
                        named("undefined"),
                    ])],
                ),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("approveToolCall"),
                Slot::Packet(&[Slot::Value("prepared"), Slot::Value("decision")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
}

pub(super) fn tool_pipeline_execution(module: &mut Module) {
    ts_link!(module, type_only [[ToolExecutionResult]] from "./definition.ts");
    ts_link!(module, type_only [[AuthorizedToolCall]] from "./pipeline-contract.ts");
    ts_link!(module, mixed [[toolPipelineBridge]] from "./pipeline-bindings.ts");
    emit_forward(
        module,
        Forward {
            name: "executeToolBody",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("call", named("AuthorizedToolCall")),
                    Parameter::required("signal", named("AbortSignal")),
                ],
                generic: vec![],
                result: applied("Promise", vec![named("ToolExecutionResult")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("toolPipelineBridge"),
            construct: false,
            arguments: &[Slot::Label("executeBody"), Slot::Value("call"), Slot::Value("signal")],
            result: ResultMode::Return,
        },
    );
}

pub(super) fn tool_pipeline(module: &mut Module) {
    link(module, true, &[], "./pipeline-contract.ts");
}
