use super::super::{
    Binding::{Type, Value},
    Body, Function, Hook, Module, Parameter, Signature, emit_hooks, hooks, link, named,
};
use super::family::family_type;
use crate::render::Type as Ty;

const CORE: &str = "@alvin0/ai-agent-sdk-core";
const PROVIDER: &str = "@alvin0/ai-agent-sdk-core/provider";
const HTTP: &str = "@alvin0/ai-agent-sdk-provider-http";

pub(super) fn codex_adapter(module: &mut Module) {
    imports(module, true);
    module.module_docs(&["The Responses API behind the ChatGPT-backed Codex endpoint."]);
    link(
        module,
        false,
        &[Value("captureCodexStore")],
        "./common/store-capture.ts",
    );
    link(
        module,
        true,
        &[
            Value("CODEX_BASE_URL"),
            Value("CODEX_ORIGINATOR"),
            Value("CODEX_CLIENT_VERSION"),
        ],
        "./adapter-types.ts",
    );
    let options = [
        Type("CodexAdapterOptions"),
        Type("CodexRevisionedAdapterOptions"),
        Type("CodexPluginOptions"),
        Type("CodexProviderOptions"),
    ];
    link(module, false, &options, "./adapter-types.ts");
    crate::companions::provider_codex::adapter::emit_0(module);
    link(
        module,
        false,
        &[Value("legacyCodexAdapter"), Value("runtimeCodexAdapter")],
        "./adapter-build.ts",
    );
    link(module, false, &[Value("codexGlue")], "./common/runtime.ts");
    hooks(
        module,
        "hooks",
        &[
            "captureCodexStore",
            "legacyCodexAdapter",
            "runtimeCodexAdapter",
            "defineModelProviderPlugin",
        ],
    );
    adapter(
        module,
        "codexAdapter",
        "codexGlue",
        "CodexRevisionedAdapterOptions",
        "CodexAdapterOptions",
    );
    let composable = || family_type("ComposableModelProviderPlugin", "codex");
    Function {
        name: "codexPlugin",
        comments: &[],
        overloads: vec![
            options_signature(named("CodexProviderOptions"), composable()),
            options_signature(named("CodexPluginOptions"), named("ModelProviderPlugin")),
        ],
        signature: options_signature(
            Ty::Union(vec![named("CodexProviderOptions"), named("CodexPluginOptions")]),
            Ty::Union(vec![named("ModelProviderPlugin"), composable()]),
        ),
        body: glue("codexGlue", "codexPlugin"),
    }
    .emit(module);
}

pub(super) fn copilot_adapter(module: &mut Module) {
    module.module_docs(&[
        "The Copilot provider: the Copilot API surface, authenticated with a GitHub user",
        "token this project's own credential store holds.",
        "",
        "## Configured, not subclassed",
        "",
        "`copilotAdapter` is built with `createRuntimeHttpProvider` and extends nothing",
        "(Requirement 7.1). Everything Copilot needs beyond a plain API-key provider —",
        "a two-tier credential, a token exchange with its own cache, two wire protocols",
        "on one route, endpoint-driven discovery — is expressed as DATA:",
        "`auth: { kind: 'dynamic' }` for the credential path, a composite protocol for",
        "the two endpoints, `discoverModels` for the catalog. That is the point of the",
        "exercise: the configuration path is proven by the provider with the most",
        "demanding requirements in this repository, not by the simplest one.",
        "",
        "## Client identity",
        "",
        "`COPILOT_EDITOR_VERSION` and `COPILOT_EDITOR_PLUGIN_VERSION` are two of the",
        "three `Client_Identity_Constants` in this package; the third is",
        "`COPILOT_OAUTH_CLIENT_ID` in `./oauth.ts`. Their defaults make this SDK",
        "identify itself AS AN EDITOR CLIENT on every request to the Copilot surface.",
        "",
        "They are EXPORTED, OVERRIDABLE constants — not hidden values — precisely",
        "because of that: presenting as another client is something the caller should be",
        "able to read off the source and change without forking, so each one is a named",
        "option (`editorHeaders`) with a visible default. Same reason",
        "`CODEX_CLIENT_VERSION` is an exported constant in `provider-codex`. All three",
        "values will also go stale, which is a second reason to keep them where a caller",
        "can reach them.",
        "",
        "Use your own account, and prefer a provider's official first-party surface for",
        "production. The README and the \"Client identity\" section of the docs carry the",
        "full tradeoff.",
        "",
        "@module ai-agent-sdk/providers/copilot/adapter",
    ]);
    imports(module, false);
    link(
        module,
        false,
        &[Value("copilotStoreHooks")],
        "./common/store-capture.ts",
    );
    module.module_docs(&[
        "The Copilot API base (Requirement 2.1).",
        "",
        "Declared in `./common/identity.ts` and re-exported here; that module's note",
        "explains why the value sits in the leaf layer while this module stays the door",
        "a reader opens.",
    ]);
    link(module, true, &[Value("COPILOT_BASE_URL")], "./common/identity.ts");
    module.module_docs(&[
        "Default `Editor-Version`.",
        "",
        "NOT cosmetic: with either editor header missing the endpoint answers HTTP 400",
        "and no request runs at all. This is also where the SDK identifies itself as an",
        "editor client — see the module note for why it is a named option.",
        "",
        "✔ CONFIRMED accepted on a live Copilot account on 2026-09-10 (`sku`",
        "`free_educational_quota`). Sent as the only editor headers, together with",
        "`COPILOT_EDITOR_PLUGIN_VERSION`, on all four live calls, and none answered",
        "HTTP 400: `GET https://api.github.com/copilot_internal/v2/token` → 200,",
        "`GET /models` → 200, a streaming `/chat/completions` on `gpt-4o-mini` → a",
        "complete stream, `POST /embeddings` → 200.",
        "",
        "Confirmed, not permanent: this constant's first failure mode is going stale, so",
        "re-run those four calls when the surface starts answering 400. The procedure is",
        "exactly the one above — an editor header the endpoint rejects and one it never",
        "received both surface as HTTP 400.",
    ]);
    link(module, true, &[Value("COPILOT_EDITOR_VERSION")], "./common/identity.ts");
    module.module_docs(&[
        "Default `Editor-Plugin-Version`.",
        "",
        "Same contract as `COPILOT_EDITOR_VERSION`: mandatory, and part of the client",
        "identity this SDK presents.",
        "",
        "✔ CONFIRMED accepted on a live Copilot account on 2026-09-10, in the same run",
        "that confirmed `COPILOT_EDITOR_VERSION` — both headers travel on every request,",
        "so the one run confirms the pair. See that constant for the four calls and",
        "their statuses.",
    ]);
    link(
        module,
        true,
        &[Value("COPILOT_EDITOR_PLUGIN_VERSION")],
        "./common/identity.ts",
    );
    module.module_docs(&[" Overrides for the two editor headers; each field is independent."]);
    link(module, true, &[Type("CopilotEditorHeaders")], "./common/identity.ts");
    link(
        module,
        true,
        &[
            Value("COPILOT_DEFAULT_DIALECT"),
            Value("toChatCompletionsDialect"),
            Value("toResponsesDialect"),
            Type("CopilotDialect"),
        ],
        "./dual-protocol.ts",
    );
    let options = [
        Value("COPILOT_ROUTE_ID"),
        Value("COPILOT_DISPLAY_NAME"),
        Type("CopilotProviderOptions"),
        Type("CopilotLegacyProviderOptions"),
        Type("CopilotPluginOptions"),
    ];
    link(module, true, &options, "./adapter-types.ts");
    link(module, false, &options, "./adapter-types.ts");
    link(module, false, &[Value("copilotBuildHooks")], "./adapter-build.ts");
    link(
        module,
        false,
        &[Value("copilotPolicy"), Value("requireCopilotRuntime")],
        "./common/runtime.ts",
    );
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("copilotStoreHooks"),
            Hook::Value("copilotBuildHooks"),
            Hook::Value("defineModelProviderPlugin"),
            Hook::Value("copilotPolicy"),
            Hook::Alias("route", "COPILOT_ROUTE_ID"),
            Hook::Alias("displayName", "COPILOT_DISPLAY_NAME"),
        ],
    );
    capture_options(
        module,
        &[
            "authStore",
            "baseUrl",
            "allowInsecureHttp",
            "editorHeaders",
            "endpointOverrides",
            "responsesModelPrefixes",
            "onEndpointDecision",
            "tokenCache",
            "exchangeMarginMs",
            "githubApiBaseUrl",
            "maxCatalogBytes",
            "maxCatalogModels",
            "maxCatalogChunks",
            "catalogTimeoutMs",
            "catalogTtlMs",
            "catalogStaleTtlMs",
            "catalogFailureBackoffMs",
            "dialect",
        ],
        &[
            "editorHeaders",
            "endpointOverrides",
            "responsesModelPrefixes",
            "dialect",
        ],
    );
    super::family_shape::runtime_dispatch(module, "copilotGlue", "requireCopilotRuntime");
    adapter(
        module,
        "copilotAdapter",
        "copilotGlue",
        "CopilotProviderOptions",
        "CopilotLegacyProviderOptions",
    );
    Function {
        name: "copilotPlugin",
        comments: &["The transactional plugin for installing the Copilot provider."],
        overloads: vec![],
        signature: options_signature(
            named("CopilotPluginOptions"),
            family_type("ComposableModelProviderPlugin", "copilot"),
        ),
        body: glue("copilotGlue", "copilotPlugin"),
    }
    .emit(module);
}

fn imports(module: &mut Module, legacy_plugin: bool) {
    if legacy_plugin {
        link(module, false, &[Type("ModelProviderPlugin")], CORE);
    }
    link(
        module,
        false,
        &[
            Value("defineModelProviderPlugin"),
            Type("ComposableModelProviderPlugin"),
        ],
        PROVIDER,
    );
    super::call_shape::inline_type_import(module, "HttpModelAdapter", HTTP);
}

fn options_signature(options: Ty, result: Ty) -> Signature {
    Signature::new(vec![Parameter::required("options", options)], result)
}

fn glue(entry: &'static str, operation: &'static str) -> Body {
    if entry == "copilotGlue" {
        return Body::Snapshot { entry, operation };
    }
    Body::Glue {
        entry,
        operation,
        hooks: "hooks",
    }
}

fn adapter(
    module: &mut Module,
    name: &'static str,
    entry: &'static str,
    revisioned: &'static str,
    legacy: &'static str,
) {
    let signature = |options| options_signature(options, named("HttpModelAdapter"));
    Function {
        name,
        comments: &[],
        overloads: vec![signature(named(revisioned)), signature(named(legacy))],
        signature: signature(Ty::Union(vec![named(revisioned), named(legacy)])),
        body: glue(entry, name),
    }
    .emit(module);
}

// Snapshot the declared option surface. Presence matters for plugin overload
// selection. Do not walk capabilities, whose methods need their own receiver.
pub(in crate::facades) fn capture_options(module: &mut Module, family: &[&str], records: &[&str]) {
    let common = [
        "defaultMaxTokens",
        "defaultContextWindow",
        "streamIdleTimeoutMs",
        "requestTimeoutMs",
        "maxRequestBytes",
        "maxResponseBytes",
        "maxResponseChunks",
        "maxSseEvents",
        "maxSseEventChars",
        "maxErrorBodyBytes",
        "requestLoggerTimeoutMs",
        "retryPolicy",
        "requestLogger",
        "responseLogger",
        "fetch",
        "id",
        "routes",
        "defaultModel",
    ];
    module.line("function captureOptions(source: object) {");
    module.line("  if (source === null || typeof source !== 'object') return source");
    module.line("  const options = source as Record<string, unknown>");
    module.line("  const fields: Record<string, unknown> = {}");
    for field in family.iter().chain(&common) {
        module.line(&format!("  if ('{field}' in options) fields.{field} = options.{field}"));
    }
    let nested = records
        .iter()
        .chain(&["retryPolicy", "routes", "defaultModel", "models"])
        .map(|name| format!("'{name}'"))
        .collect::<Vec<_>>()
        .join(", ");
    module.line(&format!("  for (const key of [{nested}]) {{"));
    module.line("    const value = fields[key]");
    module.line("    if (Array.isArray(value)) fields[key] = value.map((row: unknown) => row && typeof row === 'object' ? { ...row } : row)");
    module.line("    else if (value && typeof value === 'object') fields[key] = { ...value }");
    module.line("  }");
    if !family.contains(&"models") {
        // The Copilot adapter checks presence and reads the catalog separately.
        module.line("  if ('models' in options) Object.defineProperty(fields, 'models', { enumerable: true, get: () => options.models })");
    }
    module.line("  return fields");
    module.line("}");
}
