use super::*;

fn method(name: &'static str, params: Vec<Parameter>, result: Ty, body: Body) -> Override {
    Override {
        name,
        signature: Signature::new(params, result),
        body,
    }
}

fn imports(module: &mut Module) {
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
}

fn model(module: &mut Module) {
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
        methods: methods(),
    }
    .emit(module);
}

fn methods() -> Vec<Override> {
    vec![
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
        method("endpointPath", vec![], named("string"), Body::Text(path::GENERATE)),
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
    ]
}

pub(in super::super) fn adapter(module: &mut Module) {
    imports(module);
    model(module);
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
