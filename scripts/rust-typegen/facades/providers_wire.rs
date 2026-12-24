use super::super::field;
use super::super::{
    Binding::{Type, Value},
    Module, Parameter, applied, link, named,
};
use super::stream_shape::{
    Controls, DataTranslator, SseTranslator, data_translator_exports, direct_translator, request_translator,
    sse_imports, translate_types,
};
use super::wire_shape::{
    Handle, JsonEncoding, Serializer, WireOperation, WireRuntime, detailed_envelope, encode_wire_request, json_envelope,
};
use crate::render::{Declaration, Item, Type as Ty};

const ANTHROPIC: WireRuntime = WireRuntime {
    package: "protocol-anthropic-messages",
    translator: "AnthropicTranslator",
    serialize: "anthropicSerialize",
    operations: &[
        WireOperation {
            name: "anthropicMetadata",
            params: &[],
        },
        WireOperation {
            name: "anthropicHeaders",
            params: &["dialect"],
        },
    ],
    handle: Handle::Sse,
};

const GEMINI: WireRuntime = WireRuntime {
    package: "protocol-gemini-interactions",
    translator: "GeminiTranslator",
    serialize: "geminiSerialize",
    operations: &[WireOperation {
        name: "geminiMetadata",
        params: &[],
    }],
    handle: Handle::Sse,
};

const CHAT: WireRuntime = WireRuntime {
    package: "protocol-openai-chat-completions",
    translator: "ChatTranslator",
    serialize: "chatSerialize",
    operations: &[WireOperation {
        name: "chatOperation",
        params: &["operation", "input"],
    }],
    handle: Handle::Data,
};

const RESPONSES: WireRuntime = WireRuntime {
    package: "protocol-responses",
    translator: "ResponsesTranslator",
    serialize: "responsesSerialize",
    operations: &[WireOperation {
        name: "responsesMetadata",
        params: &[],
    }],
    handle: Handle::Separate("ResponsesWireRuntime", "./response-wire-contract.ts"),
};

pub(super) fn anthropic_runtime(module: &mut Module) {
    ANTHROPIC.emit(module);
}

pub(super) fn gemini_runtime(module: &mut Module) {
    GEMINI.emit(module);
}

pub(super) fn chat_runtime(module: &mut Module) {
    CHAT.emit(module);
}

pub(super) fn responses_runtime(module: &mut Module) {
    RESPONSES.emit(module);
}

pub(super) fn responses_contract(module: &mut Module) {
    RESPONSES.binding_contract(module, "ResponsesTranslatorHandle", "ResponsesWireRuntime", true);
}

pub(super) fn anthropic_json(module: &mut Module) {
    json_envelope(module, false);
}

pub(super) fn gemini_json(module: &mut Module) {
    json_envelope(module, true);
}

pub(super) fn responses_json(module: &mut Module) {
    json_envelope(module, false);
}

pub(super) fn chat_json(module: &mut Module) {
    detailed_envelope(
        module,
        "chatOperation",
        &[
            ("status", "number", None),
            ("providerRetryAfterMs", "number", None),
            ("requestId", "string", Some("ProviderRequestId")),
        ],
    );
}

pub(super) fn anthropic_serialize(module: &mut Module) {
    let encoding = JsonEncoding::Bytes;
    serializer_imports(module, &encoding, &[Type("WireRequest")]);
    link(
        module,
        false,
        &[Type("AnthropicSerializeOptions")],
        "./serialize-types.ts",
    );
    link(
        module,
        true,
        &[
            Value("DEFAULT_MAX_TOKENS"),
            Type("AnthropicReasoningState"),
            Type("ThinkingBudgets"),
            Type("AnthropicReasoningFormat"),
            Type("AnthropicSerializeOptions"),
        ],
        "./serialize-types.ts",
    );
    Serializer {
        function: "serializeAnthropicRequest",
        method: ANTHROPIC.serialize,
        options: "AnthropicSerializeOptions",
        parameter: "options",
        encoding,
    }
    .emit(module);
}

pub(super) fn gemini_serialize(module: &mut Module) {
    let encoding = JsonEncoding::Bytes;
    serializer_imports(
        module,
        &encoding,
        &[Type("GeminiInteractionsDialect"), Type("WireRequest")],
    );
    Serializer {
        function: "serializeGeminiInteractionsRequest",
        method: GEMINI.serialize,
        options: "GeminiInteractionsDialect",
        parameter: "dialect",
        encoding,
    }
    .emit(module);
}

pub(super) fn chat_serialize(module: &mut Module) {
    link(module, false, &[Type("ProtocolRequest")], "./contract.ts");
    link(
        module,
        false,
        &[Value("modelError"), Type("WireError")],
        "./internal/json.ts",
    );
    link(
        module,
        false,
        &[Value("requireWireRuntime")],
        "./internal/rust-runtime.ts",
    );
    link(
        module,
        false,
        &[Type("ChatCompletionsDialect"), Type("WireRequest")],
        "./wire.ts",
    );
    link(module, false, &[Value("slotPacket")], "./packet.ts");
    module.line("export function serializeChatCompletionsBody(request: ProtocolRequest, dialect: ChatCompletionsDialect): string {");
    module.line("  const packet = slotPacket(request, dialect, requireWireRuntime(), true)");
    module.line("  if (packet !== undefined) return packet");
    module.line("  return fullBody(request, dialect)");
    module.line("}");
    module.line("function fullBody(request: ProtocolRequest, dialect: ChatCompletionsDialect): string {");
    module.line("  const body = requireWireRuntime().chatSerialize(encodeWireRequest(request, JSON.stringify),");
    module.line("    JSON.stringify(dialect))");
    module.line("  if (body.startsWith('!')) throw modelError(JSON.parse(body.slice(1)) as WireError)");
    module.line("  return body");
    module.line("}");
    module.line("/** Build the Chat Completions request body. */");
    module.line("export function serializeChatCompletionsRequest(request: ProtocolRequest, dialect: ChatCompletionsDialect): WireRequest {");
    module.line("  const packet = slotPacket(request, dialect, requireWireRuntime(), false)");
    module.line("  if (packet !== undefined) return packet");
    module.line("  return JSON.parse(fullBody(request, dialect)) as WireRequest");
    module.line("}");
    encode_wire_request(module, &[]);
}

pub(super) fn responses_serialize(module: &mut Module) {
    let encoding = JsonEncoding::Bytes;
    serializer_imports(module, &encoding, &[Type("ResponsesDialect"), Type("WireRequest")]);
    link(module, true, &[Type("ResponsesReasoningState")], "./serialize-types.ts");
    Serializer {
        function: "serializeResponsesRequest",
        method: RESPONSES.serialize,
        options: "ResponsesDialect",
        parameter: "dialect",
        encoding,
    }
    .emit(module);
}

fn serializer_imports(module: &mut Module, encoding: &JsonEncoding, wire: &[super::super::Binding]) {
    link(module, false, &[Type("ProtocolRequest")], "./contract.ts");
    encoding.imports(module);
    link(
        module,
        false,
        &[Value("requireWireRuntime")],
        "./internal/rust-runtime.ts",
    );
    link(module, false, wire, "./wire.ts");
}

/// The one request field that the translator needs. It can hold `undefined`.
fn output_format() -> crate::render::Type {
    use crate::render::{Type as Shape, literal};
    let options = Shape::Indexed(Box::new(named("ProtocolRequest")), Box::new(literal("options")));
    let format = Shape::Indexed(Box::new(options), Box::new(literal("outputFormat")));
    let value = Shape::Union(vec![format, named("undefined")]);
    Shape::Object(vec![super::super::field("outputFormat", value, true, false, &[])])
}

pub(super) fn anthropic_translate(module: &mut Module) {
    sse_imports(module, &translate_types(), JsonEncoding::Bytes);
    struct Options;
    impl Declaration for Options {
        fn declaration() -> Item {
            Item::Interface {
                exported: true,
                name: "AnthropicTranslateOptions",
                docs: &["Options the translator reads from the request."],
                generic: vec![],
                bases: vec![],
                members: vec![super::super::field(
                    "jsonOutput",
                    super::super::named("boolean"),
                    true,
                    true,
                    &["The request asked for JSON output (`outputFormat: json_schema`)."],
                )],
            }
        }
    }
    module.item::<Options>();
    direct_translator(
        module,
        "translateAnthropicStream",
        "AnthropicTranslateOptions",
        "translate",
    );
    request_translator(module, "translateAnthropicResponse", "translate", &["outputFormat"]);
    SseTranslator {
        handle: ANTHROPIC.translator,
        function: "translate",
        public: false,
        parameter: Some(Parameter::required(
            "options",
            crate::render::Type::Union(vec![named("AnthropicTranslateOptions"), output_format()]),
        )),
        controls: Controls::Direct("options"),
    }
    .emit(module);
}

pub(super) fn chat_translate(module: &mut Module) {
    link(module, false, &translate_types(), "./contract.ts");
    link(
        module,
        false,
        &[
            Value("decode"),
            Value("modelError"),
            Value("operation"),
            Type("WireError"),
        ],
        "./internal/json.ts",
    );
    link(
        module,
        false,
        &[Value("requireWireRuntime")],
        "./internal/rust-runtime.ts",
    );
    super::call_shape::nullable_operation(module, "jsonAnswerFromReasoning", "jsonAnswer", "text", named("string"));
    declaration!(
        module,
        Interface {
            exported: true,
            name: "ChatCompletionsTranslateOptions",
            docs: &["Options the translator reads from the request."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "jsonOutput",
                    named("boolean"),
                    true,
                    true,
                    &["The request asked for JSON output."]
                ),
                field(
                    "thinkTags",
                    named("boolean"),
                    true,
                    true,
                    &["Read a leading `<think>…</think>` as reasoning."]
                ),
                field(
                    "model",
                    named("string"),
                    true,
                    true,
                    &["Upstream model id kept on replayable reasoning blocks."]
                ),
            ],
        }
    );
    declaration!(
        module,
        Alias {
            exported: false,
            name: "TranslationOptions",
            docs: &[],
            generic: vec![],
            ty: Ty::Intersection(vec![
                applied(
                    "Omit",
                    vec![
                        named("ChatCompletionsTranslateOptions"),
                        crate::render::literal("thinkTags")
                    ]
                ),
                Ty::Object(vec![
                    field(
                        "thinkTags",
                        Ty::Union(vec![named("boolean"), named("undefined")]),
                        false,
                        true,
                        &[]
                    ),
                    field(
                        "outputFormat",
                        Ty::Indexed(
                            Box::new(Ty::Indexed(
                                Box::new(named("ProtocolRequest")),
                                Box::new(crate::render::literal("options"))
                            )),
                            Box::new(crate::render::literal("outputFormat")),
                        ),
                        false,
                        true,
                        &[]
                    ),
                ]),
            ]),
        }
    );
    data_translator_exports(
        module,
        "translateChatCompletionsStream",
        "translateChatCompletionsRequest",
        "ChatCompletionsTranslateOptions",
        &["outputFormat", "model"],
        &["thinkTags"],
    );
    DataTranslator {
        handle: CHAT.translator,
        options: "TranslationOptions",
        exceptional_number: "nanInputTokens",
        chunk_kind: "usage",
        record: "usage",
        field: "inputTokens",
    }
    .emit(module);
}

pub(super) fn gemini_translate(module: &mut Module) {
    sse_imports(module, &translate_types(), JsonEncoding::Standard);
    SseTranslator {
        handle: GEMINI.translator,
        function: "translateGeminiInteractionsStream",
        public: true,
        parameter: Some(Parameter::optional("_request", named("ProtocolRequest"))),
        controls: Controls::None,
    }
    .emit(module);
}

pub(super) fn responses_translate(module: &mut Module) {
    sse_imports(module, &translate_types(), JsonEncoding::Bytes);
    SseTranslator {
        handle: RESPONSES.translator,
        function: "translateResponsesStream",
        public: true,
        parameter: Some(Parameter::optional("request", named("ProtocolRequest"))),
        controls: Controls::OptionalRequest(&["outputFormat", "tools"]),
    }
    .emit(module);
}
