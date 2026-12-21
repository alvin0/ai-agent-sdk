//! Core contract schema for `agent/memory/context-optimizer-types.ts`.

use crate::public_types::contracts::agent::history::types::HistorySnapshot;
use crate::public_types::contracts::agent::tool::evidence_reducer::EvidenceReducer;
use crate::public_types::contracts::agent::tool::output_budget::types::SpillStore;
use crate::public_types::*;

record! {
    exported named data ContextMilestone {
        readonly id: String => "id";
        #[doc = "Inclusive append-only sequence boundary, captured after the completed step."]
        readonly through_seq: f64 => "throughSeq";
        #[doc = "Host-verified state, including decisions and unresolved constraints needed later."]
        readonly summary: String => "summary";
        readonly remaining_turns: f64 => "remainingTurns";
        #[doc = "Same cost units as historyTokenCost; include input/output and summary-model price."]
        readonly compaction_cost: f64 => "compactionCost";
        readonly history_token_cost: f64 => "historyTokenCost", "Option::is_none";
    }
}

literals! {
    internal inline ContextOptimizerOptionsLogResultObject1StatusValue {
        Pass => "pass",
        Fail => "fail",
        Unknown => "unknown",
    }
}

record! {
    internal inline data ContextOptimizerOptionsLogResultObject1Shape {
        readonly status: ContextOptimizerOptionsLogResultObject1StatusValue => "status";
        readonly required_lines: ReadonlyArray<f64> => "requiredLines", "Option::is_none";
    }
}

union! {
    internal inline data ContextOptimizerOptionsLogResultUnion {
        Object1(Box<ContextOptimizerOptionsLogResultObject1Shape>),
        Undefined(Undefined),
    }
}

record! {
    exported named host ContextOptimizerOptions {
        #[doc = "Mount the returned retrievalTool in the same session. Use a store scoped to that session."]
        readonly store: SpillStore => "store";
        readonly observation_threshold_bytes: f64 => "observationThresholdBytes", "Option::is_none";
        readonly summary_bytes: f64 => "summaryBytes", "Option::is_none";
        readonly full_requests: f64 => "fullRequests", "Option::is_none";
        readonly max_observations: f64 => "maxObservations", "Option::is_none";
        readonly max_milestones: f64 => "maxMilestones", "Option::is_none";
        #[doc = "Persist raw snapshots locally/durably before a milestone projection is accepted."]
        readonly archive: JsFn<(Arg<symbols::Snapshot, HistorySnapshot>, Arg<symbols::Milestone,
            ContextMilestone>, Arg<symbols::Signal, AbortSignal>,), Promise<Void>> => "archive", "Option::is_none";
        readonly reducer: EvidenceReducer => "reducer", "Option::is_none";
        #[doc = "Explicitly identify logs and their authoritative outcome; core does not guess exit status."]
        readonly log: JsFn<(Arg<symbols::ToolName, String>, Arg<symbols::Text, String>,),
            ContextOptimizerOptionsLogResultUnion> => "log", "Option::is_none";
        readonly reduction_threshold_bytes: f64 => "reductionThresholdBytes", "Option::is_none";
    }
}

record! {
    exported named data ContextOptimizationMetrics {
        readonly packed_observations: f64 => "packedObservations";
        readonly verified_reductions: f64 => "verifiedReductions";
        readonly rejected_reductions: f64 => "rejectedReductions";
        readonly compacted_milestones: f64 => "compactedMilestones";
        readonly skipped_milestones: f64 => "skippedMilestones";
        #[doc = "Estimate of payload tokens avoided across prepared requests; never billing usage."]
        readonly estimated_tokens_saved: f64 => "estimatedTokensSaved";
    }
}

alias! {
    exported MutableOptimizationMetrics = ContextOptimizationMetrics as Mapped<symbols::Key2,
        KeyOf<ContextOptimizationMetrics>, Index<ContextOptimizationMetrics, Parameter<symbols::Key2>>, false>;
}

publish_schema! {
    emit {
        link(type_only [[HistorySnapshot]] from "../history/types.ts");
        link(type_only [[SpillStore]] from "../tool/output-budget.ts");
        link(type_only [[EvidenceReducer]] from "../tool/evidence-reducer.ts");
        item(ContextMilestone);
        item(ContextOptimizerOptions);
        item(ContextOptimizationMetrics);
        item(MutableOptimizationMetrics);
    }
}
