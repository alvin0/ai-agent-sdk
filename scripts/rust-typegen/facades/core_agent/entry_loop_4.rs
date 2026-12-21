use super::super::{Hook, Module, Parameter, Signature, Type, applied, emit_hooks, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn loop_turn_model_round_result(module: &mut Module) {
    ts_link!(module, type_only [[ModelFailure]] from "../../../errors/index.ts");
    ts_link!(module, type_only [[FinishReason]] from "../../../stream/index.ts");
    ts_link!(module, type_only [[RoundResult]] from "./types.ts");
    ts_link!(module, type_only [[ModelRoundContext], [ModelStreamResult]] from "./model-round-types.ts");
    ts_link!(module, mixed [[roundResultBridge]] from "./model-round-result-bindings.ts");
    emit_forward(
        module,
        Forward {
            name: "resolveFinish",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("providerFinish", named("FinishReason")),
                    Parameter::required(
                        "invalidCall",
                        Type::Union(vec![named("ModelFailure"), named("undefined")]),
                    ),
                    Parameter::required("stripped", named("boolean")),
                ],
                generic: vec![],
                result: named("FinishReason"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("roundResultBridge"),
            construct: false,
            arguments: &[
                Slot::Label("resolve"),
                Slot::Value("providerFinish"),
                Slot::Value("invalidCall"),
                Slot::Value("stripped"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "finishModelRound",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("context", named("ModelRoundContext")),
                    Parameter::required("stream", named("ModelStreamResult")),
                ],
                generic: vec![],
                result: applied("Promise", vec![named("RoundResult")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("roundResultBridge"),
            construct: false,
            arguments: &[Slot::Label("finish"), Slot::Value("context"), Slot::Value("stream")],
            result: ResultMode::Return,
        },
    );
}

pub(super) fn loop_turn_model_round_stream(module: &mut Module) {
    ts_link!(module, type_only [[GenerateOptions]] from "../../../contract/index.ts");
    ts_link!(module, mixed [
        [isDetachedPlainSnapshot], [sealDetachedPlainSnapshot]
    ] from "../../../primitives/snapshot.ts");
    ts_link!(module, mixed [[StreamAbortError]] from "./cancellation.ts");
    ts_link!(module, mixed [[BlockAssembler]] from "../../../stream/index.ts");
    ts_link!(module, mixed [[createRustHost], [runRustTask]] from "../../../internal/rust-host/index.ts");
    ts_link!(module, mixed [[requireRustRuntime]] from "../../../internal/rust-runtime/index.ts");
    ts_link!(module, mixed [[snapshotUnsettledModelCall]] from "../../../runtime/model-call-runtime.ts");
    ts_link!(module, mixed [[positiveFinite], [positiveSafeInteger], [timerMs]] from "./config.ts");
    ts_link!(module, mixed [[serializedBytes], [messageOf]] from "./common.ts");
    ts_link!(module, mixed [[settleModelRead]] from "./model-read-host.ts");
    ts_link!(module, mixed [[createStreamChunkValidator]] from "./validation.ts");
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, type_only [[ModelRoundContext], [ModelStreamResult]] from "./model-round-types.ts");
    emit_hooks(
        module,
        "host",
        &[
            Hook::Value("isDetachedPlainSnapshot"),
            Hook::Value("sealDetachedPlainSnapshot"),
            Hook::Value("StreamAbortError"),
            Hook::Value("BlockAssembler"),
            Hook::Value("createRustHost"),
            Hook::Value("runRustTask"),
            Hook::Value("requireRustRuntime"),
            Hook::Value("snapshotUnsettledModelCall"),
            Hook::Value("positiveFinite"),
            Hook::Value("positiveSafeInteger"),
            Hook::Value("timerMs"),
            Hook::Value("serializedBytes"),
            Hook::Value("messageOf"),
            Hook::Value("createStreamChunkValidator"),
            Hook::Value("settleModelRead"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "streamModelRound",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("context", named("ModelRoundContext")),
                    Parameter::required("requestBase", named("GenerateOptions")),
                ],
                generic: vec![],
                result: applied("Promise", vec![named("ModelStreamResult")]),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("modelRoundStream"),
                Slot::Packet(&[Slot::Value("context"), Slot::Value("requestBase")]),
                Slot::Value("host"),
            ],
            result: ResultMode::Return,
        },
    );
}

pub(super) fn loop_turn_repeat_recovery(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../../mode/glue.ts");
    ts_link!(module, mixed [[detachedFrozen]] from "../../../primitives/index.ts");
    ts_link!(module, type_only [[ToolDefinition], [ToolExecutionResult]] from "../../tool/definition.ts");
    ts_link!(module, type_only [[ToolCatalog]] from "../../tool/registry.ts");
    ts_link!(module, mixed [[repeatKey]] from "./repetition.ts");
    ts_link!(module, type_only [[modelRound]] from "./model-round.ts");
    struct Call;
    impl Declaration for Call {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "Call",
                docs: &[],
                generic: vec![],
                ty: Type::Indexed(
                    Box::new(Type::Indexed(
                        Box::new(applied(
                            "Awaited",
                            vec![applied("ReturnType", vec![Type::Query("modelRound")])],
                        )),
                        Box::new(crate::render::literal("calls")),
                    )),
                    Box::new(named("number")),
                ),
            }
        }
    }
    module.item::<Call>();
    struct Success;
    impl Declaration for Success {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "Success",
                docs: &[],
                generic: vec![],
                ty: Type::Object(vec![
                    Member {
                        name: "callId",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "rawArguments",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "definition",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: Type::Union(vec![named("ToolDefinition"), named("undefined")]),
                        docs: &[],
                    },
                    Member {
                        name: "result",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: applied(
                            "Extract",
                            vec![
                                named("ToolExecutionResult"),
                                Type::Object(vec![Member {
                                    name: "isError",
                                    optional: false,
                                    format: MemberFormat::Readonly,
                                    ty: named("false"),
                                    docs: &[],
                                }]),
                            ],
                        ),
                        docs: &[],
                    },
                ]),
            }
        }
    }
    module.item::<Success>();
    struct RecoveryContext;
    impl Declaration for RecoveryContext {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "RecoveryContext",
                docs: &[],
                generic: vec![],
                ty: Type::Object(vec![
                    Member {
                        name: "successfulCalls",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: applied("Map", vec![named("string"), named("Success")]),
                        docs: &[],
                    },
                    Member {
                        name: "lastRepeat",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Union(vec![
                            Type::Object(vec![
                                Member {
                                    name: "key",
                                    optional: false,
                                    format: MemberFormat::Mutable,
                                    ty: named("string"),
                                    docs: &[],
                                },
                                Member {
                                    name: "count",
                                    optional: false,
                                    format: MemberFormat::Mutable,
                                    ty: named("number"),
                                    docs: &[],
                                },
                                Member {
                                    name: "callId",
                                    optional: false,
                                    format: MemberFormat::Mutable,
                                    ty: named("string"),
                                    docs: &[],
                                },
                                Member {
                                    name: "succeeded",
                                    optional: false,
                                    format: MemberFormat::Mutable,
                                    ty: named("boolean"),
                                    docs: &[],
                                },
                            ]),
                            named("undefined"),
                        ]),
                        docs: &[],
                    },
                    Member {
                        name: "individuallyRepeatedCallIds",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: applied("Set", vec![named("string")]),
                        docs: &[],
                    },
                    Member {
                        name: "recoveredCallIds",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: applied("Set", vec![named("string")]),
                        docs: &[],
                    },
                    Member {
                        name: "tools",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Union(vec![named("ToolCatalog"), named("undefined")]),
                        docs: &[],
                    },
                ]),
            }
        }
    }
    module.item::<RecoveryContext>();
    emit_hooks(
        module,
        "hooks",
        &[Hook::Value("detachedFrozen"), Hook::Value("repeatKey")],
    );
    emit_forward(
        module,
        Forward {
            name: "createRepeatRecovery",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("ctx", named("RecoveryContext"))],
                generic: vec![],
                result: Type::Callback(
                    vec![Argument {
                        name: "call",
                        optional: false,
                        rest: false,
                        ty: named("Call"),
                    }],
                    Box::new(Type::Union(vec![named("ToolExecutionResult"), named("undefined")])),
                ),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("repeatRecovery"),
                Slot::Packet(&[Slot::Value("ctx")]),
                Slot::Value("hooks"),
            ],
            result: ResultMode::Return,
        },
    );
}

