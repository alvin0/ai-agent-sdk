//! Core contract schema for `agent/team/managed-batch-tool.ts`.

use crate::public_types::WorkerRuntime;
use crate::public_types::*;
schema_ref!(host ManagedWorkerSpawning => "ManagedWorkerSpawning");
schema_ref!(host AgentTeam => "AgentTeam");
schema_ref!(data BatchCoverage [BatchCoverage] => "BatchCoverage");

union! {
    internal inline data BatchToolHostSpawnTimeoutMsUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

union! {
    internal inline data BatchToolHostWaitTimeoutMsUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

union! {
    internal inline data BatchToolHostGuidanceBudgetResultUnion {
        String(String),
        Undefined(Undefined),
    }
}

union! {
    internal inline data BatchToolHostSpawnGuidanceResultUnion {
        String(String),
        Undefined(Undefined),
    }
}

union! {
    internal inline host BatchToolHostOwnerResultUnion {
        Set(Box<Set<WorkerRuntime>>),
        Undefined(Undefined),
    }
}

record! {
    internal named host BatchToolHost {
        readonly spawning: ManagedWorkerSpawning => "spawning";
        readonly team: AgentTeam => "team";
        readonly lead_name: String => "leadName";
        readonly max_workers: f64 => "maxWorkers";
        readonly max_queued: f64 => "maxQueued";
        readonly spawn_timeout_ms: BatchToolHostSpawnTimeoutMsUnion => "spawnTimeoutMs";
        readonly wait_timeout_ms: BatchToolHostWaitTimeoutMsUnion => "waitTimeoutMs";
        method guidance_budget: JsFn<(), BatchToolHostGuidanceBudgetResultUnion> => "guidanceBudget";
        method spawn_guidance: JsFn<(), BatchToolHostSpawnGuidanceResultUnion> => "spawnGuidance";
        method role_schema: JsFn<(), Record<String, Unknown>> => "roleSchema";
        readonly workers: ReadonlyMap<String, WorkerRuntime> => "workers";
        method owner: JsFn<(), BatchToolHostOwnerResultUnion> => "owner";
        method signal: JsFn<(), AbortSignal> => "signal";
        method resume: JsFn<(Arg<symbols::Targets, ReadonlyArray<String>>,), Void> => "resume";
        method notice: JsFn<(Arg<symbols::Coverage, Promise<BatchCoverage>>,), Void> => "notice";
    }
}

publish_schema! {
    emit {
        binding([type ToolDefinition] "");
        section();
        link(type_only [[ManagedWorkerSpawning]] from "./managed-spawn.ts");
        link(type_only [[AgentTeam]] from "./team.ts");
        section();
        link(type_only [[WorkerRuntime]] from "./managed-types.ts");
        section();
        binding([type BatchCoverage] "");
        section();
        item(BatchToolHost);
    }
}
