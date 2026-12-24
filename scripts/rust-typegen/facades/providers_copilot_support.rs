//! The last provider-copilot facades: error classes, the OAuth support helpers,
//! adapter credentials, the catalog surface and the error-body fetch.

use super::super::{
    Binding::{Type, Value},
    Docs, Module, Parameter, Signature, applied, field, link, named,
};
use super::antigravity_shape::InertObject;
use super::call_shape::{Arg, Call, Target};
use super::copilot_calls::{RUNTIME, optional, promise, refs};
use crate::render::{Declaration, Item, Type as Ty, docs, literal};

fn hook_factory(module: &mut Module, names: &[&str]) {
    module.line(&format!("const hooks = () => ({{ {} }})", names.join(", ")));
}

fn comment(module: &mut Module, comments: Docs, depth: usize) {
    if !comments.is_empty() {
        module.line(docs(comments, depth).trim_end());
    }
}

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

/// `return copilotPolicy(name, input)`: a pure decision with no host effects.
fn policy(
    module: &mut Module,
    (name, comments): (&'static str, Docs),
    signature: Signature,
    operation: &'static str,
    input: Arg,
) {
    Call {
        name,
        docs: comments,
        signature,
        target: Target::Function("copilotPolicy"),
        args: vec![Arg::Text(operation), input],
        cast: false,
        returns: true,
    }
    .emit(module);
}

fn alias(name: &'static str, comments: Docs, values: &[&'static str]) -> Item {
    Item::Alias {
        exported: true,
        name,
        docs: comments,
        generic: vec![],
        ty: Ty::Union(values.iter().map(|value| literal(value)).collect()),
    }
}

struct CredentialFailure;
impl Declaration for CredentialFailure {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "CopilotCredentialFailure",
            docs: &["A sanitized cause plus the message it is allowed to travel with."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "message",
                    named("string"),
                    true,
                    false,
                    &["SDK-authored text. Never carries a token value, because nothing interpolates one in."],
                ),
                field(
                    "cause",
                    Ty::Union(vec![named("SafeErrorRecord"), named("undefined")]),
                    true,
                    false,
                    &["The cause, reduced to serializable facts; `undefined` when there was none."],
                ),
            ],
        }
    }
}

struct ExchangeKind;
impl Declaration for ExchangeKind {
    fn declaration() -> Item {
        alias(
            "CopilotTokenExchangeFailureKind",
            &["Whether a token-exchange failure can ever succeed on a retry."],
            &["permanent", "transient"],
        )
    }
}

struct DeviceReason;
impl Declaration for DeviceReason {
    fn declaration() -> Item {
        alias(
            "CopilotDeviceLoginReason",
            &["Why a device login ended without a token."],
            &["denied", "expired", "timeout", "aborted", "failed"],
        )
    }
}

/// An `AgentSdkError` subclass whose `super` arguments the bridge derives from the failure.
struct ErrorSubclass {
    name: &'static str,
    comments: Docs,
    property: (&'static str, &'static str, Docs),
    detail: (&'static str, &'static str),
    constructor: Docs,
    action: &'static str,
}

impl ErrorSubclass {
    fn emit(self, module: &mut Module) {
        let (property, ty, property_docs) = self.property;
        let (detail, detail_ty) = self.detail;
        comment(module, self.comments, 0);
        module.line(&format!("export class {} extends AgentSdkError {{", self.name));
        comment(module, property_docs, 1);
        module.line(&format!("  readonly {property}: {ty}"));
        module.line("");
        comment(module, self.constructor, 1);
        let mut parameters = format!("failure: CopilotCredentialFailure, {detail}: {detail_ty}");
        if property != detail {
            parameters.push_str(&format!(", {property}: {ty}"));
        }
        module.line(&format!("  constructor({parameters}) {{"));
        module.line(&format!(
            "    super(...superArgs('{}', failure, {detail}))",
            self.action
        ));
        module.line(&format!("    this.{property} = {property}"));
        module.line("  }");
        module.line("}");
    }
}

pub(super) fn errors(module: &mut Module) {
    module.module_docs(&[
        "The Copilot error taxonomy: the codes this provider owns, the two error",
        "classes that carry a machine-readable classification beside them, and the one",
        "door through which every credential-path error is built.",
        "",
        "## What is deliberately NOT here",
        "",
        "Three situations get an EXISTING code rather than a Copilot one, because a",
        "second code for the same situation forces every consumer to write a second",
        "branch for it:",
        "",
        "- **No credential at all** — `MISSING_CREDENTIAL_CODE` from `packages/core`,",
        "  with a message naming the login command (Requirement 13.4).",
        "- **Abort** — the SDK's existing abort code, {@link MODEL_ERROR_CODES.ABORTED}",
        "  (Requirement 4.6). `CopilotDeviceLoginError` with `reason: 'aborted'` maps to",
        "  it rather than minting a Copilot abort code.",
        "- **HTTP failures of the generation/embedding endpoints** — `MODEL_ERROR_CODES`",
        "  plus `HTTP_PROVIDER_ERROR_CODES`. In particular there is no",
        "  `COPILOT_RATE_LIMIT`: a 429 from Copilot is `RATE_LIMIT`, the same as from",
        "  every other provider (Requirements 13.5, 15.5).",
        "",
        "@module ai-agent-sdk/providers/copilot/errors",
    ]);
    link(
        module,
        false,
        &[
            Value("AgentSdkError"),
            Value("MODEL_ERROR_CODES"),
            Value("ModelError"),
            Value("safeErrorRecord"),
            Type("SafeErrorRecord"),
        ],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[Value("COPILOT_ERROR_CODES"), Type("CopilotErrorCode")],
        "./error-codes.ts",
    );
    link(module, false, &[Value("requireCopilotRuntime")], "./runtime.ts");
    link(
        module,
        true,
        &[Value("COPILOT_ERROR_CODES"), Type("CopilotErrorCode")],
        "./error-codes.ts",
    );
    hook_factory(
        module,
        &[
            "ModelError",
            "safeErrorRecord",
            "MODEL_ERROR_CODES",
            "COPILOT_ERROR_CODES",
        ],
    );
    module.line("type SuperArgs = [message: string, code: string, options?: ErrorOptions]");
    module.line("function superArgs(action: string, failure: CopilotCredentialFailure, detail: string): SuperArgs {");
    module.line(
        "  return requireCopilotRuntime().glue('copilotSurface', [action, [failure, detail]], hooks()) as SuperArgs",
    );
    module.line("}");
    module.item::<CredentialFailure>();
    flow(
        module,
        (
            "credentialFailure",
            &[
                "Build the inputs for an error on the Copilot credential path.",
                "",
                "This is the ONLY door: {@link CopilotTokenExchangeError} and",
                "{@link CopilotDeviceLoginError} take a {@link CopilotCredentialFailure} rather",
                "than a raw `cause`, so there is no code path that can attach an unfiltered",
                "value to a credential-path error. `message` is SDK-authored text; a",
                "`GitHub_User_Token` or a `Copilot_Api_Token` is never interpolated into it, and",
                "response bodies reach `cause` only after the bounded read has replaced every",
                "occurrence of the tokens held in memory with `[REDACTED]` (Requirement 13.7).",
                "@param message - SDK-authored, actionable text. No token values.",
                "@param cause - the caught value, if any; filtered before it is retained.",
                "@returns the sanitized pair an error class accepts.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required("message", named("string")),
                Parameter::optional("cause", named("unknown")),
            ],
            named("CopilotCredentialFailure"),
        ),
        "credentialFailure",
        false,
    );
    module.item::<ExchangeKind>();
    ErrorSubclass {
        name: "CopilotTokenExchangeError",
        comments: &[
            "A `Copilot_Token_Exchange` that did not produce a token.",
            "",
            "`kind` exists because `code` alone does not answer the only question a caller",
            "has to answer next: `TOKEN_EXCHANGE_FAILED` covers both a 5xx worth waiting out",
            "and a 4xx that will fail identically forever.",
        ],
        property: (
            "kind",
            "CopilotTokenExchangeFailureKind",
            &["Retry classification for this failure."],
        ),
        detail: ("code", "CopilotErrorCode"),
        constructor: &[
            "@param failure - message and filtered cause from {@link credentialFailure}.",
            "@param code - the Copilot code for this row of the classification table.",
            "@param kind - whether a retry could ever succeed.",
        ],
        action: "exchangeErrorArgs",
    }
    .emit(module);
    module.item::<DeviceReason>();
    ErrorSubclass {
        name: "CopilotDeviceLoginError",
        comments: &[
            "A device login that ended without a `GitHub_User_Token`.",
            "",
            "The `code` is derived from `reason` rather than passed in, so the two can never",
            "disagree — a caller reading `code` and a caller reading `reason` always see the",
            "same outcome.",
        ],
        property: (
            "reason",
            "CopilotDeviceLoginReason",
            &["The distinguishable reason the flow ended."],
        ),
        detail: ("reason", "CopilotDeviceLoginReason"),
        constructor: &[
            "@param failure - message and filtered cause from {@link credentialFailure}.",
            "@param reason - the outcome; decides the `code`, with `aborted` mapping to",
            "  {@link MODEL_ERROR_CODES.ABORTED} rather than a Copilot-specific code.",
        ],
        action: "deviceErrorArgs",
    }
    .emit(module);
}

fn captured_operation() -> Vec<Parameter> {
    vec![
        Parameter::required("captured", named("CapturedCopilotStore")),
        Parameter::required("operation", named("CredentialOperationOptions")),
    ]
}

pub(super) fn oauth_support(module: &mut Module) {
    link(
        module,
        false,
        &[Type("CredentialOperationOptions")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    module.import("import", &["type CapturedCopilotStore"], "./common/store-capture.ts");
    link(module, false, &[Type("CopilotAuthFile")], "./common/store-types.ts");
    link(module, false, &[Value("DEFAULT_COPILOT_TIMER")], "./oauth-types.ts");
    link(
        module,
        false,
        &[
            Type("CopilotTimer"),
            Type("CopilotOAuthOptions"),
            Type("CopilotStoreSnapshot"),
        ],
        "./oauth-types.ts",
    );
    link(module, false, &[Value("deviceAborted")], "./oauth-errors.ts");
    link(module, false, &[Value("requireCopilotRuntime")], "./common/runtime.ts");
    hook_factory(module, &["DEFAULT_COPILOT_TIMER"]);
    super::super::clock_effect::emit(module, super::super::clock_effect::Clock::Device);
    flow(
        module,
        ("timerOf", &[]),
        Signature::new(
            vec![Parameter::required("options", named("CopilotOAuthOptions"))],
            named("CopilotTimer"),
        ),
        "timerOf",
        false,
    );
    let report = Ty::Callback(vec![], Box::new(named("void")));
    flow(
        module,
        (
            "notify",
            &["Run a progress observer; observers do not own authentication."],
        ),
        Signature::new(vec![Parameter::required("report", report)], named("void")),
        "notify",
        false,
    );
    flow(
        module,
        ("readStore", &[]),
        Signature::new(captured_operation(), promise(named("CopilotStoreSnapshot"))),
        "readStore",
        true,
    );
    let mut commit = captured_operation();
    commit.insert(1, Parameter::required("file", named("CopilotAuthFile")));
    commit.insert(
        2,
        Parameter::required("expectedRevision", Ty::Union(vec![named("string"), named("null")])),
    );
    flow(
        module,
        ("commitStore", &[]),
        Signature::new(commit, promise(named("void"))),
        "commitStore",
        true,
    );
}

const SECRETS: [&str; 6] = [
    "export interface CopilotSecrets {",
    "  /** Record the current value of one of the two tokens. */",
    "  remember(kind: 'github' | 'api', value: string): void",
    "  /** Replace every occurrence of either token with {@link REDACTED}. */",
    "  redact(text: string): string",
    "}",
];

pub(super) fn adapter_auth(module: &mut Module) {
    link(
        module,
        false,
        &[Value("AgentSdkError"), Value("MISSING_CREDENTIAL_CODE")],
        "@alvin0/ai-agent-sdk-core",
    );
    module.import(
        "import",
        &["type CredentialOperationOptions", "type SdkLogger"],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[Value("requireGitHubToken"), Type("CopilotCredentialSnapshot")],
        "./auth.ts",
    );
    module.import("import", &["type CapturedCopilotStore"], "./common/store-capture.ts");
    link(module, false, &[Type("CopilotAuthFile")], "./common/store-types.ts");
    link(
        module,
        false,
        &[Value("copilotPolicy"), Value("requireCopilotRuntime")],
        "./common/runtime.ts",
    );
    comment(
        module,
        &["Never-aborting logger sink for a resolve that arrives without a context."],
        0,
    );
    InertObject {
        name: "NULL_LOGGER",
        ty: named("SdkLogger"),
        reflexive: "child",
        methods: &["trace", "debug", "info", "warn", "error", "fatal"],
    }
    .emit(module);
    hook_factory(
        module,
        &[
            "AgentSdkError",
            "MISSING_CREDENTIAL_CODE",
            "requireGitHubToken",
            "copilotPolicy",
        ],
    );
    flow(
        module,
        (
            "readCopilotSnapshot",
            &[
                "Read the credential store once, through whichever variant was captured.",
                "",
                "The read/write variant has no revisions, so its snapshot revision is `null` —",
                "which the token cache compares just as strictly as a real revision, it simply",
                "never changes on its own.",
                "@param captured - the captured store.",
                "@param operation - the calling operation, whose signal bounds the read.",
                "@returns the file, its revision and the store label, as one snapshot.",
                "@throws AgentSdkError with the SDK's missing-credential code when the store is",
                "  empty (Requirement 13.4).",
            ],
        ),
        Signature::new(captured_operation(), promise(named("CopilotCredentialSnapshot"))),
        "readSnapshot",
        true,
    );
    flow(
        module,
        (
            "requireCopilotFile",
            &[
                "Demand a credential file, reusing the one message that says how to get one.",
                "",
                "`requireGitHubToken` owns the message and the code for all three shapes of \"no",
                "credential\", so it is asked first. The throw after it is UNREACHABLE — an",
                "absent file already failed there — and exists only so the type narrows without",
                "a non-null assertion.",
                "@param file - the file the store returned, or `undefined` for an empty store.",
                "@param label - the store location named in the diagnostic.",
                "@returns the file.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required("file", optional("CopilotAuthFile")),
                Parameter::required("label", named("string")),
            ],
            named("CopilotAuthFile"),
        ),
        "requireFile",
        false,
    );
    comment(
        module,
        &[
            "The two token values currently held in memory, and the redaction that uses them.",
            "",
            "Two slots rather than a growing set: there is exactly one long-lived token and",
            "one API token in play at a time, and a set that only ever grows would be a",
            "credential leak of its own making.",
        ],
        0,
    );
    for line in SECRETS {
        module.line(line);
    }
    flow(
        module,
        ("createCopilotSecrets", &["Build the two-slot secret registry."]),
        Signature::new(vec![], named("CopilotSecrets")),
        "secrets",
        false,
    );
    flow(
        module,
        (
            "randomId",
            &["A client-side correlation id; carries nothing about the account or the prompt."],
        ),
        Signature::new(vec![], named("string")),
        "randomId",
        false,
    );
}

pub(super) fn catalog(module: &mut Module) {
    module.module_docs(&[
        "`Copilot_Catalog`: read `GET /models`, then PARTITION what came back.",
        "",
        "Discovery is the right default for this surface (Requirement 8.1): which models",
        "an account may call depends on its plan, on its organisation's policy, and on",
        "the editor identity the request presents, so no hardcoded list is correct for",
        "two accounts at once. Passing `models` explicitly skips discovery entirely",
        "(Requirement 8.5) — that decision belongs to the adapter, which simply does not",
        "call this module in that case.",
        "",
        "## Two levels of wrongness, two different answers",
        "",
        "The defensive read runs in a fixed order, and the order IS the contract:",
        "",
        "```text",
        "1. redirect (every shape)                       ⇒ COPILOT_REDIRECT_REJECTED",
        "2. declared content-length over the limit       ⇒ RangeError, body cancelled",
        "3. accumulated bytes/chunks over the limit      ⇒ RangeError, reader cancelled",
        "4. body is not JSON, root is not an object,",
        "   or `data` is not an array                    ⇒ COPILOT_CATALOG_MALFORMED",
        "5. entry count over maxCatalogModels            ⇒ COPILOT_CATALOG_MALFORMED",
        "6. entry: id is not a non-empty string          ⇒ omitted 'model-id-missing'",
        "7. entry: capabilities.type unrecognized        ⇒ omitted 'capability-type-unrecognized'",
        "```",
        "",
        "Steps 4 and 5 are STRUCTURAL, and a structural mismatch is an error rather than",
        "a starting point for a guess (Requirement 8.8): a model list inferred from a",
        "body this SDK could not read is a list nobody can be held to. Steps 6 and 7 are",
        "at ENTRY level, and there the entry is dropped while the rest of the catalog",
        "survives — one unfamiliar entry must not kill every model that still works.",
        "",
        "Dropping rather than listing-with-a-flag is the same judgement in the other",
        "direction (Requirements 9.4, 9.5): listing a model this SDK cannot dispatch is",
        "worse than not listing it, because it shows up in a selector and then fails at",
        "call time, far from the cause.",
        "",
        "## Metadata is translated, never invented",
        "",
        "Every field of {@link ProviderCatalogModel} is filled only from a field the",
        "endpoint actually supplied (Requirement 8.4). The trap is",
        "`inputModalities`: with no vision signal at all the field is ABSENT, NOT",
        "`['text']`. An explicit list without `image` is a NEGATIVE claim the registry",
        "acts on — it projects images to text — so inventing `['text']` would silently",
        "strip images from every request to a model that may well accept them. Absent",
        "means unknown, and unknown is what the endpoint said.",
        "",
        "`declaredEndpoint` follows the same rule and stays `undefined` when the catalog",
        "discloses nothing. `undefined` is NOT \"not supported\"; the router treats the two",
        "states differently (Requirement 8.6).",
        "",
        "## The catalog is advisory",
        "",
        "`omitted` does not fail anything. A dispatched request to an omitted id still",
        "goes out — it just takes the router's default branch — and a real error from the",
        "endpoint remains the final word whenever metadata and behaviour disagree",
        "(Requirement 8.6).",
        "",
        "@module ai-agent-sdk/providers/copilot/catalog",
    ]);
    link(
        module,
        false,
        &[Value("copilotPolicy"), Value("requireCopilotRuntime")],
        "./common/runtime.ts",
    );
    link(module, false, &[Value("copilotContext")], "./common/runtime.ts");
    link(
        module,
        false,
        &[Type("RuntimeModelDiscoveryContext")],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(module, false, &[Value("COPILOT_BASE_URL")], "./common/identity.ts");
    link(module, false, &[Value("COPILOT_CATALOG_PATH")], "./catalog-types.ts");
    link(
        module,
        false,
        &[Type("CopilotCatalogSnapshot"), Type("CopilotCatalogLimits")],
        "./catalog-types.ts",
    );
    link(
        module,
        true,
        &[
            Value("COPILOT_CATALOG_PATH"),
            Value("COPILOT_DEFAULT_MAX_CATALOG_BYTES"),
            Value("COPILOT_DEFAULT_MAX_CATALOG_MODELS"),
            Value("COPILOT_DEFAULT_MAX_CATALOG_CHUNKS"),
            Value("COPILOT_DEFAULT_CATALOG_TIMEOUT_MS"),
        ],
        "./catalog-types.ts",
    );
    link(
        module,
        true,
        &[
            Type("CopilotEndpoint"),
            Type("CopilotOmitReason"),
            Type("CopilotOmittedModel"),
            Type("CopilotGenerationModel"),
            Type("CopilotEmbeddingModel"),
            Type("CopilotCatalogSnapshot"),
            Type("CopilotCatalogLimits"),
            Type("CopilotCatalogOptions"),
        ],
        "./catalog-types.ts",
    );
    link(
        module,
        true,
        &[
            Value("resolveCopilotCatalogLimits"),
            Value("copilotCatalogCacheOptions"),
        ],
        "./catalog-options.ts",
    );
    let fetch = Ty::Query("globalThis.fetch");
    Call {
        name: "discoverCopilotModels",
        docs: &[
            "Read `GET {baseUrl}/models` and partition it.",
            "",
            "The base URL is re-pinned here from `context.baseUrl` rather than trusted as a",
            "string: the catalog is the first Copilot call an adapter makes, and a pin",
            "compared before dispatch is the only check that runs before the resolved",
            "`Authorization` header leaves the process.",
            "@param context - the discovery context `provider-http` supplies: base URL,",
            "  already-resolved headers, and the operation's signal.",
            "@param limits - bounds from {@link resolveCopilotCatalogLimits}.",
            "@param fetchImpl - HTTP implementation, injected for tests and non-browser runtimes.",
            "@returns the partitioned snapshot; an empty one when the endpoint answered a",
            "  non-2xx status, because a catalog that could not be fetched is advisory too.",
            "@throws AgentSdkError with `COPILOT_REDIRECT_REJECTED` on any redirect shape, or",
            "  `COPILOT_CATALOG_MALFORMED` when the response is the wrong shape structurally.",
            "@throws RangeError when the response exceeds a configured bound.",
        ],
        signature: Signature::new(
            vec![
                Parameter::required("context", named("RuntimeModelDiscoveryContext")),
                Parameter::required("limits", named("CopilotCatalogLimits")),
                Parameter::required("fetchImpl", fetch),
            ],
            promise(named("CopilotCatalogSnapshot")),
        ),
        target: RUNTIME,
        args: vec![
            Arg::Text("copilotCatalog"),
            Arg::Array(vec![Arg::Ref("context"), Arg::Ref("limits"), Arg::Ref("fetchImpl")]),
            Arg::Ref("hooks"),
        ],
        cast: true,
        returns: true,
    }
    .emit_async(module, vec![]);
    Call {
        name: "partitionCopilotCatalog",
        docs: &[
            "Partition an already-read catalog body.",
            "",
            "Exported separately from the fetch so the partition is testable — and readable —",
            "as what it is: a pure function from a parsed body to three lists.",
            "@param body - the parsed root object of the catalog response.",
            "@param maxModels - entry-count ceiling; exceeding it is structural, not per-entry.",
            "@returns the partitioned snapshot.",
            "@throws AgentSdkError with `COPILOT_CATALOG_MALFORMED` when `data` is not an",
            "  array or holds more than `maxModels` entries.",
        ],
        signature: Signature::new(
            vec![
                Parameter::required("body", applied("Record", vec![named("string"), named("unknown")])),
                Parameter::required("maxModels", named("number")),
            ],
            named("CopilotCatalogSnapshot"),
        ),
        target: RUNTIME,
        args: vec![
            Arg::Text("copilotPartitionCatalog"),
            Arg::Array(vec![Arg::Ref("body"), Arg::Ref("maxModels")]),
            Arg::Ref("hooks"),
        ],
        cast: true,
        returns: true,
    }
    .emit(module);
    module.line("const TEXT_AND_IMAGE = Object.freeze(['text', 'image'] as const)");
    policy(
        module,
        ("parseCatalogBody", &[]),
        Signature::new(
            vec![Parameter::required("text", named("string"))],
            applied("Record", vec![named("string"), named("unknown")]),
        ),
        "parseCatalog",
        Arg::Ref("text"),
    );
    module.line("const hooks: object = { copilotPolicy, copilotContext, TEXT_AND_IMAGE,");
    module.line("  base: COPILOT_BASE_URL, path: COPILOT_CATALOG_PATH }");
    module.line("export { hooks as discoveryHooks }");
}

pub(super) fn adapter_fetch(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("copilotContext"),
            Value("copilotPolicy"),
            Value("requireCopilotRuntime"),
        ],
        "./common/runtime.ts",
    );
    link(
        module,
        false,
        &[Type("CopilotProviderOptions"), Type("CopilotLegacyProviderOptions")],
        "./adapter-types.ts",
    );
    link(module, false, &[Type("CopilotSecrets")], "./adapter-auth.ts");
    module.line("const hooks = () => ({ ...copilotContext(), DEFAULT_MAX_ERROR_BODY_BYTES })");
    flow(
        module,
        (
            "copilotProviderFetch",
            &[
                "The fetch the provider dispatches through: identical to the injected one,",
                "except that an error body is redacted — and, for the one case the endpoint is",
                "known to be unhelpful about, explained — before anything retains it.",
                "",
                "Why here and not in an error mapper: `provider-http` puts the raw error body",
                "into the failure's `cause`, and by the time a mapper sees it the text is",
                "already retained. Redacting at the transport is the only point that runs BEFORE",
                "that, and an endpoint echoing the `Authorization` header back in an error body",
                "is something that has actually happened (Requirement 13.7).",
                "",
                "What is deliberately NOT touched:",
                "",
                "- **Successful responses.** The body is a live SSE stream and must reach the",
                "  pipeline unread and unwrapped.",
                "- **Redirects, in every shape.** Rebuilding a `Response` loses `type`,",
                "  `redirected` and `url` — the three signals the transport's redirect guard",
                "  reads — so anything that is not a 4xx/5xx passes through untouched and the",
                "  guard still sees the original (Requirement 7.8).",
                "@param options - read for the injected fetch and the error-body bound.",
                "@param secrets - the live token values to redact.",
                "@returns a fetch implementation to hand to the runtime provider.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required(
                    "options",
                    Ty::Union(vec![
                        named("CopilotProviderOptions"),
                        named("CopilotLegacyProviderOptions"),
                    ]),
                ),
                Parameter::required("secrets", named("CopilotSecrets")),
            ],
            Ty::Query("globalThis.fetch"),
        ),
        "providerFetch",
        false,
    );
    flow(
        module,
        (
            "readErrorBody",
            &[
                "Read an error body up to a byte bound, marking a truncation rather than hiding it.",
                "@param response - the non-success response.",
                "@param maxBytes - the configured bound (Requirement 13.6).",
                "@returns the decoded text, truncated with a note when it hit the bound.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required("response", named("Response")),
                Parameter::required("maxBytes", named("number")),
                Parameter::optional("signal", named("AbortSignal")),
            ],
            promise(named("string")),
        ),
        "readErrorBody",
        true,
    );
    policy(
        module,
        (
            "isMissingEditorHeaderFailure",
            &[
                "Whether a failure looks like the endpoint refusing a request for a missing",
                "editor header.",
                "",
                "Matched BROADLY on purpose. The endpoint's wording is not a contract — it is",
                "one sentence that can be rephrased at any time — so this looks for the header",
                "names in any plausible spelling, or for the word \"editor\" beside a complaint",
                "about a header. It is also bounded to status 400: a 400 that says nothing about",
                "editors keeps `REQUEST_INVALID` from the shared mapping rather than being",
                "relabelled into a Copilot-specific failure it is not (Requirement 2.5).",
                "@param status - the response status.",
                "@param detail - the provider's error text, joined by the shared parser.",
                "@returns true when the missing-header diagnosis is warranted.",
            ],
        ),
        Signature::new(
            vec![
                Parameter::required("status", named("number")),
                Parameter::required("detail", named("string")),
            ],
            named("boolean"),
        ),
        "missingEditorHeader",
        Arg::Record(vec![("status", Arg::Ref("status")), ("detail", Arg::Ref("detail"))]),
    );
    policy(
        module,
        (
            "editorHeaderDiagnostic",
            &[
                "Wrap the endpoint's 400 in a body that names both headers and how to set them.",
                "",
                "The endpoint's own text is kept beside it rather than replaced: it is the",
                "evidence, and the shared classifier reads it too.",
                "@param endpointText - the endpoint's error body, already redacted.",
                "@returns a JSON error body carrying the SDK-authored diagnosis.",
            ],
        ),
        Signature::new(
            vec![Parameter::required("endpointText", named("string"))],
            named("string"),
        ),
        "editorHeaderDiagnostic",
        Arg::Ref("endpointText"),
    );
    comment(
        module,
        &["Bytes read from a non-success response when the caller configures no bound."],
        0,
    );
    module.line("export const DEFAULT_MAX_ERROR_BODY_BYTES: number = 1048576");
}
