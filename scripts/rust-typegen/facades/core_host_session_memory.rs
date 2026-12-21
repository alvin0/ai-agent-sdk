use super::*;

pub(super) fn rust_host_agent_session_memory(module: &mut Module) {
    use crate::contracts::internal::rust_host::agent_session_memory::{
        CommitState, Context, PreparedRuntimeMemory, Store,
    };
    module.item::<PreparedRuntimeMemory>();
    module.item::<Context>();
    module.item::<Store>();
    module.item::<CommitState>();
    module.link("export type", &["Store"], None);
    link(
        module,
        false,
        &[
            Binding::Value("AgentMemory"),
            Binding::Type("AgentMemoryConfig"),
            Binding::Type("AgentMemorySnapshot"),
        ],
        "../../agent/memory/memory.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("RunLedger")],
        "../../agent/accounting/ledger.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("RunAccountingPort")],
        "../../agent/accounting/contracts.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Type("MemoryLoadState"),
            Binding::Type("RuntimeMemoryPersistence"),
        ],
        "../../agent/memory/persistence-types.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("createUserMessage"), Binding::Type("UserMessage")],
        "../../message/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("History")],
        "../../agent/history/history.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("agentDefinitionTask")],
        "./agent-definition-task.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("requireAgentRuntime")],
        "./agent-policy.ts",
    );
    constant_hooks(
        module,
        "hooks",
        &[
            ("AgentMemory", Packet::Argument("AgentMemory")),
            ("createUserMessage", Packet::Argument("createUserMessage")),
            ("agentDefinitionTask", Packet::Argument("agentDefinitionTask")),
        ],
        false,
    );
    forward(
        module,
        "memory",
        FunctionKind::Local,
        Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("operation", named("string")),
                Parameter::required("first", named("unknown")),
                Parameter::required("second", named("unknown")),
                Parameter::required("input", named("unknown")),
                Parameter::optional("context", named("Context")),
            ],
            result: named("T"),
        },
        vec![],
        &[],
        Invoke::Glue("requireAgentRuntime", "sessionMemory"),
        &[
            Packet::Argument("operation"),
            Packet::Argument("first"),
            Packet::Argument("second"),
            Packet::Argument("input"),
            Packet::Argument("context"),
            Packet::Argument("hooks"),
        ],
    );
    forward(
        module,
        "loadRuntimeMemory",
        FunctionKind::Async,
        Signature::new(
            vec![
                Parameter::required("persistence", named("RuntimeMemoryPersistence")),
                Parameter::required("conversationId", named("string")),
                Parameter::required("limits", named("AgentMemoryConfig")),
                Parameter::required("context", named("Context")),
            ],
            Type::Apply("Promise", vec![named("PreparedRuntimeMemory")]),
        ),
        vec![],
        &[],
        Invoke::Local("memory"),
        &[
            Packet::Operation("load"),
            Packet::Argument("persistence"),
            Packet::Argument("conversationId"),
            Packet::Argument("limits"),
            Packet::Argument("context"),
        ],
    );
    forward(
        module,
        "commitRuntimeMemory",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("persistence", named("RuntimeMemoryPersistence")),
                Parameter::required("conversationId", named("string")),
                Parameter::required(
                    "input",
                    Type::Object(vec![
                        member(
                            "snapshot",
                            named("AgentMemorySnapshot"),
                            false,
                            MemberFormat::Mutable,
                            &[],
                        ),
                        member("state", named("CommitState"), false, MemberFormat::Mutable, &[]),
                    ]),
                ),
                Parameter::required("context", named("Context")),
            ],
            Type::Apply("Promise", vec![named("void")]),
        ),
        vec![],
        &[],
        Invoke::Local("memory"),
        &[
            Packet::Operation("commit"),
            Packet::Argument("persistence"),
            Packet::Argument("conversationId"),
            Packet::Argument("input"),
            Packet::Argument("context"),
        ],
    );
    forward(
        module,
        "renderRuntimeMemory",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("memoryStore", named("AgentMemory")),
                Parameter::required("maxInjectedChars", named("number")),
                Parameter::optional("accounting", named("RunAccountingPort")),
            ],
            Type::Array(Box::new(named("UserMessage")), true),
        ),
        vec![],
        &[],
        Invoke::Local("memory"),
        &[
            Packet::Operation("render"),
            Packet::Argument("memoryStore"),
            Packet::Argument("maxInjectedChars"),
            Packet::Argument("accounting"),
        ],
    );
    forward(
        module,
        "captureResumedObjective",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("memoryStore", named("AgentMemory")),
                Parameter::required("history", named("History")),
                Parameter::required("enabled", named("boolean")),
            ],
            named("void"),
        ),
        vec![],
        &[],
        Invoke::Local("memory"),
        &[
            Packet::Operation("objective"),
            Packet::Argument("memoryStore"),
            Packet::Argument("history"),
            Packet::Argument("enabled"),
        ],
    );
}
