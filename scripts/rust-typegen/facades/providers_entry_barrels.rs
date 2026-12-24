//! Package entry barrels: each module only re-exports values and types from its implementation
//! modules, so the generated file is the whole entry surface.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};

pub(super) fn node_journal_export(module: &mut Module) {
    let journal = [
        Value("JsonlObservationJournalExporter"),
        Value("recoverJournal"),
        Type("JournalDurabilityMode"),
        Type("JournalRecoveryRecord"),
        Type("JournalRecoveryResult"),
        Type("JournalStats"),
        Type("JsonlObservationJournalOptions"),
    ];
    link(module, true, &journal, "./journal.ts");
    let runtime = [
        Value("jsonlObservationExporter"),
        Value("recoverRuntimeObservationJournal"),
        Type("RuntimeJournalRecoveryRecord"),
        Type("RuntimeJournalRecoveryResult"),
    ];
    link(module, true, &runtime, "./journal/runtime-exporter.ts");
    let lifecycle = [
        Value("installNodeObservabilityLifecycle"),
        Type("NodeLifecycleOptions"),
        Type("NodeLifecycleTarget"),
    ];
    link(module, true, &lifecycle, "./lifecycle.ts");
    let errors = [
        Value("NODE_OBSERVATION_ERROR_CODES"),
        Value("NodeObservationError"),
        Type("NodeObservationErrorCode"),
    ];
    link(module, true, &errors, "./common/errors.ts");
}

pub(super) fn node_diagnostic(module: &mut Module) {
    let wire = [
        Value("createDiagnosticWireLogger"),
        Type("DiagnosticWireLoggerOptions"),
        Type("ProviderWireLogRecord"),
        Type("ProviderWireLogger"),
    ];
    link(module, true, &wire, "./diagnostic/wire-logger.ts");
    let request = [
        Value("combineProviderRequestLoggers"),
        Value("createDailyJsonlRequestLogger"),
        Type("DailyJsonlRequestLogger"),
        Type("DailyJsonlRequestLoggerOptions"),
        Type("ProviderRequestLogLike"),
    ];
    link(module, true, &request, "./diagnostic/request-logger.ts");
}

pub(super) fn browser_index(module: &mut Module) {
    let storage = [
        Value("BROWSER_OBSERVATION_ERROR_CODES"),
        Value("BrowserObservationError"),
        Value("IndexedDbObservationExporter"),
        Type("BrowserObservationErrorCode"),
        Type("BrowserQueueStats"),
        Type("IndexedDbObservationExporterOptions"),
    ];
    link(module, true, &storage, "./storage/indexeddb-exporter.ts");
    link(
        module,
        true,
        &[
            Value("installBrowserObservabilityLifecycle"),
            Type("BrowserLifecycleOptions"),
        ],
        "./lifecycle/browser.ts",
    );
    link(
        module,
        true,
        &[Value("indexedDbObservationExporter")],
        "./runtime/indexeddb-plugin.ts",
    );
}

pub(super) fn otel_index(module: &mut Module) {
    let bridge = [
        Value("OTEL_SEMANTIC_CONVENTIONS_COMMIT"),
        Value("OpenTelemetryBridgeError"),
        Value("createOpenTelemetryBridge"),
        Type("OpenTelemetryBridge"),
        Type("OpenTelemetryBridgeOptions"),
        Type("OpenTelemetryLogEnabledOptions"),
        Type("OpenTelemetryLogger"),
        Type("OpenTelemetryLogRecord"),
    ];
    link(module, true, &bridge, "./bridge.ts");
}

pub(super) fn fetch_index(module: &mut Module) {
    let exporter = [
        Value("FetchObservationExporter"),
        Value("fetchObservationExporter"),
        Type("FetchObservationExporterOptions"),
    ];
    link(module, true, &exporter, "./fetch-exporter.ts");
    link(
        module,
        true,
        &[Value("flushObservabilityWithWaitUntil"), Type("WaitUntil")],
        "./wait-until.ts",
    );
}
