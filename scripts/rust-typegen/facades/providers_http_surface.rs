//! provider-http facades: constants, forwards to the `httpSurface` glue and existing glue
//! operations, policy forwards, and thin classes over runtime handles.

use super::super::constants_shape::{self, Value as V};
use super::super::{
    Binding::{Type, Value},
    DefaultValue, Docs, Module, Parameter, Signature, applied, link, named,
};
use super::call_shape::{Arg, Call, Target};
use super::codex_surface::{comment, generic_t, hook_factory, verbatim};
use super::copilot_calls::{generic, optional, promise, refs};
use crate::render::{Generic, Type as Ty};

const RUNTIME: Target = Target::Runtime {
    accessor: "requireProviderHttpRuntime",
    method: "glue",
};

/// `requireProviderHttpRuntime().glue('httpSurface', [action, [params...]], hooks()) as Result`.
pub(super) fn surface(
    module: &mut Module,
    (name, docs): (&'static str, Docs),
    signature: Signature,
    action: &'static str,
) {
    let args = refs(&signature);
    call(
        module,
        (name, docs),
        signature,
        vec![
            Arg::Text("httpSurface"),
            Arg::Array(vec![Arg::Text(action), Arg::Array(args)]),
            Arg::Ref("hooks()"),
        ],
    );
}

/// `requireProviderHttpRuntime().glue(operation, [params...], hooks) as Result`.
pub(super) fn direct(
    module: &mut Module,
    (name, docs): (&'static str, Docs),
    signature: Signature,
    operation: &'static str,
    hooks: &'static str,
) {
    let args = refs(&signature);
    call(
        module,
        (name, docs),
        signature,
        vec![Arg::Text(operation), Arg::Array(args), Arg::Ref(hooks)],
    );
}

fn call(module: &mut Module, (name, docs): (&'static str, Docs), signature: Signature, args: Vec<Arg>) {
    Call {
        name,
        docs,
        signature,
        target: RUNTIME,
        args,
        cast: true,
        returns: true,
    }
    .emit(module);
}

/// `policy(operation, [params...])`.
fn policy(module: &mut Module, (name, docs): (&'static str, Docs), signature: Signature, operation: &'static str) {
    let args = refs(&signature);
    Call {
        name,
        docs,
        signature,
        target: Target::Function("policy"),
        args: vec![Arg::Text(operation), Arg::Array(args)],
        cast: false,
        returns: true,
    }
    .emit(module);
}

fn constant(module: &mut Module, comments: Docs, name: &str, value: V) {
    comment(module, comments, 0);
    constants_shape::emit(module, true, name, None, value);
}

/// A numeric constant whose source spelled an expression, so its declared type stays `number`.
fn number(module: &mut Module, comments: Docs, name: &str, value: u64) {
    comment(module, comments, 0);
    module.line(&format!("export const {name}: number = {value}"));
}

fn record(fields: &[(&'static str, u64)]) -> V {
    V::Record(fields.iter().map(|(key, value)| (*key, V::Number(*value))).collect()).freeze()
}

pub(super) fn bounded(name: &'static str, constraint: Ty) -> Generic {
    Generic {
        name,
        constraint: Some(constraint),
        default: None,
    }
}

pub(super) fn headers() -> Ty {
    applied(
        "Readonly",
        vec![applied("Record", vec![named("string"), named("string")])],
    )
}

pub(super) fn config(module: &mut Module) {
    constant(
        module,
        &["Runtime wire-protocol contract version supported by this package."],
        "HTTP_PROTOCOL_API_VERSION",
        V::Number(1).narrow(),
    );
    let codes = [
        ("PROTOCOL_API_UNSUPPORTED", "HTTP_PROTOCOL_API_UNSUPPORTED"),
        ("HEADER_INVALID", "HTTP_HEADER_INVALID"),
        ("HEADER_RESERVED", "HTTP_HEADER_RESERVED"),
        ("HEADER_COLLISION", "HTTP_HEADER_COLLISION"),
        ("QUERY_INVALID", "HTTP_QUERY_INVALID"),
        ("WIRE_BODY_INVALID", "HTTP_WIRE_BODY_INVALID"),
        ("WIRE_BODY_TOO_LARGE", "HTTP_WIRE_BODY_TOO_LARGE"),
        ("STREAM_MEDIA_TYPE_INVALID", "HTTP_STREAM_MEDIA_TYPE_INVALID"),
        ("JSON_MEDIA_TYPE_INVALID", "HTTP_JSON_MEDIA_TYPE_INVALID"),
        ("SSE_LIMIT_EXCEEDED", "HTTP_SSE_LIMIT_EXCEEDED"),
        ("REDIRECT_REJECTED", "HTTP_REDIRECT_REJECTED"),
    ];
    let codes = V::Record(codes.iter().map(|(key, value)| (*key, V::Text(value))).collect());
    constant(
        module,
        &["Stable support-safe errors owned by the runtime HTTP extension path."],
        "HTTP_PROVIDER_ERROR_CODES",
        codes.narrow().freeze(),
    );
    let protocol = [
        ("idBytes", 128),
        ("dialectDepth", 16),
        ("dialectNodes", 4_096),
        ("dialectObjectFields", 1_024),
        ("dialectArrayItems", 4_096),
        ("dialectKeyBytes", 1_024),
        ("dialectBytes", 1_048_576),
    ];
    constant(module, &[], "HTTP_PROTOCOL_LIMITS", record(&protocol));
    let options = [
        ("maxDepth", 16),
        ("maxNodes", 16_384),
        ("maxObjectFields", 4_096),
        ("maxArrayItems", 4_096),
        ("maxKeyBytes", 1_024),
        ("maxBytes", 4_194_304),
    ];
    constant(
        module,
        &["Structural limits for detached runtime-provider configuration snapshots."],
        "HTTP_RUNTIME_OPTION_LIMITS",
        record(&options),
    );
    let failure = [("messageBytes", 2_048), ("codeBytes", 128), ("requestIdBytes", 1_024)];
    constant(
        module,
        &["Bounds for a failure envelope received across a package/runtime boundary."],
        "HTTP_FOREIGN_FAILURE_LIMITS",
        record(&failure),
    );
}

pub(super) fn stream_config(module: &mut Module) {
    constant(module, &[], "DEFAULT_MAX_SSE_EVENTS", V::Number(100_000));
    constant(module, &[], "DEFAULT_MAX_SSE_EVENT_CHARS", V::Number(1_048_576));
    number(
        module,
        &[
            "Per-event bound for a request that asks for a generated image. The finished",
            "image arrives base64-encoded inside one event (a low-quality 1024px PNG is",
            "already past 1 MiB), so the text default would end every such call. The",
            "response-wide `maxResponseBytes` still bounds the whole stream.",
            "",
            "Kept below the agent history's default 16 MiB per-entry limit, with room for",
            "the rest of the message, so one image the transport accepts fits a history",
            "entry whole. Several that together do not are recorded without their bytes",
            "(the core's `recordAssistant`); the host still receives them on the event.",
        ],
        "DEFAULT_MAX_SSE_IMAGE_EVENT_CHARS",
        12_582_912,
    );
    constant(module, &[], "DEFAULT_SSE_TEARDOWN_TIMEOUT_MS", V::Number(30_000));
    verbatim(
        module,
        r##"export interface SseParserLimits {
  readonly maxEvents: number
  readonly maxEventChars: number
}"##,
    );
}

pub(super) fn limits(module: &mut Module) {
    link(module, false, &[Value("ModelError")], "@alvin0/ai-agent-sdk-core");
    link(module, false, &[Value("requireProviderHttpRuntime")], "./bridge.ts");
    link(module, false, &[Value("policy")], "../common/policy.ts");
    link(
        module,
        false,
        &[Value("isCapturedConnection"), Type("HttpTransportConnection")],
        "./connection.ts",
    );
    hook_factory(module, &["policy"]);
    number(
        module,
        &[
            "Bound on connection setup (credentials, catalog). Streaming requests have no default end-to-end",
            "deadline: a live stream is never cut, and a silent one is cut by the stream idle timeout instead.",
        ],
        "DEFAULT_REQUEST_TIMEOUT_MS",
        600_000,
    );
    number(
        module,
        &["Default serialized request ceiling."],
        "DEFAULT_MAX_REQUEST_BYTES",
        33_554_432,
    );
    number(
        module,
        &["Default cumulative successful response-body ceiling."],
        "DEFAULT_MAX_RESPONSE_BYTES",
        33_554_432,
    );
    constant(
        module,
        &["Default number of raw response chunks accepted from one request."],
        "DEFAULT_MAX_RESPONSE_CHUNKS",
        V::Number(100_000),
    );
    number(
        module,
        &["Default error body retained for classification and diagnostics."],
        "DEFAULT_MAX_ERROR_BODY_BYTES",
        1_048_576,
    );
    constant(
        module,
        &["Default diagnostic observer deadline; logging must never gate dispatch indefinitely."],
        "DEFAULT_REQUEST_LOGGER_TIMEOUT_MS",
        V::Number(5_000),
    );
    for (name, action) in [
        ("positiveInteger", "positiveInteger"),
        ("positiveFinite", "positiveFinite"),
    ] {
        let signature = Signature::new(
            vec![
                Parameter::required("value", named("number")),
                Parameter::required("name", named("string")),
            ],
            named("number"),
        );
        surface(module, (name, &[]), signature, action);
    }
    verbatim(
        module,
        r##"/**
 * Every transport bound for one request, defaulted and validated exactly once.
 *
 * Resolved from the connection snapshot, so a configuration change between two
 * reads cannot move a bound mid-request.
 */
export interface ResolvedTransportLimits {
  /** Opt-in end-to-end request/stream timeout; Infinity (the default) means none. */
  readonly requestTimeoutMs: number
  /** Maximum serialized outbound request bytes. */
  readonly maxRequestBytes: number
  /** Maximum cumulative successful response bytes. */
  readonly maxResponseBytes: number
  /** Maximum raw chunks accepted from a successful response. */
  readonly maxResponseChunks: number
  /** Maximum bytes read from a non-success response. */
  readonly maxErrorBodyBytes: number
  /** Maximum time granted to the optional request logger. */
  readonly requestLoggerTimeoutMs: number
}"##,
    );
    module.line("const limitHooks = { ModelError, isCapturedConnection }");
    let signature = Signature::new(
        vec![Parameter::required("connection", named("HttpTransportConnection"))],
        named("ResolvedTransportLimits"),
    );
    direct(
        module,
        ("resolveTransportLimits", &[]),
        signature,
        "transportLimits",
        "limitHooks",
    );
}

pub(super) fn connection(module: &mut Module) {
    let core = [
        Value("AgentSdkError"),
        Value("ModelError"),
        Value("APP_IDENTITY"),
        Type("ModelInvocationContext"),
        Type("ResolvedRetryPolicy"),
    ];
    link(module, false, &core, "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Value("DEFAULT_REQUEST_TIMEOUT_MS"), Type("HttpConnection")],
        "../base/http-adapter.ts",
    );
    let layers = [Value("DEFAULT_TRANSPORT_HEADERS")];
    link(module, false, &layers, "../common/header-layers.ts");
    module.line("import { operation as run } from '../common/operation.ts'");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    link(module, false, &[Value("transportHooks")], "../transport/connection.ts");
    link(
        module,
        false,
        &[Value("observeCredentialOperation")],
        "../observation/operations.ts",
    );
    link(module, false, &[Type("HttpCatalog")], "./catalog.ts");
    link(module, false, &[Type("HttpProviderOptions")], "./http-options.ts");
    verbatim(
        module,
        r##"interface ConnectionHost<Dialect extends object> {
  readonly options: HttpProviderOptions<Dialect>
  readonly dialect: Dialect
  readonly retry: ResolvedRetryPolicy
  readonly catalogCache: HttpCatalog<Dialect>
  readonly displayName: string
}"##,
    );
    verbatim(
        module,
        r##"interface ConnectionOperation {
  signal: AbortSignal | undefined; context: ModelInvocationContext | undefined; model: string | undefined
}"##,
    );
    verbatim(
        module,
        r##"const hooks = { AgentSdkError, ModelError, APP_IDENTITY, DEFAULT_REQUEST_TIMEOUT_MS, DEFAULT_TRANSPORT_HEADERS,
  observeCredentialOperation, transportHooks, run, plainData: () => requireProviderHttpRuntime().plainData }
export { hooks as connectionHooks }"##,
    );
    let mut signature = Signature::new(
        vec![
            Parameter::required("host", named("ConnectionHost<Dialect>")),
            Parameter::required("provider", named("string")),
            Parameter::required("input", named("ConnectionOperation")),
        ],
        promise(named("HttpConnection")),
    );
    signature.generic = vec![bounded("Dialect", named("object"))];
    direct(
        module,
        ("configuredConnection", &[]),
        signature,
        "configuredConnection",
        "hooks",
    );
}

pub(super) struct Method {
    pub docs: Docs,
    pub head: &'static str,
    pub name: &'static str,
    pub signature: Signature,
    /// The statement body; `{args}` stands for the forwarded parameter names.
    pub body: &'static str,
}

pub(super) enum Member {
    Field(Docs, &'static str),
    Method(Method),
}

/// A class whose members forward to a runtime handle or glue operation.
pub(super) fn class(module: &mut Module, header: (Docs, &str), fields: &[&'static str], methods: Vec<Method>) {
    let members = fields
        .iter()
        .map(|field| Member::Field(&[], field))
        .chain(methods.into_iter().map(Member::Method));
    class_members(module, header, members.collect());
}

/// Methods whose body is `abstract` are declared without one; an empty body renders `{}`.
pub(super) fn class_members(module: &mut Module, (comments, header): (Docs, &str), members: Vec<Member>) {
    comment(module, comments, 0);
    module.line(&format!("{header} {{"));
    for member in members {
        let Method {
            docs,
            head,
            name,
            signature,
            body,
        } = match member {
            Member::Field(docs, text) => {
                comment(module, docs, 1);
                module.line(&format!("  {text}"));
                continue;
            }
            Member::Method(method) => method,
        };
        let args = signature.arguments();
        let signature = if name == "constructor" {
            format!("({})", signature.parameters(module))
        } else {
            signature.render(module)
        };
        comment(module, docs, 1);
        match body {
            "abstract" => module.line(&format!("  {head}{name}{signature}")),
            "" => module.line(&format!("  {head}{name}{signature} {{}}")),
            _ => {
                module.line(&format!("  {head}{name}{signature} {{"));
                module.line(&format!("    {}", body.replace("{args}", &args)));
                module.line("  }");
            }
        }
    }
    module.line("}");
}

fn method(head: &'static str, name: &'static str, signature: Signature, body: &'static str) -> Method {
    Method {
        docs: &[],
        head,
        name,
        signature,
        body,
    }
}

pub(super) fn transport(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ModelInfo"), Type("ResolvedModelInfo")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Type("ProviderCatalogModel")], "./http-adapter.ts");
    link(module, false, &[Value("policy")], "../common/policy.ts");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    comment(
        module,
        &["Shared HTTP primitives live in the transport; re-exported for existing callers."],
        0,
    );
    let http = [
        "abortError",
        "cancelResponseBody",
        "endpointUrl",
        "raceWithSignal",
        "redactHeaders",
        "safeProviderFailure",
        "withAbortSignal",
    ];
    link(module, true, &http.map(Value), "../transport/http.ts");
    comment(
        module,
        &["Bound validation belongs to the transport limits module; re-exported for existing callers."],
        0,
    );
    link(
        module,
        true,
        &[Value("positiveFinite"), Value("positiveInteger")],
        "../transport/limits.ts",
    );
    let signature = Signature::new(
        vec![
            Parameter::required("provider", named("string")),
            Parameter::required("model", named("ProviderCatalogModel")),
        ],
        named("ModelInfo"),
    );
    policy(module, ("catalogModelInfo", &[]), signature, "catalogModel");
    let defaults = named("[defaultMaxTokens?: number, defaultContextWindow?: number]");
    let signature = Signature::new(
        vec![
            Parameter::required("provider", named("string")),
            Parameter::required("modelId", named("string")),
            Parameter::required("models", named("readonly ProviderCatalogModel[]")),
            Parameter::rest("defaults", defaults),
        ],
        named("ResolvedModelInfo"),
    );
    let args = refs(&signature);
    Call {
        name: "resolvedCatalogModelInfo",
        docs: &[],
        signature,
        target: Target::Runtime {
            accessor: "requireProviderHttpRuntime",
            method: "catalog",
        },
        args: vec![Arg::Array(args)],
        cast: true,
        returns: true,
    }
    .emit(module);
}

pub(super) fn catalog(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("AgentSdkError"),
            Value("ModelError"),
            Value("detachedFrozen"),
            Type("ModelInvocationContext"),
        ],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Type("ProviderCatalogModel")], "../base/http-types.ts");
    link(
        module,
        false,
        &[Value("observeModelCatalogOperation")],
        "../observation/operations.ts",
    );
    let support = [Value("DEFAULT_MAX_CATALOG_BYTES"), Value("DEFAULT_MAX_CATALOG_MODELS")];
    link(module, false, &support, "./configuration-support.ts");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    link(module, false, &[Type("HttpProviderOptions")], "./http-options.ts");
    module.line("type Models = readonly ProviderCatalogModel[]");
    verbatim(
        module,
        r##"const hooks = { AgentSdkError, ModelError, detachedFrozen, DEFAULT_MAX_CATALOG_BYTES, DEFAULT_MAX_CATALOG_MODELS,
  observeModelCatalogOperation }
export { hooks as catalogHooks }"##,
    );
    let invocation = named("{ signal: AbortSignal | undefined; context: ModelInvocationContext | undefined }");
    let resolve = Signature::new(
        vec![
            Parameter::required("provider", named("string")),
            Parameter::required("baseUrl", named("string")),
            Parameter::required("headers", headers()),
            Parameter::required("invocation", invocation),
        ],
        promise(named("Models")),
    );
    class(
        module,
        (&[], "export class HttpCatalog<Dialect extends object>"),
        &["readonly #state: object"],
        vec![
            method(
                "",
                "constructor",
                Signature::new(
                    vec![Parameter::required("options", named("HttpProviderOptions<Dialect>"))],
                    Ty::Defaulted,
                ),
                "this.#state = requireProviderHttpRuntime().glue('catalogInit', [{args}], hooks) as object",
            ),
            method(
                "get ",
                "failed",
                Signature::new(vec![], named("boolean")),
                "return requireProviderHttpRuntime().glue('catalogFailed', [this.#state], hooks) as boolean",
            ),
            method(
                "",
                "resolve",
                resolve,
                "return requireProviderHttpRuntime().glue('catalogResolve', [this.#state, [{args}]], hooks) as Promise<Models>",
            ),
        ],
    );
}

pub(super) fn endpoint_headers(module: &mut Module) {
    link(module, false, &[Value("mergeHeaderLayers")], "./header-layers.ts");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    hook_factory(module, &["mergeHeaderLayers"]);
    verbatim(
        module,
        r##"/**
 * What a context-aware `headers` function receives.
 *
 * No `model` here: headers resolve once per connection at `connect()` time,
 * which a route may reuse across several models — carrying `model` would
 * imply a per-request guarantee this layer cannot make. `transformRequest`'s
 * `RequestContext` is the place for a model-scoped hook.
 */
export interface HeaderContext {
  /** Registered provider route. */
  readonly provider: string
  /** Stable code-owned agent identity, when this call belongs to one and the caller supplied it. */
  readonly agentId?: string
  readonly signal?: AbortSignal
}"##,
    );
    let resolver = || {
        Ty::Callback(
            vec![crate::render::Argument {
                rest: false,
                name: "ctx",
                optional: false,
                ty: named("HeaderContext"),
            }],
            Box::new(headers()),
        )
    };
    let signature = Signature::new(
        vec![
            Parameter::required("headers", Ty::Union(vec![headers(), resolver(), named("undefined")])),
            Parameter::defaulted("defaults", headers(), DefaultValue::EmptyObject),
        ],
        resolver(),
    );
    surface(
        module,
        (
            "endpointHeaders",
            &["Capture custom endpoint headers per operation, rejecting reserved names and collisions."],
        ),
        signature,
        "endpointHeaders",
    );
}

pub(super) fn header_layers(module: &mut Module) {
    link(
        module,
        false,
        &[Value("AgentSdkError")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    verbatim(
        module,
        r##"export type HeaderLayer = 'transport' | 'sdk-attribution' | 'wire-protocol' | 'endpoint' | 'auth'"##,
    );
    verbatim(
        module,
        r##"export interface HeaderLayerInput { readonly layer: HeaderLayer; readonly headers: Readonly<Record<string, string>> }"##,
    );
    verbatim(
        module,
        r##"export interface HeaderMergeResult {
  readonly headers: Readonly<Record<string, string>>
  readonly sensitiveHeaderNames: readonly string[]
}"##,
    );
    let transport = V::Record(vec![
        ("content-type", V::Text("application/json")),
        ("accept", V::Text("text/event-stream")),
    ]);
    constant(module, &[], "DEFAULT_TRANSPORT_HEADERS", transport.freeze());
    module.line("const state = {}");
    module.line("const hooks = { AgentSdkError }");
    let input = || Parameter::required("input", named("HeaderLayerInput"));
    let layered = |module: &mut Module, name: &'static str, param: Parameter, result: Ty, operation: &'static str| {
        let signature = Signature::new(vec![param], result);
        let first = Arg::Ref(signature.params[0].name);
        call(
            module,
            (name, &[]),
            signature,
            vec![
                Arg::Text(operation),
                Arg::Array(vec![first, Arg::Ref("undefined"), Arg::Ref("state")]),
                Arg::Ref("hooks"),
            ],
        );
    };
    let signature = Signature::new(vec![Parameter::required("name", named("string"))], named("boolean"));
    direct(
        module,
        ("isSensitiveHeaderName", &[]),
        signature,
        "sensitiveHeader",
        "hooks",
    );
    layered(
        module,
        "captureHeaderLayer",
        input(),
        named("HeaderLayerInput"),
        "captureHeaderLayer",
    );
    let prepare = Ty::Callback(vec![], Box::new(named("void")));
    let source = named("(key: string, layer: HeaderLayer) => HeaderLayerInput");
    let signature = Signature::new(
        vec![
            Parameter::required("prepare", prepare),
            Parameter::required("source", source),
        ],
        named("readonly HeaderLayerInput[]"),
    );
    let args = vec![
        Arg::Text("configuredHeaderLayers"),
        Arg::Array(vec![Arg::Ref("prepare"), Arg::Ref("source"), Arg::Ref("state")]),
        Arg::Ref("hooks"),
    ];
    call(module, ("configuredHeaderLayers", &[]), signature, args);
    let layers = Parameter::required("layers", named("readonly HeaderLayerInput[]"));
    layered(
        module,
        "mergeHeaderLayers",
        layers,
        named("HeaderMergeResult"),
        "mergeHeaderLayers",
    );
}

pub(super) fn configuration_support(module: &mut Module) {
    link(module, false, &[Value("policy")], "../common/policy.ts");
    link(module, false, &[Value("detachedFrozen")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Type("ProviderCatalogModel")],
        "../base/http-adapter.ts",
    );
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    hook_factory(module, &["policy", "detachedFrozen"]);
    number(module, &[], "DEFAULT_CATALOG_TTL_MS", 300_000);
    constant(module, &[], "DEFAULT_CATALOG_STALE_TTL_MS", V::Number(0));
    constant(module, &[], "DEFAULT_CATALOG_FAILURE_BACKOFF_MS", V::Number(5_000));
    constant(module, &[], "DEFAULT_MAX_CATALOG_MODELS", V::Number(2_048));
    number(module, &[], "DEFAULT_MAX_CATALOG_BYTES", 4_194_304);
    let models = || named("readonly ProviderCatalogModel[]");
    let signature = Signature::new(
        vec![
            Parameter::required("value", models()),
            Parameter::required("maxModels", named("number")),
            Parameter::required("maxBytes", named("number")),
        ],
        models(),
    );
    surface(module, ("boundedCatalog", &[]), signature, "boundedCatalog");
}

pub(super) fn credential_refresh(module: &mut Module) {
    link(module, false, &[Value("operation")], "../common/operation.ts");
    link(module, false, &[Value("raceWithSignal")], "./http.ts");
    link(module, false, &[Value("requireProviderHttpRuntime")], "./bridge.ts");
    module.line("const tails = new Map<string, Promise<unknown>>()");
    hook_factory(module, &["operation", "raceWithSignal", "tails"]);
    let mut signature = Signature::new(
        vec![
            Parameter::required("grantKey", named("string")),
            Parameter::required("signal", named("AbortSignal")),
            Parameter::required("work", Ty::Callback(vec![], Box::new(promise(named("T"))))),
        ],
        promise(named("T")),
    );
    generic_t(&mut signature);
    surface(module, ("withCredentialRefresh", &[]), signature, "credentialRefresh");
    let signature = Signature::new(
        vec![
            Parameter::required("loginId", optional("string")),
            Parameter::required("refreshToken", named("string")),
        ],
        promise(named("string")),
    );
    let args = refs(&signature);
    Call {
        name: "credentialLoginId",
        docs: &[],
        signature,
        target: RUNTIME,
        args: vec![
            Arg::Text("httpSurface"),
            Arg::Array(vec![Arg::Text("loginId"), Arg::Array(args)]),
            Arg::Ref("hooks()"),
        ],
        cast: true,
        returns: true,
    }
    .emit_async(module, vec![]);
}

pub(super) fn codec_marker(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    module.line("export const configuredMethods: object = Object.create(null)");
    module.line("export const marker = Symbol.for('@alvin0/ai-agent-sdk/provider-http-codec')");
    hook_factory(module, &["marker"]);
    let signature = Signature::new(
        vec![
            Parameter::required("from", named("unknown")),
            Parameter::required("to", named("Function")),
        ],
        named("void"),
    );
    surface(module, ("preserveCodec", &[]), signature, "preserveCodec");
    module.line("export const adapterCodec = Symbol.for('@alvin0/ai-agent-sdk/provider-http-adapter-codec')");
    module.line("export const adapterErrorCode = Symbol('provider-http error code')");
}

const CONFIGURED_HOOKS: [&str; 3] = [
    "const hooks = { allocate: () => Reflect.construct(HttpModelAdapter, [], ConfiguredHttpAdapter), httpPrototype: HttpModelAdapter.prototype, configuredPrototype: ConfiguredHttpAdapter.prototype,",
    "  snapshotConfiguration, resolveRetryPolicy, HttpCatalog, catalogHooks, connectionHooks, markRequestLogUnread, markResponseLogUnread, configuredConnection,",
    "  catalogModelInfo, resolvedCatalogModelInfo, marker, appendQuery, mergeRequestBody }",
];

pub(super) fn http_provider(module: &mut Module) {
    let core = [
        Value("resolveRetryPolicy"),
        Type("ModelCatalogOptions"),
        Type("ModelCatalogSnapshot"),
        Type("ModelInfo"),
        Type("ModelInvocationContext"),
        Type("ResolvedModelInfo"),
        Type("ResolvedRetryPolicy"),
    ];
    link(module, false, &core, "@alvin0/ai-agent-sdk-core");
    let adapter = [
        Value("HttpModelAdapter"),
        Type("HttpConnection"),
        Type("ProviderRequest"),
        Type("ProviderRequestLogRecord"),
        Type("ProviderResponseLogRecord"),
    ];
    link(module, false, &adapter, "../base/http-adapter.ts");
    link(
        module,
        false,
        &[
            Value("adapterCodec"),
            Value("adapterErrorCode"),
            Value("configuredMethods"),
            Value("marker"),
        ],
        "../protocol/codec-marker.ts",
    );
    link(
        module,
        false,
        &[Value("markRequestLogUnread")],
        "../base/request-log.ts",
    );
    link(
        module,
        false,
        &[Value("markResponseLogUnread")],
        "../base/response-log.ts",
    );
    link(
        module,
        false,
        &[Value("catalogModelInfo"), Value("resolvedCatalogModelInfo")],
        "../base/transport.ts",
    );
    link(module, false, &[Value("appendQuery")], "../common/request-path.ts");
    link(module, false, &[Value("mergeRequestBody")], "../common/body-merge.ts");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    link(module, false, &[Value("configuredConnection")], "./installed.ts");
    link(
        module,
        false,
        &[Value("HttpCatalog"), Value("catalogHooks")],
        "./catalog.ts",
    );
    link(module, false, &[Value("connectionHooks")], "./connection.ts");
    link(module, false, &[Value("snapshotConfiguration")], "./installed.ts");
    link(module, false, &[Type("HttpProviderOptions")], "./http-options.ts");
    link(module, false, &[Type("SseEvent")], "../stream/sse.ts");
    link(module, false, &[Type("ProviderProtocolChunk")], "../stream/types.ts");
    let options = [
        Type("CredentialSource"),
        Type("AuthScheme"),
        Type("RequestContext"),
        Type("ModelDiscoveryContext"),
        Type("HttpProviderOptions"),
    ];
    link(module, true, &options, "./http-options.ts");
    let init = Signature::new(
        vec![Parameter::required("options", named("HttpProviderOptions<Dialect>"))],
        Ty::Defaulted,
    );
    class(
        module,
        (
            &[],
            "class ConfiguredHttpAdapter<Dialect extends object> extends HttpModelAdapter",
        ),
        &["declare protected readonly displayName: string"],
        vec![
            method(
                "",
                "constructor",
                init,
                "super(); configured('configuredInit', this, [{args}])",
            ),
            method(
                "override ",
                "providerRetryPolicy",
                Signature::new(vec![], named("ResolvedRetryPolicy")),
                "return configured('configuredRetry', this, [{args}])",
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
                "return configured('configuredList', this, [{args}])",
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
                "return configured('configuredModel', this, [{args}])",
            ),
            method(
                "override ",
                "modelCatalog",
                Signature::new(
                    vec![
                        Parameter::required("provider", named("string")),
                        Parameter::optional("options", named("ModelCatalogOptions")),
                    ],
                    named("Promise<ModelCatalogSnapshot>"),
                ),
                "return configured('configuredCatalog', this, [{args}])",
            ),
            method(
                "protected override ",
                "decorateModel",
                Signature::new(
                    vec![Parameter::required("info", named("ResolvedModelInfo"))],
                    named("ResolvedModelInfo"),
                ),
                "return configured('configuredDecorate', this, [{args}])",
            ),
            method(
                "protected override ",
                "connect",
                Signature::new(
                    vec![
                        Parameter::required("provider", named("string")),
                        Parameter::optional("signal", named("AbortSignal")),
                        Parameter::optional("context", named("ModelInvocationContext")),
                        Parameter::optional("model", named("string")),
                    ],
                    named("Promise<HttpConnection>"),
                ),
                "return configured('configuredConnect', this, [{args}])",
            ),
            method(
                "protected override ",
                "baseHeaders",
                Signature::new(vec![], named("Record<string, string>")),
                "return configured('configuredHeaders', this, [{args}])",
            ),
            method(
                "protected override ",
                "observeRequest",
                Signature::new(
                    vec![Parameter::required("record", named("ProviderRequestLogRecord"))],
                    named("Promise<void> | void"),
                ),
                "return configured('configuredRequestLog', this, [{args}])",
            ),
            method(
                "protected override ",
                "observeResponse",
                Signature::new(
                    vec![Parameter::required("record", named("ProviderResponseLogRecord"))],
                    named("Promise<void> | void"),
                ),
                "return configured('configuredResponseLog', this, [{args}])",
            ),
            method(
                "protected override ",
                "providerErrorCode",
                Signature::new(
                    vec![
                        Parameter::required("status", named("number")),
                        Parameter::required("detail", named("string")),
                    ],
                    named("string"),
                ),
                "return configured('configuredErrorCode', this, [{args}])",
            ),
            method(
                "protected override ",
                "endpointPath",
                Signature::new(
                    vec![Parameter::required("request", named("ProviderRequest"))],
                    named("string"),
                ),
                "return configured('configuredPath', this, [{args}])",
            ),
            method(
                "protected override ",
                "buildBody",
                Signature::new(
                    vec![Parameter::required("request", named("ProviderRequest"))],
                    named("unknown"),
                ),
                "return configured('configuredBody', this, [{args}])",
            ),
            method(
                "",
                "[adapterErrorCode]",
                Signature::new(vec![], named("HttpProviderOptions<Dialect>['errorCode']")),
                "return configured('configuredClassifier', this, [{args}])",
            ),
            method(
                "",
                "[adapterCodec]",
                Signature::new(
                    vec![Parameter::required("request", named("ProviderRequest"))],
                    named("unknown"),
                ),
                "return configured('configuredCodec', this, [{args}])",
            ),
            method(
                "protected override ",
                "translate",
                Signature::new(
                    vec![
                        Parameter::required("events", named("AsyncIterable<SseEvent>")),
                        Parameter::required("request", named("ProviderRequest")),
                    ],
                    named("AsyncGenerator<ProviderProtocolChunk>"),
                ),
                "return configured('configuredTranslate', this, [{args}])",
            ),
        ],
    );
    module.line("Object.defineProperty(");
    module.line("  Object.getOwnPropertyDescriptor(ConfiguredHttpAdapter.prototype, 'buildBody')!.value,");
    module.line("  Symbol.for('@alvin0/ai-agent-sdk/provider-http-serialize-body'),");
    module.line("  { value(this: object, request: ProviderRequest): string | undefined {");
    module.line("    return configured('configuredEncodedBody', this, [request])");
    module.line("  } },");
    module.line(")");
    module.line("Object.defineProperty(ConfiguredHttpAdapter.prototype, Symbol.for('@alvin0/ai-agent-sdk/provider-http-history-packet'), { value: true })");
    for line in CONFIGURED_HOOKS {
        module.line(line);
    }
    // Record identities before user code can replace methods. A subclass
    // override or a user serializer must continue through ordinary invocation.
    module.line("Object.freeze(Object.assign(configuredMethods, { hooks,");
    for (name, property) in [
        ("configuredCodec", "adapterCodec"),
        ("configuredClassifier", "adapterErrorCode"),
        ("configuredPath", "'endpointPath'"),
        ("configuredConnect", "'connect'"),
        ("configuredHeaders", "'baseHeaders'"),
        ("configuredDecorate", "'decorateModel'"),
    ] {
        module.line(&format!(
            "  {name}: Object.getOwnPropertyDescriptor(ConfiguredHttpAdapter.prototype, {property})!.value,"
        ));
    }
    module.line("  configuredEncodedBody: Object.getOwnPropertyDescriptor(ConfiguredHttpAdapter.prototype, 'buildBody')!.value[Symbol.for('@alvin0/ai-agent-sdk/provider-http-serialize-body')],");
    module.line("}))");
    module.line("function configured<T>(operation: string, adapter: object, args: unknown[]): T {");
    module.line("  return requireProviderHttpRuntime().glue(operation, [adapter, args], hooks) as T");
    module.line("}");
    let mut signature = Signature::new(
        vec![Parameter::required("options", named("HttpProviderOptions<Dialect>"))],
        named("HttpModelAdapter"),
    );
    signature.generic = vec![bounded("Dialect", named("object"))];
    comment(module, &["Create a provider adapter from endpoint configuration."], 0);
    let rendered = signature.render(module);
    module.line(&format!("export function createHttpProvider{rendered} {{"));
    module.line("  return new ConfiguredHttpAdapter(options)");
    module.line("}");
}

pub(super) fn errors(module: &mut Module) {
    link(
        module,
        false,
        &[Value("ProviderRequestId")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Value("policy")], "../common/policy.ts");
    link(module, false, &[Value("requireProviderHttpRuntime")], "./bridge.ts");
    hook_factory(module, &["policy", "ProviderRequestId"]);
    let signature = Signature::new(
        vec![
            Parameter::required("status", named("number")),
            Parameter::defaulted("detail", Ty::Defaulted, DefaultValue::Text("")),
        ],
        named("string"),
    );
    policy(module, ("httpErrorCode", &[]), signature, "httpErrorCode");
    let signature = Signature::new(
        vec![Parameter::required("value", named("string | null"))],
        optional("number"),
    );
    surface(module, ("retryAfterMs", &[]), signature, "retryAfter");
    let signature = Signature::new(
        vec![Parameter::required("headers", named("Headers"))],
        optional("ProviderRequestId"),
    );
    surface(module, ("requestIdFrom", &[]), signature, "requestId");
    verbatim(
        module,
        r##"export interface ParsedErrorBody {
  message: string | undefined
  detail: string
}"##,
    );
    let signature = Signature::new(
        vec![Parameter::required("raw", named("string"))],
        named("ParsedErrorBody"),
    );
    surface(module, ("parseErrorBody", &[]), signature, "parseErrorBody");
}

pub(super) fn translate_bridge(module: &mut Module) {
    link(module, false, &[Type("SseEvent")], "../stream/sse.ts");
    link(module, false, &[Type("ProviderProtocolChunk")], "../stream/types.ts");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    verbatim(
        module,
        r##"type Pull = { read: true } | { done: true } | { chunk: ProviderProtocolChunk }"##,
    );
    verbatim(
        module,
        r##"interface Bridge {
  pull(payload: unknown, receiver: TranslateBridge): Promise<Pull>
  close(): void
}"##,
    );
    let translate = named("(events: AsyncIterable<SseEvent>) => AsyncIterable<ProviderProtocolChunk>");
    class(
        module,
        (
            &["Suspend a JS translator at either its next input pull or its next output."],
            "export class TranslateBridge",
        ),
        &["readonly #bridge: Bridge"],
        vec![
            method(
                "",
                "constructor",
                Signature::new(vec![Parameter::required("translate", translate)], Ty::Defaulted),
                "this.#bridge = requireProviderHttpRuntime().glue('translateBridge', [{args}], {}) as Bridge",
            ),
            method(
                "",
                "pull",
                Signature::new(
                    vec![Parameter::required("payload", named("unknown"))],
                    promise(named("Pull")),
                ),
                "return this.#bridge.pull({args}, this)",
            ),
            method(
                "",
                "close",
                Signature::new(vec![], named("void")),
                "this.#bridge.close()",
            ),
        ],
    );
}

pub(super) fn data(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    let source = || Parameter::required("source", named("object"));
    let key = || Parameter::required("key", named("PropertyKey"));
    let signature = Signature::new(
        vec![
            source(),
            key(),
            Parameter::defaulted("required", Ty::Defaulted, DefaultValue::Boolean(true)),
        ],
        named("unknown"),
    );
    direct(module, ("ownData", &[]), signature, "ownData", "{}");
    let signature = Signature::new(
        vec![
            Parameter::required("value", named("unknown")),
            Parameter::required("label", named("string")),
        ],
        named("Record<PropertyKey, unknown>"),
    );
    direct(module, ("plainObject", &[]), signature, "plainObject", "{}");
    for (name, required, result) in [
        ("capturedMethod", "true", "(...args: Args) => Result"),
        (
            "optionalCapturedMethod",
            "false",
            "((...args: Args) => Result) | undefined",
        ),
    ] {
        let mut signature = Signature::new(vec![source(), key()], named(result));
        signature.generic = vec![bounded("Args", named("readonly unknown[]")), generic("Result")];
        let args = vec![
            Arg::Text("captureMethod"),
            Arg::Array(vec![Arg::Ref("source"), Arg::Ref("key"), Arg::Ref(required)]),
            Arg::Ref("{}"),
        ];
        call(module, (name, &[]), signature, args);
    }
    let signature = Signature::new(
        vec![
            Parameter::required("value", named("unknown")),
            Parameter::required("maxBytes", named("number")),
            Parameter::required("label", named("string")),
        ],
        named("string"),
    );
    direct(module, ("boundedIdentifier", &[]), signature, "identifier", "{}");
}

pub(super) fn transport_stream(module: &mut Module) {
    comment(
        module,
        &[
            "The streaming pipeline's entry into the shared transport chain.",
            "",
            "Two properties define it, and both are about what happens while a consumer is",
            "still pulling. The provider attempt stays open for the whole stream, because a",
            "stream that fails halfway through is one attempt with a failure — not a success",
            "followed by a mystery. And every pull is raced against the fused signal, so a",
            "decoder that blocks on a provider which has stopped sending still surrenders when",
            "the caller aborts, the deadline fires, or the consumer walks away.",
            "",
            "What `decode` sees is a response that already cleared every guard in",
            "{@link withTransportSession}: bounded body, no redirect, 2xx, attempt open. What",
            "it owns is the format — media type, framing, termination.",
            "",
            "@module ai-agent-sdk/providers/transport/stream",
        ],
        0,
    );
    module.line("");
    link(module, false, &[Value("withAbortSignal")], "./http.ts");
    let session = [
        Value("withTransportSession"),
        Type("HttpTransportRequestInput"),
        Type("HttpTransportSession"),
    ];
    link(module, false, &session, "./session.ts");
    link(module, false, &[Value("requireProviderHttpRuntime")], "./bridge.ts");
    hook_factory(module, &["withTransportSession", "withAbortSignal"]);
    let decode = named("(session: HttpTransportSession) => AsyncIterable<T>");
    let mut signature = Signature::new(
        vec![
            Parameter::required("input", named("HttpTransportRequestInput")),
            Parameter::required("decode", decode),
        ],
        applied("AsyncGenerator", vec![named("T")]),
    );
    generic_t(&mut signature);
    surface(
        module,
        (
            "transportStream",
            &[
                "Send one request and stream whatever `decode` makes of the response.",
                "",
                "@param input - request facts captured from one connection snapshot.",
                "@param decode - turns a guarded response into the pipeline's own values.",
                "@returns the decoded values, with the attempt held open until iteration ends.",
            ],
        ),
        signature,
        "transportStream",
    );
}

pub(super) fn json(module: &mut Module) {
    link(module, false, &[Value("policy")], "../common/policy.ts");
    link(module, false, &[Value("jsonBridge")], "./bridge.ts");
    link(
        module,
        false,
        &[Type("HttpTransportRequestInput"), Type("HttpTransportSession")],
        "./session-types.ts",
    );
    let media = V::Array(vec![V::Text("application/json")]).narrow().freeze();
    constant(
        module,
        &["Media types this pipeline accepts back from a provider."],
        "JSON_MEDIA_TYPES",
        media,
    );
    let decode = named("(session: HttpTransportSession, body: unknown) => T | Promise<T>");
    let mut signature = Signature::new(
        vec![
            Parameter::required("input", named("HttpTransportRequestInput")),
            Parameter::required("decode", decode),
        ],
        promise(named("T")),
    );
    generic_t(&mut signature);
    let args = refs(&signature);
    Call {
        name: "transportJson",
        docs: &["Send one request and decode its bounded JSON body."],
        signature,
        target: Target::Function("jsonBridge"),
        args,
        cast: false,
        returns: true,
    }
    .emit(module);
    let signature = Signature::new(
        vec![Parameter::required("contentType", named("string | null"))],
        named("boolean"),
    );
    policy(
        module,
        (
            "isJsonMediaType",
            &["True when a content type names one of the JSON media types."],
        ),
        signature,
        "jsonMedia",
    );
}

const OPERATION_OPTIONS: &str = "{ signal?: AbortSignal; settleAfterAbort?: boolean; rehydrateError?: (error: unknown, resolveHandle: (value: unknown) => unknown) => unknown }";

pub(super) fn operation(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime"), Type("Callback")],
        "../transport/bridge.ts",
    );
    hook_factory(module, &["requireProviderHttpRuntime"]);
    let mut signature = Signature::new(
        vec![
            Parameter::required("name", named("string")),
            Parameter::required("callbacks", named("Record<string, Callback>")),
            Parameter::defaulted("options", named(OPERATION_OPTIONS), DefaultValue::EmptyObject),
            Parameter::defaulted("fields", named("object"), DefaultValue::EmptyObject),
            Parameter::defaulted("stream", Ty::Defaulted, DefaultValue::Boolean(false)),
        ],
        named("T"),
    );
    generic_t(&mut signature);
    surface(module, ("operation", &[]), signature, "operation");
}

pub(super) fn request_path(module: &mut Module) {
    link(module, false, &[Value("policy")], "./policy.ts");
    link(
        module,
        false,
        &[Value("requireProviderHttpRuntime")],
        "../transport/bridge.ts",
    );
    hook_factory(module, &["policy"]);
    let query = Ty::Union(vec![
        headers(),
        Ty::Callback(vec![], Box::new(headers())),
        named("undefined"),
    ]);
    let signature = Signature::new(
        vec![
            Parameter::required("path", named("string")),
            Parameter::required("query", query),
        ],
        named("string"),
    );
    surface(module, ("appendQuery", &[]), signature, "appendQuery");
}
