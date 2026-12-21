//! Core contract schema for `contract/model-info.ts`.

use crate::public_types::contracts::contract::tool::NativeToolName;
use crate::public_types::contracts::support_safe::error::SupportSafeError;
use crate::public_types::*;
schema_ref!(brand ReasoningEffortId [ReasoningEffortId] => "ReasoningEffortId");

record! {
    #[doc = "Display metadata for one registered provider route."]
    exported named data ProviderInfo {
        #[doc = "Route key used by {@link GenerateOptions.provider}."]
        mutable id: String => "id";
        #[doc = "Human-readable provider name for selectors and diagnostics."]
        mutable name: String => "name";
    }
}

literals! {
    internal inline ModelModalityMapTextValue {
        Text => "text",
    }
}

literals! {
    internal inline ModelModalityMapImageValue {
        Image => "image",
    }
}

literals! {
    internal inline ModelModalityMapDocumentValue {
        Document => "document",
    }
}

record! {
    #[doc = "Merge-extensible model input-modality vocabulary."]
    exported named data ModelModalityMap {
        mutable text: ModelModalityMapTextValue => "text";
        mutable image: ModelModalityMapImageValue => "image";
        mutable document: ModelModalityMapDocumentValue => "document";
    }
}

union! {
    #[doc = "Any declared model input modality."]
    exported named data ModelModality as Index<ModelModalityMap, KeyOf<ModelModalityMap>> {
        Text(ModelModalityMapTextValue),
        Image(ModelModalityMapImageValue),
        Document(ModelModalityMapDocumentValue),
    }
}

record! {
    #[doc = "One model an adapter can advertise."]
    #[doc = ""]
    #[doc = "Catalog membership is ADVISORY. An adapter may accept an id it does not list —"]
    #[doc = "new models ship faster than this package can — so a consumer must never turn"]
    #[doc = "absence from this list into a request rejection."]
    exported named data ModelInfo {
        #[doc = "Provider route that owns this entry."]
        mutable provider: String => "provider";
        #[doc = "Model id passed to {@link GenerateOptions.model}."]
        mutable id: String => "id";
        #[doc = "Human-readable name for selectors."]
        mutable name: String => "name";
        #[doc = "Optional user-facing distinction from otherwise similar models."]
        mutable description: String => "description", "Option::is_none";
        #[doc = "Accepted request modalities."]
        #[doc = ""]
        #[doc = "Absent means UNKNOWN; an explicit list that omits a modality is a negative"]
        #[doc = "capability claim, and the registry acts on it by projecting images and"]
        #[doc = "documents to text."]
        mutable input_modalities: ReadonlyArray<ModelModality> => "inputModalities", "Option::is_none";
        #[doc = "Modalities this model route may return, directly or through native tools."]
        mutable output_modalities: ReadonlyArray<ModelModality> => "outputModalities", "Option::is_none";
        #[doc = "Provider-native tools explicitly supported; omission means unknown."]
        mutable native_tools: ReadonlyArray<NativeToolName> => "nativeTools", "Option::is_none";
    }
}

record! {
    #[doc = "SDK-wide fallbacks, applied only when neither the model nor its route names a"]
    #[doc = "value. Never overrides an adapter-declared fact — it fills the gap when one"]
    #[doc = "is genuinely silent."]
    #[doc = ""]
    #[doc = "There is deliberately no `reasoningEffort` here: effort is pure pass-through"]
    #[doc = "(see {@link ReasoningEffortId}), and materializing one nobody asked for would"]
    #[doc = "be exactly the guess this package no longer makes."]
    exported named data RuntimeDefaults {
        #[doc = "Combined request/response budget assumed when a route names none."]
        readonly context_window: f64 => "contextWindow", "Option::is_none";
        #[doc = "Output cap sent when neither the caller nor the route names one."]
        readonly max_tokens: f64 => "maxTokens", "Option::is_none";
        #[doc = "Accepted request modalities assumed when a route names none."]
        readonly input_modalities: ReadonlyArray<ModelModality> => "inputModalities", "Option::is_none";
    }
}

literals! {
    internal inline ModelContextPricingWarningValue {
        ExtendedContextMayCostMore => "extended-context-may-cost-more",
    }
}

record! {
    #[doc = "Provider-owned context capacity for one exact model route."]
    exported named data ModelContext {
        #[doc = "Operating budget for combined request and response tokens."]
        mutable context_window: f64 => "contextWindow";
        #[doc = "Known technical ceiling, independent of the operating budget."]
        mutable max_context_window: f64 => "maxContextWindow", "Option::is_none";
        #[doc = "Provider/model operating default before an explicit override."]
        mutable default_context_window: f64 => "defaultContextWindow", "Option::is_none";
        #[doc = "Input-token threshold above which long-context pricing may apply."]
        mutable standard_price_input_tokens: f64 => "standardPriceInputTokens", "Option::is_none";
        #[doc = "Advisory warning, not a prediction of actual billed token counts."]
        mutable pricing_warning: ModelContextPricingWarningValue => "pricingWarning", "Option::is_none";
    }
}

record! {
    #[doc = "Display metadata for one adapter-owned reasoning effort."]
    exported named data ReasoningEffortInfo {
        #[doc = "Opaque stable value accepted by {@link GenerateOptions.reasoningEffort}."]
        mutable id: ReasoningEffortId => "id";
        #[doc = "Human-readable effort name."]
        mutable name: String => "name";
        #[doc = "Optional user-facing distinction from otherwise similar efforts."]
        mutable description: String => "description", "Option::is_none";
    }
}

record! {
    #[doc = "Selectable reasoning efforts for one exact model route."]
    #[doc = ""]
    #[doc = "ADVISORY ONLY: a UI may use this to populate a selector, but the registry"]
    #[doc = "never validates a caller's {@link GenerateOptions.reasoningEffort} against"]
    #[doc = "it and never materializes an effort the caller omitted. Effort is pure"]
    #[doc = "pass-through — the provider is the only judge of what a model accepts."]
    exported named data ModelReasoningInfo {
        #[doc = "Supported efforts, in adapter-preferred display order."]
        mutable efforts: ReadonlyArray<ReasoningEffortInfo> => "efforts";
    }
}

record! {
    #[doc = "Exact-route model metadata, resolved by the adapter that owns the route."]
    exported named data ResolvedModelInfo extends [ModelInfo] flatten [base: ModelInfo] {
        #[doc = "Provider-owned context capacity, when known."]
        mutable context: ModelContext => "context", "Option::is_none";
        #[doc = "Per-request output cap materialized when the caller omits one."]
        mutable default_max_tokens: f64 => "defaultMaxTokens", "Option::is_none";
        #[doc = "Hard provider/model output ceiling; explicit requests above it are rejected."]
        mutable max_output_tokens: f64 => "maxOutputTokens", "Option::is_none";
        #[doc = "Selectable reasoning levels, when the route exposes any."]
        mutable reasoning: ModelReasoningInfo => "reasoning", "Option::is_none";
    }
}

literals! {
    exported named ModelCatalogState {
        Static => "static",
        Fresh => "fresh",
        Empty => "empty",
        Stale => "stale",
        Unavailable => "unavailable",
    }
}

literals! {
    internal inline ModelCatalogOptionsRefreshValue {
        IfStale => "if-stale",
        Force => "force",
    }
}

record! {
    exported named host ModelCatalogOptions {
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly refresh: ModelCatalogOptionsRefreshValue => "refresh", "Option::is_none";
    }
}

record! {
    exported named data ModelCatalogSnapshot {
        readonly provider: ProviderInfo => "provider";
        readonly state: ModelCatalogState => "state";
        readonly revision: String => "revision";
        readonly models: ReadonlyArray<ModelInfo> => "models";
        readonly observed_at: String => "observedAt";
        readonly expires_at: String => "expiresAt", "Option::is_none";
        readonly retry_at: String => "retryAt", "Option::is_none";
        readonly error: SupportSafeError => "error", "Option::is_none";
    }
}

publish_schema! {
    emit {
        comment("Metadata an adapter reports about the routes and models it serves.", "",
            "@module ai-agent-sdk/core/contract/model-info");
        link(type_only [[ReasoningEffortId]] from "../primitives/brand.ts");
        link(type_only [[NativeToolName]] from "./tool.ts");
        link(type_only [[SupportSafeError]] from "../support-safe/error.ts");
        item(ProviderInfo);
        item(ModelModalityMap);
        item(ModelModality);
        item(ModelInfo);
        item(RuntimeDefaults);
        item(ModelContext);
        item(ReasoningEffortInfo);
        item(ModelReasoningInfo);
        item(ResolvedModelInfo);
        item(ModelCatalogState);
        item(ModelCatalogOptions);
        item(ModelCatalogSnapshot);
    }
}
