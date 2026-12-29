use super::*;

#[path = "core_composition_embedding/profile.rs"]
mod profile;
pub(in crate::facades) use profile::*;
#[path = "core_composition_embedding/binding.rs"]
mod binding;
pub(in crate::facades) use binding::*;
#[path = "core_composition_embedding/batching.rs"]
mod batching;
pub(in crate::facades) use batching::*;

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
    export_models(module);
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

fn export_models(module: &mut Module) {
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
}

pub(in crate::facades) fn emit_composition_embedding_manager_host(module: &mut Module) {
    link(module, true, &[Val("RuntimeEmbeddingHost")], "./manager-driver.ts");
}

pub(in crate::facades) fn emit_composition_embedding_manager(module: &mut Module) {
    manager_dependencies(module);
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

fn manager_dependencies(module: &mut Module) {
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
}
