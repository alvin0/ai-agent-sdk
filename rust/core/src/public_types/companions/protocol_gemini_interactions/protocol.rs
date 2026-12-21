use super::super::super::*;
use super::super::protocol_gemini_interactions::contract::ProtocolRequest;
use super::super::protocol_gemini_interactions::contract::ProtocolSseEvent;
use super::super::protocol_gemini_interactions::contract::ProtocolStreamChunk;
use super::super::protocol_gemini_interactions::wire::GeminiInteractionsDialect;

literals! {
    internal inline GeminiInteractionsProtocolDefinitionKind {
        HttpWireProtocol => "http-wire-protocol",
    }
}

literals! {
    internal inline GeminiInteractionsProtocolDefinitionEndpointPathResult {
        Interactions => "/interactions",
    }
}

record! {
    exported named host GeminiInteractionsProtocolDefinition {
        readonly kind: GeminiInteractionsProtocolDefinitionKind => "kind";
        readonly api_version: Int<1> => "apiVersion";
        readonly id: String => "id";
        readonly default_dialect: GeminiInteractionsDialect => "defaultDialect";
        readonly endpoint_path: JsFn<(), GeminiInteractionsProtocolDefinitionEndpointPathResult> => "endpointPath";
        readonly serialize:
            JsFn<
                (
                    Arg<symbols::Request, ProtocolRequest>,
                    Arg<symbols::Dialect, GeminiInteractionsDialect>,
                ),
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

publish! {
    emit_0
    imports []
    items [
        GeminiInteractionsProtocolDefinition,
    ]
}

pub mod symbols {
    symbols! {
        Dialect => "dialect",
        DisplayName => "displayName",
        Events => "events",
        Request => "request",
    }
}
