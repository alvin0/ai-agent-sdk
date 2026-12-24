//! provider-codex part two: the standalone runner, credential predicates, the model
//! catalog, the image tool, store effects, response-media, browser OAuth and usage parsing.

use super::super::{
    Binding::{Type, Value},
    DefaultValue, Module, Parameter, Signature, applied, link, named,
};
use super::antigravity_shape::InertObject;
use super::codex_surface::{comment, flow, generic_t, hook_factory, verbatim};
use super::copilot_calls::{optional, promise};
use crate::render::Type as Ty;

pub(super) fn standalone(module: &mut Module) {
    link(module, false, &[Value("getCodexTokens")], "./oauth.ts");
    link(
        module,
        false,
        &[Value("policy"), Value("requireCodexRuntime"), Value("task")],
        "./common/runtime.ts",
    );
    verbatim(
        module,
        r##"interface Options {
  url: string
  body?: string
  headers: { originator?: string }
  auth: Parameters<typeof getCodexTokens>
  fetch: typeof fetch
  timeoutMs: number
  maxBytes: number
  maxChunks: number
  signal?: AbortSignal
}"##,
    );
    verbatim(
        module,
        r##"type EndpointError = new (message: string, code: string, status?: number, options?: ErrorOptions) => Error"##,
    );
    hook_factory(module, &["policy", "task", "getCodexTokens"]);
    verbatim(
        module,
        "type Limits = { timeoutMs: number; maxBytes: number; maxChunks: number }",
    );
    let options = Ty::Object(vec![
        super::super::field("timeoutMs", named("number"), true, false, &[]),
        super::super::field("maxBytes", named("number"), true, false, &[]),
    ]);
    flow(
        module,
        ("standaloneLimits", &[]),
        Signature::new(
            vec![
                Parameter::required("image", named("boolean")),
                Parameter::required("options", options),
            ],
            named("Limits"),
        ),
        "standaloneLimits",
        false,
    );
    let decode = Ty::Callback(
        vec![crate::render::Argument {
            rest: false,
            name: "body",
            optional: false,
            ty: applied("Record", vec![named("string"), named("unknown")]),
        }],
        Box::new(named("T")),
    );
    let mut run = Signature::new(
        vec![
            Parameter::required("options", named("Options")),
            Parameter::required("ErrorClass", named("EndpointError")),
            Parameter::optional("decode", decode),
        ],
        promise(named("T")),
    );
    generic_t(&mut run);
    flow(module, ("runStandalone", &[]), run, "runStandalone", false);
}

pub(super) fn auth(module: &mut Module) {
    comment(
        module,
        &[
            "Universal Codex credential contracts and JWT helpers.",
            "",
            "Storage is injected. Filesystem/path/environment ownership belongs to the",
            "Node auth package, never this Universal provider.",
        ],
        0,
    );
    module.line("");
    link(module, false, &[Value("AgentSdkError")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Value("defineCredentialStore")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[Value("codexGlue"), Value("policy"), Value("requireCodexRuntime")],
        "./common/runtime.ts",
    );
    let stores = [
        Type("CodexAuthFile"),
        Type("CodexAuthStore"),
        Type("CodexCredentialStore"),
        Type("CodexTokens"),
    ];
    link(module, false, &stores, "./common/store-types.ts");
    link(module, true, &stores, "./common/store-types.ts");
    hook_factory(module, &["policy"]);
    for (name, docs, method) in [
        (
            "memoryCodexAuthStore",
            &["An in-memory {@link CodexAuthStore}, for tests."],
            "providerMemoryAuth",
        ),
        (
            "memoryCodexCredentialStore",
            &["In-memory compare-and-swap store for deterministic runtime/tests."],
            "providerMemoryCredentials",
        ),
    ] {
        let store = if method == "providerMemoryAuth" {
            "CodexAuthStore"
        } else {
            "CodexCredentialStore"
        };
        comment(module, docs, 0);
        module.line(&format!("export function {name}(initial?: CodexAuthFile): {store} {{"));
        module.line(&format!("  return codexGlue('{method}', [initial], memoryHooks)"));
        module.line("}");
    }
    verbatim(
        module,
        r##"/** Claims this SDK reads out of a Codex JWT. */
export interface CodexJwtClaims {
  exp?: number
  email?: string
  accountId?: string
  planType?: string
  isFedramp: boolean
}"##,
    );
    flow(
        module,
        (
            "readJwtClaims",
            &[
                "Read the claims this SDK cares about out of a JWT.",
                "",
                "The signature is NOT verified, and does not need to be: this token is being",
                "read to decide which account id to send and whether to refresh, not to grant",
                "anything. The issuer verifies it.",
                "@param jwt - a compact-serialization JWT.",
                "@returns the claims, or `undefined` when the token is unreadable.",
            ],
        ),
        Signature::new(
            vec![Parameter::required("jwt", named("string"))],
            Ty::Union(vec![named("CodexJwtClaims"), named("undefined")]),
        ),
        "jwt",
        false,
    );
    flow(
        module,
        (
            "resolveAccountId",
            &[
                "Resolve the account id to send as `ChatGPT-Account-ID`.",
                "",
                "Prefers the stored value and falls back to the `id_token` claim, because the",
                "stored field is legitimately null for personal accounts.",
                "@param tokens - the stored tokens.",
                "@returns the account id, or `undefined` when neither source has one.",
            ],
        ),
        Signature::new(
            vec![Parameter::required("tokens", named("CodexTokens"))],
            optional("string"),
        ),
        "account",
        false,
    );
    flow(
        module,
        (
            "isFedrampAccount",
            &["Whether this account must be routed through the FedRAMP edge."],
        ),
        Signature::new(
            vec![Parameter::required("tokens", named("CodexTokens"))],
            named("boolean"),
        ),
        "fedramp",
        false,
    );
    comment(
        module,
        &["Refresh this long before the access token actually expires."],
        0,
    );
    module.line("export const ACCESS_TOKEN_REFRESH_WINDOW_MS: number = 300000");
    comment(
        module,
        &["Fallback staleness bound, used only when `exp` cannot be read."],
        0,
    );
    module.line("export const LAST_REFRESH_MAX_AGE_MS: number = 691200000");
    flow(
        module,
        (
            "shouldRefresh",
            &[
                "Whether the access token should be refreshed before the next request.",
                "",
                "Primary signal is the token's own `exp`, with a five-minute margin so a request",
                "cannot expire in flight. The `last_refresh` age is only a fallback for a token",
                "whose `exp` is unreadable — matching how the Codex CLI decides.",
                "@param file - the credential file.",
                "@param now - current time in epoch milliseconds; injectable for tests.",
                "@returns true when a refresh is due.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required("file", named("CodexAuthFile")),
                Parameter::defaulted("now", Ty::Defaulted, DefaultValue::Ref("Date.now()")),
            ],
            named("boolean"),
        ),
        "shouldRefresh",
        false,
    );
    flow(
        module,
        (
            "requireTokens",
            &[
                "Require usable ChatGPT tokens, with a message that says how to get them.",
                "@param file - the credential file, or `undefined` when absent.",
                "@param location - the path checked, named in the diagnostic.",
                "@returns the tokens.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required("file", Ty::Union(vec![named("CodexAuthFile"), named("undefined")])),
                Parameter::required("location", named("string")),
            ],
            named("CodexTokens"),
        ),
        "requireTokens",
        false,
    );
    verbatim(
        module,
        r##"const memoryHooks = {
  runtime: requireCodexRuntime, defineCredentialStore, AgentSdkError, id: 'codex-memory-credentials',
  conflictCode: 'CODEX_CREDENTIAL_REVISION_CONFLICT',
  conflictMessage: 'Codex credential revision changed before commit',
}"##,
    );
}

pub(super) fn catalog(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ModelModality")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[Type("ModelDiscoveryContext"), Type("ProviderCatalogModel")],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(module, false, &[Value("rejectCodexRedirect")], "./common/no-follow.ts");
    link(
        module,
        false,
        &[Value("policy"), Value("requireCodexRuntime"), Value("task")],
        "./common/runtime.ts",
    );
    hook_factory(module, &["policy", "task", "rejectCodexRedirect", "readResponse"]);
    let strings = Ty::Union(vec![named("readonly string[]"), named("undefined")]);
    flow(
        module,
        ("catalogModalities", &[]),
        Signature::new(
            vec![Parameter::required("values", strings)],
            named("readonly ModelModality[]"),
        ),
        "catalogModalities",
        false,
    );
    verbatim(
        module,
        "type CatalogLimits = { maxBytes: number; maxModels: number; maxChunks: number; timeoutMs: number }",
    );
    let fetch = || named("typeof globalThis.fetch");
    flow(
        module,
        ("discoverCodexModels", &[]),
        Signature::new(
            vec![
                Parameter::required("context", named("ModelDiscoveryContext")),
                Parameter::required("clientVersion", named("string")),
                Parameter::required("limits", named("CatalogLimits")),
                Parameter::required("fetchImpl", fetch()),
            ],
            promise(named("readonly ProviderCatalogModel[]")),
        ),
        "discoverModels",
        false,
    );
    verbatim(
        module,
        r##"export interface JsonReadLimits {
  readonly maxBytes: number
  readonly maxChunks: number
  readonly what?: string
}"##,
    );
    let record = || applied("Record", vec![named("string"), named("unknown")]);
    flow(
        module,
        ("readCatalogJson", &[]),
        Signature::new(
            vec![
                Parameter::required("response", named("Response")),
                Parameter::required("limits", named("JsonReadLimits")),
                Parameter::required("signal", named("AbortSignal")),
            ],
            promise(record()),
        ),
        "readCatalogJson",
        false,
    );
    let mut read = Signature::new(
        vec![
            Parameter::required("response", named("Response")),
            Parameter::required("plan", named("object")),
            Parameter::optional("signal", named("AbortSignal")),
        ],
        promise(named("T")),
    );
    generic_t(&mut read);
    flow(
        module,
        (
            "readResponse",
            &["Attach an open Fetch response to the bridge's bounded byte-stream reader."],
        ),
        read,
        "readResponse",
        false,
    );
    flow(
        module,
        ("positiveSafeInteger", &[]),
        Signature::new(
            vec![
                Parameter::required("value", named("number")),
                Parameter::required("field", named("string")),
            ],
            named("number"),
        ),
        "positiveInteger",
        false,
    );
}

pub(super) fn image_tool(module: &mut Module) {
    link(
        module,
        false,
        &[Value("defineTool"), Value("ToolError")],
        "@alvin0/ai-agent-sdk-core/tools",
    );
    link(module, false, &[Value("generateCodexImage")], "./image.ts");
    link(module, false, &[Value("CodexImageError")], "./image-response.ts");
    link(module, false, &[Value("CodexRefreshError")], "./common/oauth-errors.ts");
    link(module, false, &[Type("CodexImageOptions")], "./image-types.ts");
    link(module, false, &[Value("requireCodexRuntime")], "./common/runtime.ts");
    module.line("interface ImageArgs { prompt: string }");
    hook_factory(
        module,
        &[
            "generateCodexImage",
            "ToolError",
            "CodexImageError",
            "CodexRefreshError",
        ],
    );
    comment(
        module,
        &["Opt-in host tool. Configure the image model and credentials outside model-controlled arguments."],
        0,
    );
    module.line("export function codexImageTool(options: CodexImageOptions) {");
    module.line("  const config = requireCodexRuntime().glue('codexSurface', ['imageTool', [options]], hooks())");
    module.line("  return defineTool<ImageArgs>(config as Parameters<typeof defineTool<ImageArgs>>[0])");
    module.line("}");
}

pub(super) fn oauth_store(module: &mut Module) {
    link(
        module,
        false,
        &[Type("CredentialOperationOptions"), Type("SdkLogger")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(module, false, &[Type("CodexAuthFile")], "./auth.ts");
    link(
        module,
        false,
        &[Type("CapturedCodexStore")],
        "./common/store-capture.ts",
    );
    link(module, false, &[Type("CodexStoreSnapshot")], "./oauth-types.ts");
    link(
        module,
        false,
        &[Value("effect"), Value("requireCodexRuntime")],
        "./common/runtime.ts",
    );
    verbatim(
        module,
        r##"export const NEVER_ABORTED_SIGNAL: AbortSignal = new AbortController().signal"##,
    );
    InertObject {
        name: "NULL_LOGGER",
        ty: named("SdkLogger"),
        reflexive: "child",
        methods: &["trace", "debug", "info", "warn", "error", "fatal"],
    }
    .emit(module);
    hook_factory(module, &["NEVER_ABORTED_SIGNAL", "NULL_LOGGER", "effect"]);
    let operation = || named("CredentialOperationOptions");
    let captured = || Parameter::required("captured", named("CapturedCodexStore"));
    flow(
        module,
        ("credentialOperation", &[]),
        Signature::new(
            vec![Parameter::required(
                "signal",
                Ty::Union(vec![named("AbortSignal"), named("undefined")]),
            )],
            operation(),
        ),
        "credentialOperation",
        false,
    );
    flow(
        module,
        ("readStore", &[]),
        Signature::new(
            vec![captured(), Parameter::required("operation", operation())],
            promise(named("CodexStoreSnapshot")),
        ),
        "readStore",
        false,
    );
    let nullable = Ty::Union(vec![named("string"), named("null")]);
    flow(
        module,
        ("commitStore", &[]),
        Signature::new(
            vec![
                captured(),
                Parameter::required("file", named("CodexAuthFile")),
                Parameter::required("expectedRevision", nullable),
                Parameter::required("operation", operation()),
            ],
            promise(named("void")),
        ),
        "commitStore",
        false,
    );
    flow(
        module,
        ("storeLabel", &[]),
        Signature::new(vec![captured()], named("string")),
        "storeLabel",
        false,
    );
}

pub(super) fn response_media(module: &mut Module) {
    link(
        module,
        false,
        &[Value("policy"), Value("requireCodexRuntime")],
        "./runtime.ts",
    );
    verbatim(
        module,
        r##"export interface CodexResponseMediaFetchOptions {
  readonly baseUrl: string
  readonly officialBaseUrl: string
  readonly fetch?: typeof globalThis.fetch
}"##,
    );
    hook_factory(module, &["policy"]);
    flow(
        module,
        (
            "codexResponseMediaFetch",
            &[
                "Contain the official ChatGPT Codex endpoint's missing SSE media-type header.",
                "Generic HTTP providers and custom Codex gateways remain strict.",
            ],
        ),
        Signature::new(
            vec![Parameter::required("options", named("CodexResponseMediaFetchOptions"))],
            named("typeof globalThis.fetch"),
        ),
        "mediaFetch",
        false,
    );
}

pub(super) fn oauth_browser(module: &mut Module) {
    link(
        module,
        false,
        &[Value("policy"), Value("requireCodexRuntime"), Value("task")],
        "./common/runtime.ts",
    );
    link(
        module,
        false,
        &[Value("clientIdOf"), Value("issuerOf")],
        "./oauth-http.ts",
    );
    link(module, false, &[Type("CodexOAuthOptions")], "./oauth-types.ts");
    hook_factory(module, &["policy", "task", "issuerOf", "clientIdOf"]);
    verbatim(
        module,
        r##"/**
 * Port of the loopback callback the Codex OAuth client accepts. The client only
 * allows registered redirect URIs, so a browser login listens here.
 */
export const CODEX_BROWSER_CALLBACK_PORT = 1455"##,
    );
    verbatim(
        module,
        r##"/** Path of the loopback callback. */
export const CODEX_BROWSER_CALLBACK_PATH = '/auth/callback'"##,
    );
    verbatim(
        module,
        r##"/** Settings for starting a browser (authorization-code + PKCE) login. */
export interface CodexBrowserAuthorizationOptions extends CodexOAuthOptions {
  /**
   * Where the browser returns after sign-in. Defaults to
   * `http://localhost:1455/auth/callback`; the OAuth client rejects unregistered URIs.
   */
  readonly redirectUri?: string
  /** Restrict sign-in to one ChatGPT workspace (account) id. */
  readonly workspaceId?: string
}"##,
    );
    verbatim(
        module,
        r##"/**
 * A pending browser login: open `url`, then hand the callback back to
 * {@link completeBrowserLogin} together with this object. `state` and
 * `codeVerifier` are secrets for this one login; keep them server-side.
 */
export interface CodexBrowserAuthorization {
  /** Authorization URL to open in the user's browser. */
  readonly url: string
  /** Redirect URI the authorization was issued for; the token exchange repeats it. */
  readonly redirectUri: string
  /** Anti-forgery value the callback must echo. */
  readonly state: string
  /** PKCE verifier whose S256 challenge is in `url`. */
  readonly codeVerifier: string
}"##,
    );
    verbatim(
        module,
        r##"/** The callback query the browser delivers, or its parsed parameters. */
export type CodexBrowserCallback = string | URL | URLSearchParams"##,
    );
    let options = Parameter::defaulted(
        "options",
        named("CodexBrowserAuthorizationOptions"),
        DefaultValue::EmptyObject,
    );
    flow(
        module,
        (
            "createBrowserAuthorization",
            &[
                "Start a browser login: a PKCE verifier, an anti-forgery `state`, and the",
                "authorization URL. Unlike device-code login it needs no device authorization",
                "enabled on the account, but the browser must be able to reach the redirect",
                "URI (normally a loopback listener on the same machine).",
            ],
        ),
        Signature::new(vec![options], promise(named("CodexBrowserAuthorization"))),
        "browserAuthorization",
        false,
    );
    flow(
        module,
        (
            "authorizationCodeFrom",
            &[
                "Check a callback against its authorization and return the authorization code.",
                "Throws `CODEX_AUTH_STATE_MISMATCH` for a callback this login did not issue,",
                "and `CODEX_AUTH_FAILED` when the issuer reports an error or sends no code.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required("authorization", named("CodexBrowserAuthorization")),
                Parameter::required("callback", named("CodexBrowserCallback")),
            ],
            named("string"),
        ),
        "browserCode",
        false,
    );
}

pub(super) fn usage_parse(module: &mut Module) {
    link(module, false, &[Type("CodexUsage")], "./usage-types.ts");
    link(
        module,
        false,
        &[Value("policy"), Value("requireCodexRuntime")],
        "./common/runtime.ts",
    );
    hook_factory(module, &["policy"]);
    let observed = || Parameter::defaulted("observedAt", Ty::Defaulted, DefaultValue::Ref("new Date()"));
    flow(
        module,
        (
            "parseCodexUsageBody",
            &["Normalize a usage-endpoint body; personal identifiers in it are dropped."],
        ),
        Signature::new(
            vec![Parameter::required("body", named("unknown")), observed()],
            named("CodexUsage"),
        ),
        "usageBody",
        false,
    );
    verbatim(
        module,
        r##"type HeaderSource = Headers | Readonly<Record<string, string | undefined>>"##,
    );
    flow(
        module,
        (
            "parseCodexUsageHeaders",
            &["Read usage from Fetch Headers or an HTTP response log header record."],
        ),
        Signature::new(
            vec![Parameter::required("headers", named("HeaderSource")), observed()],
            Ty::Union(vec![named("CodexUsage"), named("undefined")]),
        ),
        "usageHeaders",
        false,
    );
}
