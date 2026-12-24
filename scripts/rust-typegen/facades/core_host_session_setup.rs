use super::*;

pub(super) fn rust_host_agent_session_hooks(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("agentDefinitionTask")],
        "./agent-definition-task.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("bindStepProjectionSources")],
        "../../agent/loop/turn/step-projection.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("normalizeToolPairing")],
        "../../agent/history/normalize.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("TurnHooks")],
        "../../agent/loop/types.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("bindCompactionAccounting")],
        "../../agent/memory/accounting-binding.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("renderRuntimeMemory")],
        "../../agent/define/session/runtime-memory.ts",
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
        &[Binding::Type("AgentSessionActivatedSkillSnapshot")],
        "../../agent/define/session-contract.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("SkillLookupOptions")],
        "../../agent/skill/index.ts",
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
            ("agentDefinitionTask", Packet::Argument("agentDefinitionTask")),
            (
                "bindStepProjectionSources",
                Packet::Argument("bindStepProjectionSources"),
            ),
            ("normalizeToolPairing", Packet::Argument("normalizeToolPairing")),
            ("bindCompactionAccounting", Packet::Argument("bindCompactionAccounting")),
            ("renderRuntimeMemory", Packet::Argument("renderRuntimeMemory")),
        ],
        false,
    );
    forward(
        module,
        "sessionHook",
        FunctionKind::Local,
        Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("method", named("string")),
                Parameter::required("host", named("unknown")),
                Parameter::optional("value", named("unknown")),
            ],
            result: named("T"),
        },
        vec![],
        &[],
        Invoke::Glue("requireAgentRuntime", "sessionHooks"),
        &[
            Packet::Argument("method"),
            Packet::Argument("host"),
            Packet::Argument("value"),
            Packet::Argument("hooks"),
        ],
    );
    forward(
        module,
        "combinedSessionHooks",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("host", named("any")),
                Parameter::optional("accounting", named("RunAccountingPort")),
            ],
            Type::Union(vec![named("TurnHooks"), named("undefined")]),
        ),
        vec![],
        &[],
        Invoke::Local("sessionHook"),
        &[
            Packet::Operation("combined"),
            Packet::Argument("host"),
            Packet::Argument("accounting"),
        ],
    );
    forward(
        module,
        "sessionSkillLookup",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("host", named("any")),
                Parameter::optional("signal", named("AbortSignal")),
            ],
            named("SkillLookupOptions"),
        ),
        vec![],
        &[],
        Invoke::Local("sessionHook"),
        &[
            Packet::Operation("lookup"),
            Packet::Argument("host"),
            Packet::Argument("signal"),
        ],
    );
    forward(
        module,
        "sessionActivationSnapshot",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("host", named("any"))],
            Type::Array(Box::new(named("AgentSessionActivatedSkillSnapshot")), true),
        ),
        vec![],
        &[],
        Invoke::Local("sessionHook"),
        &[Packet::Operation("activationSnapshot"), Packet::Argument("host")],
    );
}
