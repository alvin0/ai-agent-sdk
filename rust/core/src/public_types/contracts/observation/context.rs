//! Core contract schema for `observation/context.ts`.

use crate::public_types::*;

brand_alias! {
    exported TraceId => "OBSERVATION_ID_BRAND", "TraceId"
}

brand_alias! {
    exported SpanId => "OBSERVATION_ID_BRAND", "SpanId"
}

union! {
    internal inline data CorrelationContextParentSpanIdUnion {
        SpanId(Box<SpanId>),
        Null(Null),
    }
}

record! {
    exported named data CorrelationContext {
        readonly trace_id: TraceId => "traceId";
        readonly span_id: SpanId => "spanId";
        readonly parent_span_id: CorrelationContextParentSpanIdUnion => "parentSpanId";
        readonly run_id: String => "runId";
        readonly conversation_id: String => "conversationId", "Option::is_none";
        readonly turn_id: String => "turnId", "Option::is_none";
        readonly model_call_id: String => "modelCallId", "Option::is_none";
        readonly attempt_id: String => "attemptId", "Option::is_none";
        readonly tool_call_id: String => "toolCallId", "Option::is_none";
        readonly provider_request_id: String => "providerRequestId", "Option::is_none";
        readonly session_id: String => "sessionId", "Option::is_none";
    }
}

record! {
    #[doc = "One synchronous sequence and monotonic clock shared by every event in a run."]
    exported named host ObservationRunScope {
        method next_sequence: JsFn<(), f64> => "nextSequence";
        method monotonic_ms: JsFn<(), f64> => "monotonicMs";
    }
}

publish_schema! {
    emit {
        unique(OBSERVATION_ID_BRAND);
        item(TraceId);
        item(SpanId);
        item(CorrelationContext);
        item(ObservationRunScope);
    }
}
