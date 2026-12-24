//! Team control plane host: the hooks the Rust team glue drives, created once on first use.

use super::super::{Binding::Value, Module, link};
use super::a2a::{Slot, Surface, surfaces};

pub(super) fn host(module: &mut Module) {
    let imports: [(&[&str], &str); 18] = [
        (
            &["deliverProgressEvent", "progressActivity", "registerProgressChannel"],
            "./team-progress-internal.ts",
        ),
        (&["TeamObservation"], "./team-observation.ts"),
        (&["registerTeamObservation"], "./team-observation-internal.ts"),
        (&["TeamResults"], "./team-results.ts"),
        (&["sendTeamMessage"], "./team-delivery.ts"),
        (&["teamInstructions"], "./team-instructions.ts"),
        (&["TeamWork"], "./team-work.ts"),
        (&["TeamRoster"], "./team-roster.ts"),
        (&["evictsOldest", "TeamMailbox"], "./team-mailbox.ts"),
        (&["registerTeamInternals"], "./team-internal.ts"),
        (&["teamTimeouts"], "./team-support.ts"),
        (
            &["recordOutcome", "markPending", "observeAgentEvent"],
            "./team-lifecycle.ts",
        ),
        (&["TeamCoordination"], "./team-coordination.ts"),
        (&["dispatchRemote"], "./team-remote.ts"),
        (&["executeTeamWait"], "./team-wait-operation.ts"),
        (&["TeamTools"], "./team-tools.ts"),
        (
            &[
                "boundedString",
                "positiveInteger",
                "newTeamId",
                "DEFAULT_MIN_WAIT_TIMEOUT_MS",
            ],
            "./common.ts",
        ),
        (&["releaseOnce"], "../../primitives/release.ts"),
    ];
    for (names, path) in imports {
        let values: Vec<_> = names.iter().map(|name| Value(name)).collect();
        link(module, false, &values, path);
    }
    link(
        module,
        false,
        &[Value("teamReceiver")],
        "../../internal/rust-host/run-team-receiver.ts",
    );
    module.line("let originalMembers: (() => readonly unknown[]) | undefined");
    module.line("const createHost = () => ({");
    module.line("  Observation: TeamObservation, Results: TeamResults, Work: TeamWork, Roster: TeamRoster, Mailbox: TeamMailbox,");
    module.line("  Coordination: TeamCoordination, Tools: TeamTools, deliverProgressEvent, progressActivity, registerProgressChannel,");
    module.line("  registerTeamObservation, sendTeamMessage, teamInstructions, evictsOldest, registerTeamInternals, teamTimeouts,");
    module.line("  recordOutcome, markPending, observeAgentEvent, dispatchRemote, executeTeamWait, boundedString, positiveInteger,");
    module.line("  newTeamId, minimumWait: DEFAULT_MIN_WAIT_TIMEOUT_MS, releaseOnce, originalMembers,");
    module.line("})");
    module.line("let host: ReturnType<typeof createHost> | undefined");
    module.line(
        "export function registerMembersMethod(method: () => readonly unknown[]): void { originalMembers = method }",
    );
    let params = &[("instance", "object"), ("method", "string"), ("...args", "unknown[]")];
    surfaces(
        module,
        vec![
            Surface::new("teamBridge", params, "Result", "")
                .bridge("", "teamReceiver")
                .operation("teamControlPlane")
                .layout(&[Slot::Raw("method, instance, ...args")], Some("host ??= createHost()"))
                .type_param("Result"),
        ],
    );
}
