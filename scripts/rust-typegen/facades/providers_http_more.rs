//! provider-http facades, part two: boundary failures, wire bodies, model context policy,
//! configuration snapshots, body merges, the transport helpers and the adapter classes.

use super::super::{
    Binding::{Type, Value},
    DefaultValue, Module, Parameter, Signature, link, named,
};
use super::codex_surface::{comment, hook_factory, verbatim};
use super::http_surface::{Member, Method, bounded, class, class_members, direct, headers, surface};
use crate::companions::provider_http as companion;
use crate::render::Type as Ty;

pub(super) fn failure(module: &mut Module) {
    link(module, false, &[Value("ModelError")], "@alvin0/ai-agent-sdk-core");
    link(module, false, &[Value("policy")], "./policy.ts");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    hook_factory(module, &["policy", "ModelError"]);
    let signature = Signature::new(
        vec![
            Parameter::required("value", named("unknown")),
            Parameter::required("fallbackMessage", named("string")),
        ],
        named("ModelError"),
    );
    surface(
        module,
        (
            "normalizeHttpBoundaryError",
            &["Normalize a foreign provider failure without evaluating its accessors."],
        ),
        signature,
        "failure",
    );
}

pub(super) fn wire_body(module: &mut Module) {
    link(module, false, &[Value("ModelError")], "@alvin0/ai-agent-sdk-core");
    link(module, false, &[Value("HTTP_PROVIDER_ERROR_CODES")], "./config.ts");
    link(module, false, &[Value("snapshotJsonObject")], "./json-snapshot.ts");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    module.line("const hooks = () => ({ ModelError, snapshotJsonObject, codes: HTTP_PROVIDER_ERROR_CODES })");
    let signature = Signature::new(
        vec![
            Parameter::required("value", named("unknown")),
            Parameter::required("maxBytes", named("number")),
        ],
        named("Readonly<Record<string, unknown>>"),
    );
    surface(
        module,
        (
            "snapshotWireBody",
            &["Validate and detach one synchronous protocol JSON object before dispatch."],
        ),
        signature,
        "wireBody",
    );
}

pub(super) fn context_policy(module: &mut Module) {
    module.line("import { policy as providerPolicy } from '../common/policy.ts'");
    link(
        module,
        false,
        &[Type("ModelContext"), Type("ResolvedModelInfo")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Type("ProviderCatalogModel")], "./http-adapter.ts");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    module.line("const hooks = () => ({ policy: providerPolicy })");
    verbatim(
        module,
        r##"/** Context facts only: never advertises models or guesses their capabilities. */
export interface ModelContextPolicy {
  readonly defaultContextWindow: number
  readonly maxContextWindow?: number
  readonly standardPriceInputTokens?: number
}"##,
    );
    verbatim(
        module,
        r##"export interface ModelContextPolicyOptions {
  readonly baseUrl?: string
  readonly models?: readonly ProviderCatalogModel[]
  readonly defaultContextWindow?: number
}"##,
    );
    let signature = Signature::new(
        vec![
            Parameter::required("info", named("ContextModelInfo")),
            Parameter::required("policy", named("ModelContextPolicy | undefined")),
            Parameter::optional("configured", named("ProviderCatalogModel")),
            Parameter::optional("providerOverride", named("number")),
        ],
        named("ResolvedModelInfo"),
    );
    surface(module, ("applyModelContextPolicy", &[]), signature, "contextPolicy");
    let signature = Signature::new(
        vec![
            Parameter::required("policies", named("Readonly<Record<string, ModelContextPolicy>>")),
            Parameter::required("models", named("readonly ProviderCatalogModel[] | undefined")),
            Parameter::optional("providerOverride", named("number")),
        ],
        named("(info: ResolvedModelInfo) => ResolvedModelInfo"),
    );
    surface(
        module,
        (
            "createModelContextPolicy",
            &["Capture configuration so later caller mutations cannot change model resolution."],
        ),
        signature,
        "contextPolicyFactory",
    );
    verbatim(
        module,
        r##"type ContextModelInfo = Omit<ResolvedModelInfo, 'context'> & { readonly context?: Partial<ModelContext> }"##,
    );
}

pub(super) fn configuration_snapshot(module: &mut Module) {
    link(module, false, &[Type("HttpProviderOptions")], "./http-options.ts");
    link(module, false, &[Value("boundedCatalog")], "./configuration-support.ts");
    link(module, false, &[Value("policy")], "../common/policy.ts");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    hook_factory(module, &["policy", "boundedCatalog"]);
    let mut signature = Signature::new(
        vec![Parameter::required("options", named("HttpProviderOptions<Dialect>"))],
        named("HttpProviderOptions<Dialect>"),
    );
    signature.generic = vec![bounded("Dialect", named("object"))];
    surface(module, ("snapshotConfiguration", &[]), signature, "configuration");
}

pub(super) fn body_merge(module: &mut Module) {
    link(module, false, &[Value("policy")], "./policy.ts");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    hook_factory(module, &["policy"]);
    let signature = Signature::new(
        vec![
            Parameter::required("base", named("unknown")),
            Parameter::required("override", named("Readonly<Record<string, unknown>>")),
        ],
        named("Record<string, unknown>"),
    );
    surface(module, ("mergeRequestBody", &[]), signature, "mergeBody");
}

pub(super) fn policy(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    module.line("type Effect = (input: any) => unknown");
    module.line(
        "export function policy<T>(operation: string, input: unknown, effects: Record<string, Effect> = {}): T {",
    );
    module.line("  return requireProviderHttpRuntime().family.policy<T>(operation, input, effects)");
    module.line("}");
}

pub(super) fn transport_http(module: &mut Module) {
    link(
        module,
        false,
        &[Value("ModelError"), Type("ModelFailure"), Type("SafeErrorRecord")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Value("requireProviderHttpRuntime")], "./bridge.ts");
    link(module, false, &[Value("httpHooks")], "./http-race.ts");
    link(
        module,
        true,
        &[Value("raceWithSignal"), Value("withAbortSignal")],
        "./http-race.ts",
    );
    let signature = Signature::new(
        vec![Parameter::required("response", named("Response"))],
        named("Promise<void>"),
    );
    direct(
        module,
        (
            "cancelResponseBody",
            &["Release an unlocked response body with a bounded wait."],
        ),
        signature,
        "httpCancelBody",
        "httpHooks",
    );
    let signature = Signature::new(
        vec![
            Parameter::required("baseUrl", named("string")),
            Parameter::required("path", named("string")),
            Parameter::required("allowInsecureHttp", named("boolean")),
        ],
        named("URL"),
    );
    direct(
        module,
        (
            "endpointUrl",
            &["Join a base URL and path, validating transport and origin."],
        ),
        signature,
        "httpEndpoint",
        "httpHooks",
    );
    let signature = Signature::new(
        vec![Parameter::required("failure", named("ModelFailure"))],
        named("SafeErrorRecord"),
    );
    direct(
        module,
        ("safeProviderFailure", &[]),
        signature,
        "httpSafeFailure",
        "httpHooks",
    );
    let names = || Parameter::defaulted("sensitive", named("readonly string[]"), DefaultValue::Ref("[]"));
    let mut sensitive = names();
    sensitive.name = "sensitiveHeaderNames";
    let signature = Signature::new(
        vec![Parameter::required("headers", headers()), sensitive],
        named("Record<string, string>"),
    );
    direct(
        module,
        ("redactHeaders", &[]),
        signature,
        "httpRedactHeaders",
        "httpHooks",
    );
    let mut sensitive = names();
    sensitive.name = "sensitiveParamNames";
    let signature = Signature::new(
        vec![Parameter::required("url", named("string")), sensitive],
        named("string"),
    );
    direct(
        module,
        ("redactQueryUrl", &[]),
        signature,
        "httpRedactQuery",
        "httpHooks",
    );
    let signature = Signature::new(
        vec![
            Parameter::required("displayName", named("string")),
            Parameter::required("cause", named("unknown")),
        ],
        named("ModelError"),
    );
    direct(module, ("abortError", &[]), signature, "httpAbortError", "httpHooks");
}

pub(super) fn http_types(module: &mut Module) {
    link(module, false, &[Type("GenerateOptions")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Value("isNativeToolSchema")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[
            Type("ModelModality"),
            Type("ModelReasoningInfo"),
            Type("ResolvedModelInfo"),
        ],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Type("NativeToolName")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Type("HttpTransportConnection")],
        "../transport/connection.ts",
    );
    link(module, false, &[Value("policy")], "../common/policy.ts");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    link(module, false, &[Type("SseEvent")], "../stream/sse.ts");
    hook_factory(module, &["policy", "isNativeToolSchema"]);
    comment(
        module,
        &["Default idle bound: five minutes without a single byte is a hung stream."],
        0,
    );
    module.line("export const DEFAULT_STREAM_IDLE_TIMEOUT_MS = 300000");
    companion::base_http_types::emit_0(module);
    let signature = Signature::new(
        vec![
            Parameter::required("connection", named("HttpConnection")),
            Parameter::optional("options", named("Pick<GenerateOptions, 'tools'>")),
        ],
        named("ResolvedSseLimits"),
    );
    surface(
        module,
        (
            "resolveSseLimits",
            &[
                "Resolve the SSE bounds before any transport work starts.",
                "",
                "Deliberately validated in the pipeline and not inside `decodeSse`: an",
                "unusable bound is a configuration error, and configuration errors must not",
                "arrive after a provider attempt has been opened and a request sent.",
                "@param connection - the snapshot this call is bound to.",
                "@param options - the call; one that requests image generation gets the",
                "  image per-event default unless the connection sets its own bound.",
                "@returns defaulted, validated event bounds.",
            ],
        ),
        signature,
        "sseLimits",
    );
}

const BINDING: &str = "type Binding = Pick<ModelAdapter, 'providerInfo' | 'providerRetryPolicy' | 'listModels' | 'modelCatalog' | 'resolveModel' | 'prepareCall' | 'stream'>";

pub(super) fn field_fallback(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    link(module, false, &[Value("policy")], "../common/policy.ts");
    let core = [
        Value("ModelAdapter"),
        Type("GenerateOptions"),
        Type("ModelCatalogOptions"),
        Type("ModelCatalogSnapshot"),
        Type("ModelInfo"),
        Type("ModelInvocationContext"),
        Type("PreparedAdapterCall"),
        Type("ProviderInfo"),
        Type("ResolvedModelInfo"),
        Type("ResolvedRetryPolicy"),
        Type("StreamChunk"),
    ];
    link(module, false, &core, "@alvin0/ai-agent-sdk-core");
    link(module, false, &[Value("delegate")], "./field-fallback-delegate.ts");
    companion::configurable_field_fallback::emit_0(module);
    module.line(BINDING);
    let init = Signature::new(
        vec![
            Parameter::required("withField", named("ModelAdapter")),
            Parameter::required("withoutField", named("ModelAdapter")),
            Parameter::required("options", named("FieldFallbackOptions")),
        ],
        Ty::Defaulted,
    );
    let method = |head: &'static str, name: &'static str, signature: Signature, body: &'static str| Method {
        docs: &[],
        head,
        name,
        signature,
        body,
    };
    class(
        module,
        (&[], "export class FieldFallbackAdapter extends ModelAdapter"),
        &["readonly #bridge: Binding"],
        vec![
            method(
                "",
                "constructor",
                init,
                "super(); this.#bridge = requireProviderHttpRuntime().glue('fieldFallbackBind', [this, {args}], { delegate, policy }) as Binding",
            ),
            method(
                "override ",
                "providerInfo",
                Signature::new(
                    vec![Parameter::required("provider", named("string"))],
                    named("ProviderInfo"),
                ),
                "return this.#bridge.providerInfo({args})",
            ),
            method(
                "override ",
                "providerRetryPolicy",
                Signature::new(
                    vec![Parameter::required("provider", named("string"))],
                    named("ResolvedRetryPolicy | undefined"),
                ),
                "return this.#bridge.providerRetryPolicy({args})",
            ),
            method(
                "override ",
                "listModels",
                Signature::new(
                    vec![
                        Parameter::required("provider", named("string")),
                        Parameter::optional("signal", named("AbortSignal")),
                    ],
                    named("Promise<readonly ModelInfo[]>"),
                ),
                "return this.#bridge.listModels({args})",
            ),
            method(
                "override ",
                "modelCatalog",
                Signature::new(
                    vec![
                        Parameter::required("provider", named("string")),
                        Parameter::defaulted("options", named("ModelCatalogOptions"), DefaultValue::EmptyObject),
                    ],
                    named("Promise<ModelCatalogSnapshot>"),
                ),
                "return this.#bridge.modelCatalog({args})",
            ),
            method(
                "override ",
                "resolveModel",
                Signature::new(
                    vec![
                        Parameter::required("provider", named("string")),
                        Parameter::required("model", named("string")),
                        Parameter::optional("signal", named("AbortSignal")),
                    ],
                    named("Promise<ResolvedModelInfo>"),
                ),
                "return this.#bridge.resolveModel({args})",
            ),
            method(
                "override async ",
                "prepareCall",
                Signature::new(
                    vec![
                        Parameter::required("provider", named("string")),
                        Parameter::required("model", named("string")),
                        Parameter::optional("signal", named("AbortSignal")),
                        Parameter::optional("context", named("ModelInvocationContext")),
                    ],
                    named("Promise<PreparedAdapterCall>"),
                ),
                "return this.#bridge.prepareCall({args})",
            ),
            method(
                "override ",
                "stream",
                Signature::new(
                    vec![
                        Parameter::required("options", named("GenerateOptions")),
                        Parameter::optional("context", named("ModelInvocationContext")),
                    ],
                    named("AsyncIterable<StreamChunk>"),
                ),
                "return this.#bridge.stream({args})",
            ),
        ],
    );
    module.line("Object.defineProperty(FieldFallbackAdapter.prototype, Symbol.for('@alvin0/ai-agent-sdk/provider-http-history-packet'), { value: true })");
}

const PLATFORM: [&str; 4] = [
    "const platform = { capture: captureTransportConnection, catalog: catalogModelInfo, configuredMethods, isNativeToolSchema, codec: adapterCodec,",
    "  errorCode: adapterErrorCode, translator: TranslateBridge, requestUnread: isRequestLogUnread, responseUnread: isResponseLogUnread,",
    "  log: logRecord, bridgeHooks, resolving: resolvingBridge, race: raceWithSignal, abort: abortError }",
    "const httpAdapter = (receiver: object) => requireProviderHttpRuntime().adapter(receiver, HttpModelAdapter.prototype, platform)",
];

fn http_adapter_links(module: &mut Module) {
    let core = [
        Value("ModelAdapter"),
        Type("GenerateOptions"),
        Type("ModelInfo"),
        Type("ModelInvocationContext"),
        Type("PreparedAdapterCall"),
        Type("ProviderInfo"),
        Type("ResolvedModelInfo"),
        Type("StreamChunk"),
    ];
    link(module, false, &core, "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Value("isNativeToolSchema")],
        "@alvin0/ai-agent-sdk-core",
    );
    let types = [
        Type("HttpConnection"),
        Type("ProviderRequest"),
        Type("ProviderRequestLogRecord"),
        Type("ProviderResponseLogRecord"),
    ];
    link(module, false, &types, "./http-types.ts");
    link(module, false, &[Value("isRequestLogUnread")], "./request-log.ts");
    link(module, false, &[Value("isResponseLogUnread")], "./response-log.ts");
    link(
        module,
        false,
        &[Value("captureTransportConnection")],
        "../transport/connection.ts",
    );
    let bridge = [
        Value("logRecord"),
        Value("bridgeHooks"),
        Value("requireProviderHttpRuntime"),
        Value("resolvingBridge"),
    ];
    link(module, false, &bridge, "../transport/bridge.ts");
    link(
        module,
        false,
        &[
            Value("adapterCodec"),
            Value("adapterErrorCode"),
            Value("configuredMethods"),
        ],
        "../protocol/codec-marker.ts",
    );
    link(module, false, &[Value("TranslateBridge")], "./translate-bridge.ts");
    link(module, false, &[Value("httpErrorCode")], "./http-errors.ts");
    let transport = [
        Value("abortError"),
        Value("catalogModelInfo"),
        Value("raceWithSignal"),
        Value("resolvedCatalogModelInfo"),
    ];
    link(module, false, &transport, "./transport.ts");
    link(module, false, &[Value("policy")], "../common/policy.ts");
    link(module, false, &[Type("SseEvent")], "../stream/sse.ts");
    link(module, false, &[Type("ProviderProtocolChunk")], "../stream/types.ts");
    link(module, true, &[Value("redactHeaders")], "./transport.ts");
    let limits = [
        Value("DEFAULT_MAX_ERROR_BODY_BYTES"),
        Value("DEFAULT_MAX_REQUEST_BYTES"),
        Value("DEFAULT_MAX_RESPONSE_BYTES"),
        Value("DEFAULT_MAX_RESPONSE_CHUNKS"),
        Value("DEFAULT_REQUEST_LOGGER_TIMEOUT_MS"),
        Value("DEFAULT_REQUEST_TIMEOUT_MS"),
    ];
    link(module, true, &limits, "../transport/limits.ts");
    link(
        module,
        true,
        &[Value("DEFAULT_STREAM_IDLE_TIMEOUT_MS")],
        "./http-types.ts",
    );
    let exported = [
        Type("ProviderCatalogModel"),
        Type("HttpConnection"),
        Type("ProviderRequest"),
        Type("ProviderRequestLogRecord"),
        Type("ProviderRequestLogger"),
        Type("ProviderResponseLogRecord"),
        Type("ProviderResponseLogger"),
    ];
    link(module, true, &exported, "./http-types.ts");
}

pub(super) fn http_adapter(module: &mut Module) {
    http_adapter_links(module);
    for line in PLATFORM {
        module.line(line);
    }
    class_members(
        module,
        (
            &["Base for every HTTP provider adapter in this package."],
            "export abstract class HttpModelAdapter extends ModelAdapter",
        ),
        vec![
            Member::Field(
                &["Human-readable provider name reported by {@link providerInfo}."],
                "protected abstract readonly displayName: string",
            ),
            Member::Method(Method {
                docs: &[
                    "Capture the connection facts for one operation.",
                    "",
                    "Called once per operation and never re-read mid-request. Resolve the",
                    "credential here, together with the endpoint.",
                    "@param provider - the route being served.",
                    "@param signal - cancellation for any I/O this resolution performs.",
                    "@param context - correlation/accounting context, when the caller has one.",
                    "@param model - the exact model id, when the caller already knows it (absent",
                    "  for `listModels()`, which resolves a connection before any one model is",
                    "  chosen).",
                ],
                head: "protected abstract ",
                name: "connect",
                signature: Signature::new(
                    vec![
                        Parameter::required("provider", named("string")),
                        Parameter::optional("signal", named("AbortSignal")),
                        Parameter::optional("context", named("ModelInvocationContext")),
                        Parameter::optional("model", named("string")),
                    ],
                    named("Promise<HttpConnection>"),
                ),
                body: "abstract",
            }),
            Member::Method(Method {
                docs: &["Path appended to {@link HttpConnection.baseUrl}, e.g. `/v1/messages`."],
                head: "protected abstract ",
                name: "endpointPath",
                signature: Signature::new(
                    vec![Parameter::required("request", named("ProviderRequest"))],
                    named("string"),
                ),
                body: "abstract",
            }),
            Member::Method(Method {
                docs: &["Convert the normalized request into this provider's wire JSON."],
                head: "protected abstract ",
                name: "buildBody",
                signature: Signature::new(
                    vec![Parameter::required("request", named("ProviderRequest"))],
                    named("Promise<unknown> | unknown"),
                ),
                body: "abstract",
            }),
            Member::Method(Method {
                docs: &[
                    "Convert this provider's SSE events into the SDK's chunk protocol.",
                    "",
                    "Owns termination: this generator decides what ends the stream (a `[DONE]`",
                    "sentinel, a named terminal event, or end of body) and must raise",
                    "`STREAM_CLOSED` when the body ends before the provider said it was finished.",
                ],
                head: "protected abstract ",
                name: "translate",
                signature: Signature::new(
                    vec![
                        Parameter::required("events", named("AsyncIterable<SseEvent>")),
                        Parameter::required("request", named("ProviderRequest")),
                    ],
                    named("AsyncGenerator<ProviderProtocolChunk>"),
                ),
                body: "abstract",
            }),
            Member::Method(Method {
                docs: &[
                    "Extra headers merged in by the base pipeline. Override to change `accept`.",
                    "@returns headers applied beneath {@link HttpConnection.headers}.",
                ],
                head: "protected ",
                name: "baseHeaders",
                signature: Signature::new(vec![], named("Record<string, string>")),
                body: "return policy('adapterBaseHeaders', null)",
            }),
            Member::Method(Method {
                docs: &[
                    "Observe an exact, credential-redacted wire request before dispatch.",
                    "",
                    "The default is a no-op so library users do not silently persist prompts.",
                    "Implementations should treat this as diagnostics, not a dispatch veto.",
                    "@deprecated High-risk compatibility diagnostics; prefer structured observation.",
                ],
                head: "protected ",
                name: "observeRequest",
                signature: Signature::new(
                    vec![Parameter::required("_record", named("ProviderRequestLogRecord"))],
                    named("Promise<void> | void"),
                ),
                body: "",
            }),
            Member::Method(Method {
                docs: &[
                    "Observe the exact, header-redacted wire response once a stream ends.",
                    "",
                    "The default is a no-op so library users do not silently persist model",
                    "output. Fired best-effort from a `finally`, after the consumer has",
                    "already seen every chunk — a slow or failing sink here can neither delay",
                    "nor break the real call.",
                ],
                head: "protected ",
                name: "observeResponse",
                signature: Signature::new(
                    vec![Parameter::required("_record", named("ProviderResponseLogRecord"))],
                    named("Promise<void> | void"),
                ),
                body: "",
            }),
            Member::Method(Method {
                docs: &[
                    "Map a non-2xx response to a stable code. Override only to add codes this",
                    "provider reports that the shared mapping cannot infer from the status.",
                ],
                head: "protected ",
                name: "providerErrorCode",
                signature: Signature::new(
                    vec![
                        Parameter::required("status", named("number")),
                        Parameter::required("detail", named("string")),
                    ],
                    named("string"),
                ),
                body: "return httpErrorCode(status, detail)",
            }),
            Member::Method(Method {
                docs: &[],
                head: "override ",
                name: "providerInfo",
                signature: Signature::new(
                    vec![Parameter::required("provider", named("string"))],
                    named("ProviderInfo"),
                ),
                body: "return { id: provider, name: this.displayName }",
            }),
            Member::Method(Method {
                docs: &[],
                head: "override async ",
                name: "listModels",
                signature: Signature::new(
                    vec![
                        Parameter::required("provider", named("string")),
                        Parameter::optional("signal", named("AbortSignal")),
                    ],
                    named("Promise<readonly ModelInfo[]>"),
                ),
                body: "return httpAdapter(this).list({args})",
            }),
            Member::Method(Method {
                docs: &[],
                head: "override async ",
                name: "resolveModel",
                signature: Signature::new(
                    vec![
                        Parameter::required("provider", named("string")),
                        Parameter::required("model", named("string")),
                        Parameter::optional("signal", named("AbortSignal")),
                    ],
                    named("Promise<ResolvedModelInfo>"),
                ),
                body: "return httpAdapter(this).resolve({args})",
            }),
            Member::Method(Method {
                docs: &[],
                head: "override async ",
                name: "prepareCall",
                signature: Signature::new(
                    vec![
                        Parameter::required("provider", named("string")),
                        Parameter::required("model", named("string")),
                        Parameter::optional("signal", named("AbortSignal")),
                        Parameter::optional("context", named("ModelInvocationContext")),
                    ],
                    named("Promise<PreparedAdapterCall>"),
                ),
                body: "return httpAdapter(this).prepare({args})",
            }),
            Member::Method(Method {
                docs: &[],
                head: "",
                name: "stream",
                signature: Signature::new(
                    vec![
                        Parameter::required("options", named("GenerateOptions")),
                        Parameter::optional("context", named("ModelInvocationContext")),
                    ],
                    named("AsyncIterable<StreamChunk>"),
                ),
                body: "return httpAdapter(this).stream({args})",
            }),
            Member::Field(&[], "declare private runResolving: never"),
            Member::Method(Method {
                docs: &["Resolve exact-model metadata from the catalog, falling back to config defaults."],
                head: "protected ",
                name: "modelInfoFor",
                signature: Signature::new(
                    vec![
                        Parameter::required("connection", named("HttpConnection")),
                        Parameter::required("provider", named("string")),
                        Parameter::required("model", named("string")),
                    ],
                    named("ResolvedModelInfo"),
                ),
                body: "return resolvedCatalogModelInfo(provider, model, connection.models, connection.defaultMaxTokens, connection.defaultContextWindow)",
            }),
            Member::Method(Method {
                docs: &["Decorate resolved metadata without reopening the captured connection generation."],
                head: "protected ",
                name: "decorateModel",
                signature: Signature::new(
                    vec![
                        Parameter::required("info", named("ResolvedModelInfo")),
                        Parameter::required("_connection", named("HttpConnection")),
                    ],
                    named("ResolvedModelInfo"),
                ),
                body: "return info",
            }),
            Member::Field(
                &[],
                "// Keep the published nominal class declaration stable while Rust drives these operations.",
            ),
            Member::Field(&[], "declare private captureConnection: never"),
            Member::Field(&[], "declare private run: never"),
            Member::Field(&[], "declare private assertModalities: never"),
            Member::Field(&[], "declare private providerRequest: never"),
            Member::Field(&[], "declare private decodeSse: never"),
            Member::Field(&[], "declare private emitResponseLog: never"),
            Member::Field(&[], "declare private prepareWireBody: never"),
        ],
    );
}
