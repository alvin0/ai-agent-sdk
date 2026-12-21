//! Core contract schema for `agent/trace/trace.ts`.

use crate::public_types::contracts::observation::context::SpanId;
use crate::public_types::contracts::observation::context::TraceId;
use crate::public_types::contracts::stream::chunk::TokenUsage;
use crate::public_types::*;

union! {
    internal inline data TraceRefParentSpanIdUnion {
        SpanId(Box<SpanId>),
        Null(Null),
    }
}

record! {
    exported named data TraceRef {
        readonly trace_id: TraceId => "traceId";
        readonly span_id: SpanId => "spanId";
        readonly parent_span_id: TraceRefParentSpanIdUnion => "parentSpanId";
    }
}

literals! {
    exported named AgentSpanKind {
        InvokeAgent => "invoke_agent",
        Chat => "chat",
        ExecuteTool => "execute_tool",
        Compact => "compact",
    }
}

literals! {
    exported named AgentSpanStatus {
        Success => "success",
        Error => "error",
        Aborted => "aborted",
        Unknown => "unknown",
    }
}

literals! {
    internal inline TraceSpanStartTypeValue {
        SpanStart => "span-start",
    }
}

record! {
    exported named data TraceSpanStart {
        readonly r#type: TraceSpanStartTypeValue => "type";
        readonly trace: TraceRef => "trace";
        readonly at: String => "at";
        readonly name: String => "name";
        readonly kind: AgentSpanKind => "kind";
        readonly attributes: Readonly<Record<String, Unknown>> => "attributes", "Option::is_none";
        #[doc = "What went INTO this step, when the step has an input worth keeping."]
        #[doc = ""]
        #[doc = "The counterpart of {@link TraceSpanEnd.output}, and bounded by whoever"]
        #[doc = "emits it: a model round's whole request can be a hundred thousand tokens,"]
        #[doc = "so what lands here is a summary of the request — the tools offered and the"]
        #[doc = "tail of the conversation — not a copy of it. A span with nothing"]
        #[doc = "interesting to declare omits the field rather than sending an empty object."]
        readonly input: Unknown => "input", "Option::is_none";
    }
}

literals! {
    internal inline TraceSpanEndTypeValue {
        SpanEnd => "span-end",
    }
}

record! {
    internal inline data TraceSpanEndErrorShape {
        readonly r#type: String => "type";
        readonly message: String => "message";
        readonly code: String => "code", "Option::is_none";
    }
}

record! {
    exported named data TraceSpanEnd {
        readonly r#type: TraceSpanEndTypeValue => "type";
        readonly trace: TraceRef => "trace";
        readonly at: String => "at";
        readonly status: AgentSpanStatus => "status";
        readonly output: Unknown => "output", "Option::is_none";
        readonly usage: TokenUsage => "usage", "Option::is_none";
        readonly error: TraceSpanEndErrorShape => "error", "Option::is_none";
    }
}

union! {
    exported named data TraceEvent {
        TraceSpanStart(Box<TraceSpanStart>),
        TraceSpanEnd(Box<TraceSpanEnd>),
    }
}

union! {
    internal inline data AgentProcessSpanParentSpanIdUnion {
        SpanId(Box<SpanId>),
        Null(Null),
    }
}

union! {
    internal inline data AgentProcessSpanDurationMsUnion {
        Number(f64),
        Null(Null),
    }
}

literals! {
    internal inline AgentProcessSpanErrorKeyValue {
        Error => "error",
    }
}

record! {
    exported named data AgentProcessSpan {
        readonly trace_id: TraceId => "traceId";
        readonly span_id: SpanId => "spanId";
        readonly parent_span_id: AgentProcessSpanParentSpanIdUnion => "parentSpanId";
        readonly name: String => "name";
        readonly kind: AgentSpanKind => "kind";
        readonly started_at: String => "startedAt";
        readonly duration_ms: AgentProcessSpanDurationMsUnion => "durationMs";
        readonly status: AgentSpanStatus => "status";
        readonly attributes: Readonly<Record<String, Unknown>> => "attributes", "Option::is_none";
        readonly input: Unknown => "input", "Option::is_none";
        readonly output: Unknown => "output", "Option::is_none";
        readonly usage: TokenUsage => "usage", "Option::is_none";
        readonly error: Index<TraceSpanEnd, AgentProcessSpanErrorKeyValue> => "error", "Option::is_none";
        readonly children: ReadonlyArray<AgentProcessSpan> => "children";
    }
}

publish_schema! {
    emit_id_imports {
        link(mixed [[createSpanId], [createTraceId], [traceparent], [type SpanId], [type TraceId]] from
            "../../observation/index.ts");
    }
}

publish_schema! {
    emit_usage_imports {
        link(type_only [[TokenUsage]] from "../../stream/index.ts");
    }
}

publish_schema! {
    emit_types {
        link(type_export [[SpanId], [TraceId]]);
        item(TraceRef);
        item(AgentSpanKind);
        item(AgentSpanStatus);
        item(TraceSpanStart);
        item(TraceSpanEnd);
        item(TraceEvent);
        item(AgentProcessSpan);
    }
}
