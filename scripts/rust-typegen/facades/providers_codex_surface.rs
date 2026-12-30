//! provider-codex facades over the `codexSurface` glue: runtime wrappers, constants,
//! error classes, the redirect guard, usage and image endpoints, and adapter wiring.

#[path = "../../../rust/core/src/provider_codex/login/defaults.rs"]
mod defaults;
use super::super::{
    Binding::{Type, Value},
    DefaultValue, Docs, Module, Parameter, Signature, applied, link, named,
};
use super::antigravity_shape::InertObject;
use super::call_shape::{Arg, Call, Target};
use super::copilot_calls::{generic, optional, promise, refs};
use crate::companions::provider_codex as companion;
use crate::render::{Argument, Type as Ty, docs, quote};

pub(super) const RUNTIME: Target = Target::Runtime {
    accessor: "requireCodexRuntime",
    method: "glue",
};

pub(super) fn hook_factory(module: &mut Module, names: &[&str]) {
    module.line(&format!("const hooks = () => ({{ {} }})", names.join(", ")));
}

pub(super) fn comment(module: &mut Module, comments: Docs, depth: usize) {
    if !comments.is_empty() {
        module.line(docs(comments, depth).trim_end());
    }
}

fn constant(module: &mut Module, comments: Docs, name: &str, value: &str) {
    comment(module, comments, 0);
    module.line(&format!("export const {name} = {}", quote(value)));
}

fn number(module: &mut Module, comments: Docs, name: &str, value: &str) {
    comment(module, comments, 0);
    module.line(&format!("export const {name} = {value}"));
}

pub(super) fn flow(
    module: &mut Module,
    (name, comments): (&'static str, Docs),
    signature: Signature,
    action: &'static str,
    asynchronous: bool,
) {
    let args = refs(&signature);
    let call = Call {
        name,
        docs: comments,
        signature,
        target: RUNTIME,
        args: vec![
            Arg::Text("codexSurface"),
            Arg::Array(vec![Arg::Text(action), Arg::Array(args)]),
            Arg::Ref("hooks()"),
        ],
        cast: true,
        returns: true,
    };
    if asynchronous {
        call.emit_async(module, vec![]);
    } else {
        call.emit(module);
    }
}

/// An `AgentSdkError` subclass carrying an optional HTTP `status`.
fn status_error(module: &mut Module, name: &str, comments: Docs, status: Docs) {
    comment(module, comments, 0);
    module.line(&format!("export class {name} extends AgentSdkError {{"));
    comment(module, status, 1);
    module.line("  readonly status?: number");
    module.line("");
    module.line("  constructor(message: string, code: string, status?: number, options?: ErrorOptions) {");
    module.line("    super(message, code, options)");
    module.line("    if (status !== undefined) this.status = status");
    module.line("  }");
    module.line("}");
}

pub(super) fn adapter_types(module: &mut Module) {
    link(module, false, &[Type("RetryPolicyConfig")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Type("ModelTarget")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[
            Type("ProviderCatalogModel"),
            Type("ProviderRequestLogger"),
            Type("ProviderResponseLogger"),
        ],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(
        module,
        false,
        &[Type("CodexAuthStore"), Type("CodexCredentialStore")],
        "./auth.ts",
    );
    link(module, false, &[Type("CodexOAuthOptions")], "./oauth.ts");
    constant(
        module,
        &["The ChatGPT-backed Codex API base."],
        "CODEX_BASE_URL",
        "https://chatgpt.com/backend-api/codex",
    );
    constant(
        module,
        &["Client identifier this endpoint expects. See the module note."],
        "CODEX_ORIGINATOR",
        "codex_cli_rs",
    );
    constant(
        module,
        &[
            "Client version sent when listing models.",
            "",
            "NOT cosmetic: the model catalog is gated on it, and an older value returns a",
            "shorter list or an empty one. Verified against a live account — `0.45.0` returns",
            "`{\"models\":[]}` while `1.0.0` returns the full set.",
        ],
        "CODEX_CLIENT_VERSION",
        "1.0.0",
    );
    companion::adapter_types::emit_0(module);
}

pub(super) fn oauth_types(module: &mut Module) {
    link(
        module,
        false,
        &[
            Type("CodexAuthFile"),
            Type("CodexAuthStore"),
            Type("CodexCredentialStore"),
        ],
        "./auth.ts",
    );
    companion::oauth_types::emit_0(module);
    let src = &["OpenAI's auth issuer."];
    constant(module, src, "DEFAULT_CODEX_ISSUER", defaults::ISSUER);
    constant(
        module,
        &["The public OAuth client id the Codex CLI uses; not a secret."],
        "CODEX_CLIENT_ID",
        defaults::CLIENT_ID,
    );
    comment(module, &["The device code expires server-side after this long."], 0);
    module.line("export const DEVICE_CODE_MAX_WAIT_MS: number = 900000");
    number(
        module,
        &["Used when the server does not state a polling interval."],
        "DEFAULT_POLL_INTERVAL_SECONDS",
        "5",
    );
    companion::oauth_types::emit_1(module);
}

pub(super) fn image_response(module: &mut Module) {
    link(module, false, &[Value("AgentSdkError")], "@alvin0/ai-agent-sdk-core");
    status_error(
        module,
        "CodexImageError",
        &["No raw backend body, prompt, credential or base64 data is included in errors."],
        &[],
    );
}

pub(super) fn no_follow(module: &mut Module) {
    link(
        module,
        false,
        &[Value("policy"), Value("requireCodexRuntime")],
        "./runtime.ts",
    );
    link(
        module,
        false,
        &[Value("waitForSettlement")],
        "@alvin0/ai-agent-sdk-core",
    );
    hook_factory(module, &["policy", "waitForSettlement"]);
    let operation = Ty::Union(vec![
        crate::render::literal("OAuth"),
        crate::render::literal("model catalog"),
        crate::render::literal("usage"),
        crate::render::literal("Images"),
    ]);
    flow(
        module,
        (
            "rejectCodexRedirect",
            &["Reject every redirect shape exposed by Web fetch before any second request."],
        ),
        Signature::new(
            vec![
                Parameter::required("response", named("Response")),
                Parameter::required("requestedUrl", named("string")),
                Parameter::required("operation", operation),
                Parameter::required("teardownTimeoutMs", named("number")),
            ],
            promise(named("void")),
        ),
        "redirect",
        true,
    );
}

const BUILD_HOOKS: [&str; 2] = [
    "const hooks = { createHttpProvider, createModelContextPolicy, createRuntimeHttpProvider, openAiResponsesProtocol,",
    "  adapterOptions, adapterPlan, legacyAuth, runtimeAuth, discoverCodexModels }",
];

pub(super) fn adapter_build(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("createHttpProvider"),
            Value("createModelContextPolicy"),
            Value("createRuntimeHttpProvider"),
            Type("HttpModelAdapter"),
        ],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(
        module,
        false,
        &[Value("openAiResponsesProtocol")],
        "@alvin0/ai-agent-sdk-protocol-responses",
    );
    link(
        module,
        false,
        &[Value("captureCodexStore")],
        "./common/store-capture.ts",
    );
    link(
        module,
        false,
        &[Type("CodexAdapterOptions"), Type("CodexRevisionedAdapterOptions")],
        "./adapter-types.ts",
    );
    link(
        module,
        false,
        &[Value("adapterOptions"), Value("adapterPlan")],
        "./adapter-options.ts",
    );
    link(
        module,
        false,
        &[Value("legacyAuth"), Value("runtimeAuth")],
        "./adapter-auth.ts",
    );
    link(module, false, &[Value("discoverCodexModels")], "./catalog.ts");
    link(module, false, &[Value("codexGlue")], "./common/runtime.ts");
    for line in BUILD_HOOKS {
        module.line(line);
    }
    for (name, options, revisioned) in [
        ("legacyCodexAdapter", "CodexAdapterOptions", "false"),
        ("runtimeCodexAdapter", "CodexRevisionedAdapterOptions", "true"),
    ] {
        let signature = Signature::new(
            vec![
                Parameter::required("options", named(options)),
                Parameter::defaulted(
                    "captured",
                    Ty::Defaulted,
                    DefaultValue::Ref("captureCodexStore(options.authStore)"),
                ),
            ],
            named("HttpModelAdapter"),
        );
        Call {
            name,
            docs: &[],
            signature,
            target: Target::Function("codexGlue"),
            args: vec![
                Arg::Text("codexBuild"),
                Arg::Array(vec![Arg::Ref("options"), Arg::Ref("captured"), Arg::Ref(revisioned)]),
                Arg::Ref("hooks"),
            ],
            cast: false,
            returns: true,
        }
        .emit(module);
    }
}

pub(super) fn oauth_errors(module: &mut Module) {
    link(module, false, &[Value("AgentSdkError")], "@alvin0/ai-agent-sdk-core");
    link(module, false, &[Type("CodexTokens")], "./store-types.ts");
    link(
        module,
        false,
        &[Value("policy"), Value("requireCodexRuntime")],
        "./runtime.ts",
    );
    hook_factory(module, &["policy"]);
    comment(
        module,
        &["Why a refresh failed, which decides whether re-login is required."],
        0,
    );
    module.line("export type RefreshFailureKind = 'permanent' | 'transient'");
    comment(module, &["A refresh that did not succeed."], 0);
    module.line("export class CodexRefreshError extends AgentSdkError {");
    module.line("  readonly kind: RefreshFailureKind");
    module.line("");
    module.line("  constructor(message: string, kind: RefreshFailureKind, options?: ErrorOptions) {");
    module.line("    super(message, requireCodexRuntime().glue('codexSurface', ['refreshCode', [kind]], hooks()) as string, options)");
    module.line("    this.kind = kind");
    module.line("  }");
    module.line("}");
    let maybe = || optional("string");
    flow(
        module,
        (
            "safeOAuthErrorCode",
            &["Retain protocol classifications without retaining service-authored details."],
        ),
        Signature::new(vec![Parameter::required("value", named("unknown"))], maybe()),
        "oauthCode",
        false,
    );
    flow(
        module,
        ("requireRefreshTokens", &[]),
        Signature::new(
            vec![
                Parameter::required("tokens", named("CodexTokens")),
                Parameter::required("location", named("string")),
            ],
            named("CodexTokens"),
        ),
        "refreshRequire",
        false,
    );
    flow(
        module,
        (
            "refreshErrorCode",
            &["Pull a safe OAuth error code out of either response body shape."],
        ),
        Signature::new(vec![Parameter::required("raw", named("string"))], maybe()),
        "oauthError",
        false,
    );
}

const ACCESS: [&str; 8] = [
    "export function requireCodexRuntime(): Runtime {",
    "  const key = Symbol.for('@alvin0/ai-agent-sdk/provider-http-bridge')",
    "  const bridge = (ModelAdapter as unknown as Record<symbol, Runtime | undefined>)[key]",
    "  if (!bridge?.endpointPolicy || !bridge.endpointTask || typeof bridge.glue !== 'function') {",
    "    throw new ModelError('The provider-codex package requires the core Rust runtime', 'TRANSPORT')",
    "  }",
    "  return bridge",
    "}",
];

pub(super) fn generic_t(signature: &mut Signature) {
    signature.generic = vec![generic("T")];
}

pub(super) fn runtime(module: &mut Module) {
    link(
        module,
        false,
        &[Value("ModelAdapter"), Value("ModelError")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Value("CodexRefreshError")], "./oauth-errors.ts");
    companion::runtime::emit_0(module);
    for line in ACCESS {
        module.line(line);
    }
    // A factory: `./oauth-errors.ts` imports this module back.
    hook_factory(module, &["requireCodexRuntime", "CodexRefreshError"]);
    let mut policy = Signature::new(
        vec![
            Parameter::defaulted("input", named("unknown"), DefaultValue::Ref("null")),
            Parameter::defaulted(
                "effects",
                applied("Record", vec![named("string"), named("Effect")]),
                DefaultValue::EmptyObject,
            ),
            Parameter::optional("custom", named("Rehydrate")),
        ],
        named("T"),
    );
    policy
        .params
        .insert(0, Parameter::required("operation", named("string")));
    generic_t(&mut policy);
    flow(module, ("policy", &[]), policy, "policy", false);
    let mut task = Signature::new(
        vec![
            Parameter::required("operation", named("string")),
            Parameter::required("input", named("object")),
            Parameter::required("host", named("Host")),
            Parameter::optional("signal", named("AbortSignal")),
            Parameter::optional("custom", named("Rehydrate")),
        ],
        promise(named("T")),
    );
    generic_t(&mut task);
    flow(module, ("task", &[]), task, "task", false);
    let callback = Ty::Callback(
        vec![Argument {
            rest: false,
            name: "signal",
            optional: false,
            ty: named("AbortSignal"),
        }],
        Box::new(Ty::Union(vec![named("T"), promise(named("T"))])),
    );
    let mut effect = Signature::new(
        vec![
            Parameter::required("name", named("string")),
            Parameter::required("callback", callback),
            Parameter::optional("signal", named("AbortSignal")),
        ],
        promise(named("T")),
    );
    generic_t(&mut effect);
    flow(
        module,
        (
            "effect",
            &["The callback keeps its original object and thrown-value identity."],
        ),
        effect,
        "effect",
        true,
    );
    module.line("export function codexGlue<T>(method: string, args: unknown[], hooks: object): T {");
    module.line("  return requireCodexRuntime().glue(method, args, hooks) as T");
    module.line("}");
}

fn standalone_links(module: &mut Module) {
    link(
        module,
        false,
        &[Value("policy"), Value("requireCodexRuntime")],
        "./common/runtime.ts",
    );
    link(
        module,
        false,
        &[Value("runStandalone"), Value("standaloneLimits")],
        "./standalone.ts",
    );
}

fn url_builder(module: &mut Module, (name, comments): (&'static str, Docs), action: &'static str, annotated: bool) {
    let ty = if annotated { named("string") } else { Ty::Defaulted };
    flow(
        module,
        (name, comments),
        Signature::new(
            vec![Parameter::defaulted("baseUrl", ty, DefaultValue::Ref("CODEX_BASE_URL"))],
            named("string"),
        ),
        action,
        false,
    );
}

pub(super) fn usage(module: &mut Module) {
    standalone_links(module);
    comment(
        module,
        &[
            "Read the account's remaining Codex usage without spending any of it.",
            "",
            "The ChatGPT backend serves the same usage endpoint the Codex CLI reads for its",
            "`/status` view. It reports usage as a percentage of rolling plan windows (five",
            "hours and one week on current plans), plus credits and per-model availability.",
            "",
            "@module ai-agent-sdk/providers/codex/usage",
        ],
        0,
    );
    module.line("");
    link(module, false, &[Value("AgentSdkError")], "@alvin0/ai-agent-sdk-core");
    link(module, false, &[Value("CODEX_BASE_URL")], "./adapter-types.ts");
    link(module, false, &[Value("parseCodexUsageBody")], "./usage-parse.ts");
    link(
        module,
        false,
        &[Type("CodexUsage"), Type("GetCodexUsageOptions")],
        "./usage-types.ts",
    );
    hook_factory(
        module,
        &[
            "policy",
            "runStandalone",
            "standaloneLimits",
            "codexUsageUrl",
            "CodexUsageError",
            "parseCodexUsageBody",
        ],
    );
    status_error(
        module,
        "CodexUsageError",
        &[
            "The usage request failed. Route on `code`:",
            "`CODEX_USAGE_UNAUTHORIZED` (HTTP 401/403 — sign in again), `CODEX_USAGE_HTTP`",
            "(another error status), `CODEX_USAGE_TIMEOUT`, `CODEX_USAGE_NETWORK`,",
            "`CODEX_USAGE_REDIRECT`, `CODEX_USAGE_TOO_LARGE` or `CODEX_USAGE_MALFORMED`.",
        ],
        &["HTTP status, when the endpoint answered."],
    );
    url_builder(
        module,
        (
            "codexUsageUrl",
            &[
                "The usage endpoint for a Codex API base, mapped as the Codex CLI does.",
                "",
                "A ChatGPT backend base (`…/backend-api/codex`, the default, or a bare",
                "`https://chatgpt.com`) maps to `…/backend-api/wham/usage`; any other base maps",
                "to `<base>/api/codex/usage`.",
            ],
        ),
        "usageUrl",
        true,
    );
    flow(
        module,
        (
            "getCodexUsage",
            &[
                "Fetch the account's current Codex usage: remaining share of each plan window,",
                "when each resets, credits, and which models are available.",
                "",
                "Reading usage does not consume any. Tokens are refreshed when due, exactly as a",
                "model request would. Personal identifiers in the response are not returned.",
                "",
                "@throws {CodexUsageError} for any failure of the usage request itself; see its `code`s.",
                "@throws the credential store's error when no tokens are stored, or `CodexRefreshError`",
                "  when due tokens cannot be refreshed. Caller cancellation rethrows the signal's reason.",
            ],
        ),
        Signature::new(
            vec![Parameter::required("options", named("GetCodexUsageOptions"))],
            promise(named("CodexUsage")),
        ),
        "usage",
        true,
    );
}

pub(super) fn image(module: &mut Module) {
    standalone_links(module);
    link(module, false, &[Value("CODEX_BASE_URL")], "./adapter-types.ts");
    link(module, false, &[Value("CodexImageError")], "./image-response.ts");
    link(
        module,
        false,
        &[Type("CodexImageResult"), Type("GenerateCodexImageOptions")],
        "./image-types.ts",
    );
    link(module, true, &[Value("CodexImageError")], "./image-response.ts");
    hook_factory(
        module,
        &[
            "policy",
            "runStandalone",
            "standaloneLimits",
            "codexImageUrl",
            "CodexImageError",
        ],
    );
    url_builder(
        module,
        (
            "codexImageUrl",
            &["Same relative route used by Codex's standalone Images client."],
        ),
        "imageUrl",
        false,
    );
    flow(
        module,
        (
            "generateCodexImage",
            &[
                "Experimental: reuse Codex OAuth for a standalone Images request. Backend access",
                "is independent of Responses and may return 403. No automatic retry or fallback.",
                "Credentials refresh through the same store and CAS flow as chat requests.",
            ],
        ),
        Signature::new(
            vec![Parameter::required("options", named("GenerateCodexImageOptions"))],
            promise(named("CodexImageResult")),
        ),
        "image",
        true,
    );
}

const AUTH_HOOKS: [&str; 2] = [
    "const hooks = { NULL_LOGGER, observeCredentialOperation, requireTokens, shouldRefresh, refreshCodexTokens,",
    "  refreshCodexTokensWithOperation, policy }",
];

pub(super) fn adapter_auth(module: &mut Module) {
    module.import("import", &["type SdkLogger"], "@alvin0/ai-agent-sdk-core/provider");
    link(
        module,
        false,
        &[Value("observeCredentialOperation")],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(
        module,
        false,
        &[
            Value("requireTokens"),
            Value("shouldRefresh"),
            Type("CodexAuthStore"),
            Type("CodexCredentialStore"),
        ],
        "./auth.ts",
    );
    link(
        module,
        false,
        &[Value("refreshCodexTokens"), Value("refreshCodexTokensWithOperation")],
        "./oauth.ts",
    );
    link(
        module,
        false,
        &[Value("codexGlue"), Value("policy")],
        "./common/runtime.ts",
    );
    link(
        module,
        false,
        &[Type("CodexAdapterOptions"), Type("CodexRevisionedAdapterOptions")],
        "./adapter-types.ts",
    );
    link(
        module,
        false,
        &[Type("ModelInvocationContext")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    module.line(
        "interface RuntimeAuthContext { provider: string; signal: AbortSignal; context?: ModelInvocationContext }",
    );
    InertObject {
        name: "NULL_LOGGER",
        ty: named("SdkLogger"),
        reflexive: "child",
        methods: &["trace", "debug", "info", "warn", "error", "fatal"],
    }
    .emit(module);
    for line in AUTH_HOOKS {
        module.line(line);
    }
    let resolved = || promise(applied("Record", vec![named("string"), named("string")]));
    let legacy = Ty::Callback(
        vec![
            Argument {
                rest: false,
                name: "_signal",
                optional: true,
                ty: named("AbortSignal"),
            },
            Argument {
                rest: false,
                name: "context",
                optional: true,
                ty: named("ModelInvocationContext"),
            },
        ],
        Box::new(resolved()),
    );
    let runtime = Ty::Callback(
        vec![Argument {
            rest: false,
            name: "input",
            optional: false,
            ty: named("RuntimeAuthContext"),
        }],
        Box::new(resolved()),
    );
    for (name, store, operation, resolve) in [
        ("legacyAuth", "CodexAuthStore", "codexLegacyAuth", legacy),
        ("runtimeAuth", "CodexCredentialStore", "codexRuntimeAuth", runtime),
    ] {
        let result = Ty::Object(vec![
            super::super::field("kind", crate::render::literal("dynamic"), false, false, &[]),
            super::super::field("resolve", resolve, false, false, &[]),
        ]);
        let signature = Signature::new(
            vec![
                Parameter::required(
                    "options",
                    Ty::Union(vec![
                        named("CodexAdapterOptions"),
                        named("CodexRevisionedAdapterOptions"),
                    ]),
                ),
                Parameter::required("store", named(store)),
                Parameter::required("promptCacheKey", named("string")),
            ],
            result,
        );
        let args = refs(&signature);
        Call {
            name,
            docs: &[],
            signature,
            target: Target::Function("codexGlue"),
            args: vec![Arg::Text(operation), Arg::Array(args), Arg::Ref("hooks")],
            cast: false,
            returns: true,
        }
        .emit(module);
    }
}

/// Emits declarations kept as written: private interfaces and public data shapes.
pub(super) fn verbatim(module: &mut Module, text: &str) {
    for line in text.lines() {
        module.line(line);
    }
}

/// `export const NAME: string = '...'`, the text read from a Rust constant.
pub(super) fn text_constant(module: &mut Module, comments: Docs, name: &str, value: &str) {
    comment(module, comments, 0);
    module.line(&format!("export const {name}: string = {}", quote(value)));
}

/// A name-to-code object read from a Rust table; `frozen` wraps it in `Object.freeze`, `narrow` adds `as const`.
pub(super) fn code_table(module: &mut Module, name: &str, rows: &[(&str, u32)], frozen: bool, narrow: bool) {
    module.line(&format!(
        "export const {name} = {}{{",
        if frozen { "Object.freeze(" } else { "" }
    ));
    for (key, code) in rows {
        module.line(&format!("  {key}: {code},"));
    }
    let narrow = if narrow { " as const" } else { "" };
    module.line(&format!("}}{narrow}{}", if frozen { ")" } else { "" }));
}
