use super::super::super::*;
use super::super::protocol_openai_chat_completions::wire::ChatCompletionsDialect;
use super::super::provider_http::base_http_types::ProviderCatalogModel;
use super::super::provider_http::base_http_types::ProviderRequestLogger;
use super::super::provider_http::base_http_types::ProviderResponseLogger;
use super::super::provider_http::configurable_http_options::CredentialSource;
use super::super::provider_http::configurable_http_options::RequestContext;

external! { data CredentialInput => TypeCredentialInput }
external! { host HeaderContext => TypeHeaderContext }
external! { data ModelTarget => TypeModelTarget }
external! { data OpenAiApi => TypeOpenAiApi }
external! { data RetryPolicyConfig => TypeRetryPolicyConfig }

alias! {
    #[doc = "How the API key is obtained."]
    exported OpenAiCredential = CredentialSource;
}

literals! {
    internal inline OpenAiChatCompletionsCompatReasoningFormatKey {
        ReasoningFormat => "reasoningFormat",
    }
}

literals! {
    internal inline OpenAiChatCompletionsCompatReasoningReplayKey {
        ReasoningReplay => "reasoningReplay",
    }
}

literals! {
    internal inline OpenAiChatCompletionsCompatMaxTokensFieldKey {
        MaxTokensField => "maxTokensField",
    }
}

literals! {
    internal inline OpenAiChatCompletionsCompatSystemRoleKey {
        SystemRole => "systemRole",
    }
}

literals! {
    internal inline OpenAiChatCompletionsCompatStructuredOutputsKey {
        StructuredOutputs => "structuredOutputs",
    }
}

record! {
    #[doc = "Endpoint-specific knobs for the Chat Completions wire, exposed only when"]
    #[doc = "`api: 'chat-completions'`. Named `compat` because each field exists for one"]
    #[doc = "reason: some OpenAI-compatible endpoint needs the field sent differently, or"]
    #[doc = "not at all. Unset fields keep this protocol's own conservative defaults."]
    exported named data OpenAiChatCompletionsCompat {
        #[doc = "How this endpoint wants to be told how hard to think."]
        #[doc = ""]
        #[doc = "Defaults to `'openai'` (`reasoning_effort`, sent verbatim) — the official"]
        #[doc = "field, live-verified on `/v1/chat/completions` (see the redesign plan's"]
        #[doc = "codex2claudecode probe). `'deepseek'` matches an endpoint that reasons"]
        #[doc = "unless told not to. `false` sends nothing regardless of agent effort."]
        mutable reasoning_format:
            Index<
                ChatCompletionsDialect,
                OpenAiChatCompletionsCompatReasoningFormatKey,
            > => "reasoningFormat", "Option::is_none";
        #[doc = "Send the model's own reasoning back on the assistant messages of the"]
        #[doc = "current tool loop. Defaults to `'auto'`: reasoning this endpoint emitted"]
        #[doc = "(on `reasoning_content`, `reasoning`, or in `<think>` tags) for the same"]
        #[doc = "model goes back the same way, and never to another failover member."]
        #[doc = "DeepSeek-style thinking models need this to keep their chain of thought"]
        #[doc = "across tool calls. Name a field to force it, or `false` to never replay."]
        mutable reasoning_replay:
            Index<
                ChatCompletionsDialect,
                OpenAiChatCompletionsCompatReasoningReplayKey,
            > => "reasoningReplay", "Option::is_none";
        #[doc = "Read a `<think>…</think>` block that opens `content` as reasoning, for"]
        #[doc = "local servers running without a reasoning parser. Defaults to true, except"]
        #[doc = "on `api.openai.com`; set false for an endpoint whose answers may"]
        #[doc = "legitimately start with that tag."]
        mutable think_tags: bool => "thinkTags", "Option::is_none";
        #[doc = "Name of the output-length field; `false` sends none."]
        mutable max_tokens_field:
            Index<
                ChatCompletionsDialect,
                OpenAiChatCompletionsCompatMaxTokensFieldKey,
            > => "maxTokensField", "Option::is_none";
        #[doc = "Role the system prompt travels under."]
        mutable system_role:
            Index<
                ChatCompletionsDialect,
                OpenAiChatCompletionsCompatSystemRoleKey,
            > => "systemRole", "Option::is_none";
        #[doc = "`response_format` support."]
        mutable structured_outputs:
            Index<
                ChatCompletionsDialect,
                OpenAiChatCompletionsCompatStructuredOutputsKey,
            > => "structuredOutputs", "Option::is_none";
        #[doc = "Send `tools` + `tool_choice`."]
        mutable tools: bool => "tools", "Option::is_none";
        #[doc = "Send `parallel_tool_calls`."]
        mutable parallel_tool_calls: bool => "parallelToolCalls", "Option::is_none";
        #[doc = "Send `stream_options: { include_usage: true }`."]
        mutable stream_usage: bool => "streamUsage", "Option::is_none";
        #[doc = "Send `stop`."]
        mutable stop: bool => "stop", "Option::is_none";
        #[doc = "Send `seed`."]
        mutable seed: bool => "seed", "Option::is_none";
        #[doc = "Prompt/session cache key, when the endpoint accepts one."]
        mutable prompt_cache_key: String => "promptCacheKey", "Option::is_none";
    }
}

record! {
    #[doc = "A catalog entry that can also name which OpenAI wire this exact model speaks."]
    exported named data OpenAiCatalogModel
        extends [ProviderCatalogModel]
        flatten [base: ProviderCatalogModel] {
        mutable api: OpenAiApi => "api", "Option::is_none";
    }
}

literals! {
    internal inline OpenAiAdapterOptionsApi {
        Responses => "responses",
        ChatCompletions => "chat-completions",
    }
}

record! {
    #[doc = "Options for {@link openAiAdapter}."]
    exported named host OpenAiAdapterOptions {
        #[doc = "Injected API key or resolver. Universal packages never read environment variables."]
        mutable api_key: OpenAiCredential => "apiKey";
        #[doc = "Endpoint base; defaults to {@link OPENAI_BASE_URL}."]
        #[doc = ""]
        #[doc = "Point this at a compatible gateway to reuse this provider wholesale."]
        mutable base_url: String => "baseUrl", "Option::is_none";
        #[doc = "Name this endpoint uses in diagnostics and error messages. Defaults to"]
        #[doc = "`'OpenAI'`; set it to the real vendor name (e.g. `'DeepSeek'`) when pointing"]
        #[doc = "this provider at a compatible gateway, so a rejection names who rejected it."]
        mutable display_name: String => "displayName", "Option::is_none";
        #[doc = "Extra endpoint headers, captured once per operation. Reserved names and collisions fail."]
        mutable headers:
            Either<
                Readonly<Record<String, String>>,
                Paren<
                    JsFn<
                        (Arg<symbols::Ctx, HeaderContext>,),
                        Readonly<Record<String, String>>,
                    >,
                >,
            > => "headers", "Option::is_none";
        #[doc = "Permit cleartext HTTP explicitly for trusted local gateways."]
        mutable allow_insecure_http: bool => "allowInsecureHttp", "Option::is_none";
        #[doc = "Override the request path this protocol would otherwise pick (e.g. an Azure deployment path)."]
        mutable path: String => "path", "Option::is_none";
        #[doc = "Extra query-string parameters, or a resolver for them (e.g. Azure's `api-version`). Never for \
            secrets."]
        mutable query:
            Either<
                Readonly<Record<String, String>>,
                Paren<JsFn<(), Readonly<Record<String, String>>>>,
            > => "query", "Option::is_none";
        #[doc = "Fields to deep-merge into the serialized body. The caller's value always"]
        #[doc = "wins, even over a field the SDK set. A `null` value deletes the field."]
        mutable body: Readonly<Record<String, Unknown>> => "body", "Option::is_none";
        #[doc = "Last-resort hook with full authority over the body, run after `body` is merged in."]
        mutable transform_request:
            JsFn<
                (
                    Arg<symbols::Body, Unknown>,
                    Arg<symbols::Ctx, RequestContext>,
                ),
                Unknown,
            > => "transformRequest", "Option::is_none";
        #[doc = "Organization to bill, when the key belongs to several."]
        mutable organization: String => "organization", "Option::is_none";
        #[doc = "Project to attribute usage to."]
        mutable project: String => "project", "Option::is_none";
        #[doc = "Which OpenAI wire this endpoint speaks. Defaults to `'responses'`."]
        #[doc = ""]
        #[doc = "Most third-party OpenAI-compatible endpoints (DeepSeek, Groq, Together,"]
        #[doc = "Qwen/DashScope, vLLM, Ollama, LM Studio, many gateways) only implement"]
        #[doc = "`/chat/completions` — set `'chat-completions'` to reach those."]
        mutable api: OpenAiAdapterOptionsApi => "api", "Option::is_none";
        #[doc = "Chat Completions wire knobs. Ignored unless `api: 'chat-completions'`."]
        mutable compat: OpenAiChatCompletionsCompat => "compat", "Option::is_none";
        #[doc = "Advisory model catalog."]
        #[doc = ""]
        #[doc = "Empty by default: this package cannot know which model ids are current, and a"]
        #[doc = "stale built-in list would name retired models. Supply entries to declare"]
        #[doc = "capabilities the SDK cannot infer, such as image support."]
        #[doc = ""]
        #[doc = "`api` on an entry lets ONE route serve both OpenAI wires, model by model —"]
        #[doc = "a gateway that fronts both classic chat models (only on `/chat/completions`)"]
        #[doc = "and newer reasoning models (only on `/responses`), for instance. Omitted,"]
        #[doc = "an entry follows the route's own `api`."]
        mutable models: ReadonlyArray<OpenAiCatalogModel> => "models", "Option::is_none";
        #[doc = "Whether the provider may retain responses server-side. Defaults to false."]
        mutable store: bool => "store", "Option::is_none";
        #[doc = "Stable key letting the provider route a session's calls to the same"]
        #[doc = "cached-prefix-warm backend, cutting cost and latency on a long"]
        #[doc = "conversation that resends its own history every turn. Applies to"]
        #[doc = "whichever wire is active — Responses or Chat Completions — and, for a"]
        #[doc = "mixed route (`models[].api`), to both."]
        #[doc = ""]
        #[doc = "Leave unset and set {@link promptCaching} instead to have the SDK invent"]
        #[doc = "one per adapter instance (one per conversation, in the common case of"]
        #[doc = "building a fresh registry per session) rather than naming your own."]
        mutable prompt_cache_key: String => "promptCacheKey", "Option::is_none";
        #[doc = "Auto-generate a stable {@link promptCacheKey} when none is given."]
        #[doc = ""]
        #[doc = "Off by default: not every account or OpenAI-COMPATIBLE gateway behind"]
        #[doc = "this adapter understands `prompt_cache_key`, and a route that doesn't"]
        #[doc = "should not silently be asked to guess. If a live dispatch is ever"]
        #[doc = "rejected specifically for it, this adapter turns caching off for"]
        #[doc = "itself, permanently, and retries once without it."]
        mutable prompt_caching: bool => "promptCaching", "Option::is_none";
        #[doc = "Output cap when neither caller nor catalog names one."]
        mutable default_max_tokens: f64 => "defaultMaxTokens", "Option::is_none";
        #[doc = "Context capacity assumed for an uncatalogued model."]
        mutable default_context_window: f64 => "defaultContextWindow", "Option::is_none";
        #[doc = "Idle bound while a stream read is outstanding."]
        mutable stream_idle_timeout_ms: f64 => "streamIdleTimeoutMs", "Option::is_none";
        mutable request_timeout_ms: f64 => "requestTimeoutMs", "Option::is_none";
        mutable max_request_bytes: f64 => "maxRequestBytes", "Option::is_none";
        mutable max_response_bytes: f64 => "maxResponseBytes", "Option::is_none";
        mutable max_response_chunks: f64 => "maxResponseChunks", "Option::is_none";
        mutable max_sse_events: f64 => "maxSseEvents", "Option::is_none";
        mutable max_sse_event_chars: f64 => "maxSseEventChars", "Option::is_none";
        mutable max_error_body_bytes: f64 => "maxErrorBodyBytes", "Option::is_none";
        mutable request_logger_timeout_ms: f64 => "requestLoggerTimeoutMs", "Option::is_none";
        #[doc = "How this route's failures are classified as retryable. Classification"]
        #[doc = "only: nothing retries until the adapter is wrapped with `withRetry`."]
        mutable retry_policy: RetryPolicyConfig => "retryPolicy", "Option::is_none";
        #[doc = "Optional exact wire-request logger; credentials are redacted."]
        mutable request_logger: ProviderRequestLogger => "requestLogger", "Option::is_none";
        #[doc = "Optional exact wire-response logger, fired once a stream ends."]
        mutable response_logger: ProviderResponseLogger => "responseLogger", "Option::is_none";
        mutable fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
    }
}

record! {
    #[doc = "Registry routes installed by the plugin default to `['openai']`."]
    exported named host OpenAiPluginOptions
        extends [OpenAiAdapterOptions]
        flatten [base: OpenAiAdapterOptions] {
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
    }
}

literals! {
    internal inline OpenAiProviderOptionsBase1Argument2 {
        ApiKey => "apiKey",
    }
}

record! {
    exported named host OpenAiProviderOptions
        extends [Omit<OpenAiAdapterOptions, OpenAiProviderOptionsBase1Argument2>]
        flatten [base: Omit<OpenAiAdapterOptions, OpenAiProviderOptionsBase1Argument2>] {
        readonly default_model: Either<String, ModelTarget> => "defaultModel", "Option::is_none";
        readonly api_key: CredentialInput => "apiKey";
        readonly id: String => "id", "Option::is_none";
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
    }
}

publish! {
    emit_0
    imports [
        type_only [[RetryPolicyConfig]] from "@alvin0/ai-agent-sdk-core";
        type_only [[CredentialInput], [ModelTarget]] from "@alvin0/ai-agent-sdk-core/provider";
        mixed [[type OpenAiApi]] from "./dual-api.ts";
        type_only [
            [HeaderContext],
            [ProviderCatalogModel],
            [ProviderRequestLogger],
            [ProviderResponseLogger],
            [RequestContext],
            [CredentialSource],
        ] from "@alvin0/ai-agent-sdk-provider-http";
        type_only [[ChatCompletionsDialect]] from "@alvin0/ai-agent-sdk-protocol-openai-chat-completions";
    ]
    items [
        OpenAiCredential,
        OpenAiChatCompletionsCompat,
        OpenAiCatalogModel,
        OpenAiAdapterOptions,
        OpenAiPluginOptions,
        OpenAiProviderOptions,
    ]
}

pub mod symbols {
    symbols! {
        Body => "body",
        Ctx => "ctx",
        TypeCredentialInput => "CredentialInput",
        TypeHeaderContext => "HeaderContext",
        TypeModelTarget => "ModelTarget",
        TypeOpenAiApi => "OpenAiApi",
        TypeRetryPolicyConfig => "RetryPolicyConfig",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
