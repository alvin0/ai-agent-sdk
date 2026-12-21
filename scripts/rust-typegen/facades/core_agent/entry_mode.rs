use super::super::{Hook, Module, Parameter, Signature, Type, applied, emit_hooks, named};
use super::shapes::{Endpoint, Forward, ResultMode, Slot, emit_forward};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn mode_run_agent_answer(module: &mut Module) {
    ts_link!(module, mixed [[createMessage], [type Message]] from "../../message/index.ts");
    ts_link!(module, type_only [[TurnOutcome]] from "../loop/event-types.ts");
    ts_link!(module, type_only [[AgentRunEvent], [DeepState], [RunAgentOptions]] from "./run-agent.ts");
    ts_link!(module, mixed [
        [invalidateDraftAfterSteering], [keptAnswerMessage], [restoreKeptAnswer], [soleText]
    ] from "./run-agent-support.ts");
    ts_link!(module, mixed [[matchesAnswerMarker], [stripAnswerMarker]] from "./support/marker-text.ts");
    ts_link!(module, mixed [[agentGlue]] from "./glue.ts");
    struct AnswerEventState;
    impl Declaration for AnswerEventState {
        fn declaration() -> Item {
            Item::Alias {
                exported: true,
                name: "AnswerEventState",
                docs: &[],
                generic: vec![],
                ty: Type::Object(vec![
                    Member {
                        name: "options",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("RunAgentOptions"),
                        docs: &[],
                    },
                    Member {
                        name: "deep",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("boolean"),
                        docs: &[],
                    },
                    Member {
                        name: "deepState",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("DeepState"),
                        docs: &[],
                    },
                    Member {
                        name: "emit",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "event",
                                optional: false,
                                rest: false,
                                ty: named("AgentRunEvent"),
                            }],
                            Box::new(applied("Promise", vec![named("void")])),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "heldEvents",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Array(Box::new(named("AgentRunEvent")), false),
                        docs: &[],
                    },
                    Member {
                        name: "kept",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Union(vec![
                            Type::Object(vec![
                                Member {
                                    name: "from",
                                    optional: false,
                                    format: MemberFormat::Readonly,
                                    ty: Type::Indexed(
                                        Box::new(named("Message")),
                                        Box::new(crate::render::literal("id")),
                                    ),
                                    docs: &[],
                                },
                                Member {
                                    name: "message",
                                    optional: false,
                                    format: MemberFormat::Readonly,
                                    ty: named("Message"),
                                    docs: &[],
                                },
                            ]),
                            named("undefined"),
                        ]),
                        docs: &[],
                    },
                    Member {
                        name: "sanitized",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Union(vec![
                            Type::Object(vec![
                                Member {
                                    name: "from",
                                    optional: false,
                                    format: MemberFormat::Readonly,
                                    ty: Type::Indexed(
                                        Box::new(named("Message")),
                                        Box::new(crate::render::literal("id")),
                                    ),
                                    docs: &[],
                                },
                                Member {
                                    name: "message",
                                    optional: false,
                                    format: MemberFormat::Readonly,
                                    ty: named("Message"),
                                    docs: &[],
                                },
                            ]),
                            named("undefined"),
                        ]),
                        docs: &[],
                    },
                    Member {
                        name: "orphan",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Union(vec![
                            Type::Indexed(Box::new(named("Message")), Box::new(crate::render::literal("id"))),
                            named("undefined"),
                        ]),
                        docs: &[],
                    },
                    Member {
                        name: "keptRestored",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("boolean"),
                        docs: &[],
                    },
                    Member {
                        name: "lastRequestSeq",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("number"),
                        docs: &[],
                    },
                    Member {
                        name: "draftMessageId",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Union(vec![
                            Type::Indexed(Box::new(named("Message")), Box::new(crate::render::literal("id"))),
                            named("undefined"),
                        ]),
                        docs: &[],
                    },
                    Member {
                        name: "keptTextEmitted",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("boolean"),
                        docs: &[],
                    },
                    Member {
                        name: "markerCandidate",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("boolean"),
                        docs: &[],
                    },
                    Member {
                        name: "candidateText",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "candidateBlocks",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: applied("Map", vec![named("number"), named("string")]),
                        docs: &[],
                    },
                    Member {
                        name: "flushHeld",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Callback(vec![], Box::new(applied("Promise", vec![named("void")]))),
                        docs: &[],
                    },
                    Member {
                        name: "dropHeldText",
                        optional: false,
                        format: MemberFormat::Mutable,
                        ty: Type::Callback(vec![], Box::new(applied("Promise", vec![named("void")]))),
                        docs: &[],
                    },
                ]),
            }
        }
    }
    module.item::<AnswerEventState>();
    emit_hooks(
        module,
        "host",
        &[
            Hook::Value("createMessage"),
            Hook::Value("soleText"),
            Hook::Alias("matches", "matchesAnswerMarker"),
            Hook::Alias("strip", "stripAnswerMarker"),
            Hook::Alias("keptMessage", "keptAnswerMessage"),
            Hook::Alias("restore", "restoreKeptAnswer"),
            Hook::Alias("invalidate", "invalidateDraftAfterSteering"),
        ],
    );
    emit_forward(
        module,
        Forward {
            name: "shouldMarkCutAnswer",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("ctx", named("AnswerEventState"))],
                generic: vec![],
                result: named("boolean"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("answerCut"),
                Slot::Packet(&[Slot::Value("ctx")]),
                Slot::Value("host"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "shouldRestoreAnswer",
            docs: &[],
            signature: Signature {
                params: vec![
                    Parameter::required("ctx", named("AnswerEventState")),
                    Parameter::required("terminal", named("TurnOutcome")),
                    Parameter::required(
                        "event",
                        applied(
                            "Extract",
                            vec![
                                named("AgentRunEvent"),
                                Type::Object(vec![Member {
                                    name: "type",
                                    optional: false,
                                    format: MemberFormat::Mutable,
                                    ty: crate::render::literal("turn-end"),
                                    docs: &[],
                                }]),
                            ],
                        ),
                    ),
                    Parameter::required("state", named("DeepState")),
                ],
                generic: vec![],
                result: named("boolean"),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("answerRestore"),
                Slot::Packet(&[
                    Slot::Value("ctx"),
                    Slot::Value("terminal"),
                    Slot::Value("event"),
                    Slot::Value("state"),
                ]),
                Slot::Value("host"),
            ],
            result: ResultMode::Return,
        },
    );
    emit_forward(
        module,
        Forward {
            name: "createAnswerEventHandler",
            docs: &[],
            signature: Signature {
                params: vec![Parameter::required("ctx", named("AnswerEventState"))],
                generic: vec![],
                result: Type::Callback(
                    vec![Argument {
                        name: "event",
                        optional: false,
                        rest: false,
                        ty: named("AgentRunEvent"),
                    }],
                    Box::new(applied("Promise", vec![named("void")])),
                ),
            },
            exported: true,
            asynchronous: false,
            endpoint: Endpoint::Bridge("agentGlue"),
            construct: false,
            arguments: &[
                Slot::Label("answerHandler"),
                Slot::Packet(&[Slot::Value("ctx")]),
                Slot::Value("host"),
            ],
            result: ResultMode::Return,
        },
    );
}

pub(super) fn mode_run_agent_support(module: &mut Module) {
    ts_link!(module, mixed_export [
        [soleText], [isMarkerPrefix], [markerFallbackText], [exactMarkerOutcome], [keptAnswerOutcome],
       [keptAnswerMessage], [latestAssistantEntry], [restoreKeptAnswer], [taskChangedSince],
       [invalidateDraftAfterSteering]
    ] from "./support/marker.ts");
    ts_link!(module, mixed_export [
        [completionTool], [completionFromResult], [parseCompletion], [isAgentCompletionEligible]
    ] from "./support/completion.ts");
    ts_link!(module, mixed_export [
        [CombinedToolCatalog], [combineTools], [shieldControlTools]
    ] from "./support/control-catalog.ts");
    ts_link!(module, mixed_export [
        [validateUserResponse], [parseUserInput], [requestUserInputSchema]
    ] from "./support/user-input-contract.ts");
    ts_link!(module, mixed_export [[modeSystem], [joinSystem]] from "./support/instructions.ts");
    ts_link!(module, mixed_export [
        [record], [requiredString], [positiveFinite], [validateAgentModeValue], [validateAgentMaxTurns]
    ] from "./support/validation.ts");
}

pub(super) fn mode_run_agent(module: &mut Module) {
    ts_link!(module, mixed_export [
        [AGENT_CONTROL_TOOLS], [UNCHANGED_ANSWER_MARKER], [UNVERIFIED_ANSWER_LIMIT], [runAgent], [type AgentMode], [type
       AgentRunEvent], [type AgentRunOutcome], [type BasicAgentOptions], [type CompletionSubmission], [type
       DeepAgentOptions], [type DeepState], [type HumanInLoopAgentOptions], [type RunAgentOptions]
    ] from "./run-agent-contract.ts");
}
