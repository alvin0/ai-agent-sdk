publish_schema! {
    emit {
        binding([type RuntimeEmbeddingProviderRegistrar] ",");
        binding([type RuntimeProviderActivationInput] ",");
        section();
        binding([type EmbeddingFallbackDeclaration] ",");
        binding([type EmbeddingHandleDependencies] ",");
        binding([type EmbeddingHandleOptions] ",");
        binding([type EmbeddingOperationScheduler] ",");
        section();
        binding([type EmbeddingAdapterResolver] ",");
        binding([type EmbeddingOperationAdmission] ",");
        binding([type RuntimeEmbeddingDependencies] ",");
        binding([type RuntimeEmbeddingOptions] ",");
        section();
        binding([type ComposableEmbeddingProviderPlugin] ",");
        binding([type ComposableEmbeddingProviderRegistrar] ",");
        binding([type ComposableRuntimeProviderPlugin] ",");
        binding([type EmbeddingProviderPluginCleanupDefinition] ",");
        binding([type EmbeddingProviderPluginDefinition] ",");
        binding([type EmbeddingProviderRegistrar] ",");
        section();
        binding([type CapturedEmbeddingProvider] ",");
        binding([type EmbeddingIdentityPlan] ",");
        binding([type ProviderPreflightFailure] ",");
        binding([type RuntimeProviderPlan] ",");
        section();
        binding([type EmbeddingRegistration] "");
    }
}
