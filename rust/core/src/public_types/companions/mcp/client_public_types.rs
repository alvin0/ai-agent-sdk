use super::super::super::*;

external! { host Error => TypeError }
external! { object JsonObject => TypeJsonObject }
external! { host RequestInit => TypeRequestInit }
external! { host Response => TypeResponse }
external! { host URL => TypeUrl }

literals! {
    internal inline McpVersionNegotiationModeLegacy {
        Legacy => "legacy",
    }
}

literals! {
    internal inline McpVersionNegotiationModeAuto {
        Auto => "auto",
    }
}

record! {
    internal inline data McpVersionNegotiationModeObject {
        readonly pin: String => "pin";
    }
}

union! {
    #[doc = "Protocol-selection surface owned by the SDK so Web consumers do not inherit Node ambient types."]
    exported named data McpVersionNegotiationMode {
        Legacy(McpVersionNegotiationModeLegacy),
        Auto(McpVersionNegotiationModeAuto),
        Object(McpVersionNegotiationModeObject),
    }
}

record! {
    internal inline host McpBearerAuthProviderOnUnauthorizedContext {
        readonly response: Response => "response";
        readonly resource_metadata_url: URL => "resourceMetadataUrl", "Option::is_none";
    }
}

record! {
    exported named host McpBearerAuthProvider {
        method token: JsFn<(), Promise<Either<String, Undefined>>> => "token";
        method on_unauthorized:
            JsFn<
                (
                    Arg<
                        symbols::Context,
                        McpBearerAuthProviderOnUnauthorizedContext,
                    >,
                ),
                Promise<Void>,
            > => "onUnauthorized", "Option::is_none";
    }
}

union! {
    #[doc = "OAuth providers intentionally remain structural. The MCP protocol package accepts richer"]
    #[doc = "provider objects; this boundary keeps them portable without copying that package's full API."]
    exported named host McpAuthenticationProvider {
        McpBearerAuthProvider(McpBearerAuthProvider),
        Obj(Obj),
    }
}

alias! {
    exported McpFetch =
        JsFn<(Arg<symbols::Input, Either<String, URL>>, OptArg<symbols::Init, RequestInit>), Promise<Response>>;
}

record! {
    exported named data McpStreamableHttpReconnectionOptions {
        readonly max_reconnection_delay: f64 => "maxReconnectionDelay";
        readonly initial_reconnection_delay: f64 => "initialReconnectionDelay";
        readonly reconnection_delay_grow_factor: f64 => "reconnectionDelayGrowFactor";
        readonly max_retries: f64 => "maxRetries";
    }
}

literals! {
    internal inline McpStreamableHttpTransportOptionsOnInsufficientScope {
        Reauthorize => "reauthorize",
        Throw => "throw",
    }
}

record! {
    exported named host McpStreamableHttpTransportOptions {
        readonly auth_provider: McpAuthenticationProvider => "authProvider", "Option::is_none";
        readonly skip_issuer_metadata_validation: bool => "skipIssuerMetadataValidation", "Option::is_none";
        readonly request_init: RequestInit => "requestInit", "Option::is_none";
        readonly fetch: McpFetch => "fetch", "Option::is_none";
        readonly reconnection_options: McpStreamableHttpReconnectionOptions => "reconnectionOptions", "Option::is_none";
        readonly reconnection_scheduler:
            JsFn<
                (
                    Arg<symbols::Reconnect, JsFn<(), Void>>,
                    Arg<symbols::Delay, f64>,
                    Arg<symbols::AttemptCount, f64>,
                ),
                Either<Paren<JsFn<(), Void>>, Void>,
            > => "reconnectionScheduler", "Option::is_none";
        readonly session_id: String => "sessionId", "Option::is_none";
        readonly protocol_version: String => "protocolVersion", "Option::is_none";
        readonly on_insufficient_scope:
            McpStreamableHttpTransportOptionsOnInsufficientScope => "onInsufficientScope", "Option::is_none";
        readonly max_step_up_retries: f64 => "maxStepUpRetries", "Option::is_none";
    }
}

record! {
    internal inline host McpSseTransportOptionsEventSourceInit {
        readonly fetch: McpFetch => "fetch", "Option::is_none";
    }
}

record! {
    exported named host McpSseTransportOptions {
        readonly auth_provider: McpAuthenticationProvider => "authProvider", "Option::is_none";
        readonly skip_issuer_metadata_validation: bool => "skipIssuerMetadataValidation", "Option::is_none";
        readonly event_source_init: McpSseTransportOptionsEventSourceInit => "eventSourceInit", "Option::is_none";
        readonly request_init: RequestInit => "requestInit", "Option::is_none";
        readonly fetch: McpFetch => "fetch", "Option::is_none";
    }
}

record! {
    exported named host McpTransport {
        method start: JsFn<(), Promise<Void>> => "start";
        method send: JsFn<(RestArg<symbols::Args, Vec<Never>>,), Promise<Void>> => "send";
        method close: JsFn<(), Promise<Void>> => "close";
        readonly has_per_request_stream: bool => "hasPerRequestStream", "Option::is_none";
        mutable onclose: Either<Paren<JsFn<(), Void>>, Undefined> => "onclose", "Option::is_none";
        mutable onerror:
            Either<Paren<JsFn<(Arg<symbols::Error, Error>,), Void>>, Undefined> => "onerror", "Option::is_none";
        mutable onmessage:
            Either<
                Paren<JsFn<(RestArg<symbols::Args, Vec<Never>>,), Void>>,
                Undefined,
            > => "onmessage", "Option::is_none";
    }
}

record! {
    exported named data McpRemoteToolDefinition {
        readonly name: String => "name";
        readonly description: String => "description", "Option::is_none";
        readonly input_schema: JsonObject => "inputSchema", "Option::is_none";
        readonly output_schema: JsonObject => "outputSchema", "Option::is_none";
        readonly annotations: JsonObject => "annotations", "Option::is_none";
    }
}

record! {
    exported named data McpCallToolResult
        index [entries: IndexField<symbols::Key, String, Unknown> => first_readonly_index] {
        readonly content: ReadonlyArray<Unknown> => "content";
        readonly structured_content: Unknown => "structuredContent", "Option::is_none";
        readonly is_error: MaybeUndefined<bool> => "isError", "Option::is_none";
    }
}

record! {
    internal inline host McpProtocolClientCallToolParams {
        readonly name: String => "name";
        readonly arguments: JsonObject => "arguments", "Option::is_none";
    }
}

record! {
    internal inline host McpProtocolClientCallToolOptions {
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly timeout: f64 => "timeout", "Option::is_none";
        readonly tool_definition: McpRemoteToolDefinition => "toolDefinition", "Option::is_none";
    }
}

record! {
    internal inline host McpProtocolClientListToolsResultArgument1 {
        readonly tools: ReadonlyArray<McpRemoteToolDefinition> => "tools";
        readonly next_cursor: String => "nextCursor", "Option::is_none";
    }
}

record! {
    internal inline host McpProtocolClientReadResourceParams {
        readonly uri: String => "uri";
        readonly _meta: JsonObject => "_meta", "Option::is_none";
    }
}

record! {
    internal inline host McpProtocolClientGetPromptParams {
        readonly name: String => "name";
        readonly arguments: JsonObject => "arguments", "Option::is_none";
    }
}

record! {
    #[doc = "Common raw-protocol operations available without importing the upstream declaration graph."]
    exported named host McpProtocolClient {
        method call_tool:
            JsFn<
                (
                    Arg<symbols::Params, McpProtocolClientCallToolParams>,
                    OptArg<symbols::Options, McpProtocolClientCallToolOptions>,
                ),
                Promise<McpCallToolResult>,
            > => "callTool";
        method list_tools:
            JsFn<
                (OptArg<symbols::Params, JsonObject>, OptArg<symbols::Options, Obj>),
                Promise<McpProtocolClientListToolsResultArgument1>,
            > => "listTools";
        method list_resources:
            JsFn<
                (OptArg<symbols::Params, JsonObject>, OptArg<symbols::Options, Obj>),
                Promise<JsonObject>,
            > => "listResources";
        method read_resource:
            JsFn<
                (
                    Arg<symbols::Params, McpProtocolClientReadResourceParams>,
                    OptArg<symbols::Options, Obj>,
                ),
                Promise<JsonObject>,
            > => "readResource";
        method list_prompts:
            JsFn<
                (OptArg<symbols::Params, JsonObject>, OptArg<symbols::Options, Obj>),
                Promise<JsonObject>,
            > => "listPrompts";
        method get_prompt:
            JsFn<
                (
                    Arg<symbols::Params, McpProtocolClientGetPromptParams>,
                    OptArg<symbols::Options, Obj>,
                ),
                Promise<JsonObject>,
            > => "getPrompt";
        method ping: JsFn<(OptArg<symbols::Options, Obj>,), Promise<JsonObject>> => "ping";
        method close: JsFn<(), Promise<Void>> => "close";
    }
}

publish! {
    emit_0
    imports [
        type_only [[JsonObject]] from "@alvin0/ai-agent-sdk-core";
    ]
    items [
        McpVersionNegotiationMode,
        McpBearerAuthProvider,
        McpAuthenticationProvider,
        McpFetch,
        McpStreamableHttpReconnectionOptions,
        McpStreamableHttpTransportOptions,
        McpSseTransportOptions,
        McpTransport,
        McpRemoteToolDefinition,
        McpCallToolResult,
        McpProtocolClient,
    ]
}

pub mod symbols {
    symbols! {
        Args => "args",
        AttemptCount => "attemptCount",
        Context => "context",
        Delay => "delay",
        Error => "error",
        Init => "init",
        Input => "input",
        Key => "key",
        Options => "options",
        Params => "params",
        Reconnect => "reconnect",
        TypeError => "Error",
        TypeJsonObject => "JsonObject",
        TypeRequestInit => "RequestInit",
        TypeResponse => "Response",
        TypeUrl => "URL",
    }
}
