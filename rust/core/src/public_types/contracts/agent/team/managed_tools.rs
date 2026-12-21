//! Core contract schema for `agent/team/managed-tools.ts`.

use crate::public_types::ManagedAgentRole;
use crate::public_types::ManagedAgentSpawnRequest;
use crate::public_types::ManagedAgentTeamOptions;
use crate::public_types::ManagedAgentWorker;
use crate::public_types::ManagedAgentWorkerStatus;
use crate::public_types::WorkerRuntime;
use crate::public_types::*;
schema_ref!(host AgentTeam => "AgentTeam");
schema_ref!(host ManagedLazyTools => "ManagedLazyTools");
schema_ref!(host ManagedWorkerSpawning => "ManagedWorkerSpawning");
schema_ref!(host ManagedSettlements => "ManagedSettlements");
schema_ref!(host ManagedProgress => "ManagedProgress");

union! {
    internal inline data ManagedToolsHostSpawnTimeoutMsUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

union! {
    internal inline data ManagedToolsHostWorkerTimeoutMsUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

union! {
    internal inline host ManagedToolsHostOwnerResultUnion {
        Set(Box<Set<WorkerRuntime>>),
        Undefined(Undefined),
    }
}

record! {
    internal named host ManagedToolsHost {
        mutable options: ManagedAgentTeamOptions => "options";
        mutable team: AgentTeam => "team";
        mutable lead_name: String => "leadName";
        mutable lazy_tools: ManagedLazyTools => "lazyTools";
        mutable spawning: ManagedWorkerSpawning => "spawning";
        mutable settlements: ManagedSettlements => "settlements";
        mutable roles: Map<String, ManagedAgentRole> => "roles";
        mutable max_workers: f64 => "maxWorkers";
        mutable max_queued: f64 => "maxQueued";
        mutable spawn_timeout_ms: ManagedToolsHostSpawnTimeoutMsUnion => "spawnTimeoutMs";
        mutable worker_timeout_ms: ManagedToolsHostWorkerTimeoutMsUnion => "workerTimeoutMs";
        mutable workers: Map<String, WorkerRuntime> => "workers";
        mutable progress: ManagedProgress => "progress";
        method owner: JsFn<(), ManagedToolsHostOwnerResultUnion> => "owner";
        method signal: JsFn<(), AbortSignal> => "signal";
        method spawn: JsFn<(Arg<symbols::Request, ManagedAgentSpawnRequest>, OptArg<symbols::Signal,
            AbortSignal>,), Promise<ManagedAgentWorker>> => "spawn";
        method busy: JsFn<(Arg<symbols::Name, String>,), bool> => "busy";
        method close: JsFn<(Arg<symbols::Name, String>,), Promise<ManagedAgentWorkerStatus>> => "close";
    }
}

publish_schema! {
    emit {
        comment("Assemble model controls without changing the initial lazy catalog.");
        link(type_only [[ToolDefinition]] from "../tool/definition.ts");
        link(type_only [[ManagedAgentTeamOptions], [ManagedAgentRole], [WorkerRuntime],
            [ManagedAgentSpawnRequest], [ManagedAgentWorker], [ManagedAgentWorkerStatus]] from "./managed-types.ts");
        link(type_only [[AgentTeam]] from "./team.ts");
        link(type_only [[ManagedLazyTools]] from "./managed-lazy-tools.ts");
        link(type_only [[ManagedWorkerSpawning]] from "./managed-spawn.ts");
        link(type_only [[ManagedSettlements]] from "./managed-settlements.ts");
        link(type_only [[ManagedProgress]] from "./managed-progress.ts");
        section();
        item(ManagedToolsHost);
    }
}
