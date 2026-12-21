use super::super::handles::{self, PacketClass, PacketKind, PacketMethod};
use crate::facades::{
    Binding::{Type, Value},
    Module, Parameter, Signature, applied, hooks, link, named,
};
use crate::render::{Member, MemberFormat};

pub(in crate::facades::companions) fn emit(module: &mut Module) {
    link(module, false, &[Value("runA2AEffect")], "../internal/effect.ts");
    link(
        module,
        false,
        &[Value("requireA2ARustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Value("executionOperations")], "./operations.ts");
    link(module, false, &[Value("runA2AExecution")], "./execution-host.ts");
    link(module, false, &[Value("runSession")], "./run-session.ts");
    link(
        module,
        false,
        &[Type("DefinedAgentA2AExecutorOptions"), Type("A2ADisposeReport")],
        "./types.ts",
    );
    link(
        module,
        true,
        &[Type("DefinedAgentA2AExecutorOptions"), Type("A2ADisposeReport")],
        "./types.ts",
    );
    link(
        module,
        false,
        &[
            Value("initialTask"),
            Value("status"),
            Value("agentMessage"),
            Value("requiredRegistry"),
            Value("errorMessage"),
            Value("boundedKey"),
            Value("byteLength"),
            Value("scopedConversationId"),
            Value("abortable"),
            Value("disposeReport"),
        ],
        "./support.ts",
    );
    link(module, false, &[Value("defaultLimit")], "../common/limits.ts");
    link(
        module,
        false,
        &[
            Value("AgentEvent"),
            Type("AgentExecutor"),
            Type("ExecutionEventBus"),
            Type("RequestContext"),
        ],
        "@a2a-js/sdk/server",
    );
    link(
        module,
        false,
        &[Value("waitForSettlement")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[Value("a2aErrorCode"), Value("beginA2AIntegrationOperation")],
        "../common/integration-operation.ts",
    );
    link(
        module,
        false,
        &[Value("A2ATeardownTimeoutError"), Value("withTimeout")],
        "../common/timeout.ts",
    );
    link(
        module,
        false,
        &[Value("snapshotSessionOptions")],
        "./session-options.ts",
    );
    link(module, false, &[Value("createA2AScope")], "../common/deadline.ts");
    link(
        module,
        true,
        &[
            Value("createAgentCardFromDefinition"),
            Type("AgentCardFromDefinitionOptions"),
        ],
        "./agent-card.ts",
    );
    hooks(
        module,
        "hooks",
        &[
            "AgentEvent",
            "waitForSettlement",
            "runA2AEffect",
            "a2aErrorCode",
            "beginA2AIntegrationOperation",
            "A2ATeardownTimeoutError",
            "withTimeout",
            "defaultLimit",
            "createA2AScope",
            "executionOperations",
            "runA2AExecution",
            "runSession",
            "snapshotSessionOptions",
            "initialTask",
            "status",
            "agentMessage",
            "requiredRegistry",
            "errorMessage",
            "boundedKey",
            "byteLength",
            "scopedConversationId",
            "abortable",
            "disposeReport",
        ],
    );
    handles::bridge(module, "executor", "requireA2ARustRuntime", "a2aExecutorJs", "hooks");
    PacketClass {
        name: "DefinedAgentA2AExecutor",
        contract: "AgentExecutor",
        comments: &["Adapt a DefinedAgent to the A2A AgentExecutor contract and retain context sessions."],
        entry: "executor",
        packet: PacketKind::Flat,
        tags: &[],
        fields: vec![Member {
            name: "options",
            optional: false,
            format: MemberFormat::PrivateReadonly,
            ty: named("DefinedAgentA2AExecutorOptions"),
            docs: &[],
        }],
        constructor: handles::constructor(vec![Parameter::required(
            "options",
            named("DefinedAgentA2AExecutorOptions"),
        )]),
        methods: vec![
            PacketMethod {
                overloads: vec![],
                getter: false,
                name: "execute",
                operation: "execute",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("context", named("RequestContext")),
                        Parameter::required("eventBus", named("ExecutionEventBus")),
                    ],
                    applied("Promise", vec![named("void")]),
                ),
            },
            PacketMethod {
                overloads: vec![],
                getter: false,
                name: "cancelTask",
                operation: "cancelTask",
                comments: &[],
                signature: Signature::new(
                    vec![
                        Parameter::required("taskId", named("string")),
                        Parameter::required("eventBus", named("ExecutionEventBus")),
                    ],
                    applied("Promise", vec![named("void")]),
                ),
            },
            PacketMethod {
                overloads: vec![],
                getter: false,
                name: "dispose",
                operation: "dispose",
                comments: &["Cancel active work and permanently release retained context sessions."],
                signature: Signature::new(
                    vec![Parameter::optional("reason", named("unknown"))],
                    applied("Promise", vec![named("void")]),
                ),
            },
            PacketMethod {
                overloads: vec![],
                getter: false,
                name: "disposeWithReport",
                operation: "disposeWithReport",
                comments: &["Return bounded support evidence while retaining dispose() compatibility."],
                signature: Signature::new(
                    vec![Parameter::optional("reason", named("unknown"))],
                    applied("Promise", vec![named("A2ADisposeReport")]),
                ),
            },
        ],
    }
    .emit(module);
}
