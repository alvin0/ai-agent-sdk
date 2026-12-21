use super::super::super::*;
use super::super::observability_node::journal_types::JsonlObservationJournalOptions;

external! { host Date => TypeDate }
external! { host ObservationBoundary => TypeObservationBoundary }

literals! {
    internal inline RuntimeJournalOptionsModeKey {
        Mode => "mode",
    }
}

record! {
    exported named host RuntimeJournalOptions {
        readonly id: String => "id";
        readonly root_dir: String => "rootDir";
        readonly mode: Index<JsonlObservationJournalOptions, RuntimeJournalOptionsModeKey> => "mode";
        readonly max_segment_bytes: f64 => "maxSegmentBytes";
        readonly max_retained_bytes: f64 => "maxRetainedBytes";
        readonly acknowledged_retention_ms: f64 => "acknowledgedRetentionMs";
        readonly sync_interval_ms: f64 => "syncIntervalMs";
        readonly sync_record_count: f64 => "syncRecordCount";
        readonly now: JsFn<(), Date> => "now";
        readonly segment_id: JsFn<(), String> => "segmentId";
        readonly supported_boundaries: ReadonlyArray<ObservationBoundary> => "supportedBoundaries";
    }
}

literals! {
    internal inline OptionPlanShapeArgument2 {
        Now => "now",
        SegmentId => "segmentId",
    }
}

alias! {
    internal OptionPlan = Omit<RuntimeJournalOptions, OptionPlanShapeArgument2>;
}

literals! {
    internal inline LimitPlanShapeArgument2 {
        Id => "id",
        RootDir => "rootDir",
        Mode => "mode",
        SupportedBoundaries => "supportedBoundaries",
    }
}

alias! {
    internal LimitPlan = Omit<OptionPlan, LimitPlanShapeArgument2>;
}

publish! {
    emit_0
    imports []
    items [
        RuntimeJournalOptions,
        OptionPlan,
        LimitPlan,
    ]
}

pub mod symbols {
    symbols! {
        TypeDate => "Date",
        TypeObservationBoundary => "ObservationBoundary",
    }
}
