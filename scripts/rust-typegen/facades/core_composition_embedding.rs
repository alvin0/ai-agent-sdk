use super::*;

pub(in crate::facades) fn emit_composition_embedding_definition(module: &mut Module) {
    link(
        module,
        false,
        &[
            Ty("ComposableEmbeddingProviderPlugin"),
            Ty("EmbeddingProviderPluginDefinition"),
        ],
        "./plugin-types.ts",
    );
    link(module, false, &[Val("captureEmbeddingPlugin")], "./plugin-host.ts");
    Call::Forward("captureEmbeddingPlugin").emit(
        module,
        "defineEmbeddingProviderPlugin",
        &["Create an inert embedding plugin wrapper with deferred setup and cleanup."],
        Signature::new(
            vec![Parameter::required(
                "definition",
                named("EmbeddingProviderPluginDefinition"),
            )],
            named("ComposableEmbeddingProviderPlugin"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_embedding_handle(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("EmbeddingModelHandle")],
        "../../embedding/handle.ts",
    );
    link(module, false, &[Ty("EmbeddingHandleDependencies")], "./handle-types.ts");
    link(module, false, &[Val("embeddingHandle")], "./call-host.ts");
    link(
        module,
        true,
        &[
            Ty("EmbeddingOperationScheduler"),
            Ty("EmbeddingFallbackDeclaration"),
            Ty("EmbeddingHandleOptions"),
            Ty("EmbeddingHandleDependencies"),
        ],
        "./handle-types.ts",
    );
    Call::Forward("embeddingHandle").emit(
        module,
        "createEmbeddingModelHandle",
        &[],
        Signature::new(
            vec![Parameter::required(
                "dependencies",
                named("EmbeddingHandleDependencies"),
            )],
            named("EmbeddingModelHandle"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_embedding_index(module: &mut Module) {
    module.module_docs(&[
        "Internal barrel of `composition/embedding/`.",
        "",
        "Names the surface the rest of `packages/core` composes against — the plugin",
        "kind, startup preflight and activation, the registry, and the runtime manager",
        "that hands out handles. The batching, concurrency, retry, cache and usage",
        "modules stay behind `manager.ts` and `handle.ts`: they are mechanisms of one",
        "`Logical_Call`, not composition surface, so they are imported directly by the",
        "few modules that own them rather than re-exported here.",
        "",
        "@module ai-agent-sdk/core/composition/embedding",
    ]);
    link(
        module,
        true,
        &[
            Val("activateEmbeddingProviders"),
            Val("activateRuntimeProviders"),
            Ty("RuntimeEmbeddingProviderRegistrar"),
            Ty("RuntimeProviderActivationInput"),
        ],
        "./activation.ts",
    );
    link(module, true, &[Val("defineEmbeddingProviderPlugin")], "./definition.ts");
    link(
        module,
        true,
        &[
            Val("createEmbeddingModelHandle"),
            Ty("EmbeddingFallbackDeclaration"),
            Ty("EmbeddingHandleDependencies"),
            Ty("EmbeddingHandleOptions"),
            Ty("EmbeddingOperationScheduler"),
        ],
        "./handle.ts",
    );
    link(
        module,
        true,
        &[
            Val("RuntimeEmbedding"),
            Ty("EmbeddingAdapterResolver"),
            Ty("EmbeddingOperationAdmission"),
            Ty("RuntimeEmbeddingDependencies"),
            Ty("RuntimeEmbeddingOptions"),
        ],
        "./manager.ts",
    );
    link(
        module,
        true,
        &[
            Val("EMBEDDING_PROVIDER_PLUGIN_API_VERSION"),
            Ty("ComposableEmbeddingProviderPlugin"),
            Ty("ComposableEmbeddingProviderRegistrar"),
            Ty("ComposableRuntimeProviderPlugin"),
            Ty("EmbeddingProviderPluginCleanupDefinition"),
            Ty("EmbeddingProviderPluginDefinition"),
            Ty("EmbeddingProviderRegistrar"),
        ],
        "./plugin-types.ts",
    );
    link(
        module,
        true,
        &[
            Val("captureEmbeddingMethods"),
            Val("createEmbeddingIdentityPlan"),
            Val("preflightRuntimeProviders"),
            Ty("CapturedEmbeddingProvider"),
            Ty("EmbeddingIdentityPlan"),
            Ty("ProviderPreflightFailure"),
            Ty("RuntimeProviderPlan"),
        ],
        "./preflight.ts",
    );
    link(
        module,
        true,
        &[Val("EmbeddingRegistry"), Ty("EmbeddingRegistration")],
        "./registry.ts",
    );
}

pub(in crate::facades) fn emit_composition_embedding_manager_host(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("EmbeddingModelHandle")],
        "../../embedding/handle.ts",
    );
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Val("createEmbeddingModelHandle")], "./handle.ts");
    link(
        module,
        false,
        &[Val("captureHandleOptions"), Val("embeddingConfigurationError")],
        "./manager-options.ts",
    );
    link(module, false, &[Ty("RuntimeEmbeddingDependencies")], "./manager.ts");
    link(module, false, &[Val("embeddingState")], "./state.ts");
    hooks(
        module,
        "hooks",
        &[
            "createEmbeddingModelHandle",
            "captureHandleOptions",
            "embeddingConfigurationError",
            "embeddingState",
        ],
    );
    {
        use core_composition_shapes::{Class, Initializer, Method, MethodCall};
        Class {
            name: "RuntimeEmbeddingHost",
            exported: true,
            parent: None,
            contract: None,
            comments: &[],
            fields: vec![],
            signature: Signature::new(
                vec![Parameter::required(
                    "dependencies",
                    named("RuntimeEmbeddingDependencies"),
                )],
                named("void"),
            ),
            parameter_properties: &[],
            load: None,
            initializer: Initializer::Bind {
                field: "dispatch",
                ty: Type::Syntax(crate::render::Syntax::GenericCallback(
                    vec![Generic {
                        name: "T",
                        constraint: None,
                        default: None,
                    }],
                    vec![
                        crate::render::Argument {
                            name: "name",
                            ty: named("string"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "args",
                            ty: Type::Array(Box::new(named("unknown")), false),
                            rest: true,
                            optional: false,
                        },
                    ],
                    Box::new(named("T")),
                )),
                call: Call::Glue {
                    loader: "requireCompositionRuntime",
                    loaded: false,
                    family: "compositionEmbeddingManager",
                    operation: None,
                    nested: false,
                    hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
                },
            },
            methods: vec![
                Method {
                    name: "model",
                    signature: Signature::new(
                        vec![Parameter::required("value", named("unknown"))],
                        named("EmbeddingModelHandle"),
                    ),
                    call: MethodCall::Dispatch {
                        field: "dispatch",
                        operation: "model",
                    },
                    comments: &[],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "cachedHandleCount",
                    signature: Signature::new(vec![], named("number")),
                    call: MethodCall::Dispatch {
                        field: "dispatch",
                        operation: "size",
                    },
                    comments: &[],
                    getter: true,
                    returns: true,
                },
                Method {
                    name: "dispose",
                    signature: Signature::new(vec![], named("void")),
                    call: MethodCall::Dispatch {
                        field: "dispatch",
                        operation: "dispose",
                    },
                    comments: &[],
                    getter: false,
                    returns: false,
                },
            ],
        }
        .emit(module);
    }
}

pub(in crate::facades) fn emit_composition_embedding_manager(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("ObservationResource")],
        "../../observation/event.ts",
    );
    link(module, false, &[Ty("ObservationPort")], "../../observation/port.ts");
    link(
        module,
        false,
        &[Ty("ModelInvocationContext")],
        "../../observation/report.ts",
    );
    link(module, false, &[Ty("EmbeddingOperationScheduler")], "./handle.ts");
    link(module, false, &[Ty("EmbeddingRegistry")], "./registry.ts");
    declare_interface(
        module,
        true,
        "EmbeddingOperationAdmission",
        &[],
        vec![],
        vec![named("EmbeddingOperationScheduler")],
        vec![crate::render::Member {
            name: "assertActive",
            ty: Type::Callback(vec![], Box::new(named("void"))),
            format: crate::render::MemberFormat::Method,
            optional: false,
            docs: &[],
        }],
    );
    declare_alias(
        module,
        true,
        "EmbeddingAdapterResolver",
        &[],
        vec![],
        applied(
            "Pick",
            vec![
                named("EmbeddingRegistry"),
                Type::Union(vec![
                    crate::render::literal("resolve"),
                    crate::render::literal("onAdaptersUpdated"),
                ]),
            ],
        ),
    );
    declare_interface(
        module,
        true,
        "RuntimeEmbeddingDependencies",
        &[],
        vec![],
        vec![],
        vec![
            field("registry", named("EmbeddingAdapterResolver"), true, false, &[]),
            field("operations", named("EmbeddingOperationAdmission"), true, false, &[]),
            field("context", named("ModelInvocationContext"), true, true, &[]),
            field("observation", named("ObservationPort"), true, true, &[]),
            field("resource", named("ObservationResource"), true, true, &[]),
            field("options", named("RuntimeEmbeddingOptions"), true, true, &[]),
        ],
    );
    declare_interface(
        module,
        true,
        "RuntimeEmbeddingOptions",
        &[],
        vec![],
        vec![],
        vec![field(
            "maxCachedHandles",
            named("number"),
            true,
            true,
            &["Maximum remembered handles. Zero disables caching."],
        )],
    );
    alias(
        module,
        "export",
        &[("RuntimeEmbeddingHost", "RuntimeEmbedding", false)],
        Some("./manager-host.ts"),
    );
}

pub(in crate::facades) fn emit_composition_embedding_observation(module: &mut Module) {
    link(
        module,
        false,
        &[
            Ty("EmbeddingCallObservation"),
            Ty("EmbeddingCallObservationFacts"),
            Ty("EmbeddingObservationDependencies"),
        ],
        "./observation-types.ts",
    );
    link(module, false, &[Ty("embeddingState")], "./state.ts");
    link(module, false, &[Val("observeEmbeddingCall")], "./observation-host.ts");
    module.star("./observation-types.ts");
    link(module, true, &[Val("safeEmbeddingFailure")], "./observation-channel.ts");
    Call::Forward("observeEmbeddingCall").emit(
        module,
        "beginEmbeddingCallObservation",
        &[],
        Signature::new(
            vec![
                Parameter::required("facts", named("EmbeddingCallObservationFacts")),
                Parameter::defaulted(
                    "dependencies",
                    named("EmbeddingObservationDependencies"),
                    DefaultValue::EmptyObject,
                ),
                Parameter::optional("state", applied("ReturnType", vec![Type::Query("embeddingState")])),
            ],
            named("EmbeddingCallObservation"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_embedding_planner(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("ResolvedEmbeddingBatchLimits")],
        "../../embedding/limits.ts",
    );
    link(module, false, &[Ty("EmbeddingItem")], "../../embedding/request.ts");
    link(module, false, &[Val("planBatches")], "./planner-host.ts");
    declare_interface(
        module,
        true,
        "EmbeddingBatchPlan",
        &[],
        vec![],
        vec![],
        vec![
            field("batchIndex", named("number"), true, false, &[]),
            field(
                "items",
                Type::Array(Box::new(named("EmbeddingItem")), true),
                true,
                false,
                &[],
            ),
            field("estimatedTokens", named("number"), true, false, &[]),
            field("bytes", named("number"), true, false, &[]),
        ],
    );
    link(module, true, &[Val("measureEmbeddingItem")], "./planner-host.ts");
    Call::Forward("planBatches").emit(
        module,
        "planEmbeddingBatches",
        &[],
        Signature::new(
            vec![
                Parameter::required("items", applied("Iterable", vec![named("EmbeddingItem")])),
                Parameter::required("limits", named("ResolvedEmbeddingBatchLimits")),
            ],
            applied("Generator", vec![named("EmbeddingBatchPlan")]),
        ),
    );
}

pub(in crate::facades) fn emit_composition_embedding_plugin_types(module: &mut Module) {
    link(module, false, &[Ty("EmbeddingAdapter")], "../../embedding/adapter.ts");
    link(module, false, &[Ty("SdkLogger")], "../../logging/types.ts");
    link(
        module,
        false,
        &[Ty("AdapterRegistrationHandle")],
        "../../plugin/provider-plugin.ts",
    );
    link(
        module,
        false,
        &[Ty("ComposableModelProviderPlugin"), Ty("ModelTarget")],
        "../provider/types.ts",
    );
    core_composition_shapes::version(
        module,
        "EMBEDDING_PROVIDER_PLUGIN_API_VERSION",
        core_composition_constants::EMBEDDING_PROVIDER_PLUGIN_API_VERSION,
    );
    module.item::<crate::contracts::composition::embedding::plugin_types::EmbeddingProviderRegistrar>();
    module.item::<crate::contracts::composition::embedding::plugin_types::ComposableEmbeddingProviderPlugin>();
    module.item::<crate::contracts::composition::embedding::plugin_types::ComposableEmbeddingProviderRegistrar>();
    module.item::<crate::contracts::composition::embedding::plugin_types::EmbeddingProviderPluginCleanupDefinition>();
    module.item::<crate::contracts::composition::embedding::plugin_types::EmbeddingProviderPluginDefinition>();
    module.item::<crate::contracts::composition::embedding::plugin_types::ComposableRuntimeProviderPlugin>();
}

pub(in crate::facades) fn emit_composition_embedding_preflight(module: &mut Module) {
    link(
        module,
        false,
        &[
            Ty("RuntimeConstructionAggregateEntry"),
            Ty("RuntimeConstructionFailureCode"),
        ],
        "../common/errors.ts",
    );
    link(module, false, &[Ty("ProviderIdentityPlan")], "../provider/preflight.ts");
    link(module, false, &[Ty("ProviderMetadata")], "../provider/types.ts");
    link(
        module,
        false,
        &[Ty("ComposableEmbeddingProviderPlugin")],
        "./plugin-types.ts",
    );
    declare_interface(
        module,
        true,
        "ProviderPreflightFailure",
        &[],
        vec![],
        vec![named("RuntimeConstructionAggregateEntry")],
        vec![
            field("index", named("number"), true, false, &[]),
            field(
                "code",
                applied(
                    "Extract",
                    vec![
                        named("RuntimeConstructionFailureCode"),
                        Type::Union(vec![
                            crate::render::literal("CAPABILITY_KIND_MISMATCH"),
                            crate::render::literal("CAPABILITY_API_UNSUPPORTED"),
                            crate::render::literal("PROVIDER_ROUTE_CONFLICT"),
                            crate::render::literal("PROVIDER_OPERATION_CONFLICT"),
                            crate::render::literal("CAPABILITY_ID_CONFLICT"),
                            crate::render::literal("CAPABILITY_STARTUP_FAILED"),
                        ]),
                    ],
                ),
                true,
                false,
                &[],
            ),
            field("pluginId", named("string"), true, true, &[]),
            field("conflictsWithIndex", named("number"), true, true, &[]),
        ],
    );
    declare_interface(
        module,
        true,
        "EmbeddingIdentityPlan",
        &[],
        vec![],
        vec![],
        vec![field(
            "providers",
            Type::Array(Box::new(named("ProviderMetadata")), true),
            true,
            false,
            &[],
        )],
    );
    declare_interface(
        module,
        true,
        "CapturedEmbeddingProvider",
        &[],
        vec![],
        vec![named("ProviderMetadata")],
        vec![field(
            "setup",
            Type::Indexed(
                Box::new(named("ComposableEmbeddingProviderPlugin")),
                Box::new(crate::render::literal("setup")),
            ),
            true,
            false,
            &[],
        )],
    );
    declare_interface(
        module,
        true,
        "RuntimeProviderPlan",
        &[],
        vec![],
        vec![],
        vec![
            field("generation", named("ProviderIdentityPlan"), true, false, &[]),
            field("embedding", named("EmbeddingIdentityPlan"), true, false, &[]),
        ],
    );
    link(
        module,
        true,
        &[
            Val("captureEmbeddingMethods"),
            Val("createEmbeddingIdentityPlan"),
            Val("preflightRuntimeProviders"),
        ],
        "./preflight-host.ts",
    );
}

pub(in crate::facades) fn emit_composition_embedding_registry(module: &mut Module) {
    link(module, false, &[Ty("ProviderInfo")], "../../contract/model-info.ts");
    link(
        module,
        false,
        &[Ty("ResolvedRetryPolicy")],
        "../../contract/retry-policy.ts",
    );
    link(module, false, &[Ty("EmbeddingAdapter")], "../../embedding/adapter.ts");
    link(module, false, &[Val("EmbeddingRegistryHost")], "./registry-host.ts");
    declare_interface(
        module,
        true,
        "EmbeddingRegistration",
        &["One resolved embedding registration, detached from registry internals."],
        vec![],
        vec![],
        vec![
            field("route", named("string"), true, false, &[]),
            field("provider", named("ProviderInfo"), true, false, &[]),
            field("adapter", named("EmbeddingAdapter"), true, false, &[]),
            field("retryPolicy", named("ResolvedRetryPolicy"), true, true, &[]),
            field("models", Type::Array(Box::new(named("string")), true), true, true, &[]),
        ],
    );
    alias(
        module,
        "export",
        &[("EmbeddingRegistryHost", "EmbeddingRegistry", false)],
        None,
    );
}

pub(in crate::facades) fn emit_composition_embedding_retry(module: &mut Module) {
    module.star("./retry-types.ts");
    alias(
        module,
        "export",
        &[("embeddingRetryLedger", "createEmbeddingRetryLedger", false)],
        Some("./retry-host.ts"),
    );
}

pub(in crate::facades) fn emit_composition_embedding_state(module: &mut Module) {
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    let argument = |name, ty, optional| crate::render::Argument {
        name,
        ty,
        rest: false,
        optional,
    };
    let dispatch = Type::Syntax(crate::render::Syntax::GenericCallback(
        vec![Generic {
            name: "T",
            constraint: None,
            default: None,
        }],
        vec![
            argument("operation", named("string"), false),
            argument("input", named("unknown"), true),
        ],
        Box::new(named("T")),
    ));
    core_composition_shapes::json_state_factory(
        module,
        "embeddingState",
        "requireCompositionRuntime",
        "EmbeddingCompositionState",
        "capacity",
        Signature::new(
            vec![Parameter::defaulted(
                "capacity",
                named("number"),
                DefaultValue::Integer(0),
            )],
            dispatch,
        ),
        "The @alvin0/ai-agent-sdk-core package requires the Rust runtime for composition embedding",
    );
}

pub(in crate::facades) fn emit_composition_embedding_usage(module: &mut Module) {
    link(module, false, &[Ty("EmbeddingUsageReport")], "../../embedding/usage.ts");
    declare_interface(
        module,
        true,
        "EmbeddingBatchUsageEvidence",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "itemIndexes",
                Type::Array(Box::new(named("number")), true),
                true,
                false,
                &[],
            ),
            field("attempts", named("number"), true, false, &[]),
            field("usage", named("unknown"), true, true, &[]),
        ],
    );
    declare_interface(
        module,
        true,
        "EmbeddingUsageAggregationInput",
        &[],
        vec![],
        vec![],
        vec![
            field("inputCount", named("number"), true, false, &[]),
            field(
                "batches",
                Type::Array(Box::new(named("EmbeddingBatchUsageEvidence")), true),
                true,
                false,
                &[],
            ),
        ],
    );
    declare_interface(
        module,
        true,
        "EmbeddingUsageAggregation",
        &[],
        vec![],
        vec![],
        vec![
            field("report", named("EmbeddingUsageReport"), true, false, &[]),
            field(
                "warnings",
                Type::Array(
                    Box::new(Type::Import("../../embedding/result.ts", "EmbeddingWarning", vec![])),
                    true,
                ),
                true,
                false,
                &[],
            ),
        ],
    );
    link(module, true, &[Val("aggregateEmbeddingUsage")], "./usage-host.ts");
}

pub(in crate::facades) fn emit_composition_embedding_input_host(module: &mut Module) {
    use core_composition_shapes::Slot::{Text, Value};
    link(
        module,
        false,
        &[Val("EmbeddingError"), Ty("EmbeddingErrorOptions")],
        "../../embedding/errors.ts",
    );
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Ty("PolicyFault")],
        "../../internal/rust-host/policy.ts",
    );
    link(module, false, &[Ty("EmbeddingHandleOptions")], "./handle-types.ts");
    let arg = Parameter::required;
    core_composition_shapes::construct_fault(
        module,
        "embeddingFault",
        Signature::new(
            vec![arg(
                "fault",
                Type::Intersection(vec![named("PolicyFault"), named("EmbeddingErrorOptions")]),
            )],
            named("EmbeddingError"),
        ),
        "EmbeddingError",
        &[("message", false), ("code", true)],
        true,
        true,
    );
    let glue = |slots| Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionEmbeddingInput",
        slots,
    };
    glue(&[
        Text("identifier"),
        Value("value"),
        Value("embeddingFault"),
        Value("field"),
    ])
    .emit(
        module,
        "requireIdentifier",
        &[],
        Signature::new(
            vec![arg("value", named("unknown")), arg("field", named("string"))],
            named("string"),
        ),
    );
    glue(&[Text("fallback"), Value("options"), Value("embeddingFault")]).emit(
        module,
        "captureFallbackIdentity",
        &[],
        Signature::new(
            vec![arg("options", named("EmbeddingHandleOptions"))],
            Type::Union(vec![named("string"), named("undefined")]),
        ),
    );
    link(module, true, &[Val("captureEmbeddingItems")], "./input-transport.ts");
}

pub(in crate::facades) fn emit_composition_embedding_call_host(module: &mut Module) {
    link(module, true, &[Val("embeddingHandle")], "./call-driver.ts");
}

pub(in crate::facades) fn emit_composition_embedding_retry_host(module: &mut Module) {
    use core_composition_shapes::Slot::{Bool, Value};
    link(
        module,
        false,
        &[Val("captureRequestIndexes"), Val("observeEmbeddingContext")],
        "./vector-projection.ts",
    );
    link(
        module,
        false,
        &[Val("resolveRetryPolicy")],
        "../../contract/retry-policy.ts",
    );
    link(module, false, &[Val("EmbeddingError")], "../../embedding/errors.ts");
    link(
        module,
        false,
        &[Val("normalizeModelFailure")],
        "../../errors/failure.ts",
    );
    link(
        module,
        false,
        &[Val("createRustHost")],
        "../../internal/rust-host/index.ts",
    );
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Val("embeddingFault")], "./input-host.ts");
    link(
        module,
        false,
        &[
            Ty("BatchState"),
            Ty("EmbeddingBatchDispatcher"),
            Ty("EmbeddingRetryLedger"),
            Ty("EmbeddingRetryOptions"),
        ],
        "./retry.ts",
    );
    link(module, false, &[Val("embeddingState")], "./state.ts");
    constants_shape::emit(
        module,
        false,
        "pending",
        Some(named("BatchState")),
        constants_shape::Value::Record(vec![("phase", constants_shape::Value::Text("pending"))]).freeze(),
    );
    hooks(
        module,
        "hooks",
        &[
            "resolveRetryPolicy",
            "EmbeddingError",
            "normalizeModelFailure",
            "captureRequestIndexes",
            "observeEmbeddingContext",
            "createRustHost",
            "embeddingFault",
            "embeddingState",
            "pending",
        ],
    );
    let dispatcher = || Parameter::required("dispatcher", named("EmbeddingBatchDispatcher"));
    let glue = |slots| Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionEmbeddingRetry",
        slots,
    };
    glue(&[Value("dispatcher"), Value("options"), Bool(true), Value("hooks")]).emit(
        module,
        "embeddingRetryLedger",
        &[],
        Signature::new(
            vec![
                dispatcher(),
                Parameter::defaulted("options", named("EmbeddingRetryOptions"), DefaultValue::EmptyObject),
            ],
            named("EmbeddingRetryLedger"),
        ),
    );
    glue(&[Value("dispatcher"), Value("options"), Bool(false), Value("hooks")]).emit(
        module,
        "embeddingRetryDispatcher",
        &[],
        Signature::new(
            vec![
                dispatcher(),
                Parameter::required("options", named("EmbeddingRetryOptions")),
            ],
            Type::Indexed(
                Box::new(named("EmbeddingRetryLedger")),
                Box::new(crate::render::literal("dispatch")),
            ),
        ),
    );
}

// Ordered host reads for observation packets. Rust chooses the phase, privacy
// projection, parent, delivery and error policy. The host only samples its
// clock and entropy, advances the supplied scope and attaches opaque values.
fn observation_packets(module:&mut Module) {
    link(module,false,&[Ty("ObservationRunScope")],"../../observation/context.ts");
    let scope = "scope: ObservationRunScope";
    let wall = "new Date().toISOString()";
    let elapsed = "scope.monotonicMs()";
    let packets: [(&str, String, &[(&str,&str)]); 2] = [
        ("sampleSpan", format!("{scope}, name: string, runId: string, correlation: object"), &[
            ("name","name"), ("runId","runId"), ("correlation","correlation"),
            ("startedAt",wall), ("monotonicMs",elapsed),
        ]),
        ("sampleEvent", String::from("scope: ObservationRunScope, hooks: { captureEmbeddingEvent: typeof captureEmbeddingEvent }, port: ObservationPort, supplied: unknown, resource: ObservationResource, name: string, phase: string, correlation: object, data: object, schemaVersion: number, priority: string"), &[
            ("schemaVersion","schemaVersion"), ("eventId","createOperationId()"), ("sequence","scope.nextSequence()"),
            ("name","name"), ("phase","phase"), ("occurredAt",wall), ("monotonicMs",elapsed),
            ("priority","priority"), ("resource","resource"),
            ("correlation","correlation"), ("data","data"),
        ]),
    ];
    for (name,params,fields) in packets {
        module.line(&format!("function {name}({params}) {{"));
        if name=="sampleEvent" {
            module.line("  hooks.captureEmbeddingEvent(port, deepFreeze({");
        } else {
            module.line("  return {");
        }
        for (key,expr) in fields {
            module.line(&format!("    {key}: {expr},"));
        }
        module.line(if name=="sampleEvent" {"  } as ObservationEvent), supplied)"}else{"  }"});
        module.line("}");
    }
}

pub(in crate::facades) fn emit_composition_embedding_observation_host(module: &mut Module) {
    use constants_shape::Value;
    use core_composition_shapes::{ArgumentDefault, Hooks};
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Val("createObservationRunScope"), Val("createOperationId")],
        "../../observation/context.ts",
    );
    link(
        module,
        false,
        &[Ty("ObservationResource"), Ty("ObservationEvent")],
        "../../observation/event.ts",
    );
    link(
        module,
        false,
        &[
            Ty("ObservationPort"),
            Val("createCoreSpan"),
            Val("NOOP_OBSERVATION_PORT"),
        ],
        "../../observation/port.ts",
    );
    link(
        module,
        false,
        &[
            Val("isInactiveObservationPort"),
            Val("captureEmbeddingEvent"),
            Val("embeddingHooks"),
        ],
        "./observation-capability.ts",
    );
    link(module, false, &[Val("hostBatch")], "../../internal/rust-host/host-batch.ts");
    link(module, false, &[Val("snapshotPlain")], "../../internal/rust-host/plain.ts");
    link(module, false, &[Val("deepFreeze")], "../../primitives/freeze.ts");
    link(module, false, &[Val("SDK_VERSION")], "../../primitives/version.ts");
    link(
        module,
        false,
        &[Val("safeEmbeddingFailure")],
        "./observation-channel.ts",
    );
    link(
        module,
        false,
        &[
            Ty("EmbeddingCallObservation"),
            Ty("EmbeddingCallObservationFacts"),
            Ty("EmbeddingObservationDependencies"),
        ],
        "./observation-types.ts",
    );
    link(module, false, &[Val("embeddingState")], "./state.ts");
    observation_packets(module);
    constants_shape::emit(
        module,
        false,
        "anonymous",
        Some(named("ObservationResource")),
        Value::Record(vec![
            ("sdkName", Value::Text("ai-agent-sdk")),
            ("sdkVersion", Value::reference("SDK_VERSION")),
            ("runtime", Value::Text("unknown")),
        ])
        .freeze(),
    );
    hooks(
        module,
        "hooks",
        &[
            "anonymous",
            "sampleSpan",
            "sampleEvent",
            "createObservationRunScope",
            "createOperationId",
            "createCoreSpan",
            "NOOP_OBSERVATION_PORT",
            "isInactiveObservationPort",
            "captureEmbeddingEvent",
            "embeddingHooks",
            "hostBatch",
            "snapshotPlain",
            "deepFreeze",
            "safeEmbeddingFailure",
        ],
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionEmbeddingObservation",
        operation: None,
        nested: false,
        hooks: Some(Hooks::Reference("hooks")),
    }
    .emit_defaults(
        module,
        "observeEmbeddingCall",
        &[],
        Signature::new(
            vec![
                Parameter::required("facts", named("EmbeddingCallObservationFacts")),
                Parameter::required("dependencies", named("EmbeddingObservationDependencies")),
                Parameter::required("state", applied("ReturnType", vec![Type::Query("embeddingState")])),
            ],
            named("EmbeddingCallObservation"),
        ),
        false,
        &[("state", ArgumentDefault::Factory("embeddingState"))],
    );
}

pub(in crate::facades) fn emit_composition_embedding_limiter(module: &mut Module) {
    link(
        module,
        false,
        &[Val("compositionPolicy"), Val("scalar")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Val("embeddingFault")], "./input-host.ts");
    link(module, false, &[Val("runBatchHost")], "./limiter-host.ts");
    core_composition_shapes::version(
        module,
        "DEFAULT_EMBEDDING_CONCURRENCY",
        core_composition_constants::DEFAULT_EMBEDDING_CONCURRENCY,
    );
    core_composition_shapes::optional_scalar_policy(
        module,
        "resolveEmbeddingConcurrency",
        Signature::new(
            vec![Parameter::optional("configured", named("number"))],
            named("number"),
        ),
        ("compositionPolicy", "embeddingConcurrency"),
        "scalar",
        "embeddingFault",
    );
    let generic = || {
        vec![Generic {
            name: "Batch",
            constraint: None,
            default: None,
        }]
    };
    let argument = |name, ty| crate::render::Argument {
        name,
        ty,
        rest: false,
        optional: false,
    };
    declare_alias(
        module,
        true,
        "BatchRunner",
        &[],
        generic(),
        Type::Callback(
            vec![argument("batch", named("Batch")), argument("ordinal", named("number"))],
            Box::new(Type::Union(vec![
                applied("Promise", vec![named("void")]),
                named("void"),
            ])),
        ),
    );
    declare_interface(
        module,
        true,
        "ConcurrencyLimitOptions",
        &[],
        vec![],
        vec![],
        vec![
            field("concurrency", named("number"), true, true, &[]),
            field("signal", named("AbortSignal"), true, true, &[]),
        ],
    );
    declare_interface(
        module,
        true,
        "ConcurrencyLimitOutcome",
        &[],
        vec![],
        vec![],
        vec![
            field("started", named("number"), true, false, &[]),
            field("aborted", named("boolean"), true, false, &[]),
        ],
    );
    Call::Forward("runBatchHost").emit(
        module,
        "runBatchesWithConcurrency",
        &[],
        Signature {
            generic: generic(),
            params: vec![
                Parameter::required(
                    "source",
                    Type::Union(vec![
                        applied("Iterable", vec![named("Batch")]),
                        applied("AsyncIterable", vec![named("Batch")]),
                    ]),
                ),
                Parameter::required("run", applied("BatchRunner", vec![named("Batch")])),
                Parameter::optional("options", named("ConcurrencyLimitOptions")),
            ],
            result: applied("Promise", vec![named("ConcurrencyLimitOutcome")]),
        },
    );
}

pub(in crate::facades) fn emit_composition_embedding_registry_host(module: &mut Module) {
    use core_composition_shapes::{Class, Initializer, Method, MethodCall, Slot};
    link(module, false, &[Ty("EmbeddingAdapter")], "../../embedding/adapter.ts");
    link(
        module,
        false,
        &[Val("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Ty("AdapterRegistrationHandle")],
        "../../plugin/provider-plugin.ts",
    );
    link(module, false, &[Ty("EmbeddingProviderRegistrar")], "./plugin-types.ts");
    link(module, false, &[Ty("EmbeddingRegistration")], "./registry.ts");
    link(module, false, &[Val("embeddingFault")], "./input-host.ts");
    link(module, false, &[Val("embeddingState")], "./state.ts");
    let arg = Parameter::required;
    core_composition_shapes::construct_fault(
        module,
        "registrationError",
        Signature::new(
            vec![arg(
                "fault",
                Type::Object(vec![
                    field("code", named("string"), false, true, &[]),
                    field("message", named("string"), false, false, &[]),
                ]),
            )],
            named("AgentSdkError"),
        ),
        "AgentSdkError",
        &[("message", false), ("code", true)],
        false,
        false,
    );
    hooks(module, "hooks", &["embeddingFault", "registrationError"]);
    let dispatcher = Type::Syntax(crate::render::Syntax::GenericCallback(
        vec![Generic {
            name: "T",
            constraint: None,
            default: None,
        }],
        vec![
            crate::render::Argument {
                name: "name",
                ty: named("string"),
                rest: false,
                optional: false,
            },
            crate::render::Argument {
                name: "args",
                ty: Type::Array(Box::new(named("unknown")), false),
                rest: true,
                optional: false,
            },
        ],
        Box::new(named("T")),
    ));
    let method = |name, operation, inputs, result| Method {
        name,
        signature: Signature::new(inputs, result),
        call: MethodCall::Dispatch {
            field: "dispatch",
            operation,
        },
        comments: &[],
        getter: false,
        returns: true,
    };
    let routes = || Type::Array(Box::new(named("string")), true);
    let listener = || Type::Callback(vec![], Box::new(named("void")));
    Class {
        name: "EmbeddingRegistryHost",
        exported: true,
        parent: None,
        contract: Some("EmbeddingProviderRegistrar"),
        comments: &[],
        fields: vec![],
        signature: Signature::new(vec![], named("void")),
        parameter_properties: &[],
        load: None,
        initializer: Initializer::Bind {
            field: "dispatch",
            ty: dispatcher,
            call: Call::Packet {
                loader: "requireCompositionRuntime",
                bind_runtime: false,
                family: "compositionEmbeddingRegistry",
                slots: &[Slot::Resource("embeddingState"), Slot::Value("hooks")],
            },
        },
        methods: vec![
            method(
                "registerEmbeddingAdapter",
                "register",
                vec![
                    arg("routes", routes()),
                    arg("adapter", named("EmbeddingAdapter")),
                    Parameter::optional("modelList", routes()),
                ],
                named("AdapterRegistrationHandle"),
            ),
            method(
                "resolve",
                "resolve",
                vec![arg("route", named("string")), arg("model", named("string"))],
                named("EmbeddingRegistration"),
            ),
            method(
                "hasRoute",
                "hasRoute",
                vec![arg("route", named("string"))],
                named("boolean"),
            ),
            method("listRoutes", "listRoutes", vec![], routes()),
            method(
                "onAdaptersUpdated",
                "onAdaptersUpdated",
                vec![arg("listener", listener())],
                listener(),
            ),
        ],
    }
    .emit(module);
}

pub(in crate::facades) fn emit_composition_embedding_cache(module: &mut Module) {
    use core_composition_shapes::PropertyFact;
    link(
        module,
        false,
        &[Ty("EmbeddingCacheOptions")],
        "../../embedding/handle.ts",
    );
    link(module, false, &[Ty("EmbeddingProfile")], "../../embedding/profile.ts");
    link(module, false, &[Ty("EmbeddingPurpose")], "../../embedding/purpose.ts");
    link(
        module,
        false,
        &[Ty("EmbeddingContentPart")],
        "../../embedding/request.ts",
    );
    link(
        module,
        false,
        &[Val("compositionPolicy"), Val("scalar")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Val("embeddingFault")], "./input-host.ts");
    declare_interface(
        module,
        true,
        "EmbeddingCacheKeyInput",
        &[],
        vec![],
        vec![],
        vec![
            field("scope", named("string"), true, false, &[]),
            field("profile", named("EmbeddingProfile"), true, false, &[]),
            field("purpose", named("EmbeddingPurpose"), true, false, &[]),
            field(
                "contentParts",
                Type::Array(Box::new(named("EmbeddingContentPart")), true),
                true,
                false,
                &[],
            ),
        ],
    );
    let input_type = || Type::Union(vec![named("EmbeddingCacheOptions"), named("undefined")]);
    core_composition_shapes::validate_capabilities(
        module,
        "resolveEmbeddingCache",
        Signature::new(vec![Parameter::required("options", input_type())], input_type()),
        ("compositionPolicy", "embeddingCacheOptions", "embeddingFault"),
        &[
            ("present", PropertyFact::Present),
            ("scope", PropertyFact::Scalar("scalar", &["scope"])),
            ("store", PropertyFact::Object(&["store"])),
            ("get", PropertyFact::Callable(&["store", "get"])),
        ],
        PropertyFact::Callable(&["store", "set"]),
    );
    alias(
        module,
        "export",
        &[
            ("cacheKey", "embeddingCacheKey", false),
            ("cacheRead", "readEmbeddingCacheEntry", false),
            ("cacheWrite", "writeEmbeddingCacheEntry", false),
        ],
        Some("./cache-host.ts"),
    );
}
