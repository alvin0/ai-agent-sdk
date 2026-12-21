use super::*;

pub(in crate::facades) fn emit_runtime_registry_call(module: &mut Module) {
    link(
        module,
        false,
        &[
            Val("callConfigEquals"),
            Ty("CallConfig"),
            Ty("CallConfigAdapterDefaults"),
        ],
        "../contract/call-config.ts",
    );
    link(
        module,
        false,
        &[Ty("GenerateOptions")],
        "../contract/generate-options.ts",
    );
    link(
        module,
        false,
        &[
            Ty("ModelContext"),
            Ty("ModelModality"),
            Ty("ResolvedModelInfo"),
            Ty("RuntimeDefaults"),
        ],
        "../contract/model-info.ts",
    );
    link(
        module,
        false,
        &[Ty("ResolvedRetryPolicy")],
        "../contract/retry-policy.ts",
    );
    link(module, false, &[Val("ModelError")], "../errors/model-error.ts");
    link(
        module,
        false,
        &[Val("callRustHost")],
        "../internal/rust-host/callback.ts",
    );
    link(
        module,
        false,
        &[Val("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Val("deepFreeze")], "../primitives/freeze.ts");
    link(
        module,
        false,
        &[Ty("ModelCallHandle"), Ty("ModelInvocationContext")],
        "../observation/report.ts",
    );
    link(
        module,
        false,
        &[Val("normalizeResolvedModelInfo"), Val("resolveCallWithModelInfo")],
        "./model-metadata.ts",
    );
    link(
        module,
        false,
        &[Ty("PreparedDispatch"), Ty("RuntimeAdapterRegistration")],
        "./model-stream.ts",
    );
    declare_interface(
        module,
        true,
        "PreparedCall",
        &["One call whose configuration and adapter registration were resolved together."],
        vec![],
        vec![],
        vec![
            field(
                "config",
                named("CallConfig"),
                true,
                false,
                &["Detached, deep-frozen config with any adapter-owned default materialized."],
            ),
            field(
                "retryPolicy",
                named("ResolvedRetryPolicy"),
                true,
                false,
                &["Immutable retry policy captured with the adapter registration."],
            ),
            field(
                "context",
                named("ModelContext"),
                true,
                true,
                &["Context capacity resolved with the registration-bound call."],
            ),
            field(
                "inputModalities",
                Type::Array(Box::new(named("ModelModality")), true),
                true,
                true,
                &["Exact model modalities captured with the dispatch generation."],
            ),
            field(
                "model",
                named("ResolvedModelInfo"),
                true,
                false,
                &["Complete validated capability snapshot bound to this adapter generation."],
            ),
            field(
                "adapterDefaults",
                named("CallConfigAdapterDefaults"),
                true,
                false,
                &["Which config fields the adapter supplied rather than the caller."],
            ),
            crate::render::Member {
                name: "stream",
                ty: Type::Callback(
                    vec![
                        crate::render::Argument {
                            name: "options",
                            ty: named("GenerateOptions"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "context",
                            ty: named("ModelInvocationContext"),
                            rest: false,
                            optional: true,
                        },
                    ],
                    Box::new(named("ModelCallHandle")),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[
                    "Dispatch this call ONCE, through the registration captured at preparation.",
                    "@param options - the assembled request, carrying the prepared config.",
                    "@returns the chunk stream, including middleware.",
                ],
            },
        ],
    );
    declare_interface(
        module,
        false,
        "PreparedCallHost",
        &[],
        vec![],
        vec![],
        vec![
            field("maxCatalogBytes", named("number"), true, false, &[]),
            field("defaults", named("RuntimeDefaults"), true, false, &[]),
            crate::render::Member {
                name: "registration",
                ty: Type::Callback(
                    vec![crate::render::Argument {
                        name: "provider",
                        ty: named("string"),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(named("RuntimeAdapterRegistration")),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "dispatch",
                ty: Type::Callback(
                    vec![
                        crate::render::Argument {
                            name: "options",
                            ty: named("GenerateOptions"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "context",
                            ty: Type::Union(vec![named("ModelInvocationContext"), named("undefined")]),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "prepared",
                            ty: named("PreparedDispatch"),
                            rest: false,
                            optional: false,
                        },
                    ],
                    Box::new(named("ModelCallHandle")),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
        ],
    );
    hooks(
        module,
        "hooks",
        &[
            "callRustHost",
            "callConfigEquals",
            "ModelError",
            "deepFreeze",
            "normalizeResolvedModelInfo",
            "resolveCallWithModelInfo",
        ],
    );
    Call::Glue {
        loader: "requireRustRuntime",
        loaded: false,
        family: "prepareRegistryCall",
        operation: None,
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "prepareRegistryCall",
        &[],
        Signature::new(
            vec![
                Parameter::required("config", named("CallConfig")),
                Parameter::required("signal", Type::Union(vec![named("AbortSignal"), named("undefined")])),
                Parameter::required(
                    "invocationContext",
                    Type::Union(vec![named("ModelInvocationContext"), named("undefined")]),
                ),
                Parameter::required("host", named("PreparedCallHost")),
            ],
            applied("Promise", vec![named("PreparedCall")]),
        ),
    );
}

pub(in crate::facades) fn emit_runtime_registry_plugin(module: &mut Module) {
    link(module, false, &[Ty("ModelAdapter")], "../contract/adapter.ts");
    link(module, false, &[Val("ModelError")], "../errors/model-error.ts");
    link(
        module,
        false,
        &[Val("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[
            Val("PluginError"),
            Ty("ModelProviderPlugin"),
            Ty("PluginRegistrationHandle"),
            Ty("StreamMiddleware"),
        ],
        "../plugin/provider-plugin.ts",
    );
    link(module, false, &[Ty("RuntimeAdapterRegistration")], "./model-stream.ts");
    link(module, false, &[Ty("RegistryAdapterStore")], "./registry-topology.ts");
    declare_alias(
        module,
        false,
        "AdapterRegistration",
        &[],
        vec![],
        named("RuntimeAdapterRegistration"),
    );
    declare_interface(
        module,
        false,
        "PluginOwner",
        &[],
        vec![],
        vec![],
        vec![
            field("pluginId", named("string"), true, false, &[]),
            field("family", named("string"), true, false, &[]),
        ],
    );
    declare_interface(
        module,
        true,
        "PluginInstallationHost",
        &[],
        vec![],
        vec![],
        vec![
            field("adapters", named("RegistryAdapterStore"), true, false, &[]),
            field(
                "middleware",
                Type::Array(Box::new(named("StreamMiddleware")), false),
                true,
                false,
                &[],
            ),
            field(
                "plugins",
                applied("Map", vec![named("string"), named("InstalledPlugin")]),
                true,
                false,
                &[],
            ),
            crate::render::Member {
                name: "prepareRoutes",
                ty: Type::Callback(
                    vec![
                        crate::render::Argument {
                            name: "routes",
                            ty: Type::Array(Box::new(named("string")), true),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "adapter",
                            ty: named("ModelAdapter"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "owned",
                            ty: applied("ReadonlySet", vec![named("string")]),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "owner",
                            ty: named("PluginOwner"),
                            rest: false,
                            optional: false,
                        },
                    ],
                    Box::new(Type::Array(Box::new(named("AdapterRegistration")), false)),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "emitAdaptersUpdated",
                ty: Type::Callback(vec![], Box::new(named("void"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
        ],
    );
    declare_interface(
        module,
        true,
        "InstalledPlugin",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "routes",
                applied("ReadonlySet", vec![named("string")]),
                true,
                false,
                &[],
            ),
            field(
                "registrations",
                Type::Array(Box::new(named("AdapterRegistration")), true),
                true,
                false,
                &[],
            ),
            field(
                "middleware",
                Type::Array(Box::new(named("StreamMiddleware")), true),
                true,
                false,
                &[],
            ),
            field(
                "cleanup",
                Type::Callback(vec![], Box::new(named("void"))),
                true,
                true,
                &[],
            ),
        ],
    );
    hooks(module, "hooks", &["ModelError", "PluginError"]);
    Call::Glue {
        loader: "requireRustRuntime",
        loaded: false,
        family: "installRegistryPlugin",
        operation: None,
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "installProviderPlugin",
        &[],
        Signature::new(
            vec![
                Parameter::required("plugin", named("ModelProviderPlugin")),
                Parameter::required("host", named("PluginInstallationHost")),
            ],
            named("PluginRegistrationHandle"),
        ),
    );
}

pub(in crate::facades) fn emit_runtime_registry_routes(module: &mut Module) {
    use core_composition_shapes::{Call, Class, Initializer, Method, MethodCall, StatePacket};
    link(module, false, &[Val("routeState"),Val("registerRoutes")], "../internal/rust-host/route-admission.ts");
    link(module, false, &[Val("ModelAdapter")], "../contract/adapter.ts");
    link(module, false, &[Ty("ProviderInfo")], "../contract/model-info.ts");
    link(
        module,
        false,
        &[Val("resolveRetryPolicy")],
        "../contract/retry-policy.ts",
    );
    link(module, false, &[Val("ModelError")], "../errors/model-error.ts");
    link(
        module,
        false,
        &[Val("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Ty("RuntimeAdapterRegistration")], "./model-stream.ts");
    link(
        module,
        false,
        &[
            Ty("AdapterRegistrationHandle"),
            Ty("ModelProviderPlugin"),
            Ty("PluginRegistrationHandle"),
            Ty("StreamMiddleware"),
        ],
        "../plugin/provider-plugin.ts",
    );
    link(
        module,
        false,
        &[Val("validateAdapterInfo")],
        "./registry-support.ts",
    );
    link(
        module,
        false,
        &[Val("createRegistryAdapterStore")],
        "./registry-topology.ts",
    );
    link(module, false, &[Ty("RegistryAdapterStore")], "./registry-topology.ts");
    link(module, false, &[Val("installProviderPlugin")], "./registry-plugin.ts");
    module.line("const defaultProviderInfo = ModelAdapter.prototype.providerInfo");
    hooks(
        module,
        "hooks",
        &[
            "ModelError",
            "resolveRetryPolicy",
            "validateAdapterInfo",
            "defaultProviderInfo",
            "createRegistryAdapterStore",
            "installProviderPlugin",
        ],
    );
    let registration = || named("RuntimeAdapterRegistration");
    let callback = || Type::Callback(vec![], Box::new(named("void")));
    let arg = Parameter::required;
    let method = |name, comments: Docs, params, result| Method {
        name,
        comments,
        signature: Signature::new(params, result),
        call: if name == "registerAdapter" {
            MethodCall::Operation(Call::Configure("registerRoutes", "this.state"))
        } else { MethodCall::State {
            field: "state",
            loader: "requireRustRuntime",
            family: "registryRoutes",
            operation: name,
            packing: StatePacket::Direct(2),
        } },
        getter: false,
        returns: true,
    };
    Class {
        name: "RegistryRoutes",
        exported: true,
        parent: None,
        contract: None,
        comments: &["Own adapter topology, atomic registration swaps, and topology notifications."],
        fields: vec![],
        signature: Signature::new(
            vec![Parameter::optional("adapters", named("RegistryAdapterStore"))],
            named("void"),
        ),
        parameter_properties: &[],
        load: None,
        initializer: Initializer::Bind {
            field: "state", ty: named("unknown"), call: Call::Configure("routeState", "hooks"),
        },
        methods: vec![
            method(
                "install",
                &["Install one provider plugin as a single synchronous topology transaction."],
                vec![
                    arg("plugin", named("ModelProviderPlugin")),
                    arg("middleware", Type::Array(Box::new(named("StreamMiddleware")), false)),
                ],
                named("PluginRegistrationHandle"),
            ),
            method(
                "registerAdapter",
                &["Register all routes atomically and return their disposer."],
                vec![
                    arg("providers", Type::Array(Box::new(named("string")), true)),
                    arg("adapter", named("ModelAdapter")),
                ],
                named("AdapterRegistrationHandle"),
            ),
            method(
                "onAdaptersUpdated",
                &["Subscribe to route changes and return the unsubscriber."],
                vec![arg("listener", callback())],
                callback(),
            ),
            method(
                "listProviders",
                &[],
                vec![],
                Type::Array(Box::new(named("ProviderInfo")), false),
            ),
            method(
                "registration",
                &[],
                vec![arg("provider", named("string"))],
                registration(),
            ),
            method("has", &[], vec![arg("provider", named("string"))], named("boolean")),
            method(
                "find",
                &[],
                vec![arg("provider", named("string"))],
                Type::Union(vec![registration(), named("undefined")]),
            ),
        ],
    }
    .emit(module);
}

pub(in crate::facades) fn emit_runtime_registry_topology(module: &mut Module) {
    link(module, false, &[Ty("RuntimeAdapterRegistration")], "./model-stream.ts");
    link(
        module,
        false,
        &[Val("createNamedRegistryAdapterStore")],
        "../internal/rust-host/registry-route-store.ts",
    );
    let method = |name, params, result| crate::render::Member {
        name,
        ty: Type::Callback(params, Box::new(result)),
        optional: false,
        format: crate::render::MemberFormat::Method,
        docs: &[],
    };
    let route = || crate::render::Argument {
        name: "route",
        ty: named("string"),
        rest: false,
        optional: false,
    };
    let registration = || named("RuntimeAdapterRegistration");
    declare_interface(
        module,
        true,
        "RegistryAdapterStore",
        &[],
        vec![],
        vec![],
        vec![
            method(
                "get",
                vec![route()],
                Type::Union(vec![registration(), named("undefined")]),
            ),
            method("has", vec![route()], named("boolean")),
            method(
                "set",
                vec![
                    route(),
                    crate::render::Argument {
                        name: "registration",
                        ty: registration(),
                        rest: false,
                        optional: false,
                    },
                ],
                named("void"),
            ),
            method("delete", vec![route()], named("void")),
            method("values", vec![], applied("Iterable", vec![registration()])),
        ],
    );
    Call::Forward("createNamedRegistryAdapterStore").emit(
        module,
        "createRegistryAdapterStore",
        &["Rust owns route membership and order; the host retains the provider objects."],
        Signature::new(vec![], named("RegistryAdapterStore")),
    );
}

pub(in crate::facades) fn emit_runtime_registry(module: &mut Module) {
    link(
        module,
        false,
        &[
            Ty("CallConfig"),
            Ty("GenerateOptions"),
            Ty("ModelAdapter"),
            Ty("ModelCatalogOptions"),
            Ty("ModelCatalogSnapshot"),
            Ty("ModelInfo"),
            Ty("ProviderInfo"),
            Ty("ResolvedModelInfo"),
            Ty("ResolvedRetryPolicy"),
            Ty("RuntimeDefaults"),
        ],
        "../contract/index.ts",
    );
    link(
        module,
        false,
        &[
            Ty("ModelCallHandle"),
            Ty("ModelInvocationContext"),
            Ty("ObservationPort"),
            Ty("ObservationResource"),
        ],
        "../observation/index.ts",
    );
    link(
        module,
        false,
        &[
            Ty("AdapterRegistrationHandle"),
            Ty("ModelProviderPlugin"),
            Ty("PluginRegistrationHandle"),
            Ty("StreamMiddleware"),
        ],
        "../plugin/provider-plugin.ts",
    );
    link(
        module,
        false,
        &[Val("deepFreeze"), Val("SDK_VERSION")],
        "../primitives/index.ts",
    );
    link(
        module,
        false,
        &[Val("callRustHost")],
        "../internal/rust-host/callback.ts",
    );
    link(
        module,
        false,
        &[Val("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Val("createModelCallHandle")], "./model-call-handle.ts");
    link(
        module,
        false,
        &[Val("bindRunEngineRegistry"),Val("registerRunAdapter")],
        "../internal/rust-host/run-engine-registry.ts",
    );
    core_composition_shapes::namespace_import(module, "metadata", "./model-metadata.ts");
    link(
        module,
        false,
        &[Val("prepareRegistryCall"), Ty("PreparedCall")],
        "./registry-call.ts",
    );
    link(module, false, &[Val("adapterHooks")], "./model-stream.ts");
    link(module, false, &[Val("createRegistryStream")], "./registry-dispatch.ts");
    link(module, false, &[Val("RegistryRoutes")], "./registry-routes.ts");
    link(
        module,
        false,
        &[
            Val("positiveSafeInteger"),
            Val("registrationEvidence"),
            Val("validateRuntimeDefaults"),
        ],
        "./registry-support.ts",
    );
    link(module, true, &[Ty("PreparedCall")], "./registry-call.ts");
    link(
        module,
        true,
        &[Ty("AdapterRegistrationHandle"), Ty("StreamMiddleware")],
        "../plugin/provider-plugin.ts",
    );
    declare_interface(
        module,
        true,
        "ModelRegistryOptions",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "maxCatalogModels",
                named("number"),
                true,
                true,
                &["Maximum model rows accepted from one adapter catalog. Defaults to 2,048."],
            ),
            field(
                "maxCatalogBytes",
                named("number"),
                true,
                true,
                &["Maximum serialized bytes accepted from a catalog or model-info record. Defaults to 4 MiB."],
            ),
            field(
                "observation",
                named("ObservationPort"),
                true,
                true,
                &["Default observation port; a per-call invocation context may override it."],
            ),
            field(
                "observationResource",
                named("ObservationResource"),
                true,
                true,
                &["Safe SDK/service/runtime identity copied onto observation events."],
            ),
            field(
                "defaults",
                named("RuntimeDefaults"),
                true,
                true,
                &[
                    "SDK-wide fallbacks (context window, output cap, accepted modalities) used",
                    "only when neither a model nor its route names one. See {@link RuntimeDefaults}.",
                ],
            ),
        ],
    );
    core_composition_shapes::host_hooks(
        module,
        "hooks",
        &[
            core_composition_shapes::HostHook::Spread("metadata"),
            core_composition_shapes::HostHook::Link(Hook::Value("RegistryRoutes")),
            core_composition_shapes::HostHook::Link(Hook::Value("callRustHost")),
            core_composition_shapes::HostHook::Link(Hook::Value("deepFreeze")),
            core_composition_shapes::HostHook::Link(Hook::Value("SDK_VERSION")),
            core_composition_shapes::HostHook::Link(Hook::Value("createModelCallHandle")),
            core_composition_shapes::HostHook::Link(Hook::Value("prepareRegistryCall")),
            core_composition_shapes::HostHook::Link(Hook::Value("adapterHooks")),
            core_composition_shapes::HostHook::Link(Hook::Value("createRegistryStream")),
            core_composition_shapes::HostHook::Link(Hook::Value("positiveSafeInteger")),
            core_composition_shapes::HostHook::Link(Hook::Value("registrationEvidence")),
            core_composition_shapes::HostHook::Link(Hook::Value("validateRuntimeDefaults")),
        ],
    );
    {
        use core_composition_shapes::{Class, Initializer, Method, MethodCall};
        Class {
            name: "ModelRegistry",
            exported: true,
            parent: None,
            contract: None,
            comments: &["Routes model calls to the registered adapters."],
            fields: vec![],
            signature: Signature::new(
                vec![Parameter::defaulted(
                    "options",
                    named("ModelRegistryOptions"),
                    DefaultValue::EmptyObject,
                )],
                named("void"),
            ),
            parameter_properties: &[],
            load: None,
            initializer: Initializer::Bind {
                field: "state",
                ty: named("unknown"),
                call: Call::Configure("bindRunEngineRegistry", "this, hooks"),
            },
            methods: vec![
                Method {
                    name: "install",
                    signature: Signature::new(
                        vec![Parameter::required("plugin", named("ModelProviderPlugin"))],
                        named("PluginRegistrationHandle"),
                    ),
                    call: MethodCall::State {
                        field: "state",
                        loader: "requireRustRuntime",
                        family: "modelRegistry",
                        operation: "install",
                        packing: core_composition_shapes::StatePacket::Array,
                    },
                    comments: &["Install a provider plugin as one synchronous topology transaction."],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "registerAdapter",
                    signature: Signature::new(
                        vec![
                            Parameter::required("providers", Type::Array(Box::new(named("string")), true)),
                            Parameter::required("adapter", named("ModelAdapter")),
                        ],
                        named("AdapterRegistrationHandle"),
                    ),
                    call: MethodCall::Operation(Call::Configure("registerRunAdapter", "this.state")),
                    comments: &["Register all routes atomically and return their registration handle."],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "use",
                    signature: Signature::new(
                        vec![Parameter::required("middleware", named("StreamMiddleware"))],
                        Type::Callback(vec![], Box::new(named("void"))),
                    ),
                    call: MethodCall::State {
                        field: "state",
                        loader: "requireRustRuntime",
                        family: "modelRegistry",
                        operation: "use",
                        packing: core_composition_shapes::StatePacket::Array,
                    },
                    comments: &["Install a stream middleware and return its disposer."],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "onAdaptersUpdated",
                    signature: Signature::new(
                        vec![Parameter::required(
                            "listener",
                            Type::Callback(vec![], Box::new(named("void"))),
                        )],
                        Type::Callback(vec![], Box::new(named("void"))),
                    ),
                    call: MethodCall::State {
                        field: "state",
                        loader: "requireRustRuntime",
                        family: "modelRegistry",
                        operation: "onAdaptersUpdated",
                        packing: core_composition_shapes::StatePacket::Array,
                    },
                    comments: &["Subscribe to topology changes and return the unsubscriber."],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "listProviders",
                    signature: Signature::new(vec![], Type::Array(Box::new(named("ProviderInfo")), false)),
                    call: MethodCall::State {
                        field: "state",
                        loader: "requireRustRuntime",
                        family: "modelRegistry",
                        operation: "listProviders",
                        packing: core_composition_shapes::StatePacket::Array,
                    },
                    comments: &["Return detached provider metadata in registration order."],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "listModels",
                    signature: Signature::new(
                        vec![
                            Parameter::required("provider", named("string")),
                            Parameter::optional("signal", named("AbortSignal")),
                        ],
                        applied("Promise", vec![Type::Array(Box::new(named("ModelInfo")), false)]),
                    ),
                    call: MethodCall::State {
                        field: "state",
                        loader: "requireRustRuntime",
                        family: "modelRegistry",
                        operation: "listModels",
                        packing: core_composition_shapes::StatePacket::Array,
                    },
                    comments: &["Return the validated catalog rows advertised by a provider."],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "modelCatalog",
                    signature: Signature::new(
                        vec![
                            Parameter::required("provider", named("string")),
                            Parameter::defaulted("options", named("ModelCatalogOptions"), DefaultValue::EmptyObject),
                        ],
                        applied("Promise", vec![named("ModelCatalogSnapshot")]),
                    ),
                    call: MethodCall::State {
                        field: "state",
                        loader: "requireRustRuntime",
                        family: "modelRegistry",
                        operation: "modelCatalog",
                        packing: core_composition_shapes::StatePacket::Array,
                    },
                    comments: &["Resolve and validate an uncached adapter catalog generation."],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "resolveModelInfo",
                    signature: Signature::new(
                        vec![
                            Parameter::required("provider", named("string")),
                            Parameter::required("model", named("string")),
                            Parameter::optional("signal", named("AbortSignal")),
                        ],
                        applied("Promise", vec![named("ResolvedModelInfo")]),
                    ),
                    call: MethodCall::State {
                        field: "state",
                        loader: "requireRustRuntime",
                        family: "modelRegistry",
                        operation: "resolveModelInfo",
                        packing: core_composition_shapes::StatePacket::Array,
                    },
                    comments: &["Resolve validated metadata for one exact model."],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "retryPolicy",
                    signature: Signature::new(
                        vec![Parameter::required("provider", named("string"))],
                        named("ResolvedRetryPolicy"),
                    ),
                    call: MethodCall::State {
                        field: "state",
                        loader: "requireRustRuntime",
                        family: "modelRegistry",
                        operation: "retryPolicy",
                        packing: core_composition_shapes::StatePacket::Array,
                    },
                    comments: &["Read the retry policy captured for one route."],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "prepareCall",
                    signature: Signature::new(
                        vec![
                            Parameter::required("config", named("CallConfig")),
                            Parameter::optional("signal", named("AbortSignal")),
                            Parameter::optional("invocationContext", named("ModelInvocationContext")),
                        ],
                        applied("Promise", vec![named("PreparedCall")]),
                    ),
                    call: MethodCall::State {
                        field: "state",
                        loader: "requireRustRuntime",
                        family: "modelRegistry",
                        operation: "prepareCall",
                        packing: core_composition_shapes::StatePacket::Array,
                    },
                    comments: &["Capture an adapter registration and configuration for one dispatch."],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "stream",
                    signature: Signature::new(
                        vec![
                            Parameter::required("options", named("GenerateOptions")),
                            Parameter::optional("context", named("ModelInvocationContext")),
                        ],
                        named("ModelCallHandle"),
                    ),
                    call: MethodCall::State {
                        field: "state",
                        loader: "requireRustRuntime",
                        family: "modelRegistry",
                        operation: "stream",
                        packing: core_composition_shapes::StatePacket::Array,
                    },
                    comments: &["Stream a model call through the current adapter and middleware chain."],
                    getter: false,
                    returns: true,
                },
            ],
        }
        .emit(module);
    }
}

pub(in crate::facades) fn emit_runtime_registry_dispatch(module: &mut Module) {
    use core_composition_shapes::Hooks;
    for (name, path) in [
        ("ModelAdapter", "../contract/adapter.ts"),
        ("GenerateOptions", "../contract/generate-options.ts"),
        ("RuntimeDefaults", "../contract/model-info.ts"),
        ("ModelInvocationContext", "../observation/report.ts"),
        ("StreamMiddleware", "../plugin/provider-plugin.ts"),
        ("StreamChunk", "../stream/chunk.ts"),
    ] {
        link(module, false, &[Ty(name)], path);
    }
    link(
        module,
        false,
        &[Val("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[
            Val("streamAdapter"),
            Ty("PreparedDispatch"),
            Ty("RuntimeAdapterRegistration"),
        ],
        "./model-stream.ts",
    );
    let method = |name, result| crate::render::Member {
        name,
        optional: false,
        docs: &[],
        format: crate::render::MemberFormat::Method,
        ty: Type::Callback(
            vec![crate::render::Argument {
                name: "provider",
                ty: named("string"),
                rest: false,
                optional: false,
            }],
            Box::new(result),
        ),
    };
    let maybe = |name| Type::Union(vec![named(name), named("undefined")]);
    declare_interface(
        module,
        false,
        "RegistryStreamHost",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "chain",
                Type::Array(Box::new(named("StreamMiddleware")), true),
                true,
                false,
                &[],
            ),
            field("maxCatalogBytes", named("number"), true, false, &[]),
            field("defaults", named("RuntimeDefaults"), true, false, &[]),
            field("prepared", maybe("PreparedDispatch"), true, false, &[]),
            method("registration", named("RuntimeAdapterRegistration")),
            method("registeredAdapter", maybe("ModelAdapter")),
        ],
    );
    module.module_docs(&[
        "Compose installed middleware around the adapter boundary.",
        "",
        "Composition is deferred to the first iteration so middleware failures surface on the iterable.",
        "The middleware list is captured when the call starts.",
    ]);
    core_composition_shapes::deferred_iterable(
        module,
        "createRegistryStream",
        Signature::new(
            vec![
                Parameter::required("options", named("GenerateOptions")),
                Parameter::required("context", named("ModelInvocationContext")),
                Parameter::required("onDispatch", Type::Callback(vec![], Box::new(named("void")))),
                Parameter::required("host", named("RegistryStreamHost")),
            ],
            applied("AsyncIterable", vec![named("StreamChunk")]),
        ),
        Call::Glue {
            loader: "requireRustRuntime",
            loaded: false,
            family: "compositionRegistryStream",
            operation: None,
            nested: false,
            hooks: Some(Hooks::Reference("streamAdapter")),
        },
    );
}
