use super::super::super::*;
use super::super::protocol_openai_chat_completions::wire::ChatCompletionsDialect;
use super::super::protocol_responses::wire::ResponsesDialect;
use super::super::provider_copilot::router::CopilotEndpointDecision;
use super::super::provider_copilot::router::CopilotEndpointRouter;
use super::super::provider_http::protocol_runtime_types::ProtocolRequest;
use super::super::provider_http::protocol_runtime_types::ProtocolSseEvent;
use super::super::provider_http::protocol_runtime_types::ProtocolStreamChunk;

literals! {
    internal inline CopilotDialectReasoningSummary {
        Auto => "auto",
        Concise => "concise",
        Detailed => "detailed",
        None => "none",
    }
}

literals! {
    internal inline CopilotDialectSystemRole {
        System => "system",
        Developer => "developer",
    }
}

literals! {
    internal inline CopilotDialectReasoningFormatKey {
        ReasoningFormat => "reasoningFormat",
    }
}

record! {
    #[doc = "The Copilot dialect, FLAT on purpose."]
    #[doc = ""]
    #[doc = "Declared in this module rather than in `./adapter.ts` — where the design's file"]
    #[doc = "map lists it — for one structural reason: `copilotAdapter` builds the composite,"]
    #[doc = "so the source edge already runs adapter → dual-protocol, and the two projection"]
    #[doc = "functions are runtime values. Declaring them in `./adapter.ts` would make that"]
    #[doc = "edge bidirectional, which the repo's circular-dependency check forbids. The"]
    #[doc = "public placement is preserved by re-export: `./adapter.ts` re-exports this type"]
    #[doc = "and both projections, the same way `./router.ts` re-exports `CopilotEndpoint`"]
    #[doc = "from `./catalog.ts`. DD-2 also puts ownership here —"]
    #[doc = "\"the composite owns the two pure projection functions\"."]
    #[doc = ""]
    #[doc = "Every field is a primitive or a string array. See rule 2 in the module note for"]
    #[doc = "why nesting the two sub-dialects instead would be a silent-data-loss bug."]
    exported named data CopilotDialect {
        #[doc = "Send temperature/top_p. Both endpoints accept them; some models refuse."]
        readonly sampling: bool => "sampling";
        #[doc = "Send the output-token limit."]
        readonly max_output_tokens: bool => "maxOutputTokens";
        #[doc = "Send JSON-schema structured output."]
        readonly structured_outputs: bool => "structuredOutputs";
        #[doc = "Declare tools in the request."]
        readonly tools: bool => "tools";
        #[doc = "Responses only: `store`."]
        readonly store: bool => "store";
        #[doc = "Responses only: `include`."]
        readonly include: ReadonlyArray<String> => "include";
        #[doc = "Responses only: `reasoning.summary`. `'none'` asks for no summary at all."]
        readonly reasoning_summary: CopilotDialectReasoningSummary => "reasoningSummary";
        #[doc = "Chat Completions only: `stream_options.include_usage`."]
        readonly stream_usage: bool => "streamUsage";
        #[doc = "Chat Completions only: the role the system prompt travels under."]
        readonly system_role: CopilotDialectSystemRole => "systemRole";
        #[doc = "Chat Completions only: `parallel_tool_calls`."]
        readonly parallel_tool_calls: bool => "parallelToolCalls";
        #[doc = "Prompt/session cache key, used by BOTH branches."]
        readonly prompt_cache_key: String => "promptCacheKey", "Option::is_none";
        #[doc = "Chat Completions only: how to tell this endpoint how hard to think."]
        #[doc = ""]
        #[doc = "Defaults to `false` (send nothing) — the original design reasoned that an"]
        #[doc = "unrecognized field would 400 a request, but a live probe against a real"]
        #[doc = "Copilot Individual account (docs/plans/reasoning-effort-provider-redesign.md,"]
        #[doc = "phase 4b) found the opposite: `gpt-4o-mini` on `/chat/completions` accepted"]
        #[doc = "`reasoning_effort` in the body without error, both set and unset. The"]
        #[doc = "account's only chat-completions-entitled model is not a reasoning model, so"]
        #[doc = "this proves the field is tolerated, not that it changes behavior — still not"]
        #[doc = "enough to flip the default without guessing (decision 7), but enough to stop"]
        #[doc = "blocking the caller who wants to opt in. Set `'openai'` to send"]
        #[doc = "`reasoning_effort` verbatim, the same wire field Chat Completions uses"]
        #[doc = "elsewhere in this SDK."]
        readonly reasoning_format: Index<ChatCompletionsDialect, CopilotDialectReasoningFormatKey> => "reasoningFormat";
    }
}

publish! {
    emit_0
    imports []
    items [
        CopilotDialect,
    ]
}

record! {
    #[doc = "The parts of a sub-protocol the composite uses."]
    #[doc = ""]
    #[doc = "Structural rather than an import of either package's own definition type, so"]
    #[doc = "that a test can hand in a stub and so that neither sub-protocol's marker fields"]
    #[doc = "become part of this contract."]
    exported named host CopilotSubProtocol<Dialect : Obj> {
        #[doc = "Reported on the decision as `protocolId`."]
        readonly id: String => "id";
        #[doc = "Merged UNDER the projection by the composite; never read by the runtime."]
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

alias! {
    #[doc = "The `/responses` half. `openAiResponsesProtocol` satisfies this."]
    exported ResponsesProtocolLike = CopilotSubProtocol<ResponsesDialect>;
}

alias! {
    #[doc = "The `/chat/completions` half. `openAiChatCompletionsProtocol` satisfies this."]
    exported ChatCompletionsProtocolLike = CopilotSubProtocol<ChatCompletionsDialect>;
}

record! {
    #[doc = "Construction options for {@link copilotDualProtocol}."]
    exported named host CopilotDualProtocolOptions {
        #[doc = "Decides, once per model id, which branch a request takes."]
        readonly router: CopilotEndpointRouter => "router";
        #[doc = "The protocol serving `/responses`."]
        readonly responses: ResponsesProtocolLike => "responses";
        #[doc = "The protocol serving `/chat/completions`."]
        readonly chat: ChatCompletionsProtocolLike => "chat";
        #[doc = "Synchronous, best-effort observer of every endpoint decision (Requirement"]
        #[doc = "9.8)."]
        #[doc = ""]
        #[doc = "Carries `{ model, endpoint, protocolId, source }` — no prompt and no"]
        #[doc = "credential, because an observer is a diagnostic channel and neither of those"]
        #[doc = "is diagnostic. Throwing in here does NOT affect the request: the error is"]
        #[doc = "trapped, since a broken log sink must not decide whether a generation runs."]
        readonly on_decision:
            JsFn<(Arg<symbols::Decision, CopilotEndpointDecision>,), Void> => "onDecision", "Option::is_none";
    }
}

publish! {
    emit_1
    imports []
    items [
        CopilotSubProtocol<Parameter<symbols::Dialect>>,
        ResponsesProtocolLike,
        ChatCompletionsProtocolLike,
        CopilotDualProtocolOptions,
    ]
}

pub mod symbols {
    symbols! {
        Decision => "decision",
        Dialect => "Dialect",
        DialectValue => "dialect",
        DisplayName => "displayName",
        Events => "events",
        Request => "request",
    }
}
