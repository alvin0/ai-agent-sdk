use super::*;

pub(super) fn rust_host_agent_hooks(module: &mut Module) {
    use crate::contracts::internal::rust_host::agent_hooks::{Binding as HookBinding, Driver, Identity, ScopeOptions};
    module.item::<Identity>();
    module.item::<ScopeOptions>();
    module.item::<Driver>();
    module.item::<HookBinding>();
    link(
        module,
        false,
        &[Binding::Type("RunAccountingPort")],
        "../../agent/accounting/contracts.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("validateDetachedContent")],
        "../../agent/history/validation-content.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Type("HookBaseInput"),
            Binding::Type("HookEventName"),
            Binding::Type("HookOutput"),
            Binding::Type("HookRegistration"),
            Binding::Type("HooksConfig"),
        ],
        "../../agent/hooks/types.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Type("LifecycleHooksConfig"),
            Binding::Type("HookMessageEvent"),
            Binding::Type("LifecycleInbox"),
        ],
        "./agent-hook-registry.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("errorCodeOf")],
        "../../errors/thrown-value.ts",
    );
    link(module, false, &[Binding::Type("SdkLogger")], "../../logging/types.ts");
    link(
        module,
        false,
        &[Binding::Value("createUserMessage"), Binding::Type("UserMessage")],
        "../../message/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("agentPolicy"), Binding::Value("requireAgentRuntime")],
        "./agent-policy.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("agentDefinitionTask")],
        "./agent-definition-task.ts",
    );
    cached_factory(
        module,
        "binding",
        "bridge",
        "Binding",
        "requireAgentRuntime",
        "hookScopeFactory",
        &[Packet::Hooks(&[
            ("agentPolicy", Packet::Argument("agentPolicy")),
            ("agentDefinitionTask", Packet::Argument("agentDefinitionTask")),
            ("createUserMessage", Packet::Argument("createUserMessage")),
            ("validateDetachedContent", Packet::Argument("validateDetachedContent")),
            ("errorCodeOf", Packet::Argument("errorCodeOf")),
        ])],
        &["name", "args"],
        true,
    );
    forward(
        module,
        "captureHookSources",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("config", named("LifecycleHooksConfig"))],
            Type::Array(Box::new(named("HooksConfig")), true),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[Packet::Operation("capture"), Packet::Argument("config")],
    );
    forward(
        module,
        "hookMatches",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("event", named("HookEventName")),
                Parameter::required("input", named("object")),
                Parameter::required(
                    "matcher",
                    Type::Indexed(Box::new(named("HookRegistration")), Box::new(literal("matcher"))),
                ),
            ],
            named("boolean"),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("match"),
            Packet::Argument("event"),
            Packet::Argument("input"),
            Packet::Argument("matcher"),
        ],
    );
    forward(
        module,
        "runHookScope",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required(
                    "registrations",
                    Type::Syntax(Syntax::GenericCallback(
                        vec![Generic {
                            name: "E",
                            constraint: Some(named("HookEventName")),
                            default: None,
                        }],
                        vec![argument("event", named("E"), false, false)],
                        Box::new(Type::Array(
                            Box::new(Type::Apply("HookRegistration", vec![named("E")])),
                            true,
                        )),
                    )),
                ),
                Parameter::required("identity", named("Identity")),
                Parameter::required("signal", named("AbortSignal")),
                Parameter::required("options", named("ScopeOptions")),
            ],
            named("Driver"),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[
            Packet::Operation("scope"),
            Packet::Argument("registrations"),
            Packet::Argument("identity"),
            Packet::Argument("signal"),
            Packet::Argument("options"),
        ],
    );
    forward(
        module,
        "newHookInbox",
        FunctionKind::Sync,
        Signature::new(vec![], named("LifecycleInbox")),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[Packet::Operation("inbox")],
    );
    forward(
        module,
        "discardHookInbox",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("inbox", named("LifecycleInbox"))],
            named("void"),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[Packet::Operation("discard"), Packet::Argument("inbox")],
    );
    forward(
        module,
        "hookContextMessage",
        FunctionKind::Sync,
        Signature::new(vec![Parameter::required("text", named("string"))], named("UserMessage")),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[Packet::Operation("context"), Packet::Argument("text")],
    );
    forward(
        module,
        "hookErrorInfo",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("error", named("unknown"))],
            Type::Object(vec![
                member("message", named("string"), false, MemberFormat::Mutable, &[]),
                member("code", named("string"), true, MemberFormat::Mutable, &[]),
            ]),
        ),
        vec![],
        &[],
        Invoke::Local("bridge"),
        &[Packet::Operation("error"), Packet::Argument("error")],
    );
}
