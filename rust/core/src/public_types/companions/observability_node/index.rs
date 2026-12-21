publish_exports! {
    emit_0 bindings [
        [type JournalDurabilityMode],
        [type JournalRecoveryRecord],
        [type JournalRecoveryResult],
        [type JournalStats],
        [type RuntimeJournalRecoveryRecord],
        [type RuntimeJournalRecoveryResult],
        [type JsonlObservationJournalOptions],
    ]
}

publish_exports! {
    emit_1 bindings [
        [type DiagnosticWireLoggerOptions],
        [type ProviderWireLogRecord],
        [type ProviderWireLogger],
    ]
}

publish_exports! {
    emit_2 bindings [
        [type DailyJsonlRequestLogger],
        [type DailyJsonlRequestLoggerOptions],
        [type ProviderRequestLogLike],
    ]
}

publish_exports! {
    emit_3 bindings [
        [type NodeLifecycleOptions],
        [type NodeLifecycleTarget],
        [type NodeObservationErrorCode],
    ]
}
