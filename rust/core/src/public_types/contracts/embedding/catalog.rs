//! Core contract schema for `embedding/catalog.ts`.

use crate::public_types::contracts::embedding::profile::EmbeddingNormalization;
use crate::public_types::contracts::embedding::profile::EmbeddingRepresentation;
use crate::public_types::*;
schema_ref!(data EmbeddingPurposeHandling [EmbeddingPurposeHandling] => "EmbeddingPurposeHandling");

literals! {
    internal inline EmbeddingCapabilityBranch1StateValue {
        Supported => "supported",
    }
}

inline_generic_record! {
    data EmbeddingCapabilityBranch1Shape<T> {
        readonly state: EmbeddingCapabilityBranch1StateValue => "state";
        readonly value: T => "value";
    }
}

literals! {
    internal inline EmbeddingCapabilityBranch2StateValue {
        Unsupported => "unsupported",
    }
}

record! {
    internal inline data EmbeddingCapabilityBranch2Shape {
        readonly state: EmbeddingCapabilityBranch2StateValue => "state";
    }
}

literals! {
    internal inline EmbeddingCapabilityBranch3StateValue {
        Unknown => "unknown",
    }
}

record! {
    internal inline data EmbeddingCapabilityBranch3Shape {
        readonly state: EmbeddingCapabilityBranch3StateValue => "state";
    }
}

generic_alias! {
    #[doc = "A single catalog capability in one of exactly three states."]
    #[doc = ""]
    #[doc = "`'unsupported'` is a positive negative claim — the route states it does not"]
    #[doc = "have the thing. `'unknown'` states nothing at all. Collapsing the two would"]
    #[doc = "let a missing declaration masquerade as a denial, which is what Requirement"]
    #[doc = "10.4 rules out."]
    exported EmbeddingCapability<T (T) [] []> = Either<Inline<EmbeddingCapabilityBranch1Shape<T>>,
        Either<EmbeddingCapabilityBranch2Shape, EmbeddingCapabilityBranch3Shape>>;
}

literals! {
    #[doc = "Accepted input kinds. v1 declares exactly one."]
    #[doc = ""]
    #[doc = "There is no value here for images, audio or any other modality, so the v1"]
    #[doc = "text-only scope is readable from the type rather than from prose"]
    #[doc = "(Requirements 8.6, 8.8)."]
    exported named EmbeddingInputType {
        Text => "text",
    }
}

record! {
    #[doc = "One embedding model a route can advertise."]
    #[doc = ""]
    #[doc = "Catalog membership is ADVISORY, exactly as it is for generation: an adapter"]
    #[doc = "may accept an id it does not list."]
    exported named data EmbeddingModelInfo {
        #[doc = "Provider route that owns this entry."]
        readonly provider: String => "provider";
        #[doc = "Model id passed to `embed()`/`embedMany()`."]
        readonly id: String => "id";
        #[doc = "Human-readable name for selectors."]
        readonly name: String => "name";
        #[doc = "Optional user-facing distinction from otherwise similar models."]
        readonly description: String => "description", "Option::is_none";
        #[doc = "Accepted input kinds; v1 has only {@link EmbeddingInputType}."]
        readonly input_types: EmbeddingCapability<ReadonlyArray<EmbeddingInputType>> => "inputTypes";
        #[doc = "Output shape; v1 has only `'dense-float32'`, one dense vector per item."]
        readonly representation: EmbeddingCapability<EmbeddingRepresentation> => "representation";
        #[doc = "Selectable vector widths."]
        readonly dimensions: EmbeddingCapability<ReadonlyArray<f64>> => "dimensions";
        #[doc = "Width used when the caller requests none."]
        readonly default_dimensions: EmbeddingCapability<f64> => "defaultDimensions";
        #[doc = "Per-input token ceiling. Only a `supported` value may reject an input."]
        readonly max_input_tokens: EmbeddingCapability<f64> => "maxInputTokens";
        #[doc = "Items accepted in one physical batch."]
        readonly max_batch_items: EmbeddingCapability<f64> => "maxBatchItems";
        #[doc = "Estimated tokens accepted in one physical batch."]
        readonly max_batch_tokens: EmbeddingCapability<f64> => "maxBatchTokens";
        #[doc = "Payload bytes accepted in one physical batch."]
        readonly max_batch_bytes: EmbeddingCapability<f64> => "maxBatchBytes";
        #[doc = "How the route expresses purpose on the wire."]
        readonly purpose_handling: EmbeddingCapability<EmbeddingPurposeHandling> => "purposeHandling";
        #[doc = "Whether vectors arrive normalized. Never inferred from dimension count."]
        readonly normalization: EmbeddingCapability<EmbeddingNormalization> => "normalization";
        #[doc = "The provider's own declaration about the embedding space."]
        readonly compatibility_identity: EmbeddingCapability<String> => "compatibilityIdentity";
    }
}

record! {
    #[doc = "Exact-route embedding metadata, resolved by the adapter that owns the route."]
    exported named data ResolvedEmbeddingModelInfo extends [EmbeddingModelInfo] flatten [base: EmbeddingModelInfo] {
        #[doc = "Provider-declared model revision, when the route exposes one."]
        readonly model_revision: String => "modelRevision", "Option::is_none";
    }
}

publish_schema! {
    emit {
        comment("`Embedding_Catalog`: embedding-specific model metadata, kept entirely separate",
            "from {@link ResolvedModelInfo}.", "",
            "Generation metadata and embedding metadata answer different questions, so this",
            "module adds NO field to the generation catalog. Every capability that is not",
            "declared explicitly is `unknown`, and `unknown` is never a reason to reject a",
            "request: an id outside the catalog stays usable and the provider decides",
            "(Requirements 10.1, 10.3, 10.4, 10.5).", "", "@module ai-agent-sdk/core/embedding/catalog");
        link(type_only [[EmbeddingNormalization], [EmbeddingRepresentation]] from "./profile.ts");
        link(type_only [[EmbeddingPurposeHandling]] from "./purpose.ts");
        item(EmbeddingCapability<Parameter<symbols::T>>);
        item(EmbeddingInputType);
        item(EmbeddingModelInfo);
        item(ResolvedEmbeddingModelInfo);
    }
}
