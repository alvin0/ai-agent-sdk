//! Map live JS facts to portable lifetime decisions. The finite compiler
//! drops irrelevant reads and checks the generated branches against Rust.
use super::entry::plan::lifetimes as plans;
use super::{Module, capture_tree::decision};

// Tool lifetimes are evaluated by the active Rust binding. Only the
// vocabulary of possible replies belongs in the declarations.
fn outcome_type<const N: usize>(m: &mut Module, name: &str, verdict: fn([bool; N]) -> &'static str) {
    let labels = (0..1_usize << N)
        .map(|mask| super::quote(verdict(std::array::from_fn(|i| mask & (1 << i) != 0))))
        .collect::<std::collections::BTreeSet<_>>();
    let union = labels.into_iter().collect::<Vec<_>>().join(" | ");
    m.line(&format!("export type {name} = {union}"));
}

pub(super) fn emit(m: &mut Module) {
    outcome_type(m, "ToolWaveOutcome", plans::tool_wave);
    outcome_type(m, "ToolSlotOutcome", plans::settlement);
    outcome_type(m, "ToolCleanupOutcome", plans::cleanup);
    checkpoints(m);
    decision(
        m,
        "catalogReceipt",
        "context: boolean | undefined, pair: boolean | undefined, facts: ReadonlyArray<{ context?: boolean }> | undefined",
        [
            "context === true",
            "pair === true",
            "facts !== undefined",
            "facts!.some(row => row.context)",
        ],
        plans::catalog_receipt,
    );
    decision(
        m,
        "restoreLease",
        "existing: { sealed?: true } | undefined, owner: AgentSession",
        ["existing !== undefined", "existing!.sealed === true", "owner.isRunning"],
        plans::restore_lease,
    );
    decision(
        m,
        "effectSignal",
        "plan: unknown, first: unknown, signal: AbortSignal",
        [
            "plan === 'commit'",
            "first !== undefined",
            "signal.aborted",
            "plan === 'cleanup'",
        ],
        plans::effect_signal,
    );
    decision(
        m,
        "hookReply",
        "aborted: boolean, reply: Completion",
        [
            "aborted",
            "reply.kind === 'failure'",
            "reply.diagnostic.code === 'HOOK_TEARDOWN_TIMEOUT'",
        ],
        plans::hook_reply,
    );
    decision(
        m,
        "dispatchAbort",
        "entered: boolean, signal: AbortSignal, model: { openedModel: boolean }, effects: readonly { kind: string }[]",
        [
            "entered",
            "signal.aborted",
            "model.openedModel",
            "effects.length === 1",
            "effects[0]?.kind === 'beforeStep'",
        ],
        plans::dispatch_abort,
    );
}

fn checkpoints(m: &mut Module) {
    use super::entry::plan::steps::checkpoint_result;
    decision(
        m,
        "checkpointResult",
        "expired: boolean, failed: boolean, teardown: boolean",
        ["expired", "failed", "teardown"],
        checkpoint_result,
    );
}
