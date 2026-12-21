use super::*;

pub(super) fn rust_runtime_delivery_checkpoint(module: &mut Module) {
    module.item::<Decl<22>>();
    module.item::<Decl<23>>();
}

impl Schema<22> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "DiagnosticRingBudget",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "record",
                    Type::Callback(
                        vec![argument("bytes", named("number"), false, false)],
                        Box::new(named("number")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "counters",
                    Type::Callback(vec![], Box::new(named("Float64Array"))),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "free",
                    Type::Callback(vec![], Box::new(named("void"))),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
            ],
        }
    }
}

impl Schema<23> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "DeliveryCheckpointBindings",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "DiagnosticRingBudget",
                    Type::Syntax(Syntax::Constructor(
                        vec![
                            argument("maxEvents", named("number"), false, false),
                            argument("maxBytes", named("number"), false, false),
                        ],
                        Box::new(named("DiagnosticRingBudget")),
                    )),
                    true,
                    MemberFormat::Readonly,
                    &[],
                ),
                member(
                    "deliveryCheckpointFacts",
                    Type::Callback(
                        vec![
                            argument("rows", named("Uint8Array"), false, false),
                            argument("sealed", named("boolean"), false, false),
                        ],
                        Box::new(named("number")),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "deliveryAckIds",
                    Type::Callback(
                        vec![
                            argument("allowed", named("Uint16Array"), false, false),
                            argument("proposed", named("Uint16Array"), false, false),
                        ],
                        Box::new(named("boolean")),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "deliveryAckIdsText",
                    Type::Callback(
                        vec![
                            argument("allowed", named("string"), false, false),
                            argument("proposed", named("string"), false, false),
                        ],
                        Box::new(named("boolean")),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
            ],
        }
    }
}

pub(super) fn rust_runtime_embedding_profile(module: &mut Module) {
    module.item::<Decl<24>>();
}

impl Schema<24> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "EmbeddingProfileBindings",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "embeddingSpaceId",
                    Type::Callback(
                        vec![argument("words", named("Uint16Array"), false, false)],
                        Box::new(Type::Union(vec![
                            named("Uint16Array"),
                            Type::Literal("null".to_owned()),
                            named("undefined"),
                        ])),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "embeddingSpaceIdText",
                    Type::Callback(
                        vec![argument("words", named("string"), false, false)],
                        Box::new(Type::Union(vec![
                            named("string"),
                            Type::Literal("null".to_owned()),
                            named("undefined"),
                        ])),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "embeddingSpacesEqual",
                    Type::Callback(
                        vec![
                            argument("left", named("Uint16Array"), false, false),
                            argument("right", named("Uint16Array"), false, false),
                        ],
                        Box::new(Type::Union(vec![
                            named("boolean"),
                            Type::Literal("null".to_owned()),
                            named("undefined"),
                        ])),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "embeddingSpacesEqualText",
                    Type::Callback(
                        vec![
                            argument("left", named("string"), false, false),
                            argument("right", named("string"), false, false),
                        ],
                        Box::new(Type::Union(vec![
                            named("boolean"),
                            Type::Literal("null".to_owned()),
                            named("undefined"),
                        ])),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
            ],
        }
    }
}
