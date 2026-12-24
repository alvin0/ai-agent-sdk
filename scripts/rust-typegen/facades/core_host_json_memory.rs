use super::*;

pub(super) fn rust_host_memory_records(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("bindHandleMethods")],
        "./bind-handle-methods.ts",
    );
    link(module, false, &[Binding::Value("agentPolicy")], "./agent-policy.ts");
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    link(module, false, &[Binding::Type("UserMessage")], "../../message/index.ts");
    link(
        module,
        false,
        &[
            Binding::Type("AgentMemoryItem"),
            Binding::Type("AgentMemorySeed"),
            Binding::Type("AgentMemorySnapshot"),
        ],
        "../../agent/memory/memory.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("MemoryLimits")],
        "../../agent/memory/memory-capacity.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("memoryConfigPolicy")],
        "../../agent/memory/memory-config-policy.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("renderMemory")],
        "../../agent/memory/memory-render.ts",
    );
    module.item::<Decl<15>>();
    forward(
        module,
        "createMemoryRecords",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("limits", named("MemoryLimits"))],
            named("MemoryRecords"),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "memoryRecords"),
        &[
            Packet::Operation("create"),
            Packet::Argument("limits"),
            Packet::Hooks(&[
                ("agentPolicy", Packet::Argument("agentPolicy")),
                ("bindHandleMethods", Packet::Argument("bindHandleMethods")),
                ("memoryConfigPolicy", Packet::Argument("memoryConfigPolicy")),
                ("renderMemory", Packet::Argument("renderMemory")),
            ]),
        ],
    );
    forward(
        module,
        "admitMemorySnapshot",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("snapshot", named("AgentMemorySnapshot"))],
            named("void"),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "memoryRecords"),
        &[
            Packet::Operation("admit"),
            Packet::Argument("snapshot"),
            Packet::Hooks(&[("agentPolicy", Packet::Argument("agentPolicy"))]),
        ],
    );
}

impl Schema<15> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "MemoryRecords",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "store",
                    Type::Callback(
                        vec![argument("seed", named("AgentMemorySeed"), false, false)],
                        Box::new(named("AgentMemoryItem")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "restore",
                    Type::Callback(
                        vec![argument("snapshot", named("AgentMemorySnapshot"), false, false)],
                        Box::new(named("void")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "forget",
                    Type::Callback(
                        vec![argument("id", named("string"), false, false)],
                        Box::new(named("boolean")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "items",
                    Type::Callback(vec![], Box::new(Type::Array(Box::new(named("AgentMemoryItem")), true))),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "snapshot",
                    Type::Callback(vec![], Box::new(named("AgentMemorySnapshot"))),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "capture",
                    Type::Callback(
                        vec![argument("message", named("UserMessage"), false, false)],
                        Box::new(Type::Union(vec![named("AgentMemoryItem"), named("undefined")])),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "rewrite",
                    Type::Callback(
                        vec![
                            argument(
                                "originals",
                                Type::Array(Box::new(named("UserMessage")), true),
                                false,
                                false,
                            ),
                            argument("rewritten", named("UserMessage"), false, false),
                        ],
                        Box::new(named("void")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "render",
                    Type::Callback(
                        vec![argument("maxChars", named("number"), true, false)],
                        Box::new(named("string")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
            ],
        }
    }
}
