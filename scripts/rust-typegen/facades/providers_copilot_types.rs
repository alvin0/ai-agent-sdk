//! Copilot constant and type modules: identity, error codes and the four `*-types` leaves.

#[path = "../../../rust/core/src/provider_copilot/selection/defaults.rs"]
mod base;
#[path = "../../../rust/core/src/provider_copilot/device/constants.rs"]
mod defaults;
use super::super::{Docs, Module, export_frozen_strings, field, named, quote};
use super::antigravity_shape::InertObject;
use crate::companions::provider_copilot as companion;
use crate::render::{Declaration, Generic, Item, Syntax, Type as Ty, docs};

/// An import or re-export statement, spelled as the hand-written module spelled it:
/// `import { type X }` still loads its module, `import type { X }` does not.
fn statement(module: &mut Module, head: &str, names: &[&str], path: &str) {
    module.import(head, names, path);
}

enum Constant {
    /// A string literal; the declaration keeps the literal type.
    Text(&'static str),
    /// A number literal; the declaration keeps the literal type.
    Literal(u64),
    /// A computed number; the declaration widens to `number`.
    Number(u64),
}

fn constant(module: &mut Module, comments: Docs, name: &str, value: Constant) {
    if !comments.is_empty() {
        module.line(docs(comments, 0).trim_end());
    }
    module.line(&match value {
        Constant::Text(text) => format!("export const {name} = {}", quote(text)),
        Constant::Literal(number) => format!("export const {name} = {number}"),
        Constant::Number(number) => format!("export const {name}: number = {number}"),
    });
}

fn interface(name: &'static str, comments: Docs, members: Vec<crate::render::Member>) -> Item {
    Item::Interface {
        exported: true,
        name,
        docs: comments,
        generic: Vec::<Generic>::new(),
        bases: vec![],
        members,
    }
}

const ERROR_CODES_DOCS: Docs = &[
    "The Copilot error codes, in the leaf layer so the shared HTTP modules can reach",
    "them.",
    "",
    "The taxonomy BELONGS to `../errors.ts` — that module is the public door, and it",
    "re-exports everything here. The definition lives one layer down for a structural",
    "reason: `common/` is a leaf, and `common/http.ts` needs",
    "`ENDPOINT_ORIGIN_INVALID` and `COPILOT_REDIRECT_REJECTED` to throw. Importing",
    "them from a root module would make `common/` depend on the root while the root",
    "already depends on `common/`, which is the source-ownership cycle the repo's",
    "package-graph check forbids. Duplicating the two strings instead would be worse:",
    "a code that exists in two places is a code that can disagree with itself.",
    "",
    "Read `../errors.ts` for the taxonomy's rationale, including the three situations",
    "that deliberately get an EXISTING SDK code rather than a Copilot one.",
    "",
    "@module ai-agent-sdk/providers/copilot/error-codes",
];

const ERROR_CODES: [(&str, &str, &str); 14] = [
    (
        "CREDENTIAL_REJECTED",
        "COPILOT_CREDENTIAL_REJECTED",
        "The token-exchange surface rejected the credential: a PAT, or a non-allowlisted OAuth App.",
    ),
    (
        "TOKEN_EXCHANGE_FAILED",
        "COPILOT_TOKEN_EXCHANGE_FAILED",
        "Token exchange failed for a reason that is not the credential.",
    ),
    (
        "TOKEN_MALFORMED",
        "COPILOT_TOKEN_MALFORMED",
        "The token-exchange response carried no readable `expires_at`, or was not JSON.",
    ),
    (
        "TENANT_UNSUPPORTED",
        "COPILOT_TENANT_UNSUPPORTED",
        "A `*.ghe.com` data-residency tenant has no token-exchange surface.",
    ),
    (
        "EDITOR_HEADERS_MISSING",
        "COPILOT_EDITOR_HEADERS_MISSING",
        "The endpoint rejected the request for missing `Editor_Headers`.",
    ),
    (
        "ENDPOINT_ORIGIN_INVALID",
        "COPILOT_ENDPOINT_ORIGIN_INVALID",
        "The target URL is not on the same origin as the configured issuer/base URL.",
    ),
    (
        "REDIRECT_REJECTED",
        "COPILOT_REDIRECT_REJECTED",
        "The response was a redirect; this SDK does not follow it.",
    ),
    (
        "DEVICE_LOGIN_DENIED",
        "COPILOT_DEVICE_LOGIN_DENIED",
        "Device flow: the user denied the request.",
    ),
    (
        "DEVICE_LOGIN_EXPIRED",
        "COPILOT_DEVICE_LOGIN_EXPIRED",
        "Device flow: the code expired server-side.",
    ),
    (
        "DEVICE_LOGIN_TIMEOUT",
        "COPILOT_DEVICE_LOGIN_TIMEOUT",
        "Device flow: the absolute 15-minute bound passed without approval.",
    ),
    (
        "DEVICE_LOGIN_FAILED",
        "COPILOT_DEVICE_LOGIN_FAILED",
        "Device flow: failed for any other reason.",
    ),
    (
        "CREDENTIAL_REVISION_CONFLICT",
        "COPILOT_CREDENTIAL_REVISION_CONFLICT",
        "A credential commit found a revision other than the expected one.",
    ),
    (
        "CATALOG_MALFORMED",
        "COPILOT_CATALOG_MALFORMED",
        "The `/models` response was the wrong shape at the structural level.",
    ),
    (
        "ENDPOINT_OVERRIDE_INVALID",
        "COPILOT_ENDPOINT_OVERRIDE_INVALID",
        "`endpointOverrides` pinned a model to an endpoint that does not exist.",
    ),
];

pub(super) fn error_codes(module: &mut Module) {
    module.module_docs(ERROR_CODES_DOCS);
    module.line(
        docs(
            &[
                "Stable codes for the failures that are specific to Copilot.",
                "",
                "Frozen, and flat strings rather than a TS enum, for the same reason the core",
                "taxonomy is: a consumer routes on the value, and the value has to survive",
                "serialization into a log line.",
            ],
            0,
        )
        .trim_end(),
    );
    export_frozen_strings(module, "COPILOT_ERROR_CODES", &ERROR_CODES);
    module.item::<ErrorCode>();
}

struct ErrorCode;
impl Declaration for ErrorCode {
    fn declaration() -> Item {
        let codes = || Box::new(Ty::Query("COPILOT_ERROR_CODES"));
        Item::Alias {
            exported: true,
            name: "CopilotErrorCode",
            docs: &["One of the codes {@link COPILOT_ERROR_CODES} owns."],
            generic: vec![],
            ty: Ty::Indexed(
                Box::new(Ty::Syntax(Syntax::Group(codes()))),
                Box::new(Ty::KeyOf(codes())),
            ),
        }
    }
}

const IDENTITY_DOCS: Docs = &[
    "The two Copilot endpoint constants and the editor-header override type, in the",
    "leaf layer so every module that has to speak to the Copilot surface can reach",
    "them.",
    "",
    "They BELONG to `../adapter.ts` — that module is the public door, documents the",
    "client-identity tradeoff, and re-exports everything here. The values live one",
    "layer down for the same structural reason `COPILOT_ERROR_CODES` does:",
    "`../catalog.ts` needs {@link COPILOT_BASE_URL} and `../exchange.ts` needs the",
    "two editor headers, while `../adapter.ts` builds the catalog reader and the",
    "token cache. Declaring the constants in `../adapter.ts` would make that edge",
    "run both ways, which the repo's circular-dependency check forbids. Copying the",
    "strings instead would be worse: a client identity that exists in two places is",
    "a client identity that can disagree with itself.",
    "",
    "Read `../adapter.ts` for what these values mean, why they are overridable",
    "options rather than hidden constants, and what is still outstanding on each.",
    "",
    "@module ai-agent-sdk/providers/copilot/identity",
];

struct EditorHeaders;
impl Declaration for EditorHeaders {
    fn declaration() -> Item {
        interface(
            "CopilotEditorHeaders",
            &[
                "Overrides for the two editor headers.",
                "",
                "Each field is independent: leaving one undefined keeps that header's exported",
                "default rather than dropping the header, because a dropped header is an HTTP",
                "400 rather than a lenient request.",
            ],
            vec![
                field(
                    "editorVersion",
                    named("string"),
                    true,
                    true,
                    &["Overrides {@link COPILOT_EDITOR_VERSION}."],
                ),
                field(
                    "editorPluginVersion",
                    named("string"),
                    true,
                    true,
                    &["Overrides {@link COPILOT_EDITOR_PLUGIN_VERSION}."],
                ),
            ],
        )
    }
}

struct ResolvedEditorHeaders;
impl Declaration for ResolvedEditorHeaders {
    fn declaration() -> Item {
        interface(
            "ResolvedCopilotEditorHeaders",
            &["Both editor headers resolved, with every field present."],
            vec![
                field(
                    "editorVersion",
                    named("string"),
                    true,
                    false,
                    &["The value sent as `editor-version`."],
                ),
                field(
                    "editorPluginVersion",
                    named("string"),
                    true,
                    false,
                    &["The value sent as `editor-plugin-version`."],
                ),
            ],
        )
    }
}

pub(super) fn identity(module: &mut Module) {
    statement(
        module,
        "import",
        &["copilotPolicy", "requireCopilotRuntime"],
        "./runtime.ts",
    );
    module.line(docs(IDENTITY_DOCS, 0).trim_end());
    constant(
        module,
        &["The Copilot API base. Documented on the re-export in `../adapter.ts`."],
        "COPILOT_BASE_URL",
        Constant::Text(base::BASE_URL),
    );
    constant(
        module,
        &["Default `Editor-Version`. Documented on the re-export in `../adapter.ts`."],
        "COPILOT_EDITOR_VERSION",
        Constant::Text("vscode/1.99.0"),
    );
    constant(
        module,
        &["Default `Editor-Plugin-Version`. Documented on the re-export in `../adapter.ts`."],
        "COPILOT_EDITOR_PLUGIN_VERSION",
        Constant::Text("copilot-chat/0.26.0"),
    );
    module.item::<EditorHeaders>();
    module.item::<ResolvedEditorHeaders>();
    super::copilot_calls::editor_headers(module);
}

pub(super) fn catalog_types(module: &mut Module) {
    statement(
        module,
        "import type",
        &["ProviderCatalogModel"],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    constant(
        module,
        &["Path of the catalog surface, relative to the pinned Copilot base URL."],
        "COPILOT_CATALOG_PATH",
        Constant::Text("/models"),
    );
    constant(
        module,
        &["Maximum raw catalog bytes when the caller configures none."],
        "COPILOT_DEFAULT_MAX_CATALOG_BYTES",
        Constant::Number(4194304),
    );
    constant(
        module,
        &["Maximum catalog entries accepted when the caller configures none."],
        "COPILOT_DEFAULT_MAX_CATALOG_MODELS",
        Constant::Literal(2048),
    );
    constant(
        module,
        &["Maximum catalog response chunks accepted when the caller configures none."],
        "COPILOT_DEFAULT_MAX_CATALOG_CHUNKS",
        Constant::Literal(10000),
    );
    constant(
        module,
        &["Catalog request deadline when the caller configures none."],
        "COPILOT_DEFAULT_CATALOG_TIMEOUT_MS",
        Constant::Literal(30000),
    );
    companion::catalog_types::emit_0(module);
}

pub(super) fn exchange_types(module: &mut Module) {
    statement(
        module,
        "import",
        &["type ModelInvocationContext"],
        "@alvin0/ai-agent-sdk-core",
    );
    statement(
        module,
        "import type",
        &["CredentialOperationOptions"],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    statement(module, "import", &["type CopilotEditorHeaders"], "./common/identity.ts");
    statement(module, "import", &["type CopilotCredentialSnapshot"], "./auth.ts");
    statement(module, "import", &["type CopilotHttpOptions"], "./common/http.ts");
    constant(
        module,
        &["GitHub's API base, where the token-exchange surface lives."],
        "DEFAULT_GITHUB_API_BASE_URL",
        Constant::Text("https://api.github.com"),
    );
    constant(
        module,
        &["Path of the token-exchange surface."],
        "COPILOT_TOKEN_EXCHANGE_PATH",
        Constant::Text("/copilot_internal/v2/token"),
    );
    constant(
        module,
        &["Provider name recorded on the credential-operation observation by default."],
        "COPILOT_PROVIDER_ID",
        Constant::Text("copilot"),
    );
    companion::exchange_types::emit_0(module);
}

pub(super) fn adapter_types(module: &mut Module) {
    statement(
        module,
        "import",
        &["type RetryPolicyConfig"],
        "@alvin0/ai-agent-sdk-core",
    );
    statement(
        module,
        "import",
        &["type ModelTarget"],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    statement(
        module,
        "import type",
        &[
            "ProviderCatalogModel",
            "ProviderRequestLogger",
            "ProviderResponseLogger",
        ],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    statement(module, "import", &["type CopilotEndpoint"], "./catalog.ts");
    statement(module, "import", &["type CopilotEditorHeaders"], "./common/identity.ts");
    statement(
        module,
        "import type",
        &["CopilotAuthStore", "CopilotCredentialStore"],
        "./common/store-types.ts",
    );
    statement(module, "import", &["type CopilotDialect"], "./dual-protocol.ts");
    statement(module, "import", &["type CopilotTokenCache"], "./exchange.ts");
    statement(module, "import", &["type CopilotEndpointDecision"], "./router.ts");
    constant(
        module,
        &["Registry id, provider family, and observation label when the caller sets none."],
        "COPILOT_ROUTE_ID",
        Constant::Text("copilot"),
    );
    constant(
        module,
        &["Display name reported by the adapter and the plugin."],
        "COPILOT_DISPLAY_NAME",
        Constant::Text("GitHub Copilot"),
    );
    companion::adapter_types::emit_0(module);
}

pub(super) fn oauth_types(module: &mut Module) {
    statement(
        module,
        "import type",
        &["SdkLogger"],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    statement(module, "import", &["type CopilotHttpOptions"], "./common/http.ts");
    statement(
        module,
        "import type",
        &[
            "CopilotAccountIdentity",
            "CopilotAuthFile",
            "CopilotAuthStore",
            "CopilotCredentialStore",
        ],
        "./common/store-types.ts",
    );
    constant(
        module,
        &["GitHub's OAuth issuer."],
        "DEFAULT_COPILOT_OAUTH_ISSUER",
        Constant::Text(defaults::ISSUER),
    );
    constant(
        module,
        &[
            "Default OAuth client id. Public, not a secret.",
            "",
            "This is the client id published in GitHub's own editor-plugin sources (the",
            "value `copilot.vim` and the other Copilot editor integrations ship in the",
            "clear), which is why it is on the allowlist that",
            "`copilot_internal/v2/token` checks. Sending it means this SDK signs in AS that",
            "editor client. See the module note for why that makes it a named option",
            "instead of a hidden constant.",
            "",
            "⚠ UNVERIFIED against a live account. Recorded 2026-09-10 from public editor",
            "integration sources only; no sign-in against a real Copilot account has",
            "confirmed THIS client id.",
            "",
            "The 2026-09-10 live run that confirmed the two editor headers did NOT confirm",
            "this value, and could not: it was handed an existing `ghu_` user-to-server token",
            "out of band, so it exercised the EXCHANGE (which answered 200 for that token)",
            "while never running the device flow that would put this `client_id` on the wire.",
            "What that run does establish is the shape of the claim still outstanding — the",
            "exchange endpoint and the allowlist check are live and reachable, and the only",
            "untested link is whether they accept a token minted by this particular app.",
            "",
            "TODO(copilot-identity): confirm on a real Copilot account, then replace this",
            "warning with the confirmation date. To confirm: run the device flow against",
            "`https://github.com/login/device/code` with this `client_id` and",
            "`scope=read:user`, approve it on a Copilot-enabled account, then exchange the",
            "resulting user token at `GET https://api.github.com/copilot_internal/v2/token`.",
            "The client id is confirmed when that exchange returns a Copilot token rather",
            "than 401/403. A non-allowlisted client id fails at the exchange, not at",
            "sign-in, so the device flow succeeding on its own proves nothing — and equally,",
            "an exchange that succeeds for a token this flow did not mint proves nothing",
            "about this constant.",
        ],
        "COPILOT_OAUTH_CLIENT_ID",
        Constant::Text(defaults::CLIENT),
    );
    constant(
        module,
        &["Requested scope; enough to exchange a token and read identity, no more."],
        "COPILOT_OAUTH_SCOPE",
        Constant::Text(defaults::SCOPE),
    );
    constant(
        module,
        &[
            "The absolute ceiling on one device login, INDEPENDENT of the server's",
            "`expires_in`.",
            "",
            "`expires_in` is honoured when it is shorter — there is no point polling a code",
            "the server has already retired. It is not honoured when it is longer: a server",
            "that answers `expires_in: 86400` would otherwise hang a CLI for a day, and this",
            "SDK is not the right place to hold that terminal hostage (Requirement 4.3).",
        ],
        "COPILOT_DEVICE_CODE_MAX_WAIT_MS",
        Constant::Number(900000),
    );
    constant(
        module,
        &["Poll interval used when the device-code response states none."],
        "COPILOT_DEFAULT_POLL_INTERVAL_SECONDS",
        Constant::Literal(5),
    );
    constant(
        module,
        &[
            "Seconds added on every `slow_down`, per RFC 8628 §3.5.",
            "",
            "The increment is what makes the wait STRICTLY increase even when the server",
            "repeats `slow_down` without a new `interval`. Without it, a server that only",
            "ever says \"slow down\" would be polled at exactly the rate it just objected to.",
        ],
        "COPILOT_SLOW_DOWN_INCREMENT_SECONDS",
        Constant::Literal(5),
    );
    constant(
        module,
        &[
            "The warning shown beside the user code, worded exactly as the Codex device",
            "prompt words it.",
            "",
            "A device code is a bearer of authorization that the user types into a page they",
            "navigated to themselves. The one attack that works is getting somebody to type",
            "an attacker's code, so the prompt has to say so; and it lives here rather than",
            "in the CLI so every front end that renders a Copilot prompt renders the same",
            "sentence.",
        ],
        "COPILOT_DEVICE_LOGIN_WARNING",
        Constant::Text("Only continue if YOU started this login. If someone sent you this code, stop."),
    );
    constant(
        module,
        &["GitHub's device-authorization leg."],
        "DEVICE_CODE_PATH",
        Constant::Text(defaults::CODE),
    );
    constant(
        module,
        &["GitHub's device-token leg."],
        "DEVICE_TOKEN_PATH",
        Constant::Text(defaults::TOKEN),
    );
    constant(
        module,
        &["The device-code grant type, spelled as RFC 8628 requires."],
        "DEVICE_GRANT_TYPE",
        Constant::Text("urn:ietf:params:oauth:grant-type:device_code"),
    );
    constant(
        module,
        &["The command that produces a credential, named when a login ends without one."],
        "COPILOT_LOGIN_COMMAND",
        Constant::Text("npm run provider:copilot:login-device"),
    );
    module.line("export const NEVER_ABORTED_SIGNAL: AbortSignal = new AbortController().signal");
    InertObject {
        name: "NULL_LOGGER",
        ty: named("SdkLogger"),
        reflexive: "child",
        methods: &["trace", "debug", "info", "warn", "error", "fatal"],
    }
    .emit(module);
    module.line(docs(&["The real scheduler: `setTimeout`, `clearTimeout` and `Date.now`."], 0).trim_end());
    PlatformTimer.emit(module);
    companion::oauth_types::emit_0(module);
}

/// `setTimeout`, `clearTimeout` and `Date.now` as the host provides them.
struct PlatformTimer;
impl PlatformTimer {
    fn emit(self, module: &mut Module) {
        module.line("export const DEFAULT_COPILOT_TIMER: CopilotTimer = Object.freeze({");
        module.line("  setTimeout: (handler: () => void, ms: number) => setTimeout(handler, ms),");
        module.line("  clearTimeout: (handle: unknown) => clearTimeout(handle as ReturnType<typeof setTimeout>),");
        module.line("  now: () => Date.now(),");
        module.line("})");
    }
}

pub(super) fn http_constants(module: &mut Module) {
    constant(
        module,
        &["Deadline for one Copilot HTTP request when the caller configures none."],
        "COPILOT_DEFAULT_REQUEST_TIMEOUT_MS",
        Constant::Literal(30000),
    );
    constant(
        module,
        &["Maximum response bytes retained or parsed when the caller configures none."],
        "COPILOT_DEFAULT_MAX_RESPONSE_BYTES",
        Constant::Number(1048576),
    );
    constant(
        module,
        &["Maximum response chunks accepted when the caller configures none."],
        "COPILOT_DEFAULT_MAX_RESPONSE_CHUNKS",
        Constant::Literal(10000),
    );
}

pub(super) fn dual_protocol_id(module: &mut Module) {
    constant(module, &[], "COPILOT_DUAL_PROTOCOL_ID", Constant::Text("copilot-dual"));
}

const DEFAULT_DIALECT: [&str; 5] = [
    "export const COPILOT_DEFAULT_DIALECT: CopilotDialect = Object.freeze({",
    "  sampling: true, maxOutputTokens: true, structuredOutputs: true, tools: true,",
    "  store: false, include: Object.freeze(['reasoning.encrypted_content']), reasoningSummary: 'auto',",
    "  streamUsage: true, systemRole: 'system', parallelToolCalls: false, reasoningFormat: false,",
    "} as const satisfies CopilotDialect)",
];

pub(super) fn default_dialect(module: &mut Module) {
    let comments: Docs = &[];
    if !comments.is_empty() {
        module.line(docs(comments, 0).trim_end());
    }
    for line in DEFAULT_DIALECT {
        module.line(line);
    }
}

pub(super) struct CapturedStore;
impl Declaration for CapturedStore {
    fn declaration() -> Item {
        let variant = |kind: &str, store: &'static str| {
            Ty::Object(vec![
                field("kind", quote_literal(kind), true, false, &[]),
                field("label", named("string"), true, false, &[]),
                field("store", named(store), true, false, &[]),
            ])
        };
        Item::Alias {
            exported: true,
            name: "CapturedCopilotStore",
            docs: &[],
            generic: vec![],
            ty: Ty::Union(vec![
                variant("legacy", "CopilotAuthStore"),
                variant("versioned", "CopilotCredentialStore"),
            ]),
        }
    }
}

fn quote_literal(value: &str) -> Ty {
    Ty::Literal(quote(value))
}
