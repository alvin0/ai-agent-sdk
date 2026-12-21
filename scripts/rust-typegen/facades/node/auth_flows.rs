use super::shapes::*;
use crate::companions::auth_node::codex;
use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Module, applied, field, link, named,
};
use crate::render::{Type as TsType, literal};

pub(super) fn auth_node_codex(module: &mut Module) {
    module.module_docs(&["Node wrapper over the injected-store Universal Codex provider."]);
    import_alias(
        module,
        false,
        "codexAdapter",
        "universalCodexAdapter",
        "@alvin0/ai-agent-sdk-provider-codex",
    );
    import_alias(
        module,
        false,
        "codexPlugin",
        "universalCodexPlugin",
        "@alvin0/ai-agent-sdk-provider-codex",
    );
    import_alias(
        module,
        true,
        "CodexAdapterOptions",
        "UniversalCodexAdapterOptions",
        "@alvin0/ai-agent-sdk-provider-codex",
    );
    link(
        module,
        false,
        &[Type("ComposableModelProviderPlugin"), Type("ModelProviderPlugin")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[
            Value("CODEX_BASE_URL"),
            Value("CODEX_CLIENT_VERSION"),
            Value("CODEX_ORIGINATOR"),
            Value("codexImageTool"),
            Value("generateCodexImage"),
            Value("getCodexUsage"),
            Type("CodexImageOptions"),
            Type("GenerateCodexImageOptions"),
            Type("CodexUsage"),
            Type("GetCodexUsageOptions"),
            Type("CodexAuthStore"),
            Type("CodexCredentialStore"),
            Type("CodexProviderOptions"),
        ],
        "@alvin0/ai-agent-sdk-provider-codex",
    );
    link(
        module,
        false,
        &[
            Value("codexAccountAuthPath"),
            Value("fileCodexAuthStore"),
            Value("fileCodexCredentialStore"),
        ],
        "./codex-store.ts",
    );
    link(module, false, &[Value("withDefaultNodeFetch")], "./http2/default.ts");
    link(module, false, &[Value("nodeGlue")], "./common/bridge.ts");
    module.link(
        "export",
        &["CODEX_BASE_URL", "CODEX_CLIENT_VERSION", "CODEX_ORIGINATOR"],
        None,
    );
    codex::emit_0(module);
    Forward {
        name: "codexNodeAdapter",
        comments: &["@deprecated Use {@link codexNodeProviderPlugin} for normal runtime composition."],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::defaulted(
                "options",
                named("CodexNodeAdapterOptions"),
                DefaultValue::EmptyObject,
            )],
            result: applied("ReturnType", vec![TsType::Query("universalCodexAdapter")]),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authProviderCreate",
            packet: Packet::Array(vec![
                Argument::Binding("options"),
                Argument::Text("legacy"),
                Argument::Text("adapter"),
            ]),
            hooks: Hooks::Named("legacyHooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    Forward {
        name: "codexNodePlugin",
        comments: &["@deprecated Use {@link codexNodeProviderPlugin}."],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::defaulted(
                "options",
                named("CodexNodePluginOptions"),
                DefaultValue::EmptyObject,
            )],
            result: named("ModelProviderPlugin"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authCodexLegacyPlugin",
            packet: Packet::Array(vec![Argument::Binding("options")]),
            hooks: Hooks::Inline(vec![Capability::Alias("adapter", "codexNodeAdapter")]),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    codex::emit_1(module);
    Forward {
        name: "codexNodeProviderPlugin",
        comments: &[
            "Preferred Node composition plugin backed by revision-safe file credentials by default.",
            "Without a caller `fetch`, requests multiplex over the shared HTTP/2 transport",
            "(unless a proxy is configured in the environment).",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::defaulted(
                "options",
                named("CodexNodeProviderOptions"),
                DefaultValue::EmptyObject,
            )],
            result: TsType::Intersection(vec![
                named("ComposableModelProviderPlugin"),
                TsType::Object(vec![field("family", literal("codex"), true, false, &[])]),
            ]),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authProviderCreate",
            packet: Packet::Array(vec![
                Argument::Binding("options"),
                Argument::Undefined,
                Argument::Text("plugin"),
            ]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    codex::emit_2(module);
    Forward {
        name: "getCodexNodeUsage",
        comments: &[
            "Fetch the remaining Codex usage of the project-local (or named) account.",
            "Reading usage does not consume any. See `getCodexUsage` for the result and errors.",
        ],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::defaulted(
                "options",
                named("CodexNodeUsageOptions"),
                DefaultValue::EmptyObject,
            )],
            result: applied("Promise", vec![named("CodexUsage")]),
        },
        exported: true,
        asynchronous: true,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authProviderCreate",
            packet: Packet::Array(vec![
                Argument::Binding("options"),
                Argument::Text("standalone"),
                Argument::Text("usage"),
            ]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    codex::emit_3(module);
    hooks(
        module,
        "hooks",
        &vec![
            Capability::Binding("withDefaultNodeFetch"),
            Capability::Alias("store", "fileCodexCredentialStore"),
            Capability::Alias("accountPath", "codexAccountAuthPath"),
            Capability::Alias("plugin", "universalCodexPlugin"),
            Capability::Alias("usage", "getCodexUsage"),
            Capability::Alias("tool", "codexImageTool"),
            Capability::Alias("create", "generateCodexImage"),
        ],
    );
    hooks(
        module,
        "legacyHooks",
        &vec![
            Capability::Binding("withDefaultNodeFetch"),
            Capability::Alias("store", "fileCodexAuthStore"),
            Capability::Alias("adapter", "universalCodexAdapter"),
        ],
    );
    Forward {
        name: "generateCodexNodeImage",
        comments: &["Experimental standalone Images request using the connected project account."],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required(
                "options",
                TsType::Intersection(vec![
                    named("CodexNodeImageOptions"),
                    applied(
                        "Pick",
                        vec![
                            named("GenerateCodexImageOptions"),
                            TsType::Union(vec![literal("prompt"), literal("signal")]),
                        ],
                    ),
                ]),
            )],
            result: applied("ReturnType", vec![TsType::Query("generateCodexImage")]),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authCodexImage",
            packet: Packet::Array(vec![Argument::Binding("options"), Argument::Text("standalone")]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    Forward {
        name: "codexNodeImageTool",
        comments: &["Opt-in agent tool using the connected project account. Backend access is not guaranteed."],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("options", named("CodexNodeImageOptions"))],
            result: applied("ReturnType", vec![TsType::Query("codexImageTool")]),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authProviderCreate",
            packet: Packet::Array(vec![
                Argument::Binding("options"),
                Argument::Text("standalone"),
                Argument::Text("tool"),
            ]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    alias(
        module,
        "codexAdapter",
        "codexNodeAdapter",
        &["Compatibility alias for the former `ai-agent-sdk/codex` entry."],
    );
    alias(
        module,
        "codexPlugin",
        "codexNodePlugin",
        &["Compatibility alias for the former `ai-agent-sdk/codex` entry."],
    );
    codex::emit_4(module);
    link(
        module,
        true,
        &[
            Value("ACCESS_TOKEN_REFRESH_WINDOW_MS"),
            Value("CODEX_CLIENT_ID"),
            Value("CodexRefreshError"),
            Value("CodexImageError"),
            Value("CodexUsageError"),
            Value("codexUsageUrl"),
            Value("DEFAULT_CODEX_ISSUER"),
            Value("parseCodexUsageBody"),
            Value("parseCodexUsageHeaders"),
            Value("LAST_REFRESH_MAX_AGE_MS"),
            Value("isFedrampAccount"),
            Value("memoryCodexAuthStore"),
            Value("memoryCodexCredentialStore"),
            Value("readJwtClaims"),
            Value("refreshCodexTokens"),
            Value("getCodexTokens"),
            Type("GetCodexTokensOptions"),
            Value("requestDeviceCode"),
            Value("requireTokens"),
            Value("resolveAccountId"),
            Value("runDeviceCodeLogin"),
            Value("CODEX_BROWSER_CALLBACK_PATH"),
            Value("CODEX_BROWSER_CALLBACK_PORT"),
            Value("createBrowserAuthorization"),
            Value("completeBrowserLogin"),
            Type("CodexBrowserAuthorization"),
            Type("CodexBrowserAuthorizationOptions"),
            Type("CodexBrowserCallback"),
            Value("shouldRefresh"),
            Type("CodexAuthFile"),
            Type("CodexImageOptions"),
            Type("CodexImageResult"),
            Type("GenerateCodexImageOptions"),
            Type("CodexAuthStore"),
            Type("CodexCredentialStore"),
            Type("CodexDeviceCode"),
            Type("CodexJwtClaims"),
            Type("CodexLoginProgress"),
            Type("CodexLoginResult"),
            Type("CodexOAuthOptions"),
            Type("CodexTokens"),
            Type("CodexAdditionalRateLimit"),
            Type("CodexCredits"),
            Type("CodexModelAvailability"),
            Type("CodexRateLimit"),
            Type("CodexUsage"),
            Type("CodexUsageWindow"),
            Type("GetCodexUsageOptions"),
            Type("RefreshFailureKind"),
        ],
        "@alvin0/ai-agent-sdk-provider-codex",
    );
    link(
        module,
        true,
        &[
            Value("runBrowserLogin"),
            Type("CodexBrowserLoginOptions"),
            Type("CodexBrowserLoginProgress"),
        ],
        "./codex-browser.ts",
    );
    link(
        module,
        true,
        &[
            Value("CODEX_AUTH_PATH_ENV"),
            Value("DEFAULT_CODEX_AUTH_PATH"),
            Value("codexAccountAuthPath"),
            Value("fileCodexAuthStore"),
            Value("fileCodexCredentialStore"),
            Value("resolveCodexAuthPath"),
            Type("CodexAuthPathOptions"),
        ],
        "./codex-store.ts",
    );
}
