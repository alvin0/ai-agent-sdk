use super::super::super::*;

external! { host Error => TypeError }
external! { object JsonObject => TypeJsonObject }
external! { host Request => TypeRequest }
external! { host Response => TypeResponse }
external! { host URL => TypeUrl }

record! {
    exported named host McpRequestAuthInfo {
        readonly token: String => "token";
        readonly client_id: String => "clientId";
        readonly scopes: ReadonlyArray<String> => "scopes";
        readonly expires_at: f64 => "expiresAt", "Option::is_none";
        readonly resource: URL => "resource", "Option::is_none";
        readonly extra: Record<String, Unknown> => "extra", "Option::is_none";
    }
}

literals! {
    internal inline SdkMcpRequestContextEra {
        Legacy => "legacy",
        Modern => "modern",
    }
}

record! {
    exported named host SdkMcpRequestContext {
        readonly era: SdkMcpRequestContextEra => "era";
        readonly auth_info: McpRequestAuthInfo => "authInfo", "Option::is_none";
        readonly request_info: Request => "requestInfo", "Option::is_none";
    }
}

literals! {
    internal inline SdkMcpCallContextMcpReqLogLevel {
        Debug => "debug",
        Info => "info",
        Notice => "notice",
        Warning => "warning",
        Error => "error",
        Critical => "critical",
        Alert => "alert",
        Emergency => "emergency",
    }
}

record! {
    internal inline host SdkMcpCallContextMcpReq {
        readonly id: Either<String, f64> => "id";
        readonly signal: AbortSignal => "signal";
        readonly log:
            JsFn<
                (
                    Arg<symbols::Level, SdkMcpCallContextMcpReqLogLevel>,
                    Arg<symbols::Data, Unknown>,
                    OptArg<symbols::Logger, String>,
                ),
                Promise<Void>,
            > => "log";
    }
}

record! {
    internal inline host SdkMcpCallContextHttp {
        readonly request: Request => "request", "Option::is_none";
        readonly auth_info: McpRequestAuthInfo => "authInfo", "Option::is_none";
    }
}

record! {
    exported named host SdkMcpCallContext {
        readonly mcp_req: SdkMcpCallContextMcpReq => "mcpReq";
        readonly http: SdkMcpCallContextHttp => "http", "Option::is_none";
    }
}

record! {
    exported named host SdkMcpHandlerRequestOptions {
        readonly auth_info: McpRequestAuthInfo => "authInfo", "Option::is_none";
        readonly parsed_body: Unknown => "parsedBody", "Option::is_none";
    }
}

record! {
    exported named host SdkMcpEventBus {
        method publish: JsFn<(Arg<symbols::Event, JsonObject>,), Either<Void, Promise<Void>>> => "publish";
        method subscribe:
            JsFn<
                (
                    Arg<
                        symbols::Listener,
                        JsFn<(Arg<symbols::Event, JsonObject>,), Void>,
                    >,
                ),
                Either<Paren<JsFn<(), Void>>, Promise<JsFn<(), Void>>>,
            > => "subscribe", "Option::is_none";
    }
}

literals! {
    internal inline SdkMcpHandlerOptionsLegacy {
        Stateless => "stateless",
        Reject => "reject",
    }
}

literals! {
    internal inline SdkMcpHandlerOptionsResponseMode {
        Auto => "auto",
        Sse => "sse",
        Json => "json",
    }
}

record! {
    exported named host SdkMcpHandlerOptions {
        readonly legacy: SdkMcpHandlerOptionsLegacy => "legacy", "Option::is_none";
        readonly onerror: JsFn<(Arg<symbols::Error, Error>,), Void> => "onerror", "Option::is_none";
        readonly response_mode: SdkMcpHandlerOptionsResponseMode => "responseMode", "Option::is_none";
        readonly bus: Either<SdkMcpEventBus, Obj> => "bus", "Option::is_none";
        readonly max_subscriptions: f64 => "maxSubscriptions", "Option::is_none";
        readonly keep_alive_ms: f64 => "keepAliveMs", "Option::is_none";
    }
}

record! {
    exported named host SdkMcpServer {
        method connect: JsFn<(Arg<symbols::Transport, Obj>,), Promise<Void>> => "connect";
        method close: JsFn<(), Promise<Void>> => "close";
        #[doc = "Escape hatch for protocol-level operations without exporting upstream declarations."]
        readonly server: Obj => "server";
    }
}

record! {
    exported named host SdkMcpNotifier {
        method tools_changed: JsFn<(), Void> => "toolsChanged";
        method prompts_changed: JsFn<(), Void> => "promptsChanged";
        method resources_changed: JsFn<(), Void> => "resourcesChanged";
        method resource_updated: JsFn<(Arg<symbols::Uri, String>,), Void> => "resourceUpdated";
    }
}

record! {
    exported named host SdkMcpHttpHandler {
        method fetch:
            JsFn<
                (Arg<symbols::Request, Request>, OptArg<symbols::Options, SdkMcpHandlerRequestOptions>),
                Promise<Response>,
            > => "fetch";
        method close: JsFn<(), Promise<Void>> => "close";
        readonly notify: SdkMcpNotifier => "notify";
        readonly bus: Obj => "bus";
    }
}

record! {
    exported named data SdkMcpCallToolResult
        index [entries: IndexField<symbols::Key, String, Unknown> => first_readonly_index] {
        readonly content: ReadonlyArray<Unknown> => "content";
        readonly structured_content: Unknown => "structuredContent", "Option::is_none";
        readonly is_error: MaybeUndefined<bool> => "isError", "Option::is_none";
    }
}

publish! {
    emit_0
    imports [
        type_only [[JsonObject]] from "@alvin0/ai-agent-sdk-core";
    ]
    items [
        McpRequestAuthInfo,
        SdkMcpRequestContext,
        SdkMcpCallContext,
        SdkMcpHandlerRequestOptions,
        SdkMcpEventBus,
        SdkMcpHandlerOptions,
        SdkMcpServer,
        SdkMcpNotifier,
        SdkMcpHttpHandler,
        SdkMcpCallToolResult,
    ]
}

pub mod symbols {
    symbols! {
        Data => "data",
        Error => "error",
        Event => "event",
        Key => "key",
        Level => "level",
        Listener => "listener",
        Logger => "logger",
        Options => "options",
        Request => "request",
        Transport => "transport",
        TypeError => "Error",
        TypeJsonObject => "JsonObject",
        TypeRequest => "Request",
        TypeResponse => "Response",
        TypeUrl => "URL",
        Uri => "uri",
    }
}
