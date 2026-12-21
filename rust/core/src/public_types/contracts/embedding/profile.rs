//! Core contract schema for `embedding/profile.ts`.

use crate::public_types::*;

literals! {
    #[doc = "Output representation of a vector. v1 declares exactly one."]
    exported named EmbeddingRepresentation {
        DenseFloat32 => "dense-float32",
    }
}

literals! {
    #[doc = "Whether vectors arrive normalized."]
    #[doc = ""]
    #[doc = "`'unknown'` is a first-class value: a route that has not documented its"]
    #[doc = "normalization must say so rather than have `'none'` assumed for it."]
    exported named EmbeddingNormalization {
        UnitL2 => "unit-l2",
        None => "none",
        Unknown => "unknown",
    }
}

literals! {
    internal inline EmbeddingPostProcessingKindValue {
        L2Renormalize => "l2-renormalize",
    }
}

record! {
    #[doc = "Post-processing is version-managed; it is never an implicit slice or pad."]
    exported named data EmbeddingPostProcessing {
        readonly kind: EmbeddingPostProcessingKindValue => "kind";
        readonly revision: String => "revision";
    }
}

record! {
    #[doc = "Everything about one call configuration that a vector's meaning depends on."]
    exported named data EmbeddingProfile {
        #[doc = "`${route}:${modelId}` — a model identity, NOT a space identity."]
        readonly model_identity: String => "modelIdentity";
        readonly model_revision: String => "modelRevision", "Option::is_none";
        readonly dimensions: f64 => "dimensions";
        readonly representation: EmbeddingRepresentation => "representation";
        readonly normalization: EmbeddingNormalization => "normalization";
        readonly post_processing: EmbeddingPostProcessing => "postProcessing", "Option::is_none";
        #[doc = "Recorded for traceability; excluded from the `Space_Id` derivation (DD-7)."]
        readonly document_recipe_revision: String => "documentRecipeRevision";
        #[doc = "Recorded for traceability; excluded from the `Space_Id` derivation (DD-7)."]
        readonly query_recipe_revision: String => "queryRecipeRevision";
        #[doc = "The provider's declaration about the embedding space. Declared by adapter/route."]
        readonly compatibility_identity: String => "compatibilityIdentity";
        readonly profile_revision: String => "profileRevision";
    }
}

literals! {
    internal inline EmbeddingSpaceIdPart2BrandValue {
        EmbeddingSpaceId => "EmbeddingSpaceId",
    }
}

record! {
    internal inline data EmbeddingSpaceIdPart2Shape {
        readonly brand: EmbeddingSpaceIdPart2BrandValue => "__brand";
    }
}

alias! {
    #[doc = "Canonical identifier of an embedding space."]
    exported EmbeddingSpaceId = Brand<String, symbols::EmbeddingSpaceId> as And<String, EmbeddingSpaceIdPart2Shape>;
}

record! {
    #[doc = "Call configuration a caller supplies on top of resolved catalog metadata."]
    #[doc = ""]
    #[doc = "Every field is optional: an adapter that knows nothing beyond the model id"]
    #[doc = "still gets a usable profile out of {@link defaultEmbeddingProfile}."]
    exported named data EmbeddingProfileInput {
        #[doc = "Requested dimensions; absent means the model default."]
        readonly dimensions: f64 => "dimensions", "Option::is_none";
        #[doc = "Revision of the rule turning a document's content parts into wire input."]
        readonly document_recipe_revision: String => "documentRecipeRevision", "Option::is_none";
        #[doc = "Revision of the rule turning a query's content parts into wire input."]
        readonly query_recipe_revision: String => "queryRecipeRevision", "Option::is_none";
        #[doc = "Bumped when any profile-affecting configuration changes."]
        readonly profile_revision: String => "profileRevision", "Option::is_none";
    }
}

publish_schema! {
    emit {
        comment("`Embedding_Profile` and the derived `Space_Id`.", "",
            "Two vectors with the same dimension count are NOT compatible for that reason",
            "alone. This module owns the one place where compatibility is decided.", "",
            "@module ai-agent-sdk/core/embedding/profile");
        link(type_only [[ResolvedEmbeddingModelInfo]] from "./catalog.ts");
        item(EmbeddingRepresentation);
        item(EmbeddingNormalization);
        item(EmbeddingPostProcessing);
        item(EmbeddingProfile);
        item(EmbeddingSpaceId);
        item(EmbeddingProfileInput);
    }
}
