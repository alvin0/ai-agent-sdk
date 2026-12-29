use super::*;

pub(super) fn rust_host_agent_hook_lifecycle(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("AgentSession")],
        "../../agent/define/session.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("RunAgentOptions")],
        "../../agent/mode/run-agent.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("finishWorkerLifecycle"),
            Binding::Value("inspectPendingPrompts"),
            Binding::Value("submitPrompt"),
        ],
        "../../agent/hooks/adapters.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Type("SessionLifecycle"),
            Binding::Type("SessionLifecycleTracker"),
        ],
        "../../agent/hooks/session.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("captureResumedObjective")],
        "./agent-session-memory.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("discardLifecycleInbox"),
            Binding::Value("hookStopped"),
            Binding::Value("lifecycleInbox"),
            Binding::Value("LifecycleRegistry"),
            Binding::Value("LifecycleScope"),
            Binding::Type("LifecycleHooksConfig"),
        ],
        "./agent-hook-registry.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("agentDefinitionTask")],
        "./agent-definition-task.ts",
    );
    link(module, false, &[Binding::Value("agentPolicy")], "./agent-policy.ts");
    module.item::<Decl<1>>();
    cached_factory(
        module,
        "binding",
        "bridge",
        "Binding",
        "requireRustRuntime",
        "hookLifecycleFactory",
        &[Packet::Hooks(&[
            ("agentDefinitionTask", Packet::Argument("agentDefinitionTask")),
            ("agentPolicy", Packet::Argument("agentPolicy")),
            ("captureResumedObjective", Packet::Argument("captureResumedObjective")),
            ("finishWorkerLifecycle", Packet::Argument("finishWorkerLifecycle")),
            ("inspectPendingPrompts", Packet::Argument("inspectPendingPrompts")),
            ("submitPrompt", Packet::Argument("submitPrompt")),
            ("discardLifecycleInbox", Packet::Argument("discardLifecycleInbox")),
            ("hookStopped", Packet::Argument("hookStopped")),
            ("lifecycleInbox", Packet::Argument("lifecycleInbox")),
            ("LifecycleRegistry", Packet::Argument("LifecycleRegistry")),
            ("LifecycleScope", Packet::Argument("LifecycleScope")),
        ])],
        &["name", "args"],
        true,
    );
    forward(
        module,
        "sessionLifecycle",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("session", named("object"))],
            Type::Union(vec![named("SessionLifecycle"), named("undefined")]),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[Packet::Operation("sessionLifecycle"), Packet::Argument("session")],
    );
    forward(
        module,
        "managedLifecycleOptions",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required(
                    "common",
                    Type::Union(vec![named("LifecycleHooksConfig"), named("undefined")]),
                ),
                Parameter::required(
                    "local",
                    Type::Union(vec![named("LifecycleHooksConfig"), named("undefined")]),
                ),
            ],
            Type::Object(vec![member(
                "lifecycleHooks",
                named("LifecycleHooksConfig"),
                true,
                MemberFormat::Mutable,
                &[],
            )]),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("options"),
            Packet::Argument("common"),
            Packet::Argument("local"),
        ],
    );
    forward(
        module,
        "beginStandaloneLifecycle",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("options", named("RunAgentOptions")),
                Parameter::required("scope", named("LifecycleScope")),
            ],
            Type::Apply("Promise", vec![named("void")]),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("beginStandalone"),
            Packet::Argument("options"),
            Packet::Argument("scope"),
        ],
    );
    forward(
        module,
        "endStandaloneLifecycle",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("scope", named("LifecycleScope")),
                Parameter::required("failed", named("boolean")),
            ],
            Type::Apply("Promise", vec![named("void")]),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("endStandalone"),
            Packet::Argument("scope"),
            Packet::Argument("failed"),
        ],
    );
    module.item::<Decl<2>>();
    forward(
        module,
        "createHookSessionHost",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("owner", named("SessionLifecycle")),
                Parameter::required("session", named("AgentSession")),
                Parameter::required("config", named("LifecycleHooksConfig")),
            ],
            named("HookSessionHost"),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("session"),
            Packet::Argument("owner"),
            Packet::Argument("session"),
            Packet::Argument("config"),
        ],
    );
    module.item::<Decl<3>>();
    forward(
        module,
        "createHookSessionTracker",
        FunctionKind::Sync,
        Signature::new(vec![], named("HookSessionTracker")),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[Packet::Operation("tracker")],
    );
}

impl Schema<1> for () {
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

impl Schema<2> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "HookSessionHost",
            docs: &[],
            generic: vec![],
            ty: Type::Apply("Pick", vec![named("SessionLifecycle"), literal("registry")]),
        }
    }
}

impl Schema<3> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "HookSessionTracker",
            docs: &[],
            generic: vec![],
            ty: Type::Intersection(vec![
                Type::Apply(
                    "Pick",
                    vec![
                        named("SessionLifecycleTracker"),
                        Type::Union(vec![literal("add"), literal("delete"), literal("close")]),
                    ],
                ),
                Type::Object(vec![member(
                    "size",
                    Type::Callback(vec![], Box::new(named("number"))),
                    false,
                    MemberFormat::Method,
                    &[],
                )]),
            ]),
        }
    }
}

pub(super) fn rust_host_agent_run_options(module: &mut Module) {
    link(
        module,
        false,
        &[
            Binding::Type("AgentSession"),
            Binding::Type("AgentInvocationOptions"),
            Binding::Type("AgentSessionOptions"),
        ],
        "../../agent/define/session.ts",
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
        &[Binding::Value("runAgent"), Binding::Type("AgentRunEvent")],
        "../../agent/mode/run-agent.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    module.item::<Decl<4>>();
    module.line(r#"export function streamSessionDefinition(host: SessionDefinitionHost, invocation: AgentInvocationOptions, accounting: RunAccountingPort | undefined, spillStore: AgentSessionOptions['spillStore']): AsyncIterable<AgentRunEvent> {
  return requireRustRuntime().coreJsGlue('sessionRunOptions', [host, invocation, accounting, spillStore, runAgent]) as AsyncIterable<AgentRunEvent>
}"#);
}

impl Schema<4> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "SessionDefinitionHost",
            docs: &[],
            generic: vec![],
            ty: Type::Apply(
                "Pick",
                vec![
                    named("AgentSession"),
                    Type::Union(vec![
                        literal("definition"),
                        literal("options"),
                        literal("runtimeLimits"),
                        literal("history"),
                        literal("activeAdditionalInstructions"),
                        literal("currentConversationId"),
                        literal("contextSections"),
                        literal("combinedHooks"),
                        literal("effectiveCatalog"),
                        literal("callConfig"),
                        literal("systemInstructions"),
                        literal("lifecycleScope"),
                    ]),
                ],
            ),
        }
    }
}
