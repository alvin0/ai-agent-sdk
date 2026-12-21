use super::super::super::*;

external! { host Context => TypeContext }
external! { host Counter => TypeCounter }
external! { host Histogram => TypeHistogram }
external! { host Meter => TypeMeter }
external! { data ObservationContentPolicy => TypeObservationContentPolicy }
external! { host ObservationPort => TypeObservationPort }
external! { host ObservationProcessor => TypeObservationProcessor }
external! { data OperationStatus => TypeOperationStatus }
external! { data SafeErrorRecord => TypeSafeErrorRecord }
external! { host Span => TypeSpan }
external! { data SpanContext => TypeSpanContext }
external! { host Tracer => TypeTracer }

record! {
    exported named host OpenTelemetryBridgeOptions {
        readonly tracer: Tracer => "tracer";
        readonly meter: Meter => "meter";
        readonly logger: OpenTelemetryLogger => "logger", "Option::is_none";
        #[doc = "Exact prompt/completion span attributes remain disabled unless this is explicitly `full`."]
        readonly content: ObservationContentPolicy => "content", "Option::is_none";
        readonly on_diagnostic:
            JsFn<(Arg<symbols::Error, SafeErrorRecord>,), Void> => "onDiagnostic", "Option::is_none";
    }
}

literals! {
    internal inline OpenTelemetryBridgeOpenSpanKey {
        OpenSpan => "openSpan",
    }
}

record! {
    exported named host OpenTelemetryBridge {
        readonly open_span: Index<ObservationPort, OpenTelemetryBridgeOpenSpanKey> => "openSpan";
        readonly processor: ObservationProcessor => "processor";
        method diagnostics: JsFn<(), ReadonlyArray<SafeErrorRecord>> => "diagnostics";
    }
}

record! {
    exported named host OpenTelemetryLogger {
        method emit: JsFn<(Arg<symbols::Record, OpenTelemetryLogRecord>,), Void> => "emit";
        method enabled:
            JsFn<(OptArg<symbols::Options, OpenTelemetryLogEnabledOptions>,), bool> => "enabled", "Option::is_none";
    }
}

record! {
    exported named host OpenTelemetryLogRecord
        index [entries: IndexField<symbols::Key, String, Unknown> => readonly_index] {
        readonly context: Context => "context", "Option::is_none";
    }
}

record! {
    exported named host OpenTelemetryLogEnabledOptions
        index [entries: IndexField<symbols::Key, String, Unknown> => readonly_index] {
        readonly context: Context => "context", "Option::is_none";
    }
}

record! {
    internal inline host SpanStateEndRequested {
        readonly status: OperationStatus => "status";
        readonly ended_at: String => "endedAt";
    }
}

record! {
    exported named host SpanState {
        readonly span: Span => "span";
        readonly context: Context => "context";
        readonly span_context: SpanContext => "spanContext";
        readonly sdk_span_id: String => "sdkSpanId";
        mutable end_requested: SpanStateEndRequested => "endRequested", "Option::is_none";
        mutable terminal_seen: bool => "terminalSeen";
        mutable finished: bool => "finished";
    }
}

record! {
    exported named host MetricSinks {
        readonly sdk_model_duration: Histogram => "sdkModelDuration";
        readonly sdk_provider_duration: Histogram => "sdkProviderDuration";
        readonly sdk_tool_duration: Histogram => "sdkToolDuration";
        readonly sdk_token_usage: Counter => "sdkTokenUsage";
        readonly sdk_usage_coverage: Counter => "sdkUsageCoverage";
        readonly sdk_provider_retry: Counter => "sdkProviderRetry";
        readonly gen_ai_client_duration: Histogram => "genAiClientDuration";
        readonly gen_ai_token_usage: Histogram => "genAiTokenUsage";
        readonly gen_ai_agent_duration: Histogram => "genAiAgentDuration";
        readonly gen_ai_tool_duration: Histogram => "genAiToolDuration";
    }
}

publish! {
    emit_0
    imports []
    items [
        OpenTelemetryBridgeOptions,
        OpenTelemetryBridge,
        OpenTelemetryLogger,
        OpenTelemetryLogRecord,
        OpenTelemetryLogEnabledOptions,
        SpanState,
        MetricSinks,
    ]
}

pub mod symbols {
    symbols! {
        Error => "error",
        Key => "key",
        Options => "options",
        Record => "record",
        TypeContext => "Context",
        TypeCounter => "Counter",
        TypeHistogram => "Histogram",
        TypeMeter => "Meter",
        TypeObservationContentPolicy => "ObservationContentPolicy",
        TypeObservationPort => "ObservationPort",
        TypeObservationProcessor => "ObservationProcessor",
        TypeOperationStatus => "OperationStatus",
        TypeSafeErrorRecord => "SafeErrorRecord",
        TypeSpan => "Span",
        TypeSpanContext => "SpanContext",
        TypeTracer => "Tracer",
    }
}
