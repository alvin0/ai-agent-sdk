use super::super::super::*;
use super::super::provider_http::base_http_types::ProviderCatalogModel;

literals! {
    #[doc = "Which endpoint a generation model is dispatched to."]
    #[doc = ""]
    #[doc = "Declared HERE rather than in `./router.ts`, where the router's own types live,"]
    #[doc = "for one structural reason: `./router.ts` imports {@link CopilotGenerationModel}"]
    #[doc = "from this module, so the dependency edge already runs router → catalog. Putting"]
    #[doc = "the endpoint union in the router would make it run both ways, which the repo's"]
    #[doc = "source-ownership check forbids and which nothing here needs. `./router.ts`"]
    #[doc = "re-exports this type, so the router remains the module a reader goes to for"]
    #[doc = "endpoint selection."]
    exported named CopilotEndpoint {
        Responses => "responses",
        ChatCompletions => "chat-completions",
    }
}

record! {
    internal inline data WireCopilotModelCapabilitiesLimits {
        readonly max_context_window_tokens: Unknown => "max_context_window_tokens", "Option::is_none";
        readonly max_output_tokens: Unknown => "max_output_tokens", "Option::is_none";
        readonly max_inputs: Unknown => "max_inputs", "Option::is_none";
    }
}

record! {
    internal inline data WireCopilotModelCapabilities {
        readonly r#type: Unknown => "type", "Option::is_none";
        readonly family: Unknown => "family", "Option::is_none";
        readonly limits: WireCopilotModelCapabilitiesLimits => "limits", "Option::is_none";
        readonly supports: Readonly<Record<String, Unknown>> => "supports", "Option::is_none";
    }
}

record! {
    #[doc = "One entry of `GET /models`, typed as UNKNOWN at every leaf on purpose."]
    #[doc = ""]
    #[doc = "`unknown` rather than the shape the endpoint documents, because this is the one"]
    #[doc = "place a response that changed shape arrives: a declared `string` would let a"]
    #[doc = "number flow into a catalog field and fail somewhere else entirely."]
    exported named data WireCopilotModel {
        readonly id: Unknown => "id", "Option::is_none";
        readonly name: Unknown => "name", "Option::is_none";
        readonly capabilities: WireCopilotModelCapabilities => "capabilities", "Option::is_none";
        readonly vision: Unknown => "vision", "Option::is_none";
        readonly model_picker_enabled: Unknown => "model_picker_enabled", "Option::is_none";
        #[doc = "Endpoint paths the model serves, e.g. `['/responses', 'ws:/responses']`."]
        readonly supported_endpoints: Unknown => "supported_endpoints", "Option::is_none";
    }
}

literals! {
    #[doc = "Why an entry was left out of both catalogs."]
    exported named CopilotOmitReason {
        CapabilityTypeUnrecognized => "capability-type-unrecognized",
        ModelIdMissing => "model-id-missing",
    }
}

record! {
    #[doc = "One entry that was dropped, with the reason an operator needs to see it."]
    exported named data CopilotOmittedModel {
        #[doc = "The entry's id, or `''` when it had none — the reason says which."]
        readonly id: String => "id";
        #[doc = "Why it was dropped."]
        readonly reason: CopilotOmitReason => "reason";
    }
}

record! {
    #[doc = "A generation model, plus whatever the catalog disclosed about its endpoint."]
    exported named data CopilotGenerationModel {
        #[doc = "The SDK catalog model, handed to `provider-http` unchanged."]
        readonly model: ProviderCatalogModel => "model";
        #[doc = "The endpoint the catalog disclosed, when it disclosed one."]
        #[doc = ""]
        #[doc = "`undefined` means UNKNOWN, not \"not supported\". The router handles those two"]
        #[doc = "states differently (Requirement 8.6)."]
        required_readonly declared_endpoint: MaybeUndefined<CopilotEndpoint> => "declaredEndpoint", "Option::is_none";
    }
}

record! {
    #[doc = "An embedding model, carrying only the facts the catalog stated."]
    #[doc = ""]
    #[doc = "Deliberately NOT a {@link ProviderCatalogModel}: an embedding model has no"]
    #[doc = "context window or output cap to report, and `Copilot_Embedding_Adapter` needs"]
    #[doc = "different facts (batch ceiling, whether a requested dimension count is"]
    #[doc = "honoured). Every field but `id` is optional because every one of them is absent"]
    #[doc = "from some real entry."]
    exported named data CopilotEmbeddingModel {
        #[doc = "Wire model id, passed to the endpoint verbatim."]
        readonly id: String => "id";
        #[doc = "Display label, when the catalog supplied one."]
        readonly name: String => "name", "Option::is_none";
        #[doc = "Model family, when disclosed; embedding compatibility identity is derived from it."]
        readonly family: String => "family", "Option::is_none";
        #[doc = "Token ceiling for one input, from `limits.max_context_window_tokens`."]
        readonly max_input_tokens: f64 => "maxInputTokens", "Option::is_none";
        #[doc = "Ceiling on inputs per request, from `limits.max_inputs`."]
        readonly max_inputs: f64 => "maxInputs", "Option::is_none";
        #[doc = "Whether `supports.dimensions` was stated, and what it said."]
        readonly supports_dimensions: bool => "supportsDimensions", "Option::is_none";
    }
}

record! {
    #[doc = "The result of one discovery, partitioned."]
    exported named data CopilotCatalogSnapshot {
        #[doc = "Models usable for generation, each with its preliminary endpoint disclosure."]
        readonly generation: ReadonlyArray<CopilotGenerationModel> => "generation";
        #[doc = "Models usable for embedding."]
        readonly embedding: ReadonlyArray<CopilotEmbeddingModel> => "embedding";
        #[doc = "Dropped entries with their reasons — these go to observation, not to a catalog."]
        readonly omitted: ReadonlyArray<CopilotOmittedModel> => "omitted";
    }
}

record! {
    #[doc = "Resolved bounds for one catalog read. Every field is a bound, never \"unlimited\"."]
    exported named data CopilotCatalogLimits {
        #[doc = "Maximum raw response bytes."]
        readonly max_bytes: f64 => "maxBytes";
        #[doc = "Maximum entries accepted before the response is called malformed."]
        readonly max_models: f64 => "maxModels";
        #[doc = "Maximum response chunks."]
        readonly max_chunks: f64 => "maxChunks";
        #[doc = "Deadline for the catalog request AND its body read."]
        readonly timeout_ms: f64 => "timeoutMs";
        #[doc = "Permit an `http:` base URL for a trusted local test endpoint."]
        readonly allow_insecure_http: bool => "allowInsecureHttp", "Option::is_none";
    }
}

record! {
    #[doc = "The caller-facing catalog options, in the spelling `CopilotProviderOptions` uses."]
    #[doc = ""]
    #[doc = "Split into two groups on purpose. The four `max*`/`timeout` values bound ONE"]
    #[doc = "read and are resolved here by {@link resolveCopilotCatalogLimits}. The three"]
    #[doc = "cache values (TTL, stale TTL, failure backoff) bound how often reads happen at"]
    #[doc = "all, and `provider-http` already owns that policy — {@link"]
    #[doc = "copilotCatalogCacheOptions} forwards them without a default, so an unset option"]
    #[doc = "keeps the runtime's own default instead of this package pinning a second one"]
    #[doc = "(Requirement 8.7)."]
    exported named data CopilotCatalogOptions {
        #[doc = "Maximum raw catalog bytes. Defaults to {@link COPILOT_DEFAULT_MAX_CATALOG_BYTES}."]
        readonly max_catalog_bytes: f64 => "maxCatalogBytes", "Option::is_none";
        #[doc = "Maximum catalog entries. Defaults to {@link COPILOT_DEFAULT_MAX_CATALOG_MODELS}."]
        readonly max_catalog_models: f64 => "maxCatalogModels", "Option::is_none";
        #[doc = "Maximum catalog response chunks. Defaults to {@link COPILOT_DEFAULT_MAX_CATALOG_CHUNKS}."]
        readonly max_catalog_chunks: f64 => "maxCatalogChunks", "Option::is_none";
        #[doc = "Catalog request deadline. Defaults to {@link COPILOT_DEFAULT_CATALOG_TIMEOUT_MS}."]
        readonly catalog_timeout_ms: f64 => "catalogTimeoutMs", "Option::is_none";
        #[doc = "How long a discovered catalog stays fresh."]
        readonly catalog_ttl_ms: f64 => "catalogTtlMs", "Option::is_none";
        #[doc = "How long a stale catalog may still be served while a refresh is attempted."]
        readonly catalog_stale_ttl_ms: f64 => "catalogStaleTtlMs", "Option::is_none";
        #[doc = "How long to wait before retrying discovery after it failed."]
        readonly catalog_failure_backoff_ms: f64 => "catalogFailureBackoffMs", "Option::is_none";
        #[doc = "Permit an `http:` base URL for a trusted local test endpoint."]
        readonly allow_insecure_http: bool => "allowInsecureHttp", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        CopilotEndpoint,
        WireCopilotModel,
        CopilotOmitReason,
        CopilotOmittedModel,
        CopilotGenerationModel,
        CopilotEmbeddingModel,
        CopilotCatalogSnapshot,
        CopilotCatalogLimits,
        CopilotCatalogOptions,
    ]
}
