//! Runtime agent identity and team ownership binding: forwarding to the Rust composition agent glue.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Slot, Surface, surfaces};
use super::codex_surface::{comment, verbatim};

fn binding(
    name: &'static str,
    operation: &'static str,
    params: Params,
    result: &'static str,
    slots: &[Slot],
) -> Surface {
    Surface::new(name, params, result, "")
        .bridge("", "invoke")
        .operation(operation)
        .layout(slots, None)
        .flat()
}

pub(super) fn session_binding(module: &mut Module) {
    comment(module, &["Runtime agent identity and team ownership binding."], 0);
    link(
        module,
        false,
        &[Type("AgentTeamMemberOptions")],
        "../../agent/define/session-contract.ts",
    );
    link(
        module,
        false,
        &[Type("TeamSessionPort")],
        "../../agent/team/contracts.ts",
    );
    link(
        module,
        false,
        &[Value("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(
        module,
        false,
        &[Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Value("assertAgentIdentitySnapshot")],
        "../identity/agent.ts",
    );
    link(module, false, &[Type("BoundRuntimeAgentDefinition")], "./definition.ts");
    link(module, false, &[Type("RuntimeAgentHost")], "./session-host.ts");
    link(module, false, &[Value("createRuntimeSession")], "./session-value.ts");
    let types = [
        Type("RuntimeAgent"),
        Type("RuntimeAgentSession"),
        Type("RuntimeAgentSessionOptions"),
    ];
    link(module, false, &types, "./types.ts");
    verbatim(
        module,
        "type TeamSessionAttachment = { readonly team: AgentTeamMemberOptions; readonly ownerSignal: AbortSignal }
type PreparedTeamMember = (attachment: TeamSessionAttachment) => {
  readonly view: RuntimeAgentSession & { closeForTeam(): Promise<void> }
  readonly port: TeamSessionPort
}
type Binding = Record<'create' | 'prepare' | 'owns', (...args: unknown[]) => unknown>",
    );
    module.line("let binding: Binding | undefined");
    module.line("const hooks = { AgentSdkError, assertAgentIdentitySnapshot, createRuntimeSession }");
    module.line("const invoke = (operation: keyof Binding, ...args: unknown[]) =>");
    module.line("  (binding ??= requireCompositionRuntime().coreJsGlue('compositionAgentBinding', [hooks]) as Binding)[operation](...args)");
    let host = ("host", "RuntimeAgentHost");
    let prepare = [
        host,
        ("agent", "RuntimeAgent"),
        ("options", "RuntimeAgentSessionOptions"),
        ("additionalToolNames", "readonly string[]"),
    ];
    surfaces(
        module,
        vec![
            binding(
                "createRuntimeAgent",
                "create",
                &[host, ("definition", "BoundRuntimeAgentDefinition")],
                "RuntimeAgent",
                &[Slot::Params],
            ),
            binding(
                "preflightRuntimeTeamMember",
                "prepare",
                &prepare,
                "PreparedTeamMember",
                &[Slot::Raw("host, agent, { options, additionalToolNames }")],
            ),
            binding(
                "runtimeOwnsAgent",
                "owns",
                &[host, ("agent", "unknown")],
                "agent is RuntimeAgent",
                &[Slot::Params],
            )
            .cast("boolean"),
        ],
    );
}
