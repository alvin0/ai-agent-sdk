publish_schema! {
    emit {
        link(type_export [[PrepareEmbeddingOptions], [PreparedEmbeddingCall]] from "./adapter.ts");
        section();
        link(type_export [[EmbeddingCapability], [EmbeddingInputType], [EmbeddingModelInfo],
            [ResolvedEmbeddingModelInfo]] from "./catalog.ts");
        section();
        link(type_export [[EmbeddingErrorCode], [EmbeddingErrorOptions]] from "./errors.ts");
        link(type_export [[EmbedManyInput], [EmbedOneInput], [EmbeddingCacheEntry], [EmbeddingCacheOptions],
            [EmbeddingCacheStore], [EmbeddingModelHandle], [EmbeddingModelOptions]] from "./handle.ts");
        section();
        link(type_export [[ResolvedEmbeddingBatchLimits]] from "./limits.ts");
        section();
        link(type_export [[EmbeddingNormalization], [EmbeddingPostProcessing], [EmbeddingProfile],
            [EmbeddingProfileInput], [EmbeddingRepresentation], [EmbeddingSpaceId]] from "./profile.ts");
        link(type_export [[EmbeddingPurpose], [EmbeddingPurposeHandling]] from "./purpose.ts");
        section();
        link(type_export [[EmbeddingBatchRequest], [EmbeddingContentPart], [EmbeddingItem],
            [EmbeddingTruncation]] from "./request.ts");
        link(type_export [[EmbeddingBatchResult], [EmbeddingManyResult], [EmbeddingResult],
            [EmbeddingVector], [EmbeddingWarning]] from "./result.ts");
        section();
        link(type_export [[EmbeddingCounterKey], [EmbeddingTokenUsage], [EmbeddingUsageReport],
            [EmbeddingUsageStatus], [EmbeddingUsageValidation]] from "./usage.ts");
        section();
        link(type_export [[PreDispatchRequest]] from "./validation.ts");
    }
}
