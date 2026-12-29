use super::*;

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
    batch_runner(module, generic());
    limiter_types(module);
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

fn batch_runner(module: &mut Module, generic: Vec<Generic>) {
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
        generic,
        Type::Callback(
            vec![argument("batch", named("Batch")), argument("ordinal", named("number"))],
            Box::new(Type::Union(vec![
                applied("Promise", vec![named("void")]),
                named("void"),
            ])),
        ),
    );
}

fn limiter_types(module: &mut Module) {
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
}

pub(in crate::facades) fn emit_composition_embedding_registry_host(module: &mut Module) {
    link(module, true, &[Val("EmbeddingRegistryHost")], "./registry-driver.ts");
}

pub(in crate::facades) fn emit_composition_embedding_cache(module: &mut Module) {
    use core_composition_shapes::PropertyFact;
    cache_types(module);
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

fn cache_types(module: &mut Module) {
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
}
