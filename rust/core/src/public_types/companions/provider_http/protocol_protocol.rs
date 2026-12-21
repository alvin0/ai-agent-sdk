use super::super::super::*;
use super::super::provider_http::base_http_types::ProviderRequest;

external! { data ProviderProtocolChunk => TypeProviderProtocolChunk }
external! { data SseEvent => TypeSseEvent }

publish_exports! {
    emit_0 named [
        [HttpAuthResolveOptions],
        [ProtocolRequest],
        [ProtocolSseEvent],
        [ProtocolStreamChunk],
        [RuntimeWireProtocol],
        [WireProtocolDefinition],
    ] from "./runtime-types.ts"
}

alias! {
    #[doc = "A protocol may report partial/untrusted usage before transport validation."]
    exported WireProtocolChunk = ProviderProtocolChunk;
}

record! {
    #[doc = "One wire protocol."]
    #[doc = ""]
    #[doc = "`Dialect` is the protocol's own knob record — the per-endpoint variations that"]
    #[doc = "change which optional fields are sent without changing any behaviour. Keeping it"]
    #[doc = "a type parameter means an endpoint can override exactly the knobs its protocol"]
    #[doc = "defines and nothing else."]
    exported named host WireProtocol<Dialect> {
        #[doc = "Stable identifier, used in diagnostics and to name the protocol in config."]
        readonly id: String => "id";
        #[doc = "Knob defaults."]
        #[doc = ""]
        #[doc = "An endpoint supplies a partial override, so a new knob can be added to a"]
        #[doc = "protocol without touching any endpoint that does not care about it."]
        readonly default_dialect: Dialect => "defaultDialect";
        #[doc = "Path appended to the endpoint's base URL."]
        method endpoint_path:
            JsFn<
                (Arg<symbols::Request, ProviderRequest>, Arg<symbols::DialectValue, Dialect>),
                String,
            > => "endpointPath";
        #[doc = "Headers the PROTOCOL requires, as opposed to the ones authentication supplies."]
        #[doc = ""]
        #[doc = "`anthropic-version` is the motivating case: it is mandatory on every request"]
        #[doc = "to that API regardless of which endpoint or credential is used, so it belongs"]
        #[doc = "to the protocol rather than being copied into each endpoint's config."]
        method protocol_headers:
            JsFn<
                (Arg<symbols::DialectValue, Dialect>,),
                Record<String, String>,
            > => "protocolHeaders", "Option::is_none";
        #[doc = "Normalized request to this protocol's wire JSON."]
        method serialize:
            JsFn<
                (Arg<symbols::Request, ProviderRequest>, Arg<symbols::DialectValue, Dialect>),
                Either<Unknown, Promise<Unknown>>,
            > => "serialize";
        #[doc = "This protocol's SSE events to the SDK's chunk protocol."]
        #[doc = ""]
        #[doc = "Owns termination: it decides what ends the stream and must raise"]
        #[doc = "`STREAM_CLOSED` when the body ends before the provider said it was finished."]
        method translate:
            JsFn<
                (
                    Arg<symbols::Events, AsyncIterable<SseEvent>>,
                    Arg<symbols::Request, ProviderRequest>,
                    Arg<symbols::DisplayName, String>,
                ),
                AsyncGenerator<WireProtocolChunk>,
            > => "translate";
    }
}

alias! {
    #[doc = "Any protocol, when the dialect type does not matter to the holder."]
    exported AnyWireProtocol = WireProtocol<Never>;
}

publish! {
    emit_1
    imports []
    items [
        WireProtocolChunk,
        WireProtocol<Parameter<symbols::Dialect>>,
        AnyWireProtocol,
    ]
}

pub mod symbols {
    symbols! {
        Dialect => "Dialect",
        DialectValue => "dialect",
        DisplayName => "displayName",
        Events => "events",
        Request => "request",
        TypeProviderProtocolChunk => "ProviderProtocolChunk",
        TypeSseEvent => "SseEvent",
    }
}
