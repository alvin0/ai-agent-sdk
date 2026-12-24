//! Copilot facades over the flow glue: auth, the token exchange, the redirect
//! guard, device polling, the endpoint router, token acquisition and adapter wiring.

use super::super::{
    Binding::{Type, Value},
    DefaultValue, Docs, Hook, Module, Parameter, Signature, applied, emit_hooks, field, link, named, quote,
};
use super::call_shape::{Arg, Call};
use super::copilot_calls::{RUNTIME, bridged, exported_hooks, optional, promise, refs};
use crate::companions::provider_copilot as companion;
use crate::render::{Declaration, Generic, Item, Type as Ty, docs, literal};

/// `const hooks = () => ({ ... })`: read at call time, so a cyclic import is never read early.
fn hook_factory(module: &mut Module, names: &[&str]) {
    module.line(&format!("const hooks = () => ({{ {} }})", names.join(", ")));
}

fn comment(module: &mut Module, comments: Docs) {
    if !comments.is_empty() {
        module.line(docs(comments, 0).trim_end());
    }
}

/// `[async] function name(...) { return glue('copilotSurface', [action, [params...]], hooks()) as R }`.
fn flow(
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
            Arg::Text("copilotSurface"),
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

fn verbatim(module: &mut Module, lines: &[&str]) {
    for line in lines {
        module.line(line);
    }
}

pub(super) fn auth(module: &mut Module) {
    link(module, false, &[Value("materializeMemoryStore")], "./memory-store.ts");
    link(
        module,
        false,
        &[
            Value("copilotPolicy"),
            Value("encodeNumber"),
            Value("requireCopilotRuntime"),
        ],
        "./common/runtime.ts",
    );
    comment(
        module,
        &[
            "The Universal half of `Copilot_Auth`: the in-memory store doubles, the",
            "credential snapshot an operation carries, the one function that turns \"no",
            "credential\" into an actionable error, and the pure predicate that decides",
            "whether a token exchange is due.",
            "",
            "Storage is injected. Paths, the filesystem, and the environment belong to the",
            "Node auth package, never this Universal one (Requirement 6.1).",
            "",
            "## Two tiers, one of which lives here",
            "",
            "The long-lived `GitHub_User_Token` is what a store persists; the short-lived",
            "`Copilot_Api_Token` obtained from it never reaches a store and lives only in",
            "the process cache (Requirements 3.1, 3.3). Exchanging does not consume the",
            "long-lived token, so the persisted value is left exactly as it was",
            "(Requirement 3.4) — this module has no write path at all for that reason.",
            "",
            "@module ai-agent-sdk/providers/copilot/auth",
        ],
    );
    link(module, false, &[Value("AgentSdkError")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Value("defineCredentialStore")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(module, false, &[Value("COPILOT_ERROR_CODES")], "./common/errors.ts");
    link(
        module,
        false,
        &[
            Type("CopilotAuthFile"),
            Type("CopilotAuthStore"),
            Type("CopilotCredentialStore"),
            Type("CopilotGitHubToken"),
        ],
        "./common/store-types.ts",
    );
    companion::auth::emit_0(module);
    comment(
        module,
        &[
            "The command that produces a credential, named in every message that tells a",
            "caller how to fix a credential problem.",
            "",
            "Exported so the token-exchange path names the SAME command: a 401 and a 403",
            "there both end in \"sign in again\", and two copies of that string are two",
            "strings that can drift apart.",
        ],
    );
    module.line(&format!(
        "export const COPILOT_LOGIN_COMMAND = {}",
        quote("npm run provider:copilot:login-device")
    ));
    for (name, operation, result, comments) in [
        (
            "memoryCopilotAuthStore",
            "providerMemoryAuth",
            "CopilotAuthStore",
            &[
                "An in-memory {@link CopilotAuthStore} — the read/write variant (Requirement 6.4).",
                "",
                "The read/write variant exists for symmetry with Codex; normal runtime",
                "composition uses {@link memoryCopilotCredentialStore}, the compare-and-swap",
                "variant.",
                "@param initial - the file the store starts with, or nothing for an empty store.",
                "@returns a store backed by a single mutable slot.",
            ] as Docs,
        ),
        (
            "memoryCopilotCredentialStore",
            "providerMemoryCredentials",
            "CopilotCredentialStore",
            &[
                "An in-memory compare-and-swap store, for deterministic runtime and tests",
                "(Requirements 6.2, 6.4).",
                "",
                "Values are `structuredClone`d in BOTH directions, which is the point of this",
                "double: a caller that mutates the object it wrote, or the object it read, must",
                "not be able to change what the store holds. Without the clone a test could pass",
                "for the wrong reason — the store and the caller sharing one object rather than",
                "the store having committed anything.",
                "",
                "A commit whose `expectedRevision` disagrees with the current revision raises",
                "{@link COPILOT_ERROR_CODES.CREDENTIAL_REVISION_CONFLICT} (Requirement 6.3), the",
                "Copilot-owned code, so exactly one of two concurrent commits wins and the loser",
                "can tell why it lost.",
                "@param initial - the file the store starts with, or nothing for an empty store.",
                "@returns a compare-and-swap store over a single mutable slot.",
            ],
        ),
    ] {
        let signature = Signature::new(
            vec![Parameter::optional("initial", named("CopilotAuthFile"))],
            named(result),
        );
        bridged(module, (name, comments), signature, operation, "memoryHooks");
    }
    companion::auth::emit_1(module);
    hook_factory(module, &["copilotPolicy", "encodeNumber"]);
    flow(
        module,
        (
            "requireGitHubToken",
            &[
                "Require a usable `GitHub_User_Token`, with a message that says how to get one.",
                "",
                "Three shapes of \"there is no credential\" — an empty store, a file with no",
                "`github` field, and a `github.token` that is the empty string — collapse into",
                "the SAME code, because to the person reading the error they are one problem",
                "with one fix. That code is the SDK's own {@link MISSING_CREDENTIAL_CODE} rather",
                "than a Copilot-specific one, so a consumer does not have to write a second",
                "branch for a situation it already handles, and the message carries the command",
                "to run `Copilot_Login_Cli` (Requirement 13.4).",
                "",
                "The token value is never interpolated into the message; only the store's label",
                "is (Requirement 13.7).",
                "@param file - the credential file, or `undefined` when the store was empty.",
                "@param label - the store location named in the diagnostic.",
                "@returns the long-lived GitHub token.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required("file", optional("CopilotAuthFile")),
                Parameter::required("label", named("string")),
            ],
            named("CopilotGitHubToken"),
        ),
        "requireGitHubToken",
        false,
    );
    comment(
        module,
        &["Exchange this long before the `Copilot_Api_Token` actually expires."],
    );
    module.line("export const COPILOT_TOKEN_EXCHANGE_MARGIN_MS: number = 300000");
    companion::auth::emit_2(module);
    flow(
        module,
        (
            "shouldExchange",
            &[
                "Whether a token exchange has to happen before the next request.",
                "",
                "A pure function of three values that reads no global clock, so a property test",
                "can place `now` at every boundary without a fake timer (Requirements 5.2, 5.3).",
                "`undefined` — no token yet — is always `true`.",
                "",
                "`expires_at` is the authority and `refresh_in` is advisory: the hint may only",
                "SHORTEN the refresh moment, never lengthen it. The endpoint is allowed to ask",
                "for an earlier exchange; it is not allowed to ask this SDK to hold a token past",
                "the expiry it announced itself.",
                "",
                "There is deliberately no fallback branch. `shouldRefresh` in",
                "`provider-codex/src/auth.ts` decodes a JWT for `exp` and falls back to a",
                "`last_refresh` age when it cannot; a `Copilot_Api_Token` is not a JWT this SDK",
                "has any business reading, and the expiry is stated outright in the exchange",
                "response body. With no second source, a fallback would have to invent a",
                "lifetime, and an invented lifetime violates the no-inference principle.",
                "",
                "Because the decision is made BEFORE dispatch, a 401 from the Copilot base URL",
                "always means the credential is genuinely dead rather than \"the token expired",
                "mid-flight\" — which is what lets auth failures stay non-retryable",
                "(Requirement 5.8).",
                "@param api - the cached token, or `undefined` when there is none.",
                "@param now - current time in epoch milliseconds.",
                "@param marginMs - exchange this long before expiry.",
                "@returns true when an exchange is due.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required("api", optional("CopilotTokenExpiry")),
                Parameter::required("now", named("number")),
                Parameter::defaulted(
                    "marginMs",
                    named("number"),
                    DefaultValue::Ref("COPILOT_TOKEN_EXCHANGE_MARGIN_MS"),
                ),
            ],
            named("boolean"),
        ),
        "shouldExchange",
        false,
    );
    emit_hooks(
        module,
        "memoryHooks",
        &[
            Hook::Value("materializeMemoryStore"),
            Hook::Alias("runtime", "requireCopilotRuntime"),
            Hook::Value("defineCredentialStore"),
            Hook::Value("AgentSdkError"),
            Hook::Text("id", "copilot-memory-credentials"),
            Hook::Alias("conflictCode", "COPILOT_ERROR_CODES.CREDENTIAL_REVISION_CONFLICT"),
            Hook::Text("conflictMessage", "Copilot credential revision changed before commit"),
        ],
    );
}

pub(super) fn exchange_operation(module: &mut Module) {
    module.module_docs(&[
        "`Copilot_Token_Exchange`: turn the long-lived `GitHub_User_Token` into the",
        "short-lived `Copilot_Api_Token` the Copilot surface accepts.",
        "",
        "```text",
        "GET https://api.github.com/copilot_internal/v2/token",
        "Authorization: Bearer ghu_…",
        "Accept: application/json",
        "Editor-Version / Editor-Plugin-Version",
        "→ 200 { token, expires_at, refresh_in?, endpoints?: { api?: string }, … }",
        "```",
        "",
        "## The classification order is the contract",
        "",
        "Nine rows, in this order, each for a concrete reason:",
        "",
        "```text",
        "1. host is 'ghe.com' or ends with a '.ghe.com' label ⇒ TENANT_UNSUPPORTED   (before any I/O)",
        "2. origin is not the pinned githubApiBaseUrl origin   ⇒ ENDPOINT_ORIGIN_INVALID (before any I/O)",
        "3. the response is a redirect, in any of its shapes   ⇒ REDIRECT_REJECTED",
        "4. HTTP 404                                          ⇒ TENANT_UNSUPPORTED",
        "5. HTTP 401                                          ⇒ CREDENTIAL_REJECTED   (permanent)",
        "6. HTTP 403                                          ⇒ CREDENTIAL_REJECTED   (permanent)",
        "7. HTTP 429, HTTP 5xx, a network error, or a timeout ⇒ TOKEN_EXCHANGE_FAILED (transient)",
        "8. any remaining 4xx                                 ⇒ TOKEN_EXCHANGE_FAILED (permanent)",
        "9. body is not JSON, or expires_at is unreadable     ⇒ TOKEN_MALFORMED",
        "```",
        "",
        "Rows 1 and 2 run BEFORE a request is dispatched. A data-residency tenant has no",
        "token-exchange surface at all, so asking it is pointless; and an origin check",
        "performed after the fact would already have handed the bearer token to whatever",
        "origin the URL named (Requirements 3.6, 3.7).",
        "",
        "Row 1 detects the tenant by DOMAIN LABEL SUFFIX, never by substring: with",
        "`includes('ghe.com')`, `ghe.com.evil.tld` and `notghe.com` would both be",
        "misread as data-residency tenants, one of which is an attacker-chosen host.",
        "",
        "Row 6 does the most work of the nine. The endpoint answers 403 both for a",
        "personal access token and for a token minted by an OAuth App that is not on",
        "GitHub's allowlist, and the response does not distinguish the two — so the",
        "message names BOTH possibilities alongside the single instruction that helps in",
        "either case (Requirements 3.5, 13.2).",
        "",
        "## What is read from the body, and what is refused",
        "",
        "`expires_at` is MANDATORY and has to be a positive finite number: without it",
        "there is no second source for the lifetime, and an invented TTL is exactly the",
        "inference this SDK does not make. `refresh_in` is advisory and a bad value is",
        "dropped rather than fatal — it can only shorten the refresh moment, so losing",
        "it costs nothing. `endpoints.api` is read and exposed for diagnostics but is",
        "NEVER used as the base URL: a server-designated base URL is a redirect under",
        "another name, and this SDK does not follow provider-controlled redirects",
        "(DD-6, Requirements 3.8, 7.8).",
        "",
        "@module ai-agent-sdk/providers/copilot/exchange",
    ]);
    link(module, false, &[Value("AgentSdkError")], "@alvin0/ai-agent-sdk-core");
    link(module, false, &[Type("CopilotEditorHeaders")], "./common/identity.ts");
    link(
        module,
        false,
        &[Value("copilotUrl"), Value("issuerOf")],
        "./common/http.ts",
    );
    link(module, false, &[Type("CopilotGitHubToken")], "./common/store-types.ts");
    link(
        module,
        false,
        &[
            Value("DEFAULT_GITHUB_API_BASE_URL"),
            Value("COPILOT_TOKEN_EXCHANGE_PATH"),
        ],
        "./exchange-types.ts",
    );
    link(
        module,
        false,
        &[Type("CopilotExchangeOptions"), Type("CopilotApiToken")],
        "./exchange-types.ts",
    );
    link(
        module,
        true,
        &[
            Value("DEFAULT_GITHUB_API_BASE_URL"),
            Value("COPILOT_TOKEN_EXCHANGE_PATH"),
            Value("COPILOT_PROVIDER_ID"),
        ],
        "./exchange-types.ts",
    );
    link(
        module,
        true,
        &[
            Type("CopilotExchangeOptions"),
            Type("CopilotApiToken"),
            Type("CopilotTokenCacheEntry"),
            Type("CopilotTokenCache"),
            Type("CopilotTokenCacheOptions"),
        ],
        "./exchange-types.ts",
    );
    link(
        module,
        false,
        &[Value("rehydrate"), Value("requireCopilotRuntime")],
        "./common/runtime.ts",
    );
    hook_factory(
        module,
        &[
            "AgentSdkError",
            "rehydrate",
            "issuerOf",
            "copilotUrl",
            "DEFAULT_GITHUB_API_BASE_URL",
            "COPILOT_TOKEN_EXCHANGE_PATH",
        ],
    );
    module.line("export const exchangeHooks: () => object = hooks");
    flow(
        module,
        (
            "exchangeCopilotToken",
            &[
                "Exchange a `GitHub_User_Token` for a `Copilot_Api_Token`.",
                "",
                "The long-lived credential is NOT consumed: nothing here writes to a store, and",
                "the persisted value is left exactly as it was (Requirement 3.4).",
                "@param github - the long-lived GitHub user token. Its value never reaches an",
                "  error message, and any occurrence of it in a response body is redacted before",
                "  the body is retained as a cause (Requirement 13.7).",
                "@param options - base URL override, injected fetch, signal, and the read bounds.",
                "@returns the short-lived token plus its expiry and the advisory fields.",
                "@throws AgentSdkError with `COPILOT_ENDPOINT_ORIGIN_INVALID` or",
                "  `COPILOT_REDIRECT_REJECTED`, or {@link CopilotTokenExchangeError} with",
                "  `COPILOT_TENANT_UNSUPPORTED`, `COPILOT_CREDENTIAL_REJECTED`,",
                "  `COPILOT_TOKEN_EXCHANGE_FAILED` or `COPILOT_TOKEN_MALFORMED`, per the",
                "  classification order in the module note.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required("github", named("CopilotGitHubToken")),
                Parameter::defaulted("options", named("CopilotExchangeOptions"), DefaultValue::EmptyObject),
            ],
            promise(named("CopilotApiToken")),
        ),
        "exchangeToken",
        true,
    );
    flow(
        module,
        (
            "exchangeHeaders",
            &[
                "Headers for the exchange request.",
                "",
                "Both editor headers are mandatory: with either one missing the endpoint answers",
                "HTTP 400 and the request never runs. An override of one leaves the other at its",
                "exported default rather than dropping it.",
                "@param github - the credential whose value goes in `Authorization`.",
                "@param headers - per-call overrides for the editor identity.",
                "@returns the header map for the request init.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required("github", named("CopilotGitHubToken")),
                Parameter::required("headers", optional("CopilotEditorHeaders")),
            ],
            applied("Record", vec![named("string"), named("string")]),
        ),
        "exchangeHeaders",
        false,
    );
}

struct HttpOperation;
impl Declaration for HttpOperation {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "CopilotHttpOperation",
            docs: &[
                "The Copilot HTTP call sites, named so an error says which one refused the hop.",
                "",
                "All seven are listed because the redirect guard covers all seven: the two",
                "device-flow legs, the token exchange, the catalog, both generation endpoints",
                "and the embedding endpoint (Requirements 3.8, 7.8). A call site that is not on",
                "this list has no name to report, which is the point — adding an endpoint means",
                "naming it here, and naming it here means it went through {@link",
                "rejectCopilotRedirect}.",
            ],
            generic: vec![],
            ty: Ty::Union(vec![
                literal("device code"),
                literal("device token"),
                literal("token exchange"),
                literal("model catalog"),
                literal("responses"),
                literal("chat completions"),
                literal("embeddings"),
            ]),
        }
    }
}

pub(super) fn no_follow(module: &mut Module) {
    module.module_docs(&[
        "The redirect guard every Copilot HTTP call passes through.",
        "",
        "`redirect: 'manual'` on the request is only half of a no-follow policy: it",
        "stops the runtime from following a hop, but it does not stop the CALLER from",
        "treating the result as a normal response. This module is the other half — it",
        "turns every shape a redirect can take into a structured error before a second",
        "request can be dispatched.",
        "",
        "There are four shapes, and a check for only one of them is a hole:",
        "",
        "- **A 3xx status** — the ordinary case, visible because `redirect: 'manual'`",
        "  surfaces the response instead of following it.",
        "- **`type === 'opaqueredirect'`** — what a browser returns instead of the 3xx,",
        "  with the status flattened to `0` and the headers stripped. A status-only",
        "  check misses this entirely.",
        "- **`redirected === true`** — a hop that was already followed, by a runtime or",
        "  an intermediary that ignored `redirect: 'manual'`.",
        "- **`response.url` differing from the requested URL** — the last resort, for a",
        "  runtime that reports neither of the flags above but still moved the request.",
        "",
        "The body is RELEASED before the error is thrown. A rejected response whose body",
        "is never cancelled holds a socket open for as long as the runtime keeps the",
        "stream alive, so the guard cannot leave that to the caller's `finally`.",
        "",
        "@module ai-agent-sdk/providers/copilot/no-follow",
    ]);
    link(
        module,
        false,
        &[Value("AgentSdkError"), Value("waitForSettlement")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Value("COPILOT_ERROR_CODES")], "./error-codes.ts");
    link(
        module,
        false,
        &[Value("copilotPolicy"), Value("requireCopilotRuntime")],
        "./runtime.ts",
    );
    module.item::<HttpOperation>();
    hook_factory(
        module,
        &[
            "AgentSdkError",
            "waitForSettlement",
            "COPILOT_ERROR_CODES",
            "copilotPolicy",
        ],
    );
    flow(
        module,
        (
            "rejectCopilotRedirect",
            &[
                "Reject every redirect shape Web fetch exposes, before any second request.",
                "",
                "@param response - the response as returned by a `redirect: 'manual'` fetch.",
                "@param requestedUrl - the absolute URL that was requested, for the",
                "  `response.url` comparison.",
                "@param operation - which Copilot call site is refusing the hop.",
                "@param teardownTimeoutMs - bound on the body cancellation, so a stream that",
                "  never settles cannot hold the rejection open forever.",
                "@returns nothing when the response is not a redirect in any of its four shapes.",
                "@throws AgentSdkError with `COPILOT_REDIRECT_REJECTED` when it is.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required("response", named("Response")),
                Parameter::required("requestedUrl", named("string")),
                Parameter::required("operation", named("CopilotHttpOperation")),
                Parameter::required("teardownTimeoutMs", named("number")),
            ],
            promise(named("void")),
        ),
        "redirect",
        true,
    );
}

pub(super) fn oauth_poll(module: &mut Module) {
    link(
        module,
        false,
        &[Value("copilotUrl"), Value("issuerOf")],
        "./common/http.ts",
    );
    link(module, false, &[Value("copilotHttpTask")], "./common/bridge-http.ts");
    link(
        module,
        false,
        &[
            Value("DEFAULT_COPILOT_OAUTH_ISSUER"),
            Value("COPILOT_OAUTH_CLIENT_ID"),
            Value("DEVICE_TOKEN_PATH"),
        ],
        "./oauth-types.ts",
    );
    link(
        module,
        false,
        &[
            Type("CopilotOAuthOptions"),
            Type("CopilotDeviceCode"),
            Type("CopilotLoginProgress"),
            Type("CopilotAccessToken"),
        ],
        "./oauth-types.ts",
    );
    link(
        module,
        false,
        &[Value("timerOf"), Value("notify"), Value("sleep")],
        "./oauth-support.ts",
    );
    link(module, false, &[Value("requireCopilotRuntime")], "./common/runtime.ts");
    hook_factory(
        module,
        &[
            "copilotUrl",
            "issuerOf",
            "copilotHttpTask",
            "DEFAULT_COPILOT_OAUTH_ISSUER",
            "COPILOT_OAUTH_CLIENT_ID",
            "DEVICE_TOKEN_PATH",
            "timerOf",
            "notify",
            "sleep",
        ],
    );
    flow(
        module,
        ("pollForCopilotToken", &[]),
        Signature::new(
            vec![
                Parameter::required("code", named("CopilotDeviceCode")),
                Parameter::required("options", named("CopilotOAuthOptions")),
                Parameter::required("progress", named("CopilotLoginProgress")),
            ],
            promise(named("CopilotAccessToken")),
        ),
        "pollToken",
        true,
    );
}

const PREFIXES: [&str; 4] = [
    "export const COPILOT_RESPONSES_MODEL_PREFIXES: readonly string[] = Object.freeze([",
    "  'codex-',",
    "  'gpt-5',",
    "])",
];

pub(super) fn router(module: &mut Module) {
    module.module_docs(&[
        "`Copilot_Endpoint_Router`: decide, ONCE per model id, which endpoint a",
        "generation request is dispatched to.",
        "",
        "## The decision order, and what is deliberately missing from it",
        "",
        "```text",
        "1. endpointOverrides[modelId]          ⇒ source 'override'",
        "2. catalog disclosure (via learn())    ⇒ source 'catalog'",
        "3. responses-model prefix allowlist    ⇒ source 'allowlist'",
        "4. /chat/completions                   ⇒ source 'default'",
        "```",
        "",
        "What is missing is a PROBE. Trying `/responses` to find out whether a model",
        "accepts it was rejected (DD-4): a probe is a real request that spends real",
        "quota and needs a real prompt, so it has an observable side effect on the",
        "user's account purely to answer a metadata question. Its result is not safely",
        "cacheable across accounts either, since which models an account may call",
        "depends on its plan.",
        "",
        "## Why the default is `/chat/completions`",
        "",
        "The two ways of guessing wrong are ASYMMETRIC:",
        "",
        "| Guessed wrong | Consequence |",
        "| --- | --- |",
        "| Model supports `/responses`, we sent `/chat/completions` | works, minus some Responses-specific features |",
        "| Model does not support `/responses`, we sent `/responses` | HTTP 400, dead request |",
        "",
        "Losing a feature is recoverable at the next call; losing the call is not. So",
        "the fallback leans to the endpoint every Copilot generation model answers.",
        "",
        "## Why `decisions` is append-only",
        "",
        "Requirement 9.7 asks that the endpoint chosen for a `Logical_Call` hold for",
        "that whole call, retries included. The catalog has a TTL and may refresh",
        "between two retries, so a router that recomputed could answer `/responses` on",
        "the first attempt and `/chat/completions` on the second — one logical call",
        "split across two wire protocols, with a serialized body that no longer matches",
        "the endpoint it is going to.",
        "",
        "This module makes that STRUCTURALLY impossible rather than conventionally",
        "avoided: once a model id has a decision, no code path rewrites it.",
        "{@link CopilotEndpointRouter.learn} only adds keys that have no decision yet,",
        "so a later catalog refresh returning different metadata changes nothing.",
        "",
        "The accepted cost (DD-5): a model misclassified on the first call keeps that",
        "classification for the lifetime of the adapter instance. `endpointOverrides`",
        "is the instant fix, `--models` is the discovery path, and rebuilding the",
        "runtime is the reset. The trade is an invariant with no exceptions instead of",
        "an invariant that holds \"unless the catalog refreshed\".",
        "",
        "@module ai-agent-sdk/providers/copilot/router",
    ]);
    link(
        module,
        false,
        &[Value("copilotContext"), Value("requireCopilotRuntime")],
        "./common/runtime.ts",
    );
    link(
        module,
        false,
        &[Type("CopilotEndpoint"), Type("CopilotGenerationModel")],
        "./catalog.ts",
    );
    comment(
        module,
        &[
            "Re-exported from `./catalog.ts`, where the union is declared.",
            "",
            "The declaration lives there because this module imports",
            "{@link CopilotGenerationModel} from it, so the source edge already runs",
            "router → catalog and declaring the union here would make it bidirectional.",
            "The re-export keeps this module the one a reader opens for endpoint selection.",
        ],
    );
    companion::router::emit_0(module);
    comment(
        module,
        &[
            "Model id prefixes dispatched to `/responses` when the catalog says nothing.",
            "",
            "Exported and overridable for the same reason `COPILOT_EDITOR_VERSION` is: this",
            "is a fact about a remote endpoint that WILL go stale, and a user has to be able",
            "to correct it without waiting for a release.",
            "`CopilotProviderOptions.responsesModelPrefixes` ADDS to this list rather than",
            "replacing it, so an override cannot silently drop the prefixes shipped here.",
            "",
            "Kept deliberately short. A prefix that matches too much pushes models toward",
            "the endpoint where guessing wrong costs the request (see the module note), so",
            "an absent prefix is the cheaper error.",
        ],
    );
    verbatim(module, &PREFIXES);
    companion::router::emit_1(module);
    module.line("const hooks = () => ({ ...copilotContext(), COPILOT_RESPONSES_MODEL_PREFIXES })");
    flow(
        module,
        ("createCopilotEndpointRouter", &[]),
        Signature::new(
            vec![Parameter::defaulted(
                "options",
                named("CopilotEndpointRouterOptions"),
                DefaultValue::EmptyObject,
            )],
            named("CopilotEndpointRouter"),
        ),
        "router",
        false,
    );
}

struct TokenOptions;
impl Declaration for TokenOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "GetCopilotTokenOptions",
            docs: &["Store-backed token acquisition, with an optional application-owned cache."],
            generic: Vec::<Generic>::new(),
            bases: vec![named("CopilotTokenCacheOptions")],
            members: vec![
                field(
                    "tokenCache",
                    named("CopilotTokenCache"),
                    true,
                    true,
                    &["Reuse the same cache as copilotPlugin; when omitted each call exchanges anew."],
                ),
                field(
                    "forceRefresh",
                    named("boolean"),
                    true,
                    true,
                    &["Invalidate the cached entry before acquisition; an in-flight exchange may be reused."],
                ),
            ],
        }
    }
}

pub(super) fn token(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("requireGitHubToken"),
            Type("CopilotAuthStore"),
            Type("CopilotCredentialStore"),
        ],
        "./auth.ts",
    );
    link(
        module,
        false,
        &[Value("captureCopilotStore")],
        "./common/store-capture.ts",
    );
    link(module, false, &[Value("NULL_LOGGER")], "./oauth-types.ts");
    link(
        module,
        false,
        &[Value("copilotEffect"), Value("requireCopilotRuntime")],
        "./common/runtime.ts",
    );
    link(
        module,
        false,
        &[
            Value("createCopilotTokenCache"),
            Type("CopilotApiToken"),
            Type("CopilotTokenCache"),
            Type("CopilotTokenCacheOptions"),
        ],
        "./exchange.ts",
    );
    module.item::<TokenOptions>();
    hook_factory(
        module,
        &[
            "requireGitHubToken",
            "captureCopilotStore",
            "NULL_LOGGER",
            "copilotEffect",
            "createCopilotTokenCache",
        ],
    );
    flow(
        module,
        (
            "getCopilotToken",
            &[
                "Read a GitHub credential from any store and acquire a live Copilot API token.",
                "The GitHub credential does not rotate. A custom tokenCache can persist API tokens",
                "in a database; its acquire/invalidate methods own refresh and cache policy.",
                "When tokenCache is supplied, its configuration owns exchange settings.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required(
                    "store",
                    Ty::Union(vec![named("CopilotCredentialStore"), named("CopilotAuthStore")]),
                ),
                Parameter::defaulted("options", named("GetCopilotTokenOptions"), DefaultValue::EmptyObject),
            ],
            promise(named("CopilotApiToken")),
        ),
        "getToken",
        true,
    );
}

const TRANSPORT_HEADERS: [&str; 4] = [
    "export const COPILOT_TRANSPORT_HEADERS: Readonly<Record<string, string>> = Object.freeze({",
    "  'content-type': 'application/json',",
    "  accept: 'text/event-stream',",
    "})",
];

const BUILD_HOOKS: [&str; 20] = [
    "requireCopilotRuntime",
    "createRuntimeHttpProvider",
    "COPILOT_CHAT_PROTOCOL",
    "openAiResponsesProtocol",
    "copilotPolicy",
    "discoveryHooks",
    "resolveCopilotCatalogLimits",
    "COPILOT_ERROR_CODES",
    "COPILOT_BASE_URL",
    "resolveCopilotEditorHeaders",
    "adapterDualProtocol",
    "copilotTokenCacheHooks",
    "COPILOT_RESPONSES_MODEL_PREFIXES",
    "createCopilotEndpointRouter",
    "COPILOT_ROUTE_ID",
    "COPILOT_DISPLAY_NAME",
    "NULL_LOGGER",
    "createCopilotSecrets",
    "copilotProviderFetch",
    "COPILOT_TRANSPORT_HEADERS",
];

pub(super) fn adapter_build(module: &mut Module) {
    link(
        module,
        false,
        &[Value("createRuntimeHttpProvider")],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(
        module,
        false,
        &[Value("createOpenAiChatCompletionsProtocol")],
        "@alvin0/ai-agent-sdk-protocol-openai-chat-completions",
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
        &[Value("copilotPolicy"), Value("requireCopilotRuntime")],
        "./common/runtime.ts",
    );
    link(
        module,
        false,
        &[Value("discoveryHooks"), Value("resolveCopilotCatalogLimits")],
        "./catalog.ts",
    );
    link(
        module,
        false,
        &[Value("COPILOT_ERROR_CODES")],
        "./common/error-codes.ts",
    );
    link(
        module,
        false,
        &[Value("COPILOT_BASE_URL"), Value("resolveCopilotEditorHeaders")],
        "./common/identity.ts",
    );
    link(module, false, &[Value("adapterDualProtocol")], "./dual-protocol.ts");
    link(module, false, &[Value("copilotTokenCacheHooks")], "./token-cache.ts");
    link(
        module,
        false,
        &[
            Value("COPILOT_RESPONSES_MODEL_PREFIXES"),
            Value("createCopilotEndpointRouter"),
        ],
        "./router.ts",
    );
    link(
        module,
        false,
        &[Value("COPILOT_ROUTE_ID"), Value("COPILOT_DISPLAY_NAME")],
        "./adapter-types.ts",
    );
    link(
        module,
        false,
        &[Value("NULL_LOGGER"), Value("createCopilotSecrets")],
        "./adapter-auth.ts",
    );
    link(module, false, &[Value("copilotProviderFetch")], "./adapter-fetch.ts");
    comment(
        module,
        &["Copilot serves first-party models that never answer in `<think>` tags."],
    );
    module.line("const COPILOT_CHAT_PROTOCOL = createOpenAiChatCompletionsProtocol({ thinkTags: false })");
    verbatim(module, &TRANSPORT_HEADERS);
    link(
        module,
        false,
        &[Value("captureExchange"), Value("captureAdapter")],
        "./option-reads.ts",
    );
    let mut hooks = BUILD_HOOKS.iter().map(|name| Hook::Value(name)).collect::<Vec<_>>();
    hooks.extend([Hook::Value("captureExchange"), Hook::Value("captureAdapter")]);
    exported_hooks(module, "copilotBuildHooks", &hooks);
}
