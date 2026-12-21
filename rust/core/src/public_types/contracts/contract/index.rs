publish_schema! {
    emit {
        binding([type PreparedAdapterCall] "");
        section();
        binding([type CallConfig] ",");
        binding([type CallConfigAdapterDefaults] ",");
        section();
        link(type_export [[GenerateOptions]] from "./generate-options.ts");
        link(type_export [[JsonSchemaOutputFormat], [ModelOutputFormat], [TextOutputFormat]] from "./output-format.ts");
        link(type_export [[ModelContext], [ModelCatalogOptions], [ModelCatalogSnapshot], [ModelCatalogState],
            [ModelInfo], [ModelModality], [ModelModalityMap], [ModelReasoningInfo], [ProviderInfo],
            [ReasoningEffortInfo], [ResolvedModelInfo], [RuntimeDefaults]] from "./model-info.ts");
        section();
        binding([type AlwaysRetryPolicyConfig] ",");
        binding([type BackoffConfig] ",");
        binding([type NormalRetryPolicyConfig] ",");
        binding([type ResolvedAlwaysRetryPolicy] ",");
        binding([type ResolvedNormalRetryPolicy] ",");
        binding([type ResolvedRetryBackoff] ",");
        binding([type ResolvedRetryPolicy] ",");
        binding([type RetryPolicyConfig] ",");
        section();
        binding([type ModelToolSchema] ",");
        binding([type NativeImageGenerationTool] ",");
        binding([type NativeToolName] ",");
        binding([type NativeToolSchema] ",");
        binding([type NativeToolSchemaMap] ",");
        binding([type NativeWebSearchTool] ",");
        binding([type ToolChoice] ",");
        binding([type ToolSchema] ",");
        binding([type WebSearchContentType] ",");
        binding([type WebSearchLocation] ",");
    }
}
