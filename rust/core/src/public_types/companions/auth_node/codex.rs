use super::super::super::*;
use super::super::provider_codex::adapter_types::CodexProviderOptions;
use super::super::provider_codex::common_store_types::CodexAuthStore;
use super::super::provider_codex::common_store_types::CodexCredentialStore;
use super::super::provider_codex::image_types::CodexImageOptions;
use super::super::provider_codex::usage_types::GetCodexUsageOptions;

rename_ref! { UniversalCodexAdapterOptions = super::super::provider_codex::adapter_types::CodexAdapterOptions; }

literals! {
    internal inline CodexNodeAdapterOptionsBase1Argument2 {
        AuthStore => "authStore",
    }
}

record! {
    exported named host CodexNodeAdapterOptions
        extends [Omit<UniversalCodexAdapterOptions, CodexNodeAdapterOptionsBase1Argument2>]
        flatten [base: Omit<UniversalCodexAdapterOptions, CodexNodeAdapterOptionsBase1Argument2>] {
        #[doc = "Omit only in the Node compatibility wrapper to use the project-local file store."]
        readonly auth_store: CodexAuthStore => "authStore", "Option::is_none";
    }
}

record! {
    exported named host CodexNodePluginOptions
        extends [CodexNodeAdapterOptions]
        flatten [base: CodexNodeAdapterOptions] {
        readonly routes: ReadonlyArray<String> => "routes", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        CodexNodeAdapterOptions,
        CodexNodePluginOptions,
    ]
}

literals! {
    internal inline CodexNodeProviderOptionsBase1Argument2 {
        AuthStore => "authStore",
    }
}

record! {
    exported named host CodexNodeProviderOptions
        extends [Omit<CodexProviderOptions, CodexNodeProviderOptionsBase1Argument2>]
        flatten [base: Omit<CodexProviderOptions, CodexNodeProviderOptionsBase1Argument2>] {
        readonly auth_store: CodexCredentialStore => "authStore", "Option::is_none";
        #[doc = "Use the named account's project-local credentials"]
        #[doc = "(`.providers/.codex/accounts/<name>.json`, from `--account <name>` at login)"]
        #[doc = "instead of the default file. Ignored when `authStore` is given."]
        readonly account: String => "account", "Option::is_none";
    }
}

publish! {
    emit_1
    imports []
    items [
        CodexNodeProviderOptions,
    ]
}

literals! {
    internal inline CodexNodeUsageOptionsBase1Argument2 {
        AuthStore => "authStore",
    }
}

literals! {
    internal inline CodexNodeUsageOptionsAuthStoreKey {
        AuthStore => "authStore",
    }
}

record! {
    exported named host CodexNodeUsageOptions
        extends [Omit<GetCodexUsageOptions, CodexNodeUsageOptionsBase1Argument2>]
        flatten [base: Omit<GetCodexUsageOptions, CodexNodeUsageOptionsBase1Argument2>] {
        #[doc = "Defaults to the project-local file credentials."]
        readonly auth_store:
            Index<GetCodexUsageOptions, CodexNodeUsageOptionsAuthStoreKey> => "authStore", "Option::is_none";
        #[doc = "Read the named account's credentials (`.providers/.codex/accounts/<name>.json`)"]
        #[doc = "instead of the default file. Ignored when `authStore` is given."]
        readonly account: String => "account", "Option::is_none";
    }
}

publish! {
    emit_2
    imports []
    items [
        CodexNodeUsageOptions,
    ]
}

literals! {
    internal inline CodexNodeImageOptionsBase1Argument2 {
        AuthStore => "authStore",
    }
}

literals! {
    internal inline CodexNodeImageOptionsAuthStoreKey {
        AuthStore => "authStore",
    }
}

record! {
    exported named host CodexNodeImageOptions
        extends [Omit<CodexImageOptions, CodexNodeImageOptionsBase1Argument2>]
        flatten [base: Omit<CodexImageOptions, CodexNodeImageOptionsBase1Argument2>] {
        #[doc = "Defaults to the project-local credentials, including revision-safe refresh."]
        readonly auth_store:
            Index<CodexImageOptions, CodexNodeImageOptionsAuthStoreKey> => "authStore", "Option::is_none";
        #[doc = "Named login account; ignored when authStore is supplied."]
        readonly account: String => "account", "Option::is_none";
    }
}

publish! {
    emit_3
    imports []
    items [
        CodexNodeImageOptions,
    ]
}

alias! {
    exported CodexAdapterOptions = CodexNodeAdapterOptions;
}

alias! {
    exported CodexPluginOptions = CodexNodePluginOptions;
}

publish! {
    emit_4
    imports []
    items [
        CodexAdapterOptions,
        CodexPluginOptions,
    ]
}

publish_exports! {
    emit_5 bindings [
        [type GetCodexTokensOptions],
    ]
}

publish_exports! {
    emit_6 bindings [
        [type CodexBrowserAuthorization],
        [type CodexBrowserAuthorizationOptions],
        [type CodexBrowserCallback],
    ]
}

publish_exports! {
    emit_7 bindings [
        [type CodexAuthFile],
        [type CodexImageOptions],
        [type CodexImageResult],
        [type GenerateCodexImageOptions],
        [type CodexAuthStore],
        [type CodexCredentialStore],
        [type CodexDeviceCode],
        [type CodexJwtClaims],
        [type CodexLoginProgress],
        [type CodexLoginResult],
        [type CodexOAuthOptions],
        [type CodexTokens],
        [type CodexAdditionalRateLimit],
        [type CodexCredits],
        [type CodexModelAvailability],
        [type CodexRateLimit],
        [type CodexUsage],
        [type CodexUsageWindow],
        [type GetCodexUsageOptions],
        [type RefreshFailureKind],
    ]
}

publish_exports! {
    emit_8 bindings [
        [type CodexBrowserLoginOptions],
        [type CodexBrowserLoginProgress],
    ]
}

publish_exports! {
    emit_9 bindings [
        [type CodexAuthPathOptions],
    ]
}
