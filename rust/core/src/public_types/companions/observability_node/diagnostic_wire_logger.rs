use super::super::super::*;

external! { host Date => TypeDate }
external! { data ObservationContentPolicy => TypeObservationContentPolicy }

record! {
    exported named data ProviderWireLogRecord
        index [entries: IndexField<symbols::Key, String, JsonValue> => readonly_index] {
        readonly schema_version: Int<1> => "schemaVersion";
        readonly r#type: String => "type";
        readonly provider: String => "provider";
        readonly timestamp: String => "timestamp";
    }
}

record! {
    exported named host ProviderWireLogger {
        call call: JsFn<(Arg<symbols::Record, ProviderWireLogRecord>,), Promise<Void>> => "";
        method shutdown: JsFn<(), Promise<Void>> => "shutdown";
    }
}

record! {
    exported named host DiagnosticWireLoggerOptions {
        readonly root_dir: String => "rootDir";
        readonly content: ObservationContentPolicy => "content";
        readonly allow_wire_bodies: bool => "allowWireBodies";
        readonly now: JsFn<(), Date> => "now", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        ProviderWireLogRecord,
        ProviderWireLogger,
        DiagnosticWireLoggerOptions,
    ]
}

pub mod symbols {
    symbols! {
        Key => "key",
        Record => "record",
        TypeDate => "Date",
        TypeObservationContentPolicy => "ObservationContentPolicy",
    }
}
