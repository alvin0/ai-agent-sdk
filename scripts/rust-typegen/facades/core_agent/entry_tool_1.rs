use super::super::{Hook, Module, Parameter, Signature, Type, applied, emit_hooks, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Generic, Item, Member, MemberFormat};

pub(super) fn tool_action_fusion(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    ts_link!(module, type_only [[JsonValue]] from "../../primitives/index.ts");
    ts_link!(module, mixed [[defineTool], [type ToolDefinition]] from "./definition.ts");
    ts_link!(module, mixed [[nestedToolPort], [type ExperimentalProgramGrant]] from "./nested.ts");
    ts_link!(module, mixed [[ToolError]] from "./errors.ts");
    struct ActionFusionStep;
    impl Declaration for ActionFusionStep {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "ActionFusionStep",
                docs: &["A host-selected pipeline step. No model-generated commands are inferred."],
                generic: vec![Generic {
                    name: "Args",
                    constraint: None,
                    default: None,
                }],
                bases: vec![],
                members: vec![
                    Member {
                        name: "tool",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "arguments",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Callback(
                            vec![
                                Argument {
                                    name: "args",
                                    optional: false,
                                    rest: false,
                                    ty: named("Args"),
                                },
                                Argument {
                                    name: "previous",
                                    optional: false,
                                    rest: false,
                                    ty: Type::Array(Box::new(named("JsonValue")), true),
                                },
                            ],
                            Box::new(named("JsonValue")),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "accept",
                        optional: true,
                        format: MemberFormat::Readonly,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "value",
                                optional: false,
                                rest: false,
                                ty: named("JsonValue"),
                            }],
                            Box::new(named("boolean")),
                        ),
                        docs: &[
                            "A successful tool can still report a failed build in its value. Stop here when false.",
                        ],
                    },
                ],
            }
        }
    }
    module.item::<ActionFusionStep>();
    emit_forward(
        module,
        Forward {
            name: "defineActionFusion",
            docs: &[
                "Create an exclusive fused tool and the scheduler grant it needs.",
                "Register both the returned tool and its children; mount grant in experimentalPrograms.",
                "Every child uses the normal policy, approval, budget, checkpoint and cancellation path.",
                "Completed steps are not rolled back or automatically retried after a later failure.",
            ],
            signature: Signature {
                params: vec![Parameter::required(
                    "options",
                    Type::Object(vec![
                        Member {
                            name: "name",
                            optional: false,
                            format: MemberFormat::Readonly,
                            ty: named("string"),
                            docs: &[],
                        },
                        Member {
                            name: "description",
                            optional: false,
                            format: MemberFormat::Readonly,
                            ty: named("string"),
                            docs: &[],
                        },
                        Member {
                            name: "parameters",
                            optional: false,
                            format: MemberFormat::Readonly,
                            ty: Type::Indexed(
                                Box::new(applied("ToolDefinition", vec![named("Args")])),
                                Box::new(crate::render::literal("parameters")),
                            ),
                            docs: &[],
                        },
                        Member {
                            name: "parse",
                            optional: true,
                            format: MemberFormat::Readonly,
                            ty: Type::Indexed(
                                Box::new(applied("ToolDefinition", vec![named("Args")])),
                                Box::new(crate::render::literal("parse")),
                            ),
                            docs: &[],
                        },
                        Member {
                            name: "steps",
                            optional: false,
                            format: MemberFormat::Readonly,
                            ty: Type::Array(Box::new(applied("ActionFusionStep", vec![named("Args")])), true),
                            docs: &[],
                        },
                    ]),
                )],
                generic: vec![Generic {
                    name: "Args",
                    constraint: None,
                    default: None,
                }],
                result: Type::Object(vec![
                    Member {
                        name: "tool",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: applied("ToolDefinition", vec![named("Args")]),
                        docs: &[],
                    },
                    Member {
                        name: "grant",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("ExperimentalProgramGrant"),
                        docs: &[],
                    },
                ]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("actionFusion"),
                Slot::Packet(&[Slot::Value("options")]),
                Slot::Record(&["defineTool", "nestedToolPort", "ToolError"]),
            ],
            result: ResultMode::Return,
        },
    );
}

pub(super) fn tool_capture(module: &mut Module) {
    ts_link!(module, mixed [[admitTool]] from "../../internal/rust-host/tool-admission.ts");
    ts_link!(module, mixed [[isGeneratedControl], [markControl]] from "./generated-control.ts");
    ts_link!(module, mixed [[AgentSdkError]] from "../../errors/agent-sdk-error.ts");
    ts_link!(module, mixed [[bindToolMethod], [captured]] from "./callback-binding.ts");
    ts_link!(module, mixed [[snapshotToolSchema]] from "./schema-snapshot.ts");
    ts_link!(module, type_only [[ToolDefinition]] from "./definition.ts");
    ts_link!(module, mixed [[markCapturedOutputSchema]] from "./output-schema-tree.ts");
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    emit_hooks(
        module,
        "host",
        &[
            Hook::Value("AgentSdkError"),
            Hook::Value("snapshotToolSchema"),
            Hook::Value("bindToolMethod"),
            Hook::Value("captured"),
            Hook::Value("isGeneratedControl"),
            Hook::Value("markControl"),
            Hook::Value("markCapturedOutputSchema"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "captureToolDefinition",
            docs: &["Capture one stable tool generation while preserving the caller object's receiver."],
            signature: Signature {
                params: vec![Parameter::required(
                    "input",
                    applied("ToolDefinition", vec![named("Args")]),
                )],
                generic: vec![Generic {
                    name: "Args",
                    constraint: None,
                    default: None,
                }],
                result: applied("ToolDefinition", vec![named("Args")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("admitTool"),
            construct: false,
            arguments: &[Slot::Value("input")],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "captureToolDefinitions",
            docs: &["Capture a dense bounded tool list atomically."],
            signature: Signature {
                params: vec![Parameter::required("value", named("unknown"))],
                generic: vec![],
                result: Type::Array(Box::new(named("ToolDefinition")), true),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("toolCaptureList"),
                Slot::Packet(&[
                    Slot::Value("value"),
                ]),
                Slot::Value("host"),
            ],
            result: ResultMode::Return,
        },
    );
}

pub(super) fn tool_index(module: &mut Module) {
    module.module_docs(&["The tool layer: what a tool is, where tools live, and how failures are classed."]);
    ts_link!(module, mixed_export [
        [defineTool], [executionModeOf], [renderJsonValue], [type ToolCallPosition], [type ToolDefinition], [type
       ToolExecutionMode], [type ToolExecutionResult], [type ToolFailure], [type ToolRunContext], [type ToolSuccess]
    ] from "./definition.ts");
    ts_link!(module, mixed_export [
        [TOOL_ERROR_CODES], [ToolError], [renderToolError], [toolErrorDisposition], [type ToolErrorModelInput], [type
       ToolErrorRendering], [type ToolErrorDisposition]
    ] from "./errors.ts");
    ts_link!(module, mixed_export [
        [REGISTRY_ERROR_CODES as TOOL_REGISTRY_ERROR_CODES], [ToolRegistry], [type ToolCatalog], [type ToolFilter]
    ] from "./registry.ts");
    ts_link!(module, mixed_export [
        [createApprovalBroker], [createApprovalRequest], [fixedApprovalBroker], [type ApprovalBroker], [type
       ApprovalDecision], [type ApprovalRequest], [type InteractiveApprovalBroker], [type
       InteractiveApprovalBrokerOptions]
    ] from "./approval.ts");
    ts_link!(module, mixed_export [
        [authorizeToolCall], [dispatchAuthorizedToolCall], [dispatchToolCall], [finalizeToolCall], [prepareToolCall],
       [toolFailure], [type AuthorizationOutcome], [type AuthorizedToolCall], [type DispatchToolCallOptions], [type
       PostToolDecision], [type PreToolDecision], [type ToolCallContext], [type ToolCallRequest], [type
       ToolInterceptor], [type PreparedToolCall]
    ] from "./pipeline-contract.ts");
    ts_link!(module, mixed_export [
        [createMemorySpillStore], [estimateTextBlockTokens], [estimateTextTokens], [previewForSpill], [readSpillTool],
       [truncateMiddleToTokens], [SPILL_TOOL_NAME], [type MemorySpillStoreLimits], [type SpillRecord], [type
       SpillSlice], [type SpillStore], [type ToolOutputOverflowPolicy], [type TruncatedText]
    ] from "./output-budget.ts");
    ts_link!(module, mixed_export [[defineToolFromSchema], [type RuntimeSchema]] from "./schema.ts");
    ts_link!(module, mixed_export [
        [validateJsonFileContent], [type JsonWriteGuardOptions]
    ] from "./json-write-guard.ts");
    ts_link!(module, mixed_export [
        [createToolExecutionInterceptor], [localToolExecutionBackend], [type ToolExecutionBackend], [type
       ToolExecutionCapabilities], [type ToolExecutionRequest], [type ToolExecutionStore], [type ToolOperation], [type
       ToolOperationClaim]
    ] from "./execution.ts");
    ts_link!(module, mixed_export [[withApprovalPersistence], [type ApprovalStateStore]] from "./approval.ts");
    ts_link!(module, mixed_export [[defineActionFusion], [type ActionFusionStep]] from "./action-fusion.ts");
    ts_link!(module, mixed_export [
        [createModelEvidenceReducer], [reduceEvidence], [diagnosticLineNumbers], [type EvidenceReducer], [type
       EvidenceLine], [type EvidenceReductionInput], [type EvidenceReductionResult]
    ] from "./evidence-reducer.ts");
    ts_link!(module, mixed_export [
        [nestedToolPort as experimentalNestedToolPort], [NESTED_TOOL_ERROR_CODES as
       EXPERIMENTAL_NESTED_TOOL_ERROR_CODES], [type ExperimentalProgramGrant], [type NestedToolPort as
       ExperimentalNestedToolPort], [type NestedToolResult as ExperimentalNestedToolResult], [type NestedToolDescriptor
       as ExperimentalNestedToolDescriptor], [type NestedCallOptions as ExperimentalNestedCallOptions], [type
       NestedLoadResult as ExperimentalNestedLoadResult]
    ] from "./nested.ts");
}

pub(super) fn tool_json_error_offset(module: &mut Module) {
    ts_link!(module, mixed [[utf16Units]] from "../../primitives/utf16.ts");
    ts_link!(module, mixed [[requireToolRuntime]] from "./rust-tool.ts");
    emit_forward(
        module,
        Forward {
            name: "jsonErrorOffset",
            docs: &["Locate the first syntax failure in text already rejected by JSON.parse."],
            signature: Signature {
                params: vec![Parameter::required("text", named("string"))],
                generic: vec![],
                result: named("number"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Runtime("requireToolRuntime", "toolJsonErrorOffset"),
            construct: false,
            arguments: &[Slot::Capture("utf16Units", &["text"])],
            result: ResultMode::Return,
        },
    );
}

pub(super) fn tool_output_budget(module: &mut Module) {
    module.module_docs(&[
        "How much of a tool's output the model is allowed to read.",
        "",
        "A tool result enters the model's context unchanged, so one `cat` of a",
        "generated bundle can spend a context window that the turn then has no way to",
        "recover — the provider rejects the next request, and everything already paid",
        "for is lost. Both reference harnesses stop this at the RESULT boundary rather",
        "than waiting for the request to be assembled, and they differ only in where",
        "the removed text goes:",
        "",
        "- **Codex** truncates the middle to a token budget and tells the model how",
        "  much was dropped (`truncate_middle_with_token_budget`). Cheap and needs no",
        "  storage; the model recovers by re-running a narrower command.",
        "- **The DeepSeek harness** spills the full text to a store, and hands the",
        "  model a bounded preview plus a locator to read or search (`dsh-spill`).",
        "  Nothing is lost, but it needs somewhere to put the text.",
        "",
        "Both are offered here. `auto` — the default — takes the second when a store",
        "is mounted and the first when none is, so the cheap path works everywhere and",
        "the lossless one turns itself on the moment it can.",
        "",
        "@module ai-agent-sdk/agent/tool/output-budget",
    ]);
    ts_link!(module, type_export [
        [ToolOutputOverflowPolicy], [SpillRecord], [SpillSlice], [SpillStore], [MemorySpillStoreLimits]
    ] from "./output-budget/types.ts");
    ts_link!(module, mixed_export [[createMemorySpillStore]] from "./output-budget/memory-store.ts");
    ts_link!(module, type_export [[TruncatedText]] from "./output-budget/token-budget.ts");
    ts_link!(module, mixed_export [
        [estimateTextTokens], [estimateTextBlockTokens], [truncateMiddleToTokens], [previewForSpill]
    ] from "./output-budget/token-budget.ts");
    ts_link!(module, mixed_export [[SPILL_TOOL_NAME], [readSpillTool]] from "./output-budget/read-tool.ts");
}

