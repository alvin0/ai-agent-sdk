use super::*;

pub(super) fn rust_runtime_embedding_usage(module: &mut Module) {
    module.item::<Decl<25>>();
    module.item::<Decl<26>>();
}

impl Schema<25> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "EmbeddingUsageRollup",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "offer",
                    Type::Callback(
                        vec![argument("rows", named("Float64Array"), false, false)],
                        Box::new(named("Uint8Array")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "addIndexes",
                    Type::Callback(
                        vec![argument("indexes", named("Float64Array"), false, false)],
                        Box::new(named("void")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "finish",
                    Type::Callback(
                        vec![argument("batches", named("number"), false, false)],
                        Box::new(named("Float64Array")),
                    ),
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

impl Schema<26> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "EmbeddingUsageBindings",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "EmbeddingUsageRollup",
                    Type::Syntax(Syntax::Constructor(
                        vec![argument("inputCount", named("number"), false, false)],
                        Box::new(named("EmbeddingUsageRollup")),
                    )),
                    false,
                    MemberFormat::Readonly,
                    &[],
                ),
                member(
                    "embeddingUsageRollupOnce",
                    Type::Callback(
                        vec![
                            argument("inputCount", named("number"), false, false),
                            argument("batchRows", named("number"), false, false),
                            argument("words", named("Float64Array"), false, false),
                        ],
                        Box::new(named("Float64Array")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "normalizeEmbeddingUsage",
                    Type::Callback(
                        vec![
                            argument(
                                "input",
                                Type::Union(vec![named("number"), named("undefined")]),
                                false,
                                false,
                            ),
                            argument(
                                "total",
                                Type::Union(vec![named("number"), named("undefined")]),
                                false,
                                false,
                            ),
                        ],
                        Box::new(named("Float64Array")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
            ],
        }
    }
}

pub(super) fn rust_runtime_lease_state(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime"), Binding::Type("RuntimeLeaseState")],
        "./index.ts",
    );
    forward(
        module,
        "createRuntimeLeaseState",
        FunctionKind::Sync,
        Signature::new(vec![], named("RuntimeLeaseState")),
        vec![],
        &[],
        Invoke::Constructor("requireRustRuntime", "RuntimeLeaseState"),
        &[],
    );
}
