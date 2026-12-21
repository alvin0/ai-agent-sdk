use super::super::super::*;

external! { host IDBFactory => TypeIdbFactory }
external! { data ObservationEvent => TypeObservationEvent }

literals! {
    internal inline BrowserObservationErrorCodeValue {
        Quota => "OBSERVABILITY_BROWSER_QUOTA",
        Unavailable => "OBSERVABILITY_EXPORT_FAILED",
    }
}

alias! {
    exported BrowserObservationErrorCode = BrowserObservationErrorCodeValue as
        Index<
            ValueQuery<symbols::ValueBrowserObservationErrorCodes>,
            KeyOf<ValueQuery<symbols::ValueBrowserObservationErrorCodes>>,
        >;
}

publish! {
    emit_0
    imports []
    items [
        BrowserObservationErrorCode,
    ]
}

record! {
    exported named host IndexedDbObservationExporterOptions {
        readonly id: String => "id", "Option::is_none";
        readonly database_name: String => "databaseName", "Option::is_none";
        readonly indexed_db: IDBFactory => "indexedDB", "Option::is_none";
        readonly max_events: f64 => "maxEvents", "Option::is_none";
        readonly max_bytes: f64 => "maxBytes", "Option::is_none";
        readonly open_timeout_ms: f64 => "openTimeoutMs", "Option::is_none";
    }
}

record! {
    exported named data BrowserQueueStats {
        readonly event_count: f64 => "eventCount";
        readonly total_bytes: f64 => "totalBytes";
        readonly batch_count: f64 => "batchCount";
    }
}

literals! {
    internal inline UsageRecordKeyLiteral {
        Usage => "usage",
    }
}

projected! { UsageRecordKeyType = UsageRecordKeyLiteral as ValueQuery<symbols::ValueUsageKey>; }

record! {
    exported named data UsageRecord {
        readonly key: UsageRecordKeyType => "key";
        mutable event_count: f64 => "eventCount";
        mutable total_bytes: f64 => "totalBytes";
        mutable next_order: f64 => "nextOrder";
    }
}

literals! {
    internal inline EventRecordItemKind {
        Event => "event",
        RunRecord => "run-record",
    }
}

literals! {
    internal inline EventRecordPriorityKey {
        Priority => "priority",
    }
}

record! {
    exported named data EventRecord {
        readonly item_kind: EventRecordItemKind => "itemKind";
        readonly run_id: String => "runId";
        readonly sequence: f64 => "sequence";
        readonly event_id: String => "eventId";
        readonly priority: Index<ObservationEvent, EventRecordPriorityKey> => "priority";
        readonly order: f64 => "order";
        readonly bytes: f64 => "bytes";
        readonly payload_json: String => "payloadJson";
        mutable batch_id: String => "batchId", "Option::is_none";
    }
}

record! {
    exported named data BatchRecord {
        readonly batch_id: String => "batchId";
        readonly created_at: String => "createdAt";
        readonly event_ids: ReadonlyArray<String> => "eventIds";
        readonly order: f64 => "order";
    }
}

literals! {
    internal inline ItemIdentityItemKindKey {
        ItemKind => "itemKind",
    }
}

literals! {
    internal inline ItemIdentityPriorityKey {
        Priority => "priority",
    }
}

record! {
    exported named data ItemIdentity {
        readonly item_kind: Index<EventRecord, ItemIdentityItemKindKey> => "itemKind";
        readonly run_id: String => "runId";
        readonly sequence: f64 => "sequence";
        readonly id: String => "id";
        readonly priority: Index<ObservationEvent, ItemIdentityPriorityKey> => "priority";
    }
}

publish! {
    emit_1
    imports []
    items [
        IndexedDbObservationExporterOptions,
        BrowserQueueStats,
        UsageRecord,
        EventRecord,
        BatchRecord,
        ItemIdentity,
    ]
}

pub mod symbols {
    symbols! {
        TypeIdbFactory => "IDBFactory",
        TypeObservationEvent => "ObservationEvent",
        ValueBrowserObservationErrorCodes => "BROWSER_OBSERVATION_ERROR_CODES",
        ValueUsageKey => "USAGE_KEY",
    }
}
