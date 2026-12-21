use super::super::super::*;

external! { data ObservationEvent => TypeObservationEvent }
external! { data ObservationExportItem => TypeObservationExportItem }

literals! {
    exported named RuntimeFrameKind {
        Event => "event",
        RunTerminalRecord => "run-terminal-record",
    }
}

record! {
    exported named data RuntimeJournalRecord {
        readonly segment: String => "segment";
        readonly line: f64 => "line";
        readonly kind: RuntimeFrameKind => "kind";
        readonly id: String => "id";
        readonly key: String => "key";
        readonly item: ObservationExportItem => "item";
        readonly payload_json: String => "payloadJson";
    }
}

literals! {
    internal inline CapturedRuntimeItemBase1Argument2 {
        Kind => "kind",
        Id => "id",
        Key => "key",
        PayloadJson => "payloadJson",
    }
}

literals! {
    internal inline CapturedRuntimeItemPriorityKey {
        Priority => "priority",
    }
}

record! {
    exported named data CapturedRuntimeItem
        extends [Pick<RuntimeJournalRecord, CapturedRuntimeItemBase1Argument2>]
        flatten [base: Pick<RuntimeJournalRecord, CapturedRuntimeItemBase1Argument2>] {
        readonly priority: Index<ObservationEvent, CapturedRuntimeItemPriorityKey> => "priority";
        readonly payload_hash: String => "payloadHash";
        readonly line: String => "line";
    }
}

publish! {
    emit_0
    imports []
    items [
        RuntimeFrameKind,
        RuntimeJournalRecord,
        CapturedRuntimeItem,
    ]
}

pub mod symbols {
    symbols! {
        TypeObservationEvent => "ObservationEvent",
        TypeObservationExportItem => "ObservationExportItem",
    }
}
