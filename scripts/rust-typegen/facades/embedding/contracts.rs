use super::super::{
    Binding::{Type, Value},
    Module, field, link, named,
};
use crate::render::{Declaration, Item, Type as TsType, literal};

struct Purpose;
impl Declaration for Purpose {
    fn declaration() -> Item {
        Item::Alias {
            exported: true,
            name: "EmbeddingPurpose",
            docs: &["Why an input is being embedded. The adapter translates this into the provider's mechanism."],
            generic: vec![],
            ty: TsType::Union(
                super::defaults::PURPOSES
                    .iter()
                    .map(|purpose| literal(purpose))
                    .collect(),
            ),
        }
    }
}

struct Handling;
impl Declaration for Handling {
    fn declaration() -> Item {
        let branch = |kind, extra| {
            let mut fields = vec![field("kind", literal(kind), true, false, &[])];
            fields.extend(extra);
            TsType::Object(fields)
        };
        Item::Alias {
            exported: true,
            name: "EmbeddingPurposeHandling",
            docs: &["How a route expresses an embedding purpose on the wire."],
            generic: vec![],
            ty: TsType::Union(vec![
                branch(
                    "wire-parameter",
                    Some(field("parameter", named("string"), true, false, &[])),
                ),
                branch(
                    "adapter-prefix",
                    Some(field(
                        "documented",
                        TsType::Literal("true".to_owned()),
                        true,
                        false,
                        &[],
                    )),
                ),
                branch("none", None),
            ]),
        }
    }
}

pub(super) fn purpose(module: &mut Module) {
    module.item::<Purpose>();
    module.item::<Handling>();
}

pub(super) fn runtime(module: &mut Module) {
    link(module, false, &[Value("utf16Units")], "../primitives/utf16.ts");
    link(
        module,
        false,
        &[Value("getRustRuntime"), Type("RustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    super::super::runtime_shape::Runtime {
        accessor: "requireEmbeddingRuntime",
        requirement: "embeddingCall",
        missing: "@alvin0/ai-agent-sdk-core embedding requires the Rust runtime",
    }
    .emit(module);
    super::super::runtime_shape::TextComparison {
        function: "sameEmbeddingSpace",
        accessor: "requireEmbeddingRuntime",
        text_binding: "embeddingSpaceMatchesText",
        units_binding: "embeddingSpaceMatches",
    }
    .emit(module);
}
