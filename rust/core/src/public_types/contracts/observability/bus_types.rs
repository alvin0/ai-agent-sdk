//! Core contract schema for `observability/bus-types.ts`.

use crate::public_types::contracts::observability::types::FlushResult;
use crate::public_types::contracts::observability::types::ObservabilityOptions;
use crate::public_types::contracts::observation::event::ObservationEvent;
use crate::public_types::contracts::observation::event::SafeErrorRecord;
use crate::public_types::contracts::primitives::background_drain::DrainStepOutcome;
use crate::public_types::*;

record! {
    exported named host QueueEntry {
        readonly event: Bare<ObservationEvent, symbols::ObservationEvent> => "event";
        readonly bytes: f64 => "bytes";
        readonly pending: Set<String> => "pending";
        readonly protected: bool => "protected";
    }
}

record! {
    exported named data MutableHealth {
        mutable accepted: f64 => "accepted";
        mutable exported: f64 => "exported";
        mutable dropped_verbose: f64 => "droppedVerbose";
        mutable dropped_normal: f64 => "droppedNormal";
        mutable critical_rejected: f64 => "criticalRejected";
        mutable processor_failures: f64 => "processorFailures";
        mutable exporter_failures: f64 => "exporterFailures";
        mutable flush_timeouts: f64 => "flushTimeouts";
        mutable last_export_at: String => "lastExportAt", "Option::is_none";
        mutable last_failure: SafeErrorRecord => "lastFailure", "Option::is_none";
        mutable required_failure: bool => "requiredFailure";
    }
}

record! {
    exported named data FlushOutcome extends [FlushResult] flatten [base: FlushResult] {
        readonly required_complete: bool => "requiredComplete";
        #[doc = "How a background step went, for its pacing; never part of a public result."]
        readonly step: DrainStepOutcome => "step";
    }
}

literals! {
    internal inline BusOptionsPart1ValueArgument2Value {
        Content => "content",
        IncludeErrorStacks => "includeErrorStacks",
        MinimumLogLevel => "minimumLogLevel",
        MaxQueueEvents => "maxQueueEvents",
        MaxQueueBytes => "maxQueueBytes",
        MaxBatchEvents => "maxBatchEvents",
        MaxBatchBytes => "maxBatchBytes",
        FlushTimeoutMs => "flushTimeoutMs",
        ShutdownTimeoutMs => "shutdownTimeoutMs",
    }
}

literals! {
    internal inline BusOptionsPart2Argument2Value {
        Redactors => "redactors",
        OnHealthChange => "onHealthChange",
        OpenSpan => "openSpan",
    }
}

alias! {
    exported BusOptions = And<Required<Pick<ObservabilityOptions, BusOptionsPart1ValueArgument2Value>>,
        Pick<ObservabilityOptions, BusOptionsPart2Argument2Value>>;
}

publish_schema! {
    emit {
        link(type_only [[DrainStepOutcome]] from "../primitives/background-drain.ts");
        link(type_only [[ObservationEvent], [SafeErrorRecord]] from "../observation/index.ts");
        link(type_only [[FlushResult], [ObservabilityOptions]] from "./types.ts");
        item(QueueEntry);
        item(MutableHealth);
        item(FlushOutcome);
        item(BusOptions);
    }
}
