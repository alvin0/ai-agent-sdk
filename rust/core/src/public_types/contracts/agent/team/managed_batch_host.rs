//! Core contract schema for `agent/team/managed-batch-host.ts`.

use crate::public_types::ManagedAgentSpawnRequest;
use crate::public_types::ResolvedManagedAgentSpawnRequest;
use crate::public_types::contracts::agent::team::team_timeline::TeamSpawnRejection;
use crate::public_types::*;
schema_ref!(data BatchWorkerView [BatchWorkerView] => "BatchWorkerView");

generic_record! {
    exported named host BatchSpawnHost<T (T) [] []> {
        readonly max_workers: f64 => "maxWorkers";
        readonly max_queued: f64 => "maxQueued";
        readonly busy: f64 => "busy";
        readonly queued: f64 => "queued";
        method rejected: JsFn<(Arg<symbols::Request, ManagedAgentSpawnRequest>, Arg<symbols::Reason,
            TeamSpawnRejection>, Arg<symbols::Code, String>,), Void> => "rejected";
        method resolve: JsFn<(Arg<symbols::Request, ManagedAgentSpawnRequest>, Arg<symbols::Reserved,
            ReadonlySet<String>>,), ResolvedManagedAgentSpawnRequest> => "resolve";
        method check: JsFn<(Arg<symbols::Request, ResolvedManagedAgentSpawnRequest>,), Void> => "check";
        method prepare: JsFn<(Arg<symbols::Request, ResolvedManagedAgentSpawnRequest>, Arg<symbols::Queued,
            bool>,), T> => "prepare";
        method finish: JsFn<(Arg<symbols::Prepared, T>,), Void> => "finish";
        method warnings: JsFn<(Arg<symbols::Prepared, T>,), ReadonlyArray<String>> => "warnings";
        method start: JsFn<(Arg<symbols::Prepared, T>, Arg<symbols::Warnings, ReadonlyArray<String>>,),
            Promise<BatchWorkerView>> => "start";
        method enqueue: JsFn<(Arg<symbols::Prepared, T>, Arg<symbols::Warnings, ReadonlyArray<String>>,),
            Void> => "enqueue";
    }
}

publish_schema! {
    emit {
        link(type_only [[ManagedAgentSpawnRequest], [ManagedAgentWorker], [ResolvedManagedAgentSpawnRequest],
            [WorkerRuntime]] from "./managed-types.ts");
        link(type_only [[BatchSpawnCallbacks], [BatchWorkerView]] from "./managed-batch-spawn.ts");
        section();
        link(type_only [[TeamSpawnRejection]] from "./team-timeline.ts");
        item(BatchSpawnHost<Parameter<symbols::T>>);
    }
}
