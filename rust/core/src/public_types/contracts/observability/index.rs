publish_schema! {
    emit {
        binding([type TestObservationExporterOptions] ",");
        section();
        link(type_export [[ObservationDeliveryAck], [ObservationDeliveryBatch], [ObservationExportItem],
            [RunReport], [RunTerminalRecord]] from "../composition/exporter/delivery-types.ts");
        link(type_export [[ObservationExporterPlugin], [ObservationExporterPluginDefinition],
            [RuntimeObservationExporterRegistration]] from "../composition/exporter/types.ts");
        link(type_export [[JsonObject], [JsonValue]] from "../primitives/index.ts");
        link(type_export [[AttemptUsageReport], [ModelCallReport], [ObservationBoundary],
            [ObservationDeliverySummary], [ObservationEvent], [ObservationPort], [ObservationResource],
            [ObservationResourceInput], [SafeErrorRecord], [UsageCounters], [UsageCoverage]] from
            "../observation/index.ts");
        link(type_export [[RuntimeLoggerContext]] from "../composition/logging/logger.ts");
        link(type_export [[RuntimeObservationHealthSnapshot]] from "../composition/observation/health.ts");
        link(type_export [[DiagnosticSnapshot]] from "../composition/runtime/types.ts");
        link(type_export [[RunUsageReport], [UsageEstimationInput], [UsageEstimator], [UsagePolicy]] from
            "../agent/accounting/report.ts");
        link(type_export [[UsageCoverageSummary]] from "../support-safe/error.ts");
        link(type_export [[ContentRedactor], [ExportAck], [FlushResult],
            [IntegrationOperationEvidenceFields], [LoggerContext], [LogLevel], [LogProjection],
            [MetricProjection], [ObservationBatch], [ObservationContentPolicy], [ObservationExporter],
            [ObservationExporterRegistration], [ObservationHealthSnapshot], [ObservationProcessor],
            [Observability], [ObservabilityOptions], [SdkLogger], [TraceProjection]] from "./types.ts");
    }
}
