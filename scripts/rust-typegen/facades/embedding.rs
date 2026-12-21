use super::{
    Binding::{Type, Value},
    Module, Registry, export_frozen_strings, link, named,
};
use crate::render::{Item, Member, MemberFormat};

mod adapter;
mod contracts;
#[path = "../../../rust/core/src/embedding/errors.rs"]
mod errors;
mod readonly;

pub(super) const OUTPUTS: Registry = &[
    ("packages/core/src/embedding/adapter.ts", adapter::emit),
    ("packages/core/src/embedding/purpose.ts", contracts::purpose),
    ("packages/core/src/embedding/rust.ts", contracts::runtime),
    ("packages/core/src/embedding/errors.ts", error),
    ("packages/core/src/embedding/request.ts", request),
    ("packages/core/src/embedding/limits.ts", limits),
    ("packages/core/src/embedding/profile.ts", readonly::profile),
    ("packages/core/src/embedding/catalog.ts", readonly::catalog),
    ("packages/core/src/embedding/usage.ts", readonly::usage),
];

fn fields(readonly: bool) -> Vec<Member> {
    errors::FACTS
        .iter()
        .map(|&(name, kind, comment)| {
            let ty = match (name, kind) {
                (_, errors::FactKind::Indexes) => crate::render::Type::Array(Box::new(named("number")), true),
                (_, errors::FactKind::Limit) => named("number"),
                ("space", _) => named("EmbeddingSpaceId"),
                _ => named("string"),
            };
            super::field(name, ty, readonly, true, comment)
        })
        .collect()
}

struct Options;
impl crate::render::Declaration for Options {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "EmbeddingErrorOptions",
            docs: &["Structured embedding facts and cause accepted by {@link EmbeddingError}."],
            generic: vec![],
            bases: vec![named("ModelErrorOptions")],
            members: fields(false),
        }
    }
}

fn error(module: &mut Module) {
    link(
        module,
        false,
        &[Value("validateErrorFacts"), Value("assignErrorFacts")],
        "../internal/rust-host/error-facts.ts",
    );
    link(module, false, &[Value("AgentSdkError")], "../errors/agent-sdk-error.ts");
    link(
        module,
        false,
        &[Value("ModelError"), Type("ModelErrorOptions")],
        "../errors/model-error.ts",
    );
    link(module, false, &[Type("ModelFailure")], "../errors/failure.ts");
    link(module, false, &[Type("EmbeddingSpaceId")], "./profile.ts");
    export_frozen_strings(module, "EMBEDDING_ERROR_CODES", errors::CODES);
    struct Code;
    impl crate::render::Declaration for Code {
        fn declaration() -> Item {
            let query = || Box::new(crate::render::Type::Query("EMBEDDING_ERROR_CODES"));
            Item::Alias {
                exported: true,
                name: "EmbeddingErrorCode",
                generic: vec![],
                docs: &[
                    "Any value of {@link EMBEDDING_ERROR_CODES}; a foreign adapter may still use its own `string`.",
                ],
                ty: crate::render::Type::Indexed(query(), Box::new(crate::render::Type::KeyOf(query()))),
            }
        }
    }
    module.item::<Code>();
    module.item::<Options>();
    let mut properties = vec![Member {
        name: "failure",
        optional: false,
        format: MemberFormat::Readonly,
        ty: named("ModelFailure"),
        docs: &["Validated provider facts survive the embedding wrapper and normalization."],
    }];
    properties.extend(fields(true));
    let facts = errors::FACTS
        .iter()
        .map(|&(key, kind, _)| {
            (
                key,
                match kind {
                    errors::FactKind::Indexes => "indexes",
                    errors::FactKind::Limit => "limit",
                    errors::FactKind::Text => "text",
                },
            )
        })
        .collect();
    super::ErrorClass {
        name: errors::NAME,
        parent: "AgentSdkError",
        options: "EmbeddingErrorOptions",
        failure: "ModelError",
        validation: errors::VALIDATION_OPERATION,
        facts,
        properties,
        comments: &[
            "Typed error for embedding failures, carrying a stable `code` plus the facts a",
            "caller needs to act without re-deriving them.",
            "",
            "No field carries raw input text or vector values.",
        ],
    }
    .emit(module);
}

fn request(module: &mut Module) {
    crate::contracts::embedding::request::emit(module);
    super::export_typed_string(
        module,
        "DEFAULT_EMBEDDING_TRUNCATION",
        "EmbeddingTruncation",
        defaults::DEFAULT_TRUNCATION,
    );
    crate::contracts::embedding::request::emit_batch(module);
}

#[path = "../../../rust/core/src/embedding/defaults.rs"]
mod defaults;

fn limits(module: &mut Module) {
    use super::{Body, Function, Parameter, Signature, applied};
    use crate::render::{Argument, Type as TsType};
    link(
        module,
        false,
        &[Value("leafPolicy"), Value("numberFact")],
        "../internal/rust-host/leaf.ts",
    );
    link(
        module,
        false,
        &[Value("resolveNumericCapabilities")],
        "../internal/rust-host/capability-facts.ts",
    );
    link(module, false, &[Type("ResolvedEmbeddingModelInfo")], "./catalog.ts");
    module.module_docs(&["Safe fallback batch bounds when model capabilities are unknown."]);
    super::emit_frozen_table(
        module,
        "EMBEDDING_BATCH_DEFAULTS",
        defaults::BATCH_LIMITS
            .iter()
            .map(|&(key, _, bound)| (key, bound, key == "maxBytes")),
    );
    struct Limits;
    impl crate::render::Declaration for Limits {
        fn declaration() -> Item {
            let mut members = defaults::BATCH_LIMITS
                .iter()
                .map(|&(key, _, _)| super::field(key, named("number"), true, false, &[]))
                .collect::<Vec<_>>();
            members.push(super::field(
                "estimateTokens",
                TsType::Callback(
                    vec![Argument {
                        name: "text",
                        rest: false,
                        optional: false,
                        ty: named("string"),
                    }],
                    Box::new(named("number")),
                ),
                true,
                false,
                &[],
            ));
            Item::Interface {
                name: "ResolvedEmbeddingBatchLimits",
                exported: true,
                generic: vec![],
                bases: vec![],
                members,
                docs: &["Fully decided batch bounds plus the estimator that measures against them."],
            }
        }
    }
    module.item::<Limits>();
    Function {
        name: "estimateTokens",
        comments: &["Shared token estimate for batching and input-length checks."],
        overloads: vec![],
        signature: Signature::new(vec![Parameter::required("text", named("string"))], named("number")),
        body: Body::Policy {
            operation: "embeddingEstimateText",
            packet: super::PolicyPacket::Argument("text"),
        },
    }
    .emit(module);
    Function {
        name: "estimateTokensFromBytes",
        comments: &[],
        overloads: vec![],
        signature: Signature::new(vec![Parameter::required("bytes", named("number"))], named("number")),
        body: Body::Policy {
            operation: "embeddingEstimateBytes",
            packet: super::PolicyPacket::Number("bytes"),
        },
    }
    .emit(module);
    Function {
        name: "resolveBatchLimits",
        comments: &["Merges caller overrides over declared bounds with the SDK defaults as fallbacks."],
        overloads: vec![],
        signature: Signature::new(
            vec![
                Parameter::required("model", named("ResolvedEmbeddingModelInfo")),
                Parameter::optional(
                    "overrides",
                    applied("Partial", vec![named("ResolvedEmbeddingBatchLimits")]),
                ),
            ],
            named("ResolvedEmbeddingBatchLimits"),
        ),
        body: Body::CaptureLimits {
            operation: "embeddingLimits",
            model: "model",
            overrides: "overrides",
            callback: "estimateTokens",
        },
    }
    .emit(module);
}
