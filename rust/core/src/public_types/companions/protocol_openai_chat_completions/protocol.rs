use super::super::super::*;
use super::super::protocol_openai_chat_completions::contract::ProtocolRequest;
use super::super::protocol_openai_chat_completions::contract::ProtocolSseEvent;
use super::super::protocol_openai_chat_completions::contract::ProtocolStreamChunk;
use super::super::protocol_openai_chat_completions::wire::ChatCompletionsDialect;

external! { data ModelTarget => TypeModelTarget }
external! { data ResolvedModelInfo => TypeResolvedModelInfo }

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
    internal inline ChatCompletionsProtocolDefinitionKind {
        HttpWireProtocol => "http-wire-protocol",
    }
}

record! {
    #[doc = "Marker-based runtime view, kept structurally independent from provider-http."]
    exported named host ChatCompletionsProtocolDefinition {
        readonly kind: ChatCompletionsProtocolDefinitionKind => "kind";
        readonly api_version: Int<1> => "apiVersion";
        readonly id: String => "id";
        readonly default_dialect: ChatCompletionsDialect => "defaultDialect";
        readonly example_model: ModelTarget => "exampleModel", "Option::is_none";
        readonly endpoint_path:
            JsFn<
                (
                    Arg<symbols::Request, RuntimeProtocolRequest>,
                    Arg<symbols::Dialect, ChatCompletionsDialect>,
                ),
                String,
            > => "endpointPath";
        readonly protocol_headers:
            JsFn<
                (Arg<symbols::Dialect, ChatCompletionsDialect>,),
                Readonly<Record<String, String>>,
            > => "protocolHeaders", "Option::is_none";
        readonly serialize:
            JsFn<
                (
                    Arg<symbols::Request, RuntimeProtocolRequest>,
                    Arg<symbols::Dialect, ChatCompletionsDialect>,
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

record! {
    #[doc = "Behaviour of a Chat Completions protocol instance that the dialect cannot carry."]
    exported named data ChatCompletionsProtocolOptions {
        #[doc = "Read a `<think>…</think>` block that opens `content` as reasoning (local"]
        #[doc = "servers without a reasoning parser). Defaults to true; turn it off for an"]
        #[doc = "endpoint whose answers may legitimately start with that tag."]
        readonly think_tags: bool => "thinkTags", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        RuntimeProtocolRequest,
        ChatCompletionsProtocolDefinition,
        ChatCompletionsProtocolOptions,
    ]
}

publish_exports! {
    emit_1 named [
        [ChatCompletionsDialect],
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
