use super::super::{Body, Function, Module, Parameter, Signature, Type, applied, named};
use super::receiver_shape::{
    HookSource, PacketParameter, ReceiverClass, ReceiverDispatch, ReceiverField, ReceiverMethod,
};
use crate::render::{Member, MemberFormat};

pub(super) fn emit(module: &mut Module) {
    ts_link!(module, type_only [[TeamSnapshot]] from "./team-timeline.ts");
    ts_link!(module, type_only [[TeamProgressHostStopReason], [TeamProgressState]] from "./team-progress.ts");
    ts_link!(module, type_only [
        [AgentInput], [AgentInvocationOptions], [AgentResponse], [AgentSession]
    ] from "../define/session.ts");
    ts_link!(module, type_only [[AgentTeam]] from "./team.ts");
    ts_link!(module, type_only [
        [ManagedMemoryNote], [ManagedMemoryEntry], [ManagedAgentSpawnRequest], [ManagedAgentTeamOptions], [ManagedAgentWorker], [ManagedAgentWorkerResult],
        [ManagedAgentWorkerStatus]
    ] from "./managed-types.ts");
    ts_link!(module, type_only [[ManagedTeamCollaboration]] from "./managed-collaboration.ts");
    ts_link!(module, mixed [[managedTeamGlue]] from "../../internal/rust-host/run-managed-team.ts");
    ts_link!(module, mixed_export [
        [DEFAULT_SPAWN_SETUP_TIMEOUT_MS], [DEFAULT_WORKER_CLOSE_TIMEOUT_MS]
    ] from "./managed-config.ts");
    ts_link!(module, mixed_export [[completedHistoryPrefix]] from "./managed-support.ts");
    ts_link!(module, type_export [
        [ManagedBoardChannel], [ManagedMessageBoardOptions],
        [ManagedMemoryNote], [ManagedMemoryEntry], [ManagedTeamMemoryOptions], [ManagedAgentSpawnContext], [ManagedAgentRole], [WriteScopeConflictPolicy], [ManagedAgentSpawnRequest],
        [ResolvedManagedAgentSpawnRequest], [ManagedAgentWorkerResult], [ManagedAgentWorkerStatus],
        [ManagedAgentWorker], [ManagedAgentTeamOptions]
    ] from "./managed-types.ts");
    ReceiverClass {
        name: "ManagedAgentTeam",
        comments: &["Dynamic worker harness. Dependencies retain producer identity across address closure."],
        implements: None,
        fields: vec![
            ReceiverField {
                name: "team",
                ty: named("AgentTeam"),
                private: false,
                readonly: true,
                optional: false,
            },
            ReceiverField {
                name: "lead",
                ty: named("AgentSession"),
                private: false,
                readonly: true,
                optional: false,
            },
            ReceiverField {
                name: "leadName",
                ty: named("string"),
                private: false,
                readonly: true,
                optional: false,
            },
            ReceiverField {
                name: "collaboration",
                ty: Type::Union(vec![named("ManagedTeamCollaboration"), named("undefined")]),
                private: false,
                readonly: true,
                optional: false,
            },
            ReceiverField {
                name: "options",
                ty: named("ManagedAgentTeamOptions"),
                private: true,
                readonly: true,
                optional: false,
            },
        ],
        constructor: vec![Parameter::required("options", named("ManagedAgentTeamOptions"))],
        initializer: "init",
        dispatch: ReceiverDispatch::Packet {
            entry: "managedTeamGlue",
            family: "managedTeam",
            hooks: HookSource::None,
            operation_param: "operation",
            parameter: PacketParameter::Rest { readonly: false },
        },
        methods: vec![
            ReceiverMethod {
                name: "run",
                operation: "run",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("input", named("AgentInput")),
                        Parameter::optional("invocation", named("AgentInvocationOptions")),
                    ],
                    applied("Promise", vec![named("AgentResponse")]),
                ),
                getter: false,
                asynchronous: true,
                returns: true,
            },
            ReceiverMethod {
                name: "steer",
                operation: "steer",
                comments: &[],
                signature: Signature::new(vec![Parameter::required("text", named("string"))], named("boolean")),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "spawn",
                operation: "spawn",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("request", named("ManagedAgentSpawnRequest")),
                        Parameter::optional("signal", named("AbortSignal")),
                    ],
                    applied("Promise", vec![named("ManagedAgentWorker")]),
                ),
                getter: false,
                asynchronous: true,
                returns: true,
            },
            ReceiverMethod {
                name:"consolidateMemory",
                operation:"consolidateMemory",
                comments:&["Invoke an offline host summarizer explicitly and record its result under the lead."],
                signature:Signature::new(vec![
                    Parameter::required("summarize",named("(records: readonly ManagedMemoryEntry[]) => ManagedMemoryNote | Promise<ManagedMemoryNote>")),
                    Parameter::optional("signal",named("AbortSignal")),
                ],applied("Promise",vec![named("void")])),
                getter:false,asynchronous:true,returns:true,
            },
            ReceiverMethod {
                name: "whenQuiet",
                operation: "whenQuiet",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::optional("signal", named("AbortSignal"))],
                    applied("Promise", vec![named("void")]),
                ),
                getter: false,
                asynchronous: true,
                returns: true,
            },
            ReceiverMethod {
                name: "snapshot",
                operation: "snapshot",
                comments: &["Team metadata and completed-run usage, including retained/closed members."],
                signature: Signature::new(vec![], named("TeamSnapshot")),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "progressUpdates",
                operation: "progressUpdates",
                comments: &[],
                signature: Signature::new(vec![], named("TeamProgressState")),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "stopProgressUpdates",
                operation: "stopProgressUpdates",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::optional("reason", named("TeamProgressHostStopReason"))],
                    named("void"),
                ),
                getter: false,
                asynchronous: false,
                returns: false,
            },
            ReceiverMethod {
                name: "workers",
                operation: "workers",
                comments: &[],
                signature: Signature::new(vec![], Type::Array(Box::new(named("ManagedAgentWorker")), true)),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "awaitWorker",
                operation: "awaitWorker",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("name", named("string")),
                        Parameter::optional(
                            "options",
                            Type::Object(vec![
                                Member {
                                    name: "timeoutMs",
                                    optional: true,
                                    format: MemberFormat::Readonly,
                                    ty: named("number"),
                                    docs: &[],
                                },
                                Member {
                                    name: "signal",
                                    optional: true,
                                    format: MemberFormat::Readonly,
                                    ty: named("AbortSignal"),
                                    docs: &[],
                                },
                            ]),
                        ),
                    ],
                    applied(
                        "Promise",
                        vec![Type::Union(vec![named("ManagedAgentWorkerResult"), named("undefined")])],
                    ),
                ),
                getter: false,
                asynchronous: true,
                returns: true,
            },
            ReceiverMethod {
                name: "closeWorker",
                operation: "closeWorker",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("name", named("string")),
                        Parameter::optional("reason", named("unknown")),
                    ],
                    applied("Promise", vec![named("ManagedAgentWorkerStatus")]),
                ),
                getter: false,
                asynchronous: true,
                returns: true,
            },
            ReceiverMethod {
                name: "dispose",
                operation: "dispose",
                comments: &[],
                signature: Signature::new(
                    vec![Parameter::optional("reason", named("unknown"))],
                    applied("Promise", vec![named("void")]),
                ),
                getter: false,
                asynchronous: false,
                returns: true,
            },
            ReceiverMethod {
                name: "removeWorker",
                operation: "removeWorker",
                comments: &[],
                signature: Signature::new(vec![Parameter::required("name", named("string"))], named("void")),
                getter: false,
                asynchronous: false,
                returns: false,
            },
        ],
    }
    .emit(module);
    Function {
        name: "createManagedAgentTeam",
        comments: &[],
        overloads: vec![],
        signature: Signature::new(
            vec![Parameter::required("options", named("ManagedAgentTeamOptions"))],
            named("ManagedAgentTeam"),
        ),
        body: Body::Construct("ManagedAgentTeam"),
    }
    .emit(module);
}
