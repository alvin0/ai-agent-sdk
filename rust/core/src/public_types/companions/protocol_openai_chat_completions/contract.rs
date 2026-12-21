use super::super::super::*;

external! { host GenerateOptions => TypeGenerateOptions }
external! { data ResolvedModelInfo => TypeResolvedModelInfo }
external! { data StreamChunk => TypeStreamChunk }
external! { data UsageCounters => TypeUsageCounters }

record! {
    #[doc = "The request fields a pure wire protocol is allowed to inspect."]
    #[doc = ""]
    #[doc = "`model` is present at every decision point — `endpointPath`, `serialize` and"]
    #[doc = "`translate` all receive this shape — which is what makes model-keyed routing"]
    #[doc = "possible for a composite protocol built on top of this one."]
    exported named host ProtocolRequest {
        readonly options: GenerateOptions => "options";
        readonly model: ResolvedModelInfo => "model";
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
    #[doc = "Structural protocol contract for the OpenAI Chat Completions wire protocol."]
    #[doc = ""]
    #[doc = "Declared here rather than imported from `provider-http` on purpose (DD-10):"]
    #[doc = "a wire protocol is a pure translation layer, so its only dependency is"]
    #[doc = "`@alvin0/ai-agent-sdk-core`, and only for types. The shapes below are"]
    #[doc = "structurally compatible with `RuntimeWireProtocol`, which is what lets the"]
    #[doc = "runtime HTTP adapter accept this protocol without either package importing"]
    #[doc = "the other."]
    #[doc = ""]
    #[doc = "@module ai-agent-sdk/protocols/openai-chat-completions/contract"]
    imports [
        type_only [[GenerateOptions], [StreamChunk], [UsageCounters]] from "@alvin0/ai-agent-sdk-core";
        type_only [[ResolvedModelInfo]] from "@alvin0/ai-agent-sdk-core/provider";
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
        TypeResolvedModelInfo => "ResolvedModelInfo",
        TypeStreamChunk => "StreamChunk",
        TypeUsageCounters => "UsageCounters",
    }
}
