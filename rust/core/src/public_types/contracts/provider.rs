publish_schema! {
    emit {
        binding([type FailoverProviderMember] ",");
        binding([type FailoverProviderOptions] ",");
        section();
        link(type_export [[CredentialCommitInput], [CredentialCommitResult], [CredentialInput],
            [CredentialOperationOptions], [CredentialRecord], [CredentialSource], [CredentialStore],
            [CredentialStoreDefinition]] from "./composition/credential/index.ts");
        link(type_export [[ComposableEmbeddingProviderPlugin], [ComposableEmbeddingProviderRegistrar],
            [ComposableRuntimeProviderPlugin], [EmbeddingProviderPluginDefinition],
            [EmbeddingProviderRegistrar]] from "./composition/embedding/plugin-types.ts");
        link(type_export [[ComposableModelProviderPlugin], [ComposableModelProviderRegistrar],
            [ModelProviderPluginDefinition], [ModelTarget]] from "./composition/provider/types.ts");
        link(type_export [[AdapterRegistrationHandle], [EndProviderAttemptInput], [GenerateOptions],
            [ModelInfo], [ModelInvocationContext], [ModelModality], [ModelProviderPlugin],
            [ModelProviderRegistrar], [ModelReasoningInfo], [ModelToolSchema], [NativeImageGenerationTool],
            [NativeToolName], [NativeToolSchema], [NativeToolSchemaMap], [NativeWebSearchTool],
            [PreparedAdapterCall], [ProviderAttemptHandle], [ProviderInfo], [ProviderRequestId],
            [ResolvedModelInfo], [ResolvedRetryPolicy], [RetryPolicyConfig], [SdkLogger],
            [StartProviderAttemptInput], [StreamChunk], [StreamMiddleware], [ToolChoice], [UsageCounters],
            [WebSearchLocation]] from "./index.ts");
    }
}
