use super::super::super::*;
use super::super::provider_http::base_http_types::HttpConnection;

external! { host GenerateOptions => TypeGenerateOptions }
external! { host ModelInvocationContext => TypeModelInvocationContext }
external! { data ResolvedModelInfo => TypeResolvedModelInfo }
external! { data StreamChunk => TypeStreamChunk }
external! { host URL => TypeUrl }
external! { data UsageCounters => TypeUsageCounters }

record! {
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
    exported named data ProtocolStreamChunk
        fallback [Other(StreamChunk) as Exclude<StreamChunk, ProtocolStreamChunkExcludeArgument2>] {
        Usage(ProtocolStreamChunkUsage),
    }
}

record! {
    exported named host ProtocolRequest {
        readonly options: GenerateOptions => "options";
        readonly model: ResolvedModelInfo => "model";
        readonly connection: HttpConnection => "connection";
        #[doc = "Output cap to send. Absent when neither the caller, the model, nor the"]
        #[doc = "route names one; an endpoint that requires the field regardless (such as"]
        #[doc = "Anthropic's Messages API) supplies its own fallback in its own protocol"]
        #[doc = "package, not here."]
        readonly max_tokens: f64 => "maxTokens", "Option::is_none";
    }
}

literals! {
    internal inline RuntimeWireProtocolKind {
        HttpWireProtocol => "http-wire-protocol",
    }
}

projected! { RuntimeWireProtocolApiVersionType = Int<1> as ValueQuery<symbols::ValueHttpProtocolApiVersion>; }

record! {
    #[doc = "Versioned executable protocol accepted by the runtime HTTP adapter."]
    exported named host RuntimeWireProtocol<Dialect : Obj> {
        readonly kind: RuntimeWireProtocolKind => "kind";
        readonly api_version: RuntimeWireProtocolApiVersionType => "apiVersion";
        readonly id: String => "id";
        readonly default_dialect: Dialect => "defaultDialect";
        readonly endpoint_path:
            JsFn<
                (Arg<symbols::Request, ProtocolRequest>, Arg<symbols::DialectValue, Dialect>),
                String,
            > => "endpointPath";
        readonly protocol_headers:
            JsFn<
                (Arg<symbols::DialectValue, Dialect>,),
                Readonly<Record<String, String>>,
            > => "protocolHeaders", "Option::is_none";
        readonly serialize:
            JsFn<
                (Arg<symbols::Request, ProtocolRequest>, Arg<symbols::DialectValue, Dialect>),
                Readonly<Record<String, Unknown>>,
            > => "serialize";
        readonly translate:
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

literals! {
    internal inline WireProtocolDefinitionShapeArgument2 {
        Kind => "kind",
        ApiVersion => "apiVersion",
    }
}

alias! {
    exported WireProtocolDefinition<Dialect : Obj> =
        Omit<RuntimeWireProtocol<Dialect>, WireProtocolDefinitionShapeArgument2>;
}

record! {
    exported named host HttpAuthResolveOptions {
        readonly provider: String => "provider";
        readonly base_url: URL => "baseUrl";
        readonly signal: AbortSignal => "signal";
        readonly context: ModelInvocationContext => "context", "Option::is_none";
    }
}

publish! {
    emit_0
    imports [
        type_only [
            [GenerateOptions],
            [ModelInvocationContext],
            [ResolvedModelInfo],
            [StreamChunk],
            [UsageCounters],
        ] from "@alvin0/ai-agent-sdk-core/provider";
        type_only [[HTTP_PROTOCOL_API_VERSION]] from "./config.ts";
        type_only [[HttpConnection]] from "../base/http-adapter.ts";
    ]
    items [
        ProtocolSseEvent,
        ProtocolStreamChunk,
        ProtocolRequest,
        RuntimeWireProtocol<Parameter<symbols::Dialect>>,
        WireProtocolDefinition<Parameter<symbols::Dialect>>,
        HttpAuthResolveOptions,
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
        TypeModelInvocationContext => "ModelInvocationContext",
        TypeResolvedModelInfo => "ResolvedModelInfo",
        TypeStreamChunk => "StreamChunk",
        TypeUrl => "URL",
        TypeUsageCounters => "UsageCounters",
        ValueHttpProtocolApiVersion => "HTTP_PROTOCOL_API_VERSION",
    }
}
