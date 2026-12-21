use super::{Module, Type, Value, link};

barrel! { observation {
    "./context.ts" => [
        Value("createOperationId"),
        Value("createObservationRunScope"),
        Value("createSpanId"),
        Value("createTraceId"),
        Value("freezeCorrelation"),
        Value("isSpanId"),
        Value("isTraceId"),
        Value("traceparent"),
        Type("CorrelationContext"),
        Type("ObservationRunScope"),
        Type("SpanId"),
        Type("TraceId"),
    ];
    "./event.ts" => [
        Value("safeErrorRecord"),
        Type("ObservationEvent"),
        Type("ObservationEventName"),
        Type("ObservationPhase"),
        Type("ObservationPriority"),
        Type("ObservationResourceInput"),
        Type("ObservationResource"),
        Type("OperationStatus"),
        Type("SafeErrorRecord"),
    ];
    "./port.ts" => [
        Value("NOOP_OBSERVATION_PORT"),
        Value("createCoreSpan"),
        Value("disabledDeliverySummary"),
        Value("validObservationSpan"),
        Value("snapshotObservationSpan"),
        Value("validateCaptureReceipt"),
        Type("CaptureReceipt"),
        Type("DeliveryMode"),
        Type("ObservationBoundary"),
        Type("ObservationDeliverySummary"),
        Type("ObservationPort"),
        Type("ObservationSpan"),
        Type("ObservationSpanName"),
        Type("OpenObservationSpanInput"),
    ];
    "./report.ts" => [
        Value("ModelCallObservationError"),
        Value("OBSERVATION_ERROR_CODES"),
        Type("ModelCallHandle"),
        Type("ModelCallReport"),
        Type("ModelInvocationContext"),
        Type("EndProviderAttemptInput"),
        Type("ProviderAttemptHandle"),
        Type("ProviderRetryScheduledInput"),
        Type("StartProviderAttemptInput"),
    ];
    "./usage.ts" => [
        Value("addUsageCounters"),
        Value("classifyUsageCoverage"),
        Value("hasUsageCounters"),
        Value("possiblyBilledAttemptsWithoutUsage"),
        Value("validateUsageCounters"),
        Type("AttemptUsageReport"),
        Type("DispatchState"),
        Type("UsageAdditionResult"),
        Type("UsageCounters"),
        Type("UsageCoverage"),
        Type("UsageValidationResult"),
    ];
} }

barrel! { observability {
    "./bus.ts" => [
        Value("createObservability"),
    ];
    "./exporters.ts" => [
        Value("MemoryObservationExporter"),
        Value("TestObservationExporter"),
        Type("TestObservationExporterOptions"),
    ];
    "./projections.ts" => [
        Value("projectLog"),
        Value("projectMetrics"),
        Value("projectTrace"),
    ];
    "../composition/exporter/definition.ts" => [
        Value("defineObservationExporter"),
    ];
    "../composition/exporter/types.ts" => [
        Value("OBSERVATION_EXPORTER_API_VERSION"),
    ];
    "../composition/exporter/delivery-types.ts" => [
        Type("ObservationDeliveryAck"),
        Type("ObservationDeliveryBatch"),
        Type("ObservationExportItem"),
        Type("RunReport"),
        Type("RunTerminalRecord"),
    ];
    "../composition/exporter/types.ts" => [
        Type("ObservationExporterPlugin"),
        Type("ObservationExporterPluginDefinition"),
        Type("RuntimeObservationExporterRegistration"),
    ];
    "../primitives/index.ts" => [
        Type("JsonObject"),
        Type("JsonValue"),
    ];
    "../observation/index.ts" => [
        Type("AttemptUsageReport"),
        Type("ModelCallReport"),
        Type("ObservationBoundary"),
        Type("ObservationDeliverySummary"),
        Type("ObservationEvent"),
        Type("ObservationPort"),
        Type("ObservationResource"),
        Type("ObservationResourceInput"),
        Type("SafeErrorRecord"),
        Type("UsageCounters"),
        Type("UsageCoverage"),
    ];
    "../composition/logging/logger.ts" => [
        Type("RuntimeLoggerContext"),
    ];
    "../composition/observation/health.ts" => [
        Type("RuntimeObservationHealthSnapshot"),
    ];
    "../composition/runtime/types.ts" => [
        Type("DiagnosticSnapshot"),
    ];
    "../agent/accounting/report.ts" => [
        Type("RunUsageReport"),
        Type("UsageEstimationInput"),
        Type("UsageEstimator"),
        Type("UsagePolicy"),
    ];
    "../support-safe/error.ts" => [
        Type("UsageCoverageSummary"),
    ];
    "./types.ts" => [
        Type("ContentRedactor"),
        Type("ExportAck"),
        Type("FlushResult"),
        Type("IntegrationOperationEvidenceFields"),
        Type("LoggerContext"),
        Type("LogLevel"),
        Type("LogProjection"),
        Type("MetricProjection"),
        Type("ObservationBatch"),
        Type("ObservationContentPolicy"),
        Type("ObservationExporter"),
        Type("ObservationExporterRegistration"),
        Type("ObservationHealthSnapshot"),
        Type("ObservationProcessor"),
        Type("Observability"),
        Type("ObservabilityOptions"),
        Type("SdkLogger"),
        Type("TraceProjection"),
    ];
} }

barrel! { plugin {
    "./provider-plugin.ts" => [
        Value("PLUGIN_ERROR_CODES"),
        Value("PluginError"),
        Type("AdapterRegistrationHandle"),
        Type("ModelProviderPlugin"),
        Type("ModelProviderRegistrar"),
        Type("PluginRegistrationHandle"),
        Type("StreamMiddleware"),
    ];
} }

barrel! { async_exports {
    "./settlement.ts" => [
        Value("waitForSettlement"),
    ];
} }

barrel! { http {
    "./api-key.ts" => [
        Value("assertUsableApiKey"),
        Value("normalizeApiKey"),
        Type("ApiKeyCheck"),
        Type("ApiKeyRejection"),
    ];
    "./attribution.ts" => [
        Value("APP_IDENTITY"),
        Value("SDK_VERSION"),
        Value("attributionHeaders"),
        Value("userAgent"),
        Type("AppIdentity"),
    ];
} }

barrel! { provider {
    "./contract/adapter.ts" => [
        Value("ModelAdapter"),
    ];
    "./errors/agent-sdk-error.ts" => [
        Value("AgentSdkError"),
    ];
    "./runtime/registry.ts" => [
        Value("ModelRegistry"),
    ];
    "./composition/credential/index.ts" => [
        Value("CREDENTIAL_CAPABILITY_API_VERSION"),
        Value("defineCredentialSource"),
        Value("defineCredentialStore"),
    ];
    "./composition/embedding/definition.ts" => [
        Value("defineEmbeddingProviderPlugin"),
    ];
    "./composition/embedding/plugin-types.ts" => [
        Value("EMBEDDING_PROVIDER_PLUGIN_API_VERSION"),
    ];
    "./composition/provider/definition.ts" => [
        Value("defineModelProviderPlugin"),
    ];
    "./composition/provider/failover.ts" => [
        Value("failoverProviderPlugin"),
        Type("FailoverProviderMember"),
        Type("FailoverProviderOptions"),
    ];
    "./composition/provider/types.ts" => [
        Value("PROVIDER_PLUGIN_API_VERSION"),
    ];
    "./composition/credential/index.ts" => [
        Type("CredentialCommitInput"),
        Type("CredentialCommitResult"),
        Type("CredentialInput"),
        Type("CredentialOperationOptions"),
        Type("CredentialRecord"),
        Type("CredentialSource"),
        Type("CredentialStore"),
        Type("CredentialStoreDefinition"),
    ];
    "./composition/embedding/plugin-types.ts" => [
        Type("ComposableEmbeddingProviderPlugin"),
        Type("ComposableEmbeddingProviderRegistrar"),
        Type("ComposableRuntimeProviderPlugin"),
        Type("EmbeddingProviderPluginDefinition"),
        Type("EmbeddingProviderRegistrar"),
    ];
    "./composition/provider/types.ts" => [
        Type("ComposableModelProviderPlugin"),
        Type("ComposableModelProviderRegistrar"),
        Type("ModelProviderPluginDefinition"),
        Type("ModelTarget"),
    ];
    "./index.ts" => [
        Type("AdapterRegistrationHandle"),
        Type("EndProviderAttemptInput"),
        Type("GenerateOptions"),
        Type("ModelInfo"),
        Type("ModelInvocationContext"),
        Type("ModelModality"),
        Type("ModelProviderPlugin"),
        Type("ModelProviderRegistrar"),
        Type("ModelReasoningInfo"),
        Type("ModelToolSchema"),
        Type("NativeImageGenerationTool"),
        Type("NativeToolName"),
        Type("NativeToolSchema"),
        Type("NativeToolSchemaMap"),
        Type("NativeWebSearchTool"),
        Type("PreparedAdapterCall"),
        Type("ProviderAttemptHandle"),
        Type("ProviderInfo"),
        Type("ProviderRequestId"),
        Type("ResolvedModelInfo"),
        Type("ResolvedRetryPolicy"),
        Type("RetryPolicyConfig"),
        Type("SdkLogger"),
        Type("StartProviderAttemptInput"),
        Type("StreamChunk"),
        Type("StreamMiddleware"),
        Type("ToolChoice"),
        Type("UsageCounters"),
        Type("WebSearchLocation"),
    ];
} }

barrel! { privacy {
    "../observation/privacy.ts" => [];
} }
