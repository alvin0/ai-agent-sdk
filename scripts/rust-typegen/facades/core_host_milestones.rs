use super::*;

pub(super) fn rust_host_milestones(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("requireAgentRuntime")],
        "./agent-policy.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("createMessage"), Binding::Type("Message")],
        "../../message/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("projectHistorySurface")],
        "../../agent/history/project.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("BeforeStepContext")],
        "../../agent/loop/event-types.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("balanced")],
        "../../agent/memory/context-optimizer-support.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Type("ContextMilestone"),
            Binding::Type("ContextOptimizerOptions"),
            Binding::Type("MutableOptimizationMetrics"),
        ],
        "../../agent/memory/context-optimizer-types.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("estimateMessageTokens")],
        "../../agent/memory/token-estimator.ts",
    );
    link(module, false, &[Binding::Value("agentTask")], "./agent-task.ts");
    module.item::<Decl<202>>();
    constant_hooks(
        module,
        "hooks",
        &[
            ("createMessage", Packet::Argument("createMessage")),
            ("projectHistorySurface", Packet::Argument("projectHistorySurface")),
            ("balanced", Packet::Argument("balanced")),
            ("estimateMessageTokens", Packet::Argument("estimateMessageTokens")),
            ("agentTask", Packet::Argument("agentTask")),
        ],
        false,
    );
    DriverClass {
        name: "MilestoneProjector",
        driver: "driver",
        runtime: "requireAgentRuntime",
        operation: "milestoneProjector",
        constructor: Signature::new(
            vec![
                Parameter::required(
                    "archive",
                    Type::Indexed(Box::new(named("ContextOptimizerOptions")), Box::new(literal("archive"))),
                ),
                Parameter::required("metrics", named("MutableOptimizationMetrics")),
                Parameter::required("isDisposed", Type::Callback(vec![], Box::new(named("boolean")))),
            ],
            named("void"),
        ),
        packet: &[
            Packet::Argument("archive"),
            Packet::Argument("metrics"),
            Packet::Argument("isDisposed"),
            Packet::Argument("hooks"),
            Packet::Argument("this"),
        ],
        fields: vec![
            member(
                "pending",
                Type::Array(Box::new(named("ContextMilestone")), false),
                false,
                MemberFormat::Readonly,
                &[],
            ),
            member(
                "completed",
                Type::Array(Box::new(named("Completed")), false),
                false,
                MemberFormat::Readonly,
                &[],
            ),
            member(
                "driver",
                Type::Apply(
                    "Pick",
                    vec![
                        named("MilestoneProjector"),
                        Type::Union(vec![literal("pending"), literal("completed"), literal("project")]),
                    ],
                ),
                false,
                MemberFormat::PrivateReadonly,
                &[],
            ),
        ],
        expose: &["pending", "completed"],
        methods: vec![DriverMethod {
            name: "project",
            signature: Signature::new(
                vec![
                    Parameter::required("context", named("BeforeStepContext")),
                    Parameter::required("source", Type::Array(Box::new(named("Message")), true)),
                ],
                Type::Apply("Promise", vec![Type::Array(Box::new(named("Message")), true)]),
            ),
            asynchronous: true,
        }],
    }
    .emit(module);
}

impl Schema<202> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: false,
            name: "Completed",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "targets",
                    Type::Apply("ReadonlySet", vec![named("string")]),
                    false,
                    MemberFormat::Readonly,
                    &[],
                ),
                member(
                    "inputs",
                    Type::Apply("ReadonlyMap", vec![named("string"), named("string")]),
                    false,
                    MemberFormat::Readonly,
                    &[],
                ),
                member("message", named("Message"), false, MemberFormat::Readonly, &[]),
            ],
        }
    }
}
