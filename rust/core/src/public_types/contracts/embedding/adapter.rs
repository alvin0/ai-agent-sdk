//! Core contract schema for `embedding/adapter.ts`.

use crate::public_types::contracts::embedding::catalog::ResolvedEmbeddingModelInfo;
use crate::public_types::contracts::embedding::profile::EmbeddingProfile;
use crate::public_types::contracts::embedding::profile::EmbeddingProfileInput;
use crate::public_types::contracts::embedding::profile::EmbeddingSpaceId;
use crate::public_types::contracts::embedding::request::EmbeddingBatchRequest;
use crate::public_types::contracts::embedding::result::EmbeddingBatchResult;
use crate::public_types::contracts::observation::report::ModelInvocationContext;
use crate::public_types::*;
schema_ref!(host ResolvedEmbeddingBatchLimits => "ResolvedEmbeddingBatchLimits");

record! {
    #[doc = "Call configuration handed to {@link EmbeddingAdapter.prepareEmbeddingCall}."]
    exported named host PrepareEmbeddingOptions extends [EmbeddingProfileInput] flatten [base: EmbeddingProfileInput] {
        #[doc = "Caller overrides on the catalog's declared batch bounds."]
        readonly limits: Partial<ResolvedEmbeddingBatchLimits> => "limits", "Option::is_none";
    }
}

record! {
    #[doc = "One adapter-owned embedding-resolution generation, bound to its dispatch call."]
    #[doc = ""]
    #[doc = "The embedding counterpart of `PreparedAdapterCall`. Metadata, profile,"]
    #[doc = "`spaceId`, and batch limits all come from the SAME capture as"]
    #[doc = "{@link PreparedEmbeddingCall.embedBatch}, so dimensions can never be checked"]
    #[doc = "against one configuration while the request goes out through another."]
    exported named host PreparedEmbeddingCall {
        #[doc = "Exact model metadata from the SAME generation as {@link embedBatch}."]
        readonly model: ResolvedEmbeddingModelInfo => "model";
        #[doc = "The `Embedding_Profile` this generation will actually produce vectors in."]
        readonly profile: EmbeddingProfile => "profile";
        #[doc = "Canonical space identity derived from {@link profile}."]
        readonly space_id: EmbeddingSpaceId => "spaceId";
        #[doc = "From `embedding/limits.ts`, never from `composition/`."]
        readonly limits: ResolvedEmbeddingBatchLimits => "limits";
        #[doc = "Dispatch through that generation, without re-reading dynamic connection facts."]
        method embed_batch: JsFn<(Arg<symbols::Batch, EmbeddingBatchRequest>, OptArg<symbols::Context,
            ModelInvocationContext>,), Promise<EmbeddingBatchResult>> => "embedBatch";
    }
}

publish_schema! {
    emit {
        link(type_only [[ModelInvocationContext]] from "../observation/report.ts");
        link(type_only [[ProviderInfo]] from "../contract/model-info.ts");
        link(type_only [[ResolvedRetryPolicy]] from "../contract/retry-policy.ts");
        link(type_only [[EmbeddingModelInfo], [ResolvedEmbeddingModelInfo]] from "./catalog.ts");
        link(type_only [[ResolvedEmbeddingBatchLimits]] from "./limits.ts");
        link(type_only [[EmbeddingProfile], [EmbeddingProfileInput], [EmbeddingSpaceId]] from "./profile.ts");
        link(type_only [[EmbeddingBatchRequest]] from "./request.ts");
        link(type_only [[EmbeddingBatchResult]] from "./result.ts");
        item(PrepareEmbeddingOptions);
        item(PreparedEmbeddingCall);
    }
}
