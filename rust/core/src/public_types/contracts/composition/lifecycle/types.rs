//! Core contract schema for `composition/lifecycle/types.ts`.

use crate::public_types::*;

literals! {
    internal inline RuntimeOperationKindKeyValue {
        AgentRun => "agent-run",
        ModelCatalog => "model-catalog",
        ManualCompaction => "manual-compaction",
        TeamOperation => "team-operation",
        EmbeddingCall => "embedding-call",
    }
}

query!(TypeOfRUNTIMEOPERATIONKINDS = RuntimeOperationKindKeyValue => "RUNTIME_OPERATION_KINDS");

alias! {
    exported RuntimeOperationKind = TypeOfRUNTIMEOPERATIONKINDS as Index<TypeOfRUNTIMEOPERATIONKINDS, f64>;
}

record! {
    exported named data RuntimeOperationCloseSummary {
        readonly kind: RuntimeOperationKind => "kind";
        readonly active_at_close: f64 => "activeAtClose";
        readonly aborted: f64 => "aborted";
        readonly settled: f64 => "settled";
        readonly unsettled: f64 => "unsettled";
    }
}

literals! {
    internal inline QuiescenceReportQuiescenceEndValue {
        Settled => "settled",
        Timeout => "timeout",
        CallerAbort => "caller-abort",
    }
}

record! {
    exported named data QuiescenceReport {
        readonly quiescence_end: QuiescenceReportQuiescenceEndValue => "quiescenceEnd";
        readonly deadline_reached: bool => "deadlineReached";
        readonly active_runs_at_close: f64 => "activeRunsAtClose";
        readonly aborted_runs: f64 => "abortedRuns";
        readonly unsettled_runs: f64 => "unsettledRuns";
        readonly operations: ReadonlyArray<RuntimeOperationCloseSummary> => "operations";
    }
}

record! {
    exported named host OperationLease {
        readonly signal: AbortSignal => "signal";
        readonly when_sealed: Promise<Void> => "whenSealed";
        #[doc = "The callback must commit synchronously and must not perform user code or await."]
        method publish: JsFn<(Arg<symbols::Commit, JsFn<(), Void>>,), bool> => "publish";
        method settle: JsFn<(), Void> => "settle";
    }
}

record! {
    exported named host OperationOptions {
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly timeout_ms: f64 => "timeoutMs", "Option::is_none";
    }
}

publish_schema! {
    emit {
        item(RuntimeOperationKind);
        item(RuntimeOperationCloseSummary);
        item(QuiescenceReport);
        item(OperationLease);
        item(OperationOptions);
    }
}
