use super::*;

pub(super) fn rust_runtime_text_policy(module: &mut Module) {
    module.item::<Decl<30>>();
    module.item::<Decl<31>>();
}

impl Schema<30> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "ObservationRedactionScanner",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "scan",
                    Type::Callback(
                        vec![
                            argument("units", named("Uint16Array"), false, false),
                            argument("finalWindow", named("boolean"), false, false),
                        ],
                        Box::new(named("Float64Array")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "scanText",
                    Type::Callback(
                        vec![
                            argument("value", named("string"), false, false),
                            argument("finalWindow", named("boolean"), false, false),
                        ],
                        Box::new(named("Float64Array")),
                    ),
                    true,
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

impl Schema<31> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "TextPolicyBindings",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "ObservationRedactionScanner",
                    Type::Syntax(Syntax::Constructor(
                        vec![argument("named", named("boolean"), false, false)],
                        Box::new(named("ObservationRedactionScanner")),
                    )),
                    true,
                    MemberFormat::Readonly,
                    &[],
                ),
                member(
                    "agentMarkerCheck",
                    Type::Callback(
                        vec![
                            argument("units", named("Uint16Array"), false, false),
                            argument("test", named("number"), false, false),
                        ],
                        Box::new(named("boolean")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "agentMarkerCheckText",
                    Type::Callback(
                        vec![
                            argument("text", named("string"), false, false),
                            argument("test", named("number"), false, false),
                        ],
                        Box::new(named("boolean")),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "agentMarkerProject",
                    Type::Callback(
                        vec![
                            argument("units", named("Uint16Array"), false, false),
                            argument("mode", named("number"), false, false),
                        ],
                        Box::new(named("Uint16Array")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "agentMarkerProjectText",
                    Type::Callback(
                        vec![
                            argument("text", named("string"), false, false),
                            argument("mode", named("number"), false, false),
                        ],
                        Box::new(named("Uint16Array")),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "jsonWriteLocation",
                    Type::Callback(
                        vec![
                            argument("units", named("Uint16Array"), false, false),
                            argument("hasBom", named("boolean"), false, false),
                            argument("reportedOffset", named("number"), false, false),
                        ],
                        Box::new(named("Float64Array")),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "jsonWriteLocationText",
                    Type::Callback(
                        vec![
                            argument("value", named("string"), false, false),
                            argument("hasBom", named("boolean"), false, false),
                            argument("reportedOffset", named("number"), false, false),
                        ],
                        Box::new(named("Float64Array")),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "redactObservationTextString",
                    Type::Callback(
                        vec![argument("value", named("string"), false, false)],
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
                    "redactObservationText",
                    Type::Callback(
                        vec![argument("value", named("Uint16Array"), false, false)],
                        Box::new(named("Uint16Array")),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
            ],
        }
    }
}
