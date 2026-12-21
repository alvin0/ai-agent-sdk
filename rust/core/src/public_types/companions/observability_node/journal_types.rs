use super::super::super::*;

external! { host Date => TypeDate }
external! { data ObservationEvent => TypeObservationEvent }

publish_exports! {
    emit_0 named [
        [SegmentState],
    ] from "./private-types.ts"
}

record! {
    exported named data JournalStats {
        readonly segment_count: f64 => "segmentCount";
        readonly retained_bytes: f64 => "retainedBytes";
        readonly unacknowledged_events: f64 => "unacknowledgedEvents";
        readonly current_segment: String => "currentSegment", "Option::is_none";
    }
}

literals! {
    exported named JournalDurabilityMode {
        Operational => "operational",
        Reliable => "reliable",
        Audit => "audit",
    }
}

record! {
    exported named host JsonlObservationJournalOptions {
        readonly id: String => "id", "Option::is_none";
        readonly root_dir: String => "rootDir";
        readonly mode: JournalDurabilityMode => "mode";
        readonly max_segment_bytes: f64 => "maxSegmentBytes", "Option::is_none";
        readonly max_retained_bytes: f64 => "maxRetainedBytes", "Option::is_none";
        readonly acknowledged_retention_ms: f64 => "acknowledgedRetentionMs", "Option::is_none";
        readonly sync_interval_ms: f64 => "syncIntervalMs", "Option::is_none";
        readonly sync_record_count: f64 => "syncRecordCount", "Option::is_none";
        readonly now: JsFn<(), Date> => "now", "Option::is_none";
        readonly segment_id: JsFn<(), String> => "segmentId", "Option::is_none";
    }
}

record! {
    exported named data JournalRecoveryRecord {
        readonly segment: String => "segment";
        readonly line: f64 => "line";
        readonly event: ObservationEvent => "event";
        readonly payload_json: String => "payloadJson";
    }
}

record! {
    exported named data JournalRecoveryResult {
        readonly records: ReadonlyArray<JournalRecoveryRecord> => "records";
        readonly quarantined_segments: ReadonlyArray<String> => "quarantinedSegments";
        readonly truncated_segments: ReadonlyArray<String> => "truncatedSegments";
    }
}

publish! {
    emit_1
    imports []
    items [
        JournalStats,
        JournalDurabilityMode,
        JsonlObservationJournalOptions,
        JournalRecoveryRecord,
        JournalRecoveryResult,
    ]
}

pub mod symbols {
    symbols! {
        TypeDate => "Date",
        TypeObservationEvent => "ObservationEvent",
    }
}
