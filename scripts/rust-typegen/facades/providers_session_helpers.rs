//! Agent session support facades: idle waiters, the run ledger and the
//! session lease. Each forwards to the Rust `agentHelpers` glue's `session` family.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Slot, Surface, declared_class, surfaces};
use super::codex_surface::{hook_factory, verbatim};

const ACTION_PARAMS: &[Slot] = &[Slot::Action, Slot::Params];
const ACTION_THIS_PARAMS: &[Slot] = &[Slot::Action, Slot::Raw("this"), Slot::Params];

fn helper(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("", "agentGlue")
        .operation("agentHelpers")
        .layout(ACTION_PARAMS, Some("hooks()"))
}

fn glue(module: &mut Module) {
    link(module, false, &[Value("agentGlue")], "../../agent/mode/glue.ts");
}

pub(super) fn idle_state(module: &mut Module) {
    glue(module);
    let member = |name, params, result, action| {
        helper(name, params, result, action)
            .layout(ACTION_THIS_PARAMS, Some("{}"))
            .method()
    };
    let fields = [
        "private readonly waiters: Set<() => void>",
        "private readonly isRunning: () => boolean",
    ];
    declared_class(
        module,
        "SessionIdleState",
        &fields,
        vec![
            member(
                "constructor",
                &[("isRunning", "() => boolean")],
                "void",
                "session.idle.init",
            )
            .constructor(),
            member(
                "whenIdle",
                &[("signal?", "AbortSignal")],
                "Promise<void>",
                "session.idle.when",
            ),
            member("release", &[], "void", "session.idle.release"),
        ],
    );
}

pub(super) fn accounting(module: &mut Module) {
    link(
        module,
        false,
        &[Type("AgentDefinition")],
        "../../agent/define/definition.ts",
    );
    link(
        module,
        false,
        &[Type("AgentRuntimeLimits"), Type("AgentSessionOptions")],
        "../../agent/define/session-contract.ts",
    );
    link(
        module,
        false,
        &[Type("RuntimeSessionConfiguration")],
        "./agent-session-runtime-binding.ts",
    );
    link(module, false, &[Value("RunLedger")], "../../agent/accounting/ledger.ts");
    glue(module);
    hook_factory(module, &["RunLedger"]);
    verbatim(
        module,
        "export interface SessionLedgerInput {
  readonly definition: AgentDefinition
  readonly options: AgentSessionOptions
  readonly runtimeLimits: Readonly<AgentRuntimeLimits>
  readonly conversationId: string
  readonly runtime?: RuntimeSessionConfiguration
}",
    );
    surfaces(
        module,
        vec![helper(
            "createSessionLedger",
            &[("input", "SessionLedgerInput")],
            "RunLedger",
            "session.ledger",
        )],
    );
}

pub(super) fn lease(module: &mut Module) {
    link(
        module,
        false,
        &[Value("getPersistentRustRuntime"), Type("RuntimeLeaseState")],
        "../rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Value("agentPolicy"), Value("requireAgentRuntime")],
        "./agent-policy.ts",
    );
    glue(module);
    hook_factory(
        module,
        &["agentPolicy", "requireAgentRuntime", "getPersistentRustRuntime"],
    );
    surfaces(
        module,
        vec![helper("createSessionLease", &[], "RuntimeLeaseState", "session.lease")],
    );
}
