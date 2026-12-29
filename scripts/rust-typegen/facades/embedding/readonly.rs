use super::super::constants_shape::{Value as Constant, emit as emit_constant};
use super::super::{Binding::Value, Body, Function, Module, Parameter, Signature, applied, link, named};
use crate::render::Type;

pub(super) fn profile(module: &mut Module) {
    rust_runtime(module);
    link(
        module,
        false,
        &[Value("readSpace"), Value("readProfile")],
        "./profile-transport.ts",
    );
    crate::contracts::embedding::profile::emit(module);
    let profile = |label| Parameter::required(label, named("EmbeddingProfile"));
    export(
        module,
        "deriveSpaceId",
        "embeddingSpace",
        vec![profile("profile")],
        named("EmbeddingSpaceId"),
        &[],
        None,
        &["Derives the canonical identifier from the profile fields that define vector compatibility."],
    );
    export(
        module,
        "isSpaceCompatible",
        "embeddingSpaces",
        vec![profile("a"), profile("b")],
        named("boolean"),
        &[],
        None,
        &["Whether both profiles describe the same embedding space."],
    );
    export(
        module,
        "defaultEmbeddingProfile",
        "embeddingProfile",
        vec![
            Parameter::required("model", named("ResolvedEmbeddingModelInfo")),
            Parameter::required("request", named("EmbeddingProfileInput")),
        ],
        named("EmbeddingProfile"),
        &[],
        None,
        &["A usable default for an adapter with only resolved model metadata."],
    );
}

pub(super) fn catalog(module: &mut Module) {
    link(module, false, &[Value("descriptor")], "./profile-transport.ts");
    crate::contracts::embedding::catalog::emit(module);
    let unknown = applied("EmbeddingCapability", vec![named("never")]);
    let state = Constant::Record(vec![("state", Constant::Text("unknown"))]).freeze();
    emit_constant(module, false, "UNKNOWN", Some(unknown), state);
    let fields = super::defaults::CAPABILITY_KEYS
        .iter()
        .map(|&key| (key, Constant::reference("UNKNOWN")))
        .collect();
    emit_constant(module, false, "UNKNOWN_CAPABILITIES", None, Constant::Record(fields));
    export(
        module,
        "unknownEmbeddingModel",
        "unknownEmbeddingModel",
        vec![
            Parameter::required("provider", named("string")),
            Parameter::required("model", named("string")),
        ],
        named("ResolvedEmbeddingModelInfo"),
        &["UNKNOWN_CAPABILITIES"],
        None,
        &["The minimal descriptor for an unlisted model. Each capability has the shared unknown value."],
    );
}

pub(super) fn usage(module: &mut Module) {
    rust_runtime(module);
    link(module, false, &[Value("deepFreeze")], "../primitives/freeze.ts");
    link(
        module,
        false,
        &[Value("leafPolicy"), Value("numberFact")],
        "../internal/rust-host/leaf.ts",
    );
    crate::contracts::embedding::usage::emit(module);
    let counters = super::defaults::COUNTER_KEYS
        .iter()
        .map(|&key| Constant::Text(key))
        .collect();
    emit_constant(module, false, "COUNTER_KEYS", None, Constant::Array(counters).narrow());
    crate::contracts::embedding::usage::emit_validation(module);
    export(
        module,
        "validateEmbeddingUsage",
        "embeddingUsage",
        vec![Parameter::required("value", named("unknown"))],
        named("EmbeddingUsageValidation"),
        &[],
        Some("deepFreeze"),
        &[],
    );
    export(
        module,
        "hasEmbeddingUsage",
        "hasEmbeddingUsage",
        vec![Parameter::required(
            "value",
            Type::Union(vec![named("EmbeddingTokenUsage"), named("undefined")]),
        )],
        named("boolean"),
        &[],
        None,
        &[],
    );
    Function {
        name: "classifyEmbeddingUsageStatus",
        comments: &["Applies the status rule to batches that were sent to the provider."],
        overloads: vec![],
        signature: Signature::new(
            vec![
                Parameter::required("batchesSent", named("number")),
                Parameter::required("batchesWithUsage", named("number")),
            ],
            named("EmbeddingUsageStatus"),
        ),
        body: Body::Policy {
            operation: "embeddingUsageStatus",
            packet: super::super::PolicyPacket::NumberList(&["batchesSent", "batchesWithUsage"]),
        },
    }
    .emit(module);
}

fn rust_runtime(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
}

fn export(
    module: &mut Module,
    name: &'static str,
    operation: &'static str,
    params: Vec<Parameter>,
    result: Type,
    extra: &'static [&'static str],
    wrap: Option<&'static str>,
    comments: crate::render::Docs,
) {
    Function {
        name,
        comments,
        overloads: vec![],
        signature: Signature::new(params, result),
        body: match operation {
            "embeddingProfile" => Body::Forward {
                entry: "readProfile",
                extra,
            },
            "embeddingSpace" => Body::Forward {
                entry: "readSpace",
                extra,
            },
            "unknownEmbeddingModel" => Body::Forward {
                entry: "descriptor",
                extra,
            },
            _ => Body::CoreGlue {
                family: "embeddingFacade",
                operation,
                extra,
                wrap,
            },
        },
    }
    .emit(module);
}
