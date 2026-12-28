use super::*;

pub(super) fn rust_host_agent_context(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Type("ContextSectionRuntimeOptions")],
        "../../agent/context/section.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("ContextSection"), Binding::Type("ContextToolTouch")],
        "../../agent/context/types.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("createUserMessage")],
        "../../message/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("agentDefinitionTask")],
        "./agent-definition-task.ts",
    );
    forward(
        module,
        "captureContextSection",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("input", named("ContextSection"))],
            named("ContextSection"),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "contextSections"),
        &[
            Packet::Operation("section"),
            Packet::Argument("input"),
            Packet::Argument("AgentSdkError"),
        ],
    );
    forward(
        module,
        "captureContextSectionList",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required(
                "sections",
                Type::Union(vec![
                    Type::Array(Box::new(named("ContextSection")), true),
                    named("undefined"),
                ]),
            )],
            Type::Union(vec![
                Type::Array(Box::new(named("ContextSection")), true),
                named("undefined"),
            ]),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "contextSections"),
        &[
            Packet::Operation("sections"),
            Packet::Argument("sections"),
            Packet::Argument("AgentSdkError"),
        ],
    );
    forward(
        module,
        "contextReconciler",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("options", named("ContextSectionRuntimeOptions"))],
            Type::Callback(
                vec![
                    argument("step", named("number"), false, false),
                    argument(
                        "touches",
                        Type::Array(Box::new(named("ContextToolTouch")), true),
                        false,
                        false,
                    ),
                    argument("signal", named("AbortSignal"), false, false),
                ],
                Box::new(Type::Apply("Promise", vec![named("void")])),
            ),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "contextSections"),
        &[
            Packet::Operation("reconciler"),
            Packet::Argument("options"),
            Packet::Hooks(&[
                ("agentDefinitionTask", Packet::Argument("agentDefinitionTask")),
                ("createUserMessage", Packet::Argument("createUserMessage")),
            ]),
        ],
    );
}

pub(super) fn rust_host_agent_hook_adapters(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    link(module, false, &[Binding::Value("agentPolicy")], "./agent-policy.ts");
    link(
        module,
        false,
        &[Binding::Value("agentDefinitionTask")],
        "./agent-definition-task.ts",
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
        &[Binding::Type("SurfaceOp")],
        "../../agent/history/types.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("hookStopped"), Binding::Type("LifecycleScope")],
        "./agent-hook-registry.ts",
    );
    module.item::<Decl<0>>();
    cached_factory(
        module,
        "binding",
        "bridge",
        "Binding",
        "requireRustRuntime",
        "hookAdaptersFactory",
        &[Packet::Hooks(&[
            ("agentPolicy", Packet::Argument("agentPolicy")),
            ("agentDefinitionTask", Packet::Argument("agentDefinitionTask")),
            ("createUserMessage", Packet::Argument("createUserMessage")),
            ("hookStopped", Packet::Argument("hookStopped")),
        ])],
        &["name", "args"],
        true,
    );
    forward(
        module,
        "submitPrompt",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("scope", named("LifecycleScope")),
                Parameter::required("message", named("UserMessage")),
                Parameter::optional("signal", named("AbortSignal")),
            ],
            Type::Apply("Promise", vec![named("UserMessage")]),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("submit"),
            Packet::Argument("scope"),
            Packet::Argument("message"),
            Packet::Argument("signal"),
        ],
    );
    forward(
        module,
        "appendInspectedPrompt",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("history", named("History")),
                Parameter::required("message", named("UserMessage")),
                Parameter::optional("surfaceOp", named("SurfaceOp")),
            ],
            named("void"),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("append"),
            Packet::Argument("history"),
            Packet::Argument("message"),
            Packet::Argument("surfaceOp"),
        ],
    );
    forward(
        module,
        "inspectPendingPrompts",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("scope", named("LifecycleScope")),
                Parameter::required("history", named("History")),
                Parameter::optional("signal", named("AbortSignal")),
            ],
            Type::Apply("Promise", vec![named("void")]),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("inspect"),
            Packet::Argument("scope"),
            Packet::Argument("history"),
            Packet::Argument("signal"),
        ],
    );
    forward(
        module,
        "finishWorkerLifecycle",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("scope", named("LifecycleScope")),
                Parameter::required("text", named("string")),
            ],
            Type::Apply("Promise", vec![named("void")]),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("finishWorker"),
            Packet::Argument("scope"),
            Packet::Argument("text"),
        ],
    );
}

impl Schema<0> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "Binding",
            docs: &[],
            generic: vec![],
            ty: Type::Syntax(Syntax::GenericCallback(
                vec![Generic {
                    name: "T",
                    constraint: None,
                    default: None,
                }],
                vec![
                    argument("name", named("string"), false, false),
                    argument("args", Type::Array(Box::new(named("unknown")), false), false, true),
                ],
                Box::new(named("T")),
            )),
        }
    }
}
