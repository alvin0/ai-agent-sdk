//! Copilot call facades: every body forwards to the provider bridge's `glue`.

use super::super::{
    Binding::{Type, Value},
    DefaultValue, Docs, Hook, Module, Parameter, Signature, applied, emit_hooks, link, named,
};
use super::call_shape::{Arg, Call, Target};
use crate::render::{Argument, Generic, Type as Ty, literal};

pub(super) const RUNTIME: Target = Target::Runtime {
    accessor: "requireCopilotRuntime",
    method: "glue",
};

pub(super) fn generic(name: &'static str) -> Generic {
    Generic {
        name,
        constraint: None,
        default: None,
    }
}

fn union(types: Vec<Ty>) -> Ty {
    Ty::Union(types)
}

pub(super) fn optional(name: &'static str) -> Ty {
    union(vec![named(name), named("undefined")])
}

pub(super) fn promise(ty: Ty) -> Ty {
    applied("Promise", vec![ty])
}

pub(super) fn refs(signature: &Signature) -> Vec<Arg> {
    signature.params.iter().map(|param| Arg::Ref(param.name)).collect()
}

/// `requireCopilotRuntime().glue(operation, [params...], hooks) as Result`.
pub(super) fn bridged(
    module: &mut Module,
    (name, docs): (&'static str, Docs),
    signature: Signature,
    operation: &'static str,
    hooks: &'static str,
) {
    let args = refs(&signature);
    Call {
        name,
        docs,
        signature,
        target: RUNTIME,
        args: vec![Arg::Text(operation), Arg::Array(args), Arg::Ref(hooks)],
        cast: true,
        returns: true,
    }
    .emit(module);
}

/// `requireCopilotRuntime().glue('copilotSurface', [action, [params...]], hooks) as Result`.
pub(super) fn surface(
    module: &mut Module,
    (name, docs): (&'static str, Docs),
    signature: Signature,
    action: &'static str,
    hooks: &'static str,
) {
    let args = refs(&signature);
    Call {
        name,
        docs,
        signature,
        target: RUNTIME,
        args: vec![
            Arg::Text("copilotSurface"),
            Arg::Array(vec![Arg::Text(action), Arg::Array(args)]),
            Arg::Ref(hooks),
        ],
        cast: true,
        returns: true,
    }
    .emit(module);
}

pub(super) fn editor_headers(module: &mut Module) {
    emit_hooks(module, "hooks", &[Hook::Value("copilotPolicy")]);
    surface(
        module,
        (
            "resolveCopilotEditorHeaders",
            &[
                "Resolve each editor header from the override first and the exported default",
                "second.",
                "",
                "Per field rather than per object: an override of one header leaves the other at",
                "its default instead of dropping it, because a dropped editor header is an HTTP",
                "400 (Requirement 2.4).",
                "@param headers - the caller's overrides, when they set any.",
                "@returns both header values, neither of them empty.",
            ],
        ),
        Signature::new(
            vec![Parameter::required("headers", optional("CopilotEditorHeaders"))],
            named("ResolvedCopilotEditorHeaders"),
        ),
        "editorHeaders",
        "hooks",
    );
}

/// A module-local forwarder: `function name<T>(action, args): T` over one bridge operation.
fn local_glue(module: &mut Module, name: &str, operation: &str) {
    module.line(&format!(
        "function {name}<T>(action: string, args: unknown[]): T {{ return requireCopilotRuntime().glue({}, [action, args], hooks) as T }}",
        super::super::quote(operation)
    ));
}

/// `return local(action, [params...])`, with no cast: the local forwarder is generic.
fn local(
    module: &mut Module,
    (name, docs): (&'static str, Docs),
    signature: Signature,
    (target, action): (&'static str, &'static str),
    asynchronous: bool,
) {
    let args = refs(&signature);
    let call = Call {
        name,
        docs,
        signature,
        target: Target::Function(target),
        args: vec![Arg::Text(action), Arg::Array(args)],
        cast: false,
        returns: true,
    };
    if asynchronous {
        call.emit_async(module, vec![]);
    } else {
        call.emit(module);
    }
}

fn http_options() -> Parameter {
    Parameter::defaulted("options", named("CopilotHttpOptions"), DefaultValue::EmptyObject)
}

pub(super) fn common_http(module: &mut Module) {
    link(
        module,
        false,
        &[Value("copilotPolicy"), Value("requireCopilotRuntime")],
        "./runtime.ts",
    );
    link(
        module,
        false,
        &[
            Value("AgentSdkError"),
            Value("MODEL_ERROR_CODES"),
            Value("waitForSettlement"),
        ],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Type("CopilotHttpOperation")], "./no-follow.ts");
    link(
        module,
        false,
        &[Value("copilotFetchTask"), Value("readResponseThroughBridge")],
        "./bridge-http.ts",
    );
    super::copilot_types::http_constants(module);
    crate::companions::provider_copilot::common_http::emit_0(module);
    emit_hooks(
        module,
        "hooks: object",
        &[
            Hook::Value("AgentSdkError"),
            Hook::Alias("aborted", "MODEL_ERROR_CODES.ABORTED"),
            Hook::Value("waitForSettlement"),
            Hook::Value("copilotPolicy"),
            Hook::Value("copilotFetchTask"),
            Hook::Value("readResponseThroughBridge"),
            Hook::Alias("bytes", "COPILOT_DEFAULT_MAX_RESPONSE_BYTES"),
            Hook::Alias("chunks", "COPILOT_DEFAULT_MAX_RESPONSE_CHUNKS"),
        ],
    );
    module.line("export { hooks as httpHooks }");
    local_glue(module, "http", "copilotHttp");
    let insecure = applied(
        "Pick",
        vec![named("CopilotHttpOptions"), literal("allowInsecureIssuer")],
    );
    local(
        module,
        (
            "issuerOf",
            &["Validate and pin an origin before any credentials can be attached to a request."],
        ),
        Signature::new(
            vec![
                Parameter::required("field", named("CopilotOriginField")),
                Parameter::required("configured", optional("string")),
                Parameter::required("fallback", named("string")),
                Parameter::defaulted("options", insecure, DefaultValue::EmptyObject),
            ],
            named("CopilotOrigin"),
        ),
        ("http", "issuer"),
        false,
    );
    local(
        module,
        ("copilotUrl", &["Build a request URL on the pinned origin."]),
        Signature::new(
            vec![
                Parameter::required("pinned", named("CopilotOrigin")),
                Parameter::required("path", named("string")),
            ],
            named("string"),
        ),
        ("http", "path"),
        false,
    );
    local(
        module,
        (
            "copilotFetch",
            &["Dispatch a request using the origin pin, no-follow policy, and deadline."],
        ),
        Signature::new(
            vec![Parameter::required("request", named("CopilotRequest")), http_options()],
            promise(named("Response")),
        ),
        ("http", "fetch"),
        true,
    );
    local(
        module,
        (
            "readCopilotResponseText",
            &["Read a body within the configured byte and chunk limits."],
        ),
        Signature::new(
            vec![Parameter::required("response", named("Response")), http_options()],
            promise(named("string")),
        ),
        ("http", "read"),
        true,
    );
    let abandoned = Ty::Callback(
        vec![Argument {
            rest: false,
            name: "value",
            optional: false,
            ty: named("T"),
        }],
        Box::new(named("void")),
    );
    let mut race = Signature::new(
        vec![
            Parameter::required("pending", promise(named("T"))),
            Parameter::required("signal", named("AbortSignal")),
            Parameter::optional("onAbandoned", abandoned),
        ],
        promise(named("T")),
    );
    race.generic = vec![generic("T")];
    local(module, ("raceAbort", &[]), race, ("http", "race"), false);
    local(
        module,
        ("positiveSafeInteger", &[]),
        Signature::new(
            vec![
                Parameter::required("value", named("number")),
                Parameter::required("field", named("string")),
            ],
            named("number"),
        ),
        ("http", "positive"),
        false,
    );
}

fn task_callbacks() -> Ty {
    Ty::Indexed(
        Box::new(Ty::Indexed(
            Box::new(applied("Parameters", vec![Ty::Query("runCopilotTask")])),
            Box::new(Ty::Literal("1".to_owned())),
        )),
        Box::new(literal("callbacks")),
    )
}

fn response_sink() -> Ty {
    Ty::Callback(
        vec![Argument {
            rest: false,
            name: "response",
            optional: false,
            ty: named("Response"),
        }],
        Box::new(named("void")),
    )
}

/// `requireCopilotRuntime().glue(operation, [[params...]], hooks) as Result`: one packed slot.
fn packed(module: &mut Module, name: &'static str, signature: Signature, operation: &'static str) {
    let args = refs(&signature);
    Call {
        name,
        docs: &[],
        signature,
        target: RUNTIME,
        args: vec![
            Arg::Text(operation),
            Arg::Array(vec![Arg::Array(args)]),
            Arg::Ref("copilotContext()"),
        ],
        cast: true,
        returns: true,
    }
    .emit(module);
}

pub(super) fn bridge_http(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("copilotContext"),
            Value("requireCopilotRuntime"),
            Type("runCopilotTask"),
        ],
        "./runtime.ts",
    );
    link(
        module,
        false,
        &[Type("CopilotHttpOptions"), Type("CopilotRequest")],
        "./http.ts",
    );
    let mut task = Signature::new(
        vec![
            Parameter::required("request", named("CopilotRequest")),
            Parameter::required("options", named("CopilotHttpOptions")),
            Parameter::defaulted(
                "fields",
                applied("Record", vec![named("string"), named("unknown")]),
                DefaultValue::EmptyObject,
            ),
            Parameter::optional("callbacks", task_callbacks()),
            Parameter::optional("captureResponse", response_sink()),
        ],
        promise(named("Result")),
    );
    task.generic = vec![generic("Result")];
    packed(module, "copilotHttpTask", task, "copilotHttpRequest");
    Call {
        name: "copilotFetchTask",
        docs: &[],
        signature: Signature::new(
            vec![
                Parameter::required("request", named("CopilotRequest")),
                Parameter::required("options", named("CopilotHttpOptions")),
                Parameter::required("captureResponse", response_sink()),
            ],
            promise(named("unknown")),
        ),
        target: Target::Function("copilotHttpTask"),
        args: vec![
            Arg::Ref("request"),
            Arg::Ref("options"),
            Arg::Record(vec![("mode", Arg::Text("fetch"))]),
            Arg::Ref("undefined"),
            Arg::Ref("captureResponse"),
        ],
        cast: false,
        returns: true,
    }
    .emit(module);
    packed(
        module,
        "readResponseThroughBridge",
        Signature::new(
            vec![
                Parameter::required("response", named("Response")),
                Parameter::defaulted("options", named("CopilotHttpOptions"), DefaultValue::EmptyObject),
                Parameter::defaulted(
                    "mode",
                    union(vec![literal("read"), literal("readError")]),
                    DefaultValue::Text("read"),
                ),
            ],
            promise(named("string")),
        ),
        "copilotReadResponse",
    );
}

pub(super) fn dual_protocol(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ChatCompletionsDialect")],
        "@alvin0/ai-agent-sdk-protocol-openai-chat-completions",
    );
    link(
        module,
        false,
        &[Type("ResponsesDialect")],
        "@alvin0/ai-agent-sdk-protocol-responses",
    );
    link(
        module,
        false,
        &[
            Value("defineWireProtocol"),
            Type("ProtocolRequest"),
            Type("ProtocolSseEvent"),
            Type("ProtocolStreamChunk"),
            Type("RuntimeWireProtocol"),
        ],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(
        module,
        false,
        &[Type("CopilotEndpointDecision"), Type("CopilotEndpointRouter")],
        "./router.ts",
    );
    link(module, false, &[Value("requireCopilotRuntime")], "./common/runtime.ts");
    super::copilot_types::dual_protocol_id(module);
    crate::companions::provider_copilot::dual_protocol::emit_0(module);
    super::copilot_types::default_dialect(module);
    for (name, side, result) in [
        ("toResponsesDialect", "responses", "ResponsesDialect"),
        ("toChatCompletionsDialect", "chat", "ChatCompletionsDialect"),
    ] {
        Call {
            name,
            docs: &[],
            signature: Signature::new(
                vec![Parameter::required("dialect", named("CopilotDialect"))],
                applied("Partial", vec![named(result)]),
            ),
            target: RUNTIME,
            args: vec![
                Arg::Text("copilotProject"),
                Arg::Array(vec![Arg::Text(side), Arg::Ref("dialect")]),
                Arg::Ref("hooks"),
            ],
            cast: true,
            returns: true,
        }
        .emit(module);
    }
    crate::companions::provider_copilot::dual_protocol::emit_1(module);
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Alias("id", "COPILOT_DUAL_PROTOCOL_ID"),
            Hook::Alias("defaultDialect", "COPILOT_DEFAULT_DIALECT"),
            Hook::Value("defineWireProtocol"),
        ],
    );
    for (name, adapter) in [("copilotDualProtocol", "false"), ("adapterDualProtocol", "true")] {
        Call {
            name,
            docs: &[],
            signature: Signature::new(
                vec![Parameter::required("options", named("CopilotDualProtocolOptions"))],
                applied("RuntimeWireProtocol", vec![named("CopilotDialect")]),
            ),
            target: RUNTIME,
            args: vec![
                Arg::Text("copilotDual"),
                Arg::Array(vec![if name == "copilotDualProtocol" { Arg::Ref("{ router: options.router, responses: options.responses, chat: options.chat, onDecision: options.onDecision }") } else { Arg::Ref("options") }, Arg::Ref(adapter)]),
                Arg::Ref("hooks"),
            ],
            cast: true,
            returns: true,
        }
        .emit(module);
    }
}

/// `export const name: object = { ... }`: a hook table other modules hand to the bridge.
pub(super) fn exported_hooks(module: &mut Module, name: &str, hooks: &[Hook]) {
    let fields = hooks
        .iter()
        .map(|hook| match hook {
            Hook::Text(key, value) => format!("{key}: {}", super::super::quote(value)),
            Hook::Alias(key, value) => format!("{key}: {value}"),
            Hook::Value(key) => (*key).to_owned(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    module.line(&format!("export const {name}: object = {{ {fields} }}"));
}

pub(super) fn token_cache(module: &mut Module) {
    link(
        module,
        false,
        &[Value("observeCredentialOperation")],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(module, false, &[Value("COPILOT_TOKEN_EXCHANGE_MARGIN_MS")], "./auth.ts");
    link(
        module,
        false,
        &[Value("COPILOT_DEFAULT_REQUEST_TIMEOUT_MS"), Value("httpHooks")],
        "./common/http.ts",
    );
    link(module, false, &[Value("exchangeHooks")], "./exchange-operation.ts");
    link(module, false, &[Value("COPILOT_PROVIDER_ID")], "./exchange-types.ts");
    link(
        module,
        false,
        &[Type("CopilotTokenCache"), Type("CopilotTokenCacheOptions")],
        "./exchange-types.ts",
    );
    link(
        module,
        false,
        &[
            Value("requireCopilotRuntime"),
            Value("runCopilotTask"),
            Value("copilotPolicy"),
        ],
        "./common/runtime.ts",
    );
    exported_hooks(
        module,
        "copilotTokenCacheHooks",
        &[
            Hook::Alias("provider", "COPILOT_PROVIDER_ID"),
            Hook::Alias("margin", "COPILOT_TOKEN_EXCHANGE_MARGIN_MS"),
            Hook::Alias("timeout", "COPILOT_DEFAULT_REQUEST_TIMEOUT_MS"),
            Hook::Value("copilotPolicy"),
            Hook::Value("httpHooks"),
            Hook::Value("runCopilotTask"),
            Hook::Value("observeCredentialOperation"),
            Hook::Value("exchangeHooks"),
        ],
    );
    bridged(
        module,
        (
            "createCopilotTokenCache",
            &["Share pending exchanges for the same credential. Each caller can cancel its own wait."],
        ),
        Signature::new(
            vec![Parameter::defaulted(
                "options",
                named("CopilotTokenCacheOptions"),
                DefaultValue::EmptyObject,
            )],
            named("CopilotTokenCache"),
        ),
        "copilotTokenCache",
        "copilotTokenCacheHooks",
    );
    bridged(
        module,
        ("sharedExchangeSignal", &[]),
        Signature::new(
            vec![Parameter::required("options", named("CopilotTokenCacheOptions"))],
            named("AbortSignal"),
        ),
        "copilotExchangeSignal",
        "copilotTokenCacheHooks",
    );
}

pub(super) fn store_capture(module: &mut Module) {
    link(module, false, &[Value("requireCopilotRuntime")], "./runtime.ts");
    link(
        module,
        false,
        &[Value("AgentSdkError"), Value("CREDENTIAL_CAPABILITY_API_VERSION")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[Type("CopilotAuthStore"), Type("CopilotCredentialStore")],
        "./store-types.ts",
    );
    module.item::<super::copilot_types::CapturedStore>();
    exported_hooks(
        module,
        "copilotStoreHooks",
        &[
            Hook::Value("AgentSdkError"),
            Hook::Value("CREDENTIAL_CAPABILITY_API_VERSION"),
            Hook::Alias("plainData", "() => requireCopilotRuntime().plainData"),
        ],
    );
    bridged(
        module,
        (
            "captureCopilotStore",
            &["Capture store identity and methods without invoking accessors or doing storage I/O."],
        ),
        Signature::new(
            vec![Parameter::required("value", named("unknown"))],
            named("CapturedCopilotStore"),
        ),
        "copilotStore",
        "copilotStoreHooks",
    );
}

pub(super) fn catalog_options(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("copilotPolicy"),
            Value("encodeNumber"),
            Value("projectCopilotOptions"),
            Value("requireCopilotRuntime"),
        ],
        "./common/runtime.ts",
    );
    link(
        module,
        false,
        &[Type("CopilotCatalogLimits"), Type("CopilotCatalogOptions")],
        "./catalog-types.ts",
    );
    super::super::hooks(
        module,
        "hooks",
        &["copilotPolicy", "encodeNumber", "projectCopilotOptions"],
    );
    surface(
        module,
        (
            "resolveCopilotCatalogLimits",
            &[
                "Resolve the per-read bounds, rejecting a value that cannot bound anything.",
                "",
                "Validation happens here rather than at the read, so a `0` or a `NaN` in the",
                "configuration is a construction-time error instead of a silently disabled limit",
                "discovered under load (Requirement 8.2).",
                "@param options - the caller's catalog options.",
                "@returns the four resolved bounds plus the insecure-HTTP opt-in.",
                "@throws RangeError when a configured bound is not a positive safe integer.",
            ],
        ),
        Signature::new(
            vec![Parameter::defaulted(
                "options",
                named("CopilotCatalogOptions"),
                DefaultValue::EmptyObject,
            )],
            named("CopilotCatalogLimits"),
        ),
        "catalogLimits",
        "hooks",
    );
    surface(
        module,
        (
            "copilotCatalogCacheOptions",
            &[
                "Forward the three cache-policy options, and only the ones that were set.",
                "",
                "A conditional spread rather than defaults: `provider-http` owns catalog caching,",
                "and a default written here would override the runtime's own without anyone",
                "asking for it (Requirement 8.7).",
                "@param options - the caller's catalog options.",
                "@returns an object carrying only the cache options the caller supplied.",
            ],
        ),
        Signature::new(
            vec![Parameter::defaulted(
                "options",
                named("CopilotCatalogOptions"),
                DefaultValue::EmptyObject,
            )],
            Ty::Object(vec![
                super::super::field("catalogTtlMs", named("number"), true, true, &[]),
                super::super::field("catalogStaleTtlMs", named("number"), true, true, &[]),
                super::super::field("catalogFailureBackoffMs", named("number"), true, true, &[]),
            ]),
        ),
        "catalogCacheOptions",
        "hooks",
    );
}

pub(super) fn exchange_response(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("copilotPolicy"),
            Value("rehydrate"),
            Value("requireCopilotRuntime"),
        ],
        "./common/runtime.ts",
    );
    link(module, false, &[Type("CopilotApiToken")], "./exchange-types.ts");
    super::super::hooks(module, "hooks", &["copilotPolicy", "rehydrate"]);
    surface(
        module,
        ("readApiToken", &[]),
        Signature::new(
            vec![
                Parameter::required("raw", named("string")),
                Parameter::required("_secrets", Ty::Array(Box::new(named("string")), true)),
            ],
            named("CopilotApiToken"),
        ),
        "apiToken",
        "hooks",
    );
}

pub(super) fn oauth_errors(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("CopilotDeviceLoginError"),
            Value("credentialFailure"),
            Type("CopilotDeviceLoginReason"),
        ],
        "./common/errors.ts",
    );
    link(module, false, &[Value("requireCopilotRuntime")], "./common/runtime.ts");
    module.line("const hooks = () => ({ CopilotDeviceLoginError, credentialFailure })");
    let factory = || Arg::Ref("hooks()");
    for (name, action, params) in [
        ("deviceAborted", "deviceAborted", vec![]),
        (
            "deviceFailure",
            "deviceFailure",
            vec![
                Parameter::required("message", named("string")),
                Parameter::required("reason", named("CopilotDeviceLoginReason")),
                Parameter::optional("cause", named("unknown")),
            ],
        ),
    ] {
        let signature = Signature::new(params, named("CopilotDeviceLoginError"));
        let args = refs(&signature);
        Call {
            name,
            docs: &[],
            signature,
            target: RUNTIME,
            args: vec![
                Arg::Text("copilotSurface"),
                Arg::Array(vec![Arg::Text(action), Arg::Array(args)]),
                factory(),
            ],
            cast: true,
            returns: true,
        }
        .emit(module);
    }
}

pub(super) fn oauth_http(module: &mut Module) {
    link(module, false, &[Type("CopilotOAuthOptions")], "./oauth-types.ts");
    link(module, false, &[Value("deviceFailure")], "./oauth-errors.ts");
    link(module, false, &[Value("requireCopilotRuntime")], "./common/runtime.ts");
    super::super::hooks(module, "hooks", &["deviceFailure"]);
    surface(
        module,
        ("verificationUrlOf", &[]),
        Signature::new(
            vec![
                Parameter::required("raw", named("string")),
                Parameter::required("options", named("CopilotOAuthOptions")),
            ],
            named("string"),
        ),
        "verificationUrl",
        "hooks",
    );
}
