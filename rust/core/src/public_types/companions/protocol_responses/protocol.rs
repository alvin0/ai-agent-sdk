use super::super::super::*;
use super::super::protocol_responses::contract::ProtocolRequest;
use super::super::protocol_responses::contract::ProtocolSseEvent;
use super::super::protocol_responses::contract::ProtocolStreamChunk;
use super::super::protocol_responses::wire::ResponsesDialect;

external! { data ModelTarget => TypeModelTarget }
external! { data ResolvedModelInfo => TypeResolvedModelInfo }

record! {
    internal named data ProtocolMetadata {
        mutable default_dialect: ResponsesDialect => "defaultDialect";
        mutable endpoint_path: String => "endpointPath";
    }
}

publish! {
    emit_0
    imports []
    items [
        ProtocolMetadata,
    ]
}

record! {
    internal inline host RuntimeProtocolRequestConnection {
        readonly base_url: String => "baseUrl";
        readonly headers: Readonly<Record<String, String>> => "headers";
    }
}

record! {
    internal named host RuntimeProtocolRequest
        extends [ProtocolRequest]
        flatten [base: ProtocolRequest] {
        readonly model: ResolvedModelInfo => "model";
        readonly connection: RuntimeProtocolRequestConnection => "connection";
    }
}

literals! {
    internal inline ResponsesProtocolDefinitionKind {
        HttpWireProtocol => "http-wire-protocol",
    }
}

record! {
    #[doc = "Marker-based runtime view, kept structurally independent from provider-http."]
    exported named host ResponsesProtocolDefinition {
        readonly kind: ResponsesProtocolDefinitionKind => "kind";
        readonly api_version: Int<1> => "apiVersion";
        readonly id: String => "id";
        readonly default_dialect: ResponsesDialect => "defaultDialect";
        readonly example_model: ModelTarget => "exampleModel", "Option::is_none";
        readonly endpoint_path:
            JsFn<
                (
                    Arg<symbols::Request, RuntimeProtocolRequest>,
                    Arg<symbols::Dialect, ResponsesDialect>,
                ),
                String,
            > => "endpointPath";
        readonly protocol_headers:
            JsFn<
                (Arg<symbols::Dialect, ResponsesDialect>,),
                Readonly<Record<String, String>>,
            > => "protocolHeaders", "Option::is_none";
        readonly serialize:
            JsFn<
                (
                    Arg<symbols::Request, RuntimeProtocolRequest>,
                    Arg<symbols::Dialect, ResponsesDialect>,
                ),
                Readonly<Record<String, Unknown>>,
            > => "serialize";
        readonly translate:
            JsFn<
                (
                    Arg<symbols::Events, AsyncIterable<ProtocolSseEvent>>,
                    Arg<symbols::Request, RuntimeProtocolRequest>,
                    Arg<symbols::DisplayName, String>,
                ),
                AsyncGenerator<ProtocolStreamChunk>,
            > => "translate";
    }
}

publish! {
    emit_1
    imports []
    items [
        RuntimeProtocolRequest,
        ResponsesProtocolDefinition,
    ]
}

publish_exports! {
    emit_2 named [
        [ResponsesDialect],
    ]
}

pub mod symbols {
    symbols! {
        Dialect => "dialect",
        DisplayName => "displayName",
        Events => "events",
        Request => "request",
        TypeModelTarget => "ModelTarget",
        TypeResolvedModelInfo => "ResolvedModelInfo",
    }
}
