use super::super::{
    Binding::{Type, Value},
    Module, export_string, link,
};
use super::protocol_shape::{Factory, Metadata, Protocol};
use crate::companions::{
    protocol_anthropic_messages as anthropic, protocol_gemini_interactions as gemini,
    protocol_openai_chat_completions as chat, protocol_responses as responses,
};

#[path = "../../../rust/core/src/wire/protocol_constants.rs"]
pub(super) mod constants;

pub(super) fn chat_wire(module: &mut Module) {
    link(module, false, &[Value("operation")], "./internal/json.ts");
    chat::wire::emit_0(module);
    super::call_shape::frozen_operation(
        module,
        "DEFAULT_DIALECT",
        "ChatCompletionsDialect",
        "operation",
        "metadata",
    );
}

pub(super) fn anthropic_protocol(module: &mut Module) {
    let protocol = Protocol {
        name: "anthropicMessagesProtocol",
        id: "ANTHROPIC_MESSAGES_PROTOCOL_ID",
        dialect: "AnthropicDialect",
        definition: "AnthropicMessagesProtocolDefinition",
        serialize: "serializeAnthropicRequest",
        body: "serializeAnthropicBody",
        translate: "translateAnthropicResponse",
        metadata: Metadata::Binding {
            method: "anthropicMetadata",
            frozen_fields: &["budgets", "beta"],
            path_literal: None,
            shape: None,
        },
        headers: Some("anthropicHeaders"),
        factory: None,
    };
    imports(module, &protocol, true);
    link(
        module,
        false,
        &[Type("AnthropicReasoningFormat"), Type("ThinkingBudgets")],
        "./serialize.ts",
    );
    link(module, false, &[Value("decode"), Value("encode")], "./internal/json.ts");
    protocol.emit_metadata(module);
    export_string(module, protocol.id, constants::ANTHROPIC_MESSAGES);
    export_string(module, "ANTHROPIC_VERSION", constants::ANTHROPIC_VERSION);
    Protocol::dialect_field(module, "DEFAULT_THINKING_BUDGETS", "ThinkingBudgets", "budgets");
    anthropic::protocol::emit_0(module);
    protocol.emit(module);
    anthropic::protocol::emit_1(module);
}

pub(super) fn gemini_protocol(module: &mut Module) {
    let protocol = Protocol {
        name: "geminiInteractionsProtocol",
        id: "GEMINI_INTERACTIONS_PROTOCOL_ID",
        dialect: "GeminiInteractionsDialect",
        definition: "GeminiInteractionsProtocolDefinition",
        serialize: "serializeGeminiInteractionsRequest",
        body: "serializeGeminiInteractionsBody",
        translate: "translateGeminiInteractionsStream",
        metadata: Metadata::Binding {
            method: "geminiMetadata",
            frozen_fields: &[],
            path_literal: Some("/interactions"),
            shape: None,
        },
        headers: None,
        factory: None,
    };
    imports(module, &protocol, false);
    link(module, false, &[Type(protocol.dialect)], "./wire.ts");
    export_string(module, protocol.id, constants::GEMINI_INTERACTIONS);
    protocol.emit_metadata(module);
    gemini::protocol::emit_0(module);
    protocol.emit(module);
}

pub(super) fn responses_protocol(module: &mut Module) {
    let protocol = Protocol {
        name: "openAiResponsesProtocol",
        id: "OPENAI_RESPONSES_PROTOCOL_ID",
        dialect: "ResponsesDialect",
        definition: "ResponsesProtocolDefinition",
        serialize: "serializeResponsesRequest",
        body: "serializeResponsesBody",
        translate: "translateResponsesStream",
        metadata: Metadata::Binding {
            method: "responsesMetadata",
            frozen_fields: &["include"],
            path_literal: None,
            shape: Some("ProtocolMetadata"),
        },
        headers: None,
        factory: None,
    };
    imports(module, &protocol, true);
    link(module, false, &[Type(protocol.dialect)], "./wire.ts");
    export_string(module, protocol.id, constants::OPENAI_RESPONSES);
    responses::protocol::emit_0(module);
    protocol.emit_metadata(module);
    responses::protocol::emit_1(module);
    protocol.emit(module);
    responses::protocol::emit_2(module);
}

pub(super) fn chat_protocol(module: &mut Module) {
    let protocol = Protocol {
        name: "openAiChatCompletionsProtocol",
        id: "OPENAI_CHAT_COMPLETIONS_PROTOCOL_ID",
        dialect: "ChatCompletionsDialect",
        definition: "ChatCompletionsProtocolDefinition",
        serialize: "serializeChatCompletionsRequest",
        body: "serializeChatCompletionsBody",
        translate: "translateChatCompletionsRequest",
        metadata: Metadata::Operation {
            dialect: "DEFAULT_DIALECT",
            operation: "endpointPath",
        },
        headers: None,
        factory: Some(Factory {
            name: "createOpenAiChatCompletionsProtocol",
            options: "ChatCompletionsProtocolOptions",
            stream_controls: &["thinkTags"],
        }),
    };
    imports(module, &protocol, true);
    link(
        module,
        false,
        &[Value("DEFAULT_DIALECT"), Type(protocol.dialect)],
        "./wire.ts",
    );
    link(module, false, &[Value("operation")], "./internal/json.ts");
    export_string(module, protocol.id, constants::OPENAI_CHAT_COMPLETIONS);
    chat::protocol::emit_0(module);
    protocol.emit(module);
    chat::protocol::emit_1(module);
}

fn imports(module: &mut Module, protocol: &Protocol, model_types: bool) {
    link(
        module,
        false,
        &[
            Type("ProtocolDefinition"),
            Type("ProtocolRequest"),
            Type("ProtocolSseEvent"),
            Type("ProtocolStreamChunk"),
        ],
        "./contract.ts",
    );
    if model_types {
        link(
            module,
            false,
            &[Type("ModelTarget"), Type("ResolvedModelInfo")],
            "@alvin0/ai-agent-sdk-core/provider",
        );
    }
    link(
        module,
        false,
        &[Value(protocol.serialize), Value(protocol.body)],
        "./serialize.ts",
    );
    link(module, false, &[Value(protocol.translate)], "./translate.ts");
    if matches!(protocol.metadata, Metadata::Binding { .. }) {
        link(
            module,
            false,
            &[Value("requireWireRuntime")],
            "./internal/rust-runtime.ts",
        );
    }
}
