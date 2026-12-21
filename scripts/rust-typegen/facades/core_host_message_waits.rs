use super::*;

pub(super) fn rust_host_message(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    forward(
        module,
        "messagePolicy",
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
                Parameter::required("output", Type::Union(vec![literal("value"), literal("handle")])),
                Parameter::optional(
                    "freeze",
                    Type::Callback(
                        vec![argument("message", named("never"), false, false)],
                        Box::new(named("unknown")),
                    ),
                ),
                Parameter::optional("randomId", Type::Callback(vec![], Box::new(named("string")))),
            ],
            result: named("T"),
        },
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "messageLeaf"),
        &[
            Packet::Argument("operation"),
            Packet::Argument("input"),
            Packet::Argument("output"),
            Packet::Argument("freeze"),
            Packet::Argument("randomId"),
        ],
    );
}

pub(super) fn rust_host_program_waits(module: &mut Module) {
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    module.item::<Decl<16>>();
    module.item::<Decl<17>>();
    module.item::<Decl<18>>();
    forward(
        module,
        "programWaitHost",
        FunctionKind::Sync,
        Signature::new(
            vec![],
            Type::Object(vec![
                member("subscribe", named("Subscribe"), false, MemberFormat::Mutable, &[]),
                member(
                    "start",
                    Type::Callback(vec![], Box::new(Type::Callback(vec![], Box::new(named("void"))))),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "timer",
                    Type::Callback(
                        vec![
                            argument("remaining", named("number"), false, false),
                            argument("expire", Type::Callback(vec![], Box::new(named("void"))), false, false),
                        ],
                        Box::new(Type::Callback(vec![], Box::new(named("void")))),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
            ]),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "programWaits"),
        &[Packet::Operation("host")],
    );
    forward(
        module,
        "trackProgramActivity",
        FunctionKind::Sync,
        Signature::new(
            vec![
                Parameter::required("activity", Type::Union(vec![named("Activity"), named("undefined")])),
                Parameter::required("direct", named("boolean")),
                Parameter::optional("subscribe", named("Subscribe")),
            ],
            Type::Callback(vec![], Box::new(named("void"))),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "programWaits"),
        &[
            Packet::Operation("activity"),
            Packet::Argument("activity"),
            Packet::Argument("direct"),
            Packet::Argument("subscribe"),
        ],
    );
}

impl Schema<16> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "Listener",
            docs: &[],
            generic: vec![],
            ty: Type::Callback(
                vec![argument("waiting", named("boolean"), false, false)],
                Box::new(named("void")),
            ),
        }
    }
}

impl Schema<17> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "Activity",
            docs: &[],
            generic: vec![],
            ty: Type::Callback(
                vec![
                    argument("person", named("boolean"), false, false),
                    argument("active", named("boolean"), false, false),
                ],
                Box::new(named("void")),
            ),
        }
    }
}

impl Schema<18> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "Subscribe",
            docs: &[],
            generic: vec![],
            ty: Type::Callback(
                vec![argument("listener", named("Listener"), false, false)],
                Box::new(Type::Callback(vec![], Box::new(named("void")))),
            ),
        }
    }
}
