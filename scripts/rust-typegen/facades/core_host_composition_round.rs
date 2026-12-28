use super::*;

pub(super) fn rust_host_composition_values(module: &mut Module) {
    link(module, false, &[Binding::Type("PolicyFault")], "./policy.ts");
    link(
        module,
        false,
        &[
            Binding::Value("arrayData"),
            Binding::Value("objectValue"),
            Binding::Value("ownData"),
        ],
        "../../capability/common/data.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("requireCompositionRuntime")],
        "./composition.ts",
    );
    link(module, false, &[Binding::Value("readDataFields")], "./plain.ts");
    module.item::<Decl<10>>();
    module.item::<Decl<11>>();
    module.link("export type", &["Properties"], None);
    constant_hooks(
        module,
        "hooks",
        &[
            ("readDataFields", Packet::Argument("readDataFields")),
            ("arrayData", Packet::Argument("arrayData")),
            ("objectValue", Packet::Argument("objectValue")),
            ("ownData", Packet::Argument("ownData")),
        ],
        false,
    );
    forward(
        module,
        "compositionOptions",
        FunctionKind::Sync,
        Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("operation", named("string")),
                Parameter::required("input", named("unknown")),
                Parameter::defaulted("captures", named("Captures"), DefaultValue::EmptyObject),
                Parameter::optional("context", named("unknown")),
                Parameter::optional(
                    "rehydrate",
                    Type::Callback(
                        vec![argument("fault", named("PolicyFault"), false, false)],
                        Box::new(named("unknown")),
                    ),
                ),
            ],
            result: named("T"),
        },
        vec![],
        &["Serialize property facts and keep opaque values in the calling realm."],
        Invoke::Glue("requireCompositionRuntime", "compositionOptions"),
        &[
            Packet::Argument("operation"),
            Packet::Argument("input"),
            Packet::Argument("captures"),
            Packet::Argument("context"),
            Packet::Argument("rehydrate"),
            Packet::Argument("hooks"),
        ],
    );
}

impl Schema<10> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "Captures",
            docs: &[],
            generic: vec![],
            ty: Type::Apply(
                "Readonly",
                vec![Type::Apply(
                    "Record",
                    vec![
                        named("string"),
                        Type::Callback(
                            vec![
                                argument("value", named("unknown"), false, false),
                                argument("receiver", named("object"), false, false),
                            ],
                            Box::new(named("unknown")),
                        ),
                    ],
                )],
            ),
        }
    }
}

impl Schema<11> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "Properties",
            docs: &[],
            generic: vec![],
            ty: Type::Apply(
                "Readonly",
                vec![Type::Apply("Record", vec![named("string"), named("number")])],
            ),
        }
    }
}
