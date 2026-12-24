use super::*;

pub(super) fn rust_host_agent_session_options(module: &mut Module) {
    link(
        module,
        true,
        &[Binding::Value("resolveSessionCall")],
        "./run-session-call-config.ts",
    );
    link(
        module,
        true,
        &[
            Binding::Value("captureRuntimeLimits"),
            Binding::Value("captureSessionOptions"),
        ],
        "./run-engine.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("AgentSessionSnapshot")],
        "../../agent/define/session-contract.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("captureSkillReference")],
        "../../agent/skill/provider/snapshot.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    forward(
        module,
        "checkSessionSnapshot",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("value", named("AgentSessionSnapshot")),
                Parameter::required("expectedAgentId", named("string")),
                Parameter::required("maxActivatedSkills", named("number")),
            ],
            named("void"),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "sessionOptions"),
        &[
            Packet::Operation("snapshot"),
            Packet::Argument("value"),
            Packet::Argument("expectedAgentId"),
            Packet::Argument("maxActivatedSkills"),
            Packet::Argument("captureSkillReference"),
        ],
    );
}

pub(super) fn rust_host_agent_session_run_seal(module: &mut Module) {
    use crate::contracts::internal::rust_host::agent_session_run_seal::emit;
    project(module, emit);
    link(
        module,
        false,
        &[Binding::Value("requireAgentRuntime")],
        "./agent-policy.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("AgentRunError")],
        "../../agent/accounting/error.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("createRunTerminalRecord"),
            Binding::Value("withTerminalDelivery"),
        ],
        "../../agent/accounting/delivery/terminal.ts",
    );
    constant_hooks(
        module,
        "hooks",
        &[
            ("AgentRunError", Packet::Argument("AgentRunError")),
            ("createRunTerminalRecord", Packet::Argument("createRunTerminalRecord")),
            ("withTerminalDelivery", Packet::Argument("withTerminalDelivery")),
        ],
        false,
    );
    forward(
        module,
        "sealRuntimeRun",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("input", named("RuntimeRunSealInput"))],
            Type::Apply("Promise", vec![named("RunReport")]),
        ),
        vec![],
        &["Seal an uncooperative run without allowing its eventual return to replace public terminal state."],
        Invoke::Glue("requireAgentRuntime", "sessionSealRun"),
        &[Packet::Argument("input"), Packet::Argument("hooks")],
    );
}
