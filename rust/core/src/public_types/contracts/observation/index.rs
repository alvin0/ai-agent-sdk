publish_schema! {
    emit {
        binding([type CorrelationContext] ",");
        binding([type ObservationRunScope] ",");
        binding([type SpanId] ",");
        binding([type TraceId] ",");
        section();
        binding([type ObservationEvent] ",");
        binding([type ObservationEventName] ",");
        binding([type ObservationPhase] ",");
        binding([type ObservationPriority] ",");
        binding([type ObservationResourceInput] ",");
        binding([type ObservationResource] ",");
        binding([type OperationStatus] ",");
        binding([type SafeErrorRecord] ",");
        section();
        binding([type CaptureReceipt] ",");
        binding([type DeliveryMode] ",");
        binding([type ObservationBoundary] ",");
        binding([type ObservationDeliverySummary] ",");
        binding([type ObservationPort] ",");
        binding([type ObservationSpan] ",");
        binding([type ObservationSpanName] ",");
        binding([type OpenObservationSpanInput] ",");
        section();
        binding([type ModelCallHandle] ",");
        binding([type ModelCallReport] ",");
        binding([type ModelInvocationContext] ",");
        binding([type EndProviderAttemptInput] ",");
        binding([type ProviderAttemptHandle] ",");
        binding([type ProviderRetryScheduledInput] ",");
        binding([type StartProviderAttemptInput] ",");
        section();
        binding([type AttemptUsageReport] ",");
        binding([type DispatchState] ",");
        binding([type UsageAdditionResult] ",");
        binding([type UsageCounters] ",");
        binding([type UsageCoverage] ",");
        binding([type UsageValidationResult] ",");
    }
}
