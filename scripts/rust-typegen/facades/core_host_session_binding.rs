use super::*;

pub(super) fn rust_host_agent_session_runtime_binding(module: &mut Module) {
    use crate::contracts::internal::rust_host::agent_session_runtime_binding::emit;
    project(module, emit);
    link(
        module,
        false,
        &[Binding::Value("runtimeBinding")],
        "./session-runtime-state.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("streamOwnedRuntimeSession"),
            Binding::Value("compactOwnedRuntimeSession"),
        ],
        "./run-engine-session.ts",
    );
    module.line("const invoke: Binding = runtimeBinding");
    forward(
        module,
        "attachRuntimeSession",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("session", named("AgentSession")),
                Parameter::required("stream", named("RuntimeStream")),
                Parameter::required("streamPending", named("RuntimePendingStream")),
                Parameter::required(
                    "bindings",
                    Type::Object(vec![
                        member("compact", named("RuntimeCompact"), true, MemberFormat::Mutable, &[]),
                        member(
                            "onConfigure",
                            Type::Callback(vec![], Box::new(named("void"))),
                            false,
                            MemberFormat::Mutable,
                            &[],
                        ),
                    ]),
                ),
            ],
            named("void"),
        ),
        vec![],
        &[],
        Invoke::Local("invoke"),
        &[
            Packet::Operation("attach"),
            Packet::Argument("session"),
            Packet::List(&[
                Packet::Argument("stream"),
                Packet::Argument("streamPending"),
                Packet::Argument("bindings"),
            ]),
        ],
    );
    module.line("export function streamPendingRuntimeSession(session: AgentSession, invocation: AgentInvocationOptions): RuntimeSessionRunHandle {");
    module.line(
        "  return streamOwnedRuntimeSession(session, undefined, invocation, runtimeSessionConfiguration(session))",
    );
    module.line("    ?? invoke('pending', session, [invocation])");
    module.line("}");
    module.line("export function compactRuntimeSession(session: AgentSession, invocation: AgentInvocationOptions): Promise<RuntimeCompactionOutcome> {");
    module.line("  return compactOwnedRuntimeSession(session, invocation, runtimeSessionConfiguration(session))");
    module.line("    ?? invoke('compact', session, [invocation])");
    module.line("}");
    forward(
        module,
        "runtimeSessionConfiguration",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("session", named("AgentSession"))],
            Type::Union(vec![named("RuntimeSessionConfiguration"), named("undefined")]),
        ),
        vec![],
        &[],
        Invoke::Local("invoke"),
        &[Packet::Operation("configuration"), Packet::Argument("session")],
    );
    module.line("/** Internal composition seam; keeps run-only overlays out of preserved session options. */");
    module.line("export function streamRuntimeSession(session: AgentSession, input: AgentInput, invocation: AgentInvocationOptions, additionalInstructions?: string): RuntimeSessionRunHandle {");
    module.line("  return streamOwnedRuntimeSession(session, input, invocation, runtimeSessionConfiguration(session), additionalInstructions)");
    module.line("    ?? invoke('stream', session, [input, invocation, additionalInstructions])");
    module.line("}");
    forward(
        module,
        "configureRuntimeSessionModel",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("session", named("AgentSession")),
                Parameter::required("configuration", named("RuntimeSessionConfiguration")),
            ],
            named("void"),
        ),
        vec![],
        &["Preserve reasoning-effort omission while binding one high-level runtime session."],
        Invoke::Local("invoke"),
        &[
            Packet::Operation("configure"),
            Packet::Argument("session"),
            Packet::Argument("configuration"),
        ],
    );
    forward(
        module,
        "releaseRuntimeSessionBinding",
        FunctionKind::Sync,
        Signature::new(
            vec![Parameter::required("session", named("AgentSession"))],
            named("void"),
        ),
        vec![],
        &["Drop the execution bindings while retaining the metadata needed for snapshots."],
        Invoke::Local("invoke"),
        &[Packet::Operation("release"), Packet::Argument("session")],
    );
}
