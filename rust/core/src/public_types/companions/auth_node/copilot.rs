use super::super::super::*;
use super::super::provider_copilot::adapter_types::CopilotProviderOptions;
use super::super::provider_copilot::common_store_types::CopilotCredentialStore;

literals! {
    internal inline CopilotNodeProviderOptionsBase1Argument2 {
        AuthStore => "authStore",
    }
}

record! {
    exported named host CopilotNodeProviderOptions
        extends [Omit<CopilotProviderOptions, CopilotNodeProviderOptionsBase1Argument2>]
        flatten [base: Omit<CopilotProviderOptions, CopilotNodeProviderOptionsBase1Argument2>] {
        #[doc = "Omit to use the project-local file credential store."]
        readonly auth_store: CopilotCredentialStore => "authStore", "Option::is_none";
        #[doc = "Use the named account's project-local credentials"]
        #[doc = "(`.providers/.copilot/accounts/<name>.json`, from `--account <name>` at login)"]
        #[doc = "instead of the default file. Ignored when `authStore` is given."]
        readonly account: String => "account", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        CopilotNodeProviderOptions,
    ]
}

publish_exports! {
    emit_1 bindings [
        [type GetCopilotTokenOptions],
    ]
}

publish_exports! {
    emit_2 bindings [
        [type ChatCompletionsProtocolLike],
        [type CopilotAccountIdentity],
        [type CopilotApiToken],
        [type CopilotAuthFile],
        [type CopilotAuthStore],
        [type CopilotCatalogLimits],
        [type CopilotCatalogOptions],
        [type CopilotCatalogSnapshot],
        [type CopilotCredentialFailure],
        [type CopilotCredentialSnapshot],
        [type CopilotCredentialStore],
        [type CopilotDeviceCode],
        [type CopilotDeviceLoginReason],
        [type CopilotDialect],
        [type CopilotDualProtocolOptions],
        [type CopilotEditorHeaders],
        [type CopilotEmbeddingModel],
        [type CopilotEndpoint],
        [type CopilotEndpointDecision],
        [type CopilotEndpointRouter],
        [type CopilotEndpointRouterOptions],
        [type CopilotErrorCode],
        [type CopilotExchangeOptions],
        [type CopilotGenerationModel],
        [type CopilotGitHubToken],
        [type CopilotLegacyProviderOptions],
        [type CopilotLoginProgress],
        [type CopilotLoginResult],
        [type CopilotOAuthOptions],
        [type CopilotOmitReason],
        [type CopilotOmittedModel],
        [type CopilotPluginOptions],
        [type CopilotProviderOptions],
        [type CopilotSubProtocol],
        [type CopilotTimer],
        [type CopilotTokenCache],
        [type CopilotTokenCacheEntry],
        [type CopilotTokenCacheOptions],
        [type CopilotTokenExchangeFailureKind],
        [type CopilotTokenExpiry],
        [type ResponsesProtocolLike],
    ]
}

publish_exports! {
    emit_3 bindings [
        [type CopilotAuthPathOptions],
    ]
}
