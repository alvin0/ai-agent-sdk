use super::*;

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
    preflight_types(module);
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

fn preflight_types(module: &mut Module) {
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
