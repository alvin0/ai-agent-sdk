use super::super::{Hook, Module, Parameter, Signature, Type, applied, emit_hooks, named};
use super::receiver_shape::{
    HookSource, PacketParameter, ReceiverClass, ReceiverDispatch, ReceiverField, ReceiverMethod,
};
use crate::render::{Argument, Declaration, Item, Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, mixed [[agentGlue]] from "../mode/glue.ts");
    ts_link!(module, mixed [[agentPolicy]] from "../../internal/rust-host/agent-policy.ts");
    ts_link!(module, mixed [[managedTask]] from "./managed-task-host.ts");
    ts_link!(module, mixed [[teamInternals], [applyManagedState]] from "./team-internal.ts");
    ts_link!(module, mixed [[recordTeamTimeline]] from "./team-observation-internal.ts");
    ts_link!(module, mixed [[createUserMessage]] from "../../message/index.ts");
    ts_link!(module, mixed [[managedTeamNoticeRequest]] from "../history/input-work.ts");
    ts_link!(module, mixed [[recordEvidence]] from "./managed-outcomes.ts");
    ts_link!(module, type_only [[AgentResponse], [AgentSession]] from "../define/session.ts");
    ts_link!(module, type_only [[AgentTeam]] from "./team.ts");
    ts_link!(module, type_only [[BatchCoverage]] from "./managed-batch-coverage.ts");
    ts_link!(module, type_only [[ManagedAgentTeamOptions], [WorkerRuntime]] from "./managed-types.ts");
    struct SettlementHost;
    impl Declaration for SettlementHost {
        fn declaration() -> Item {
            Item::Interface {
                exported: false,
                name: "SettlementHost",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    Member {
                        name: "options",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("ManagedAgentTeamOptions"),
                        docs: &[],
                    },
                    Member {
                        name: "team",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("AgentTeam"),
                        docs: &[],
                    },
                    Member {
                        name: "leadName",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("string"),
                        docs: &[],
                    },
                    Member {
                        name: "signal",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: named("AbortSignal"),
                        docs: &[],
                    },
                    Member {
                        name: "workers",
                        optional: false,
                        format: MemberFormat::Readonly,
                        ty: applied("ReadonlyMap", vec![named("string"), named("WorkerRuntime")]),
                        docs: &[],
                    },
                    Member {
                        name: "lead",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(vec![], Box::new(named("AgentSession"))),
                        docs: &[],
                    },
                    Member {
                        name: "joining",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(vec![], Box::new(named("boolean"))),
                        docs: &[],
                    },
                    Member {
                        name: "invocationSignal",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![],
                            Box::new(Type::Union(vec![named("AbortSignal"), named("undefined")])),
                        ),
                        docs: &[],
                    },
                    Member {
                        name: "releaseDependents",
                        optional: false,
                        format: MemberFormat::Method,
                        ty: Type::Callback(
                            vec![Argument {
                                name: "runtime",
                                optional: false,
                                rest: false,
                                ty: named("WorkerRuntime"),
                            }],
                            Box::new(applied("Promise", vec![named("void")])),
                        ),
                        docs: &[],
                    },
                ],
            }
        }
    }
    module.item::<SettlementHost>();
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("agentPolicy"),
            Hook::Value("managedTask"),
            Hook::Value("teamInternals"),
            Hook::Value("applyManagedState"),
            Hook::Value("recordTeamTimeline"),
            Hook::Value("createUserMessage"),
            Hook::Value("managedTeamNoticeRequest"),
            Hook::Value("recordEvidence"),
        ],
    );
    ReceiverClass {
        name: "ManagedSettlements",
        comments: &[],
        implements: None,
        fields: vec![
            ReceiverField {
                name: "latestResponse",
                ty: Type::Union(vec![named("AgentResponse"), named("undefined")]),
                private: false,
                readonly: false,
                optional: false,
            },
            ReceiverField {
                name: "leadFailure",
                ty: Type::Union(vec![named("string"), named("undefined")]),
                private: false,
                readonly: false,
                optional: false,
            },
        ],
        constructor: vec![Parameter::required("host", named("SettlementHost"))],
        initializer: "init",
        dispatch: ReceiverDispatch::Packet {
            entry: "agentGlue",
            family: "managedSettlements",
            hooks: HookSource::Table("hooks"),
            operation_param: "operation",
            parameter: PacketParameter::Optional("input"),
        },
        methods: vec![
            ReceiverMethod {
                name: "deliveredRevision",
                operation: "deliveredRevision",
                comments: &[],
                signature: Signature::new(vec![], named("number")),
                getter: true,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "hasPending",
                operation: "hasPending",
                comments: &[],
                signature: Signature::new(vec![], named("boolean")),
                getter: true,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "resumeCaptured",
                operation: "resumeCaptured",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::required(
                        "targets",
                        Type::Array(Box::new(named("string")), true),
                    )],
                    named("void"),
                ),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "trackBatch",
                operation: "trackBatch",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::required(
                        "coverage",
                        applied("Promise", vec![named("BatchCoverage")]),
                    )],
                    named("void"),
                ),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "batchCoverage",
                operation: "batchCoverage",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::required("coverage", named("BatchCoverage"))],
                    named("void"),
                ),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "pending",
                operation: "pending",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::required("runtime", named("WorkerRuntime"))],
                    named("void"),
                ),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "isPending",
                operation: "isPending",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::required("runtime", named("WorkerRuntime"))],
                    named("boolean"),
                ),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "dispose",
                operation: "dispose",
                comments: &[],
                signature: Signature::new(vec![], named("void")),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "throwLeadFailure",
                operation: "throwLeadFailure",
                comments: &[],
                signature: Signature::new(vec![], named("void")),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "resumeReports",
                operation: "resumeReports",
                comments: &[],
                signature: Signature::new(vec![], named("void")),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "deferReports",
                operation: "deferReports",
                comments: &[],
                signature: Signature::new(vec![], named("void")),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "whenFlushed",
                operation: "whenFlushed",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::optional("signal", named("AbortSignal"))],
                    applied("Promise", vec![named("void")]),
                ),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "notify",
                operation: "notify",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::required("runtime", named("WorkerRuntime"))],
                    applied("Promise", vec![named("void")]),
                ),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "wakeForReport",
                operation: "wakeForReport",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::required("runtime", named("WorkerRuntime"))],
                    named("void"),
                ),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "flushReports",
                operation: "flushReports",
                comments: &[],
                signature: Signature::new(vec![], applied("Promise", vec![named("boolean")])),
                getter: false,
                asynchronous: false,
                returns: true,
            },
        ],
    }
    .emit(module);
}
