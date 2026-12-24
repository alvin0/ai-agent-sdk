use super::super::{
    Binding::{Type, Value},
    DefaultValue, Docs, Hook, Module, Parameter, Signature, applied, emit_hooks, field, link, named,
};
use super::antigravity_shape::{Body, BoundSubclass, FactError, InertObject, Override, identity_set, symbol_key};
use super::call_shape::{Arg, Call, Target};
use super::family_shape::symbol_dispatch;
use crate::render::{Declaration, Generic, Item, Type as Ty};

const CORE: &str = "@alvin0/ai-agent-sdk-core";
const PROVIDER: &str = "@alvin0/ai-agent-sdk-core/provider";
const HTTP: &str = "@alvin0/ai-agent-sdk-provider-http";
const PACKAGE: &str = "provider-antigravity";

fn generic() -> Generic {
    Generic {
        name: "T",
        constraint: None,
        default: None,
    }
}

fn promise(ty: Ty) -> Ty {
    applied("Promise", vec![ty])
}

fn bridge(module: &mut Module, hooks: &[Hook]) {
    glue(module, hooks);
}

fn core(module: &mut Module, extra: &[super::super::Binding]) {
    let mut bindings = vec![Value("ModelAdapter"), Value("ModelError")];
    bindings.extend(extra.iter().map(|binding| match binding {
        Value(name) => Value(name),
        Type(name) => Type(name),
    }));
    link(module, false, &bindings, CORE);
}

fn glue(module: &mut Module, hooks: &[Hook]) {
    emit_hooks(module, "hooks", hooks);
    symbol_dispatch(module, PACKAGE, None);
}

/// One `glue` forward that passes every parameter, in order, with the module hooks.
fn forward(module: &mut Module, name: &'static str, docs: Docs, signature: Signature, operation: &'static str) {
    let args = signature.params.iter().map(|param| Arg::Ref(param.name)).collect();
    Call {
        name,
        docs,
        signature,
        target: Target::Function("glue"),
        args: vec![Arg::Text(operation), Arg::Array(args), Arg::Ref("hooks")],
        cast: false,
        returns: true,
    }
    .emit(module);
}

const HTTP_HOOKS: [Hook; 3] = [
    Hook::Value("rust"),
    Hook::Value("AgentSdkError"),
    Hook::Value("AntigravityHttpError"),
];

fn options_with(extra: Ty) -> Ty {
    Ty::Intersection(vec![named("AntigravityOAuthOptions"), extra])
}

pub(super) fn http(module: &mut Module) {
    core(module, &[]);
    link(module, false, &[Value("AgentSdkError"), Type("SdkLogger")], PROVIDER);
    link(module, false, &[Type("AntigravityOAuthOptions")], "./types.ts");
    link(module, false, &[Value("rust")], "./rust.ts");
    InertObject {
        name: "NULL_LOGGER",
        ty: named("SdkLogger"),
        reflexive: "child",
        methods: &["trace", "debug", "info", "warn", "error", "fatal"],
    }
    .emit(module);
    FactError {
        name: "AntigravityHttpError",
        parent: "AgentSdkError",
        fact: "status",
        ty: named("number"),
        prefix: "Antigravity request failed (HTTP ",
        suffix: ")",
    }
    .emit(module);
    declaration!(
        module,
        Alias {
            exported: false,
            name: "Callback",
            docs: &[],
            generic: vec![],
            ty: Ty::Callback(
                vec![
                    crate::render::Argument {
                        rest: false,
                        name: "payload",
                        optional: false,
                        ty: named("any")
                    },
                    crate::render::Argument {
                        rest: false,
                        name: "signal",
                        optional: false,
                        ty: named("AbortSignal")
                    },
                ],
                Box::new(named("unknown")),
            ),
        }
    );
    declaration!(
        module,
        Alias {
            exported: false,
            name: "HostOptions",
            docs: &[],
            generic: vec![],
            ty: options_with(Ty::Object(vec![
                field("redirectUri", named("string"), true, true, &[]),
                field("streamIdleTimeoutMs", named("number"), true, true, &[]),
                field("maxSseEventChars", named("number"), true, true, &[]),
            ])),
        }
    );
    bridge(module, &HTTP_HOOKS);
    forward(
        module,
        "task",
        &[],
        Signature {
            generic: vec![generic()],
            params: vec![
                Parameter::required("operation", named("string")),
                Parameter::required("input", named("object")),
                Parameter::defaulted("options", named("HostOptions"), DefaultValue::EmptyObject),
                Parameter::defaulted(
                    "callbacks",
                    applied("Record", vec![named("string"), named("Callback")]),
                    DefaultValue::EmptyObject,
                ),
                Parameter::optional("extraInit", named("RequestInit")),
            ],
            result: promise(named("T")),
        },
        "antigravityTask",
    );
    forward(
        module,
        "requestJson",
        &[],
        Signature::new(
            vec![
                Parameter::required("url", named("string")),
                Parameter::required("init", named("RequestInit")),
                Parameter::required("options", named("AntigravityOAuthOptions")),
            ],
            promise(applied("Record", vec![named("string"), named("unknown")])),
        ),
        "antigravityRequestJson",
    );
    forward(
        module,
        "abortable",
        &[],
        Signature {
            generic: vec![generic()],
            params: vec![
                Parameter::required("promise", promise(named("T"))),
                Parameter::required("signal", named("AbortSignal")),
            ],
            result: promise(named("T")),
        },
        "antigravityAbortable",
    );
}

pub(super) fn auth(module: &mut Module) {
    core(module, &[]);
    link(
        module,
        false,
        &[
            Value("AgentSdkError"),
            Value("defineCredentialStore"),
            Type("CredentialOperationOptions"),
        ],
        PROVIDER,
    );
    link(module, false, &[Value("withCredentialRefresh")], HTTP);
    link(module, false, &[Value("AntigravityHttpError")], "./http.ts");
    link(module, false, &[Value("rust")], "./rust.ts");
    link(
        module,
        false,
        &[
            Type("AntigravityAuthFile"),
            Type("AntigravityCredentialStore"),
            Type("AntigravityOAuthOptions"),
        ],
        "./types.ts",
    );
    bridge(
        module,
        &[
            Hook::Value("rust"),
            Hook::Value("AgentSdkError"),
            Hook::Value("AntigravityHttpError"),
            Hook::Value("defineCredentialStore"),
            Hook::Value("withCredentialRefresh"),
        ],
    );
    forward(
        module,
        "validateAntigravityAuthFile",
        &[],
        Signature::new(
            vec![Parameter::required("value", named("unknown"))],
            named("AntigravityAuthFile"),
        ),
        "antigravityValidate",
    );
    forward(
        module,
        "memoryAntigravityCredentialStore",
        &[],
        Signature::new(
            vec![Parameter::optional("initial", named("AntigravityAuthFile"))],
            named("AntigravityCredentialStore"),
        ),
        "antigravityMemoryStore",
    );
    forward(
        module,
        "createAntigravityCredentialResolver",
        &[],
        Signature::new(
            vec![
                Parameter::required("store", named("AntigravityCredentialStore")),
                Parameter::required("options", named("AntigravityOAuthOptions")),
            ],
            Ty::Callback(
                vec![crate::render::Argument {
                    rest: false,
                    name: "operation",
                    optional: false,
                    ty: named("CredentialOperationOptions"),
                }],
                Box::new(promise(named("AntigravityAuthFile"))),
            ),
        ),
        "antigravityResolver",
    );
}

pub(super) fn oauth(module: &mut Module) {
    core(module, &[]);
    link(module, false, &[Value("AgentSdkError")], PROVIDER);
    link(
        module,
        false,
        &[Value("AntigravityHttpError"), Value("NULL_LOGGER")],
        "./http.ts",
    );
    link(module, false, &[Value("rust")], "./rust.ts");
    link(
        module,
        false,
        &[
            Type("AntigravityAuthorization"),
            Type("AntigravityCredentialStore"),
            Type("AntigravityLoginResult"),
            Type("AntigravityOAuthOptions"),
        ],
        "./types.ts",
    );
    identity_set(module, "consumed", named("AntigravityAuthorization"));
    bridge(
        module,
        &[
            Hook::Value("rust"),
            Hook::Value("AgentSdkError"),
            Hook::Value("AntigravityHttpError"),
            Hook::Value("NULL_LOGGER"),
            Hook::Value("consumed"),
        ],
    );
    forward(
        module,
        "createAntigravityAuthorization",
        &["Create a random, opaque state. The PKCE verifier never travels in the URL."],
        Signature::new(
            vec![Parameter::required(
                "options",
                options_with(Ty::Object(vec![field(
                    "redirectUri",
                    named("string"),
                    true,
                    false,
                    &[],
                )])),
            )],
            promise(named("AntigravityAuthorization")),
        ),
        "antigravityAuthorize",
    );
    forward(
        module,
        "resolveAntigravityProject",
        &["Discover the account's actual project; never manufacture a project or switch quota hosts."],
        Signature::new(
            vec![
                Parameter::required("accessToken", named("string")),
                Parameter::required("options", named("AntigravityOAuthOptions")),
            ],
            promise(named("string")),
        ),
        "antigravityProject",
    );
    forward(
        module,
        "readAntigravityCredentialRevision",
        &["Read the revision to bind an interactive login to the credential it is replacing."],
        Signature::new(
            vec![
                Parameter::required("store", named("AntigravityCredentialStore")),
                Parameter::required("signal", named("AbortSignal")),
            ],
            promise(Ty::Union(vec![named("string"), named("null")])),
        ),
        "antigravityRevision",
    );
    forward(
        module,
        "completeAntigravityLogin",
        &["Validate one callback and commit credentials only after token exchange and project discovery succeed."],
        Signature::new(
            vec![
                Parameter::required("store", named("AntigravityCredentialStore")),
                Parameter::required("authorization", named("AntigravityAuthorization")),
                Parameter::required("params", named("URLSearchParams")),
                Parameter::defaulted(
                    "options",
                    options_with(Ty::Object(vec![field(
                        "expectedRevision",
                        Ty::Union(vec![named("string"), named("null")]),
                        true,
                        true,
                        &[],
                    )])),
                    DefaultValue::EmptyObject,
                ),
            ],
            promise(named("AntigravityLoginResult")),
        ),
        "antigravityLogin",
    );
}

fn method(name: &'static str, params: Vec<Parameter>, result: Ty, body: Body) -> Override {
    Override {
        name,
        signature: Signature::new(params, result),
        body,
    }
}

pub(super) fn adapter(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("defineModelProviderPlugin"),
            Type("ModelInvocationContext"),
            Type("ModelTarget"),
        ],
        PROVIDER,
    );
    core(module, &[Value("resolveRetryPolicy")]);
    link(
        module,
        false,
        &[
            Value("HttpModelAdapter"),
            Value("endpointHeaders"),
            Value("mergeRequestBody"),
            Value("observeCredentialOperation"),
            Value("observeModelCatalogOperation"),
            Type("HttpConnection"),
            Type("ProviderCatalogModel"),
            Type("ProviderRequest"),
            Type("ProtocolSseEvent"),
            Type("ProtocolStreamChunk"),
            Type("ProviderRequestLogger"),
            Type("ProviderResponseLogger"),
            Type("RuntimeHttpProviderOptions"),
        ],
        HTTP,
    );
    link(
        module,
        false,
        &[Value("createAntigravityCredentialResolver")],
        "./auth.ts",
    );
    link(module, false, &[Value("NULL_LOGGER"), Value("task")], "./http.ts");
    link(module, false, &[Value("rust")], "./rust.ts");
    link(module, false, &[Value("serializeAntigravityRequest")], "./serialize.ts");
    link(module, false, &[Value("translateAntigravityStream")], "./translate.ts");
    link(
        module,
        false,
        &[Type("AntigravityCredentialStore"), Type("AntigravityOAuthOptions")],
        "./types.ts",
    );
    crate::companions::provider_antigravity::adapter::emit_0(module);
    symbol_key(
        module,
        "adapterCodec",
        "@alvin0/ai-agent-sdk/provider-http-adapter-codec",
    );
    crate::companions::provider_antigravity::adapter::emit_1(module);
    BoundSubclass {
        name: "AntigravityAdapter",
        parent: "HttpModelAdapter",
        comments: &[],
        codec: ("adapterCodec", "antigravity"),
        display: "Antigravity",
        handle: ("bound", named("BoundAdapter")),
        param: ("options", named("AntigravityProviderOptions")),
        create: ("glue", "antigravityBind", "hooks"),
        optional: ("response", "observeResponse"),
        methods: vec![
            method(
                "connect",
                vec![
                    Parameter::required("provider", named("string")),
                    Parameter::optional("signal", named("AbortSignal")),
                    Parameter::optional("context", named("ModelInvocationContext")),
                    Parameter::optional("model", named("string")),
                ],
                promise(named("AntigravityConnection")),
                Body::Bound("connect"),
            ),
            method(
                "endpointPath",
                vec![],
                named("string"),
                Body::Text("/v1internal:streamGenerateContent?alt=sse"),
            ),
            method(
                "buildBody",
                vec![Parameter::required("request", named("ProviderRequest"))],
                named("unknown"),
                Body::Bound("buildBody"),
            ),
            method(
                "translate",
                vec![Parameter::required(
                    "events",
                    applied("AsyncIterable", vec![named("ProtocolSseEvent")]),
                )],
                applied("AsyncGenerator", vec![named("ProtocolStreamChunk")]),
                Body::Function("translateAntigravityStream"),
            ),
            method(
                "observeRequest",
                vec![Parameter::required(
                    "record",
                    Ty::Indexed(
                        Box::new(applied("Parameters", vec![named("ProviderRequestLogger")])),
                        Box::new(named("0")),
                    ),
                )],
                applied("ReturnType", vec![named("ProviderRequestLogger")]),
                Body::Bound("request"),
            ),
        ],
    }
    .emit(module);
    glue(
        module,
        &[
            Hook::Value("AntigravityAdapter"),
            Hook::Value("rust"),
            Hook::Value("task"),
            Hook::Value("NULL_LOGGER"),
            Hook::Value("defineModelProviderPlugin"),
            Hook::Value("createAntigravityCredentialResolver"),
            Hook::Value("resolveRetryPolicy"),
            Hook::Value("endpointHeaders"),
            Hook::Value("mergeRequestBody"),
            Hook::Value("observeCredentialOperation"),
            Hook::Value("observeModelCatalogOperation"),
            Hook::Value("serializeAntigravityRequest"),
        ],
    );
    forward(
        module,
        "antigravityAdapter",
        &[],
        Signature::new(
            vec![Parameter::required("options", named("AntigravityProviderOptions"))],
            named("HttpModelAdapter"),
        ),
        "antigravityAdapter",
    );
    forward(
        module,
        "antigravityPlugin",
        &[],
        Signature::new(
            vec![Parameter::required("options", named("AntigravityPluginOptions"))],
            Ty::InferredImport(PROVIDER, "ComposableModelProviderPlugin"),
        ),
        "antigravityPlugin",
    );
}
