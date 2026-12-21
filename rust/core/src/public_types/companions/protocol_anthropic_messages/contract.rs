use super::super::super::*;

external! { host GenerateOptions => TypeGenerateOptions }
external! { data StreamChunk => TypeStreamChunk }
external! { data UsageCounters => TypeUsageCounters }

record! {
    #[doc = "The request fields a pure wire protocol is allowed to inspect."]
    exported named host ProtocolRequest {
        readonly options: GenerateOptions => "options";
        #[doc = "Absent when neither the caller, the model, nor the route names an output cap."]
        readonly max_tokens: f64 => "maxTokens", "Option::is_none";
    }
}

record! {
    #[doc = "One decoded SSE event, expressed without depending on an HTTP transport."]
    exported named data ProtocolSseEvent {
        required_readonly event: MaybeUndefined<String> => "event", "Option::is_none";
        readonly data: String => "data";
    }
}

literals! {
    internal inline ProtocolStreamChunkExcludeArgument2Type {
        Usage => "usage",
    }
}

record! {
    internal inline data ProtocolStreamChunkExcludeArgument2 {
        readonly r#type: ProtocolStreamChunkExcludeArgument2Type => "type";
    }
}

literals! {
    internal inline ProtocolStreamChunkUsageType {
        Usage => "usage",
    }
}

record! {
    internal inline data ProtocolStreamChunkUsage {
        readonly r#type: ProtocolStreamChunkUsageType => "type";
        readonly usage: UsageCounters => "usage";
    }
}

union! {
    #[doc = "Protocol-internal chunks may carry a partial untrusted usage report."]
    exported named data ProtocolStreamChunk
        fallback [Other(StreamChunk) as Exclude<StreamChunk, ProtocolStreamChunkExcludeArgument2>] {
        Usage(ProtocolStreamChunkUsage),
    }
}

record! {
    #[doc = "Structural protocol contract implemented without importing provider-http."]
    exported named host ProtocolDefinition<Dialect> {
        readonly id: String => "id";
        readonly default_dialect: Dialect => "defaultDialect";
        method endpoint_path:
            JsFn<
                (Arg<symbols::Request, ProtocolRequest>, Arg<symbols::DialectValue, Dialect>),
                String,
            > => "endpointPath";
        method protocol_headers:
            JsFn<
                (Arg<symbols::DialectValue, Dialect>,),
                Record<String, String>,
            > => "protocolHeaders", "Option::is_none";
        method serialize:
            JsFn<
                (Arg<symbols::Request, ProtocolRequest>, Arg<symbols::DialectValue, Dialect>),
                Either<Unknown, Promise<Unknown>>,
            > => "serialize";
        method translate:
            JsFn<
                (
                    Arg<symbols::Events, AsyncIterable<ProtocolSseEvent>>,
                    Arg<symbols::Request, ProtocolRequest>,
                    Arg<symbols::DisplayName, String>,
                ),
                AsyncGenerator<ProtocolStreamChunk>,
            > => "translate";
    }
}

publish! {
    emit_0
    imports [
        type_only [[GenerateOptions], [StreamChunk], [UsageCounters]] from "@alvin0/ai-agent-sdk-core";
    ]
    items [
        ProtocolRequest,
        ProtocolSseEvent,
        ProtocolStreamChunk,
        ProtocolDefinition<Parameter<symbols::Dialect>>,
    ]
}

pub mod symbols {
    symbols! {
        Dialect => "Dialect",
        DialectValue => "dialect",
        DisplayName => "displayName",
        Events => "events",
        Request => "request",
        TypeGenerateOptions => "GenerateOptions",
        TypeStreamChunk => "StreamChunk",
        TypeUsageCounters => "UsageCounters",
    }
}
