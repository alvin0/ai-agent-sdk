//! Core contract schema for `agent/team/managed-worker-host.ts`.

use crate::public_types::ManagedAgentTeamOptions;
use crate::public_types::WorkerRuntime;
use crate::public_types::*;
schema_ref!(host AgentTeam => "AgentTeam");

union! {
    internal inline data ManagedWorkerHostWorkerTimeoutMsUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

union! {
    internal inline data ManagedWorkerHostSpawnTimeoutMsUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

record! {
    internal named host ManagedWorkerHost {
        readonly options: ManagedAgentTeamOptions => "options";
        readonly team: AgentTeam => "team";
        readonly signal: AbortSignal => "signal";
        readonly worker_runtimes: ReadonlyMap<String, WorkerRuntime> => "workerRuntimes";
        readonly lead_name: String => "leadName";
        readonly worker_timeout_ms: ManagedWorkerHostWorkerTimeoutMsUnion => "workerTimeoutMs";
        readonly observer_timeout_ms: f64 => "observerTimeoutMs";
        readonly spawn_timeout_ms: ManagedWorkerHostSpawnTimeoutMsUnion => "spawnTimeoutMs";
        readonly max_dependency_report_bytes: f64 => "maxDependencyReportBytes";
        method notify_lead: JsFn<(Arg<symbols::Runtime, WorkerRuntime>,), Promise<Void>> => "notifyLead";
        method release_dependents: JsFn<(Arg<symbols::Runtime, WorkerRuntime>,), Promise<Void>> => "releaseDependents";
    }
}

publish_schema! {
    emit {
        link(type_only [[AgentResponse]] from "../define/session.ts");
        link(type_only [[AgentTeam]] from "./team.ts");
        link(type_only [[ManagedAgentTeamOptions], [WorkerRuntime]] from "./managed-types.ts");
        section();
        item(ManagedWorkerHost);
    }
}
