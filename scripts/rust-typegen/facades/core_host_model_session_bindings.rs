use super::*;

pub(super) fn rust_runtime_model_policy(module: &mut Module) {
    module.item::<Decl<27>>();
}

impl Schema<27> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "ModelPolicyBindings",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "modelCallPacket",
                    Type::Callback(
                        vec![
                            argument("operation", named("string"), false, false),
                            argument("input", named("string"), false, false),
                        ],
                        Box::new(named("string")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "catalogPacket",
                    Type::Callback(
                        vec![
                            argument("operation", named("string"), false, false),
                            argument("input", named("string"), false, false),
                        ],
                        Box::new(named("string")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "modelDefaultOutput",
                    Type::Callback(
                        vec![
                            argument("requested", named("number"), false, false),
                            argument("outputCeiling", named("number"), false, false),
                            argument("contextWindow", named("number"), false, false),
                        ],
                        Box::new(named("number")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "modelTokenLimitExceeded",
                    Type::Callback(
                        vec![
                            argument("requested", named("number"), false, false),
                            argument("limit", named("number"), false, false),
                            argument("reserveInput", named("boolean"), false, false),
                        ],
                        Box::new(named("boolean")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "modelInputPlan",
                    Type::Callback(
                        vec![argument(
                            "read",
                            Type::Callback(
                                vec![argument("fact", named("number"), false, false)],
                                Box::new(named("number")),
                            ),
                            false,
                            false,
                        )],
                        Box::new(named("number")),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "modelMetadataPlan",
                    Type::Callback(
                        vec![argument(
                            "read",
                            Type::Callback(
                                vec![argument("fact", named("number"), false, false)],
                                Box::new(named("number")),
                            ),
                            false,
                            false,
                        )],
                        Box::new(named("number")),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
            ],
        }
    }
}

pub(super) fn rust_runtime_session(module: &mut Module) {
    module.item::<Decl<28>>();
    module.item::<Decl<29>>();
}

impl Schema<28> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "SessionInputAdmission",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "inFlight",
                    Type::Callback(vec![], Box::new(named("boolean"))),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "pending",
                    Type::Callback(vec![], Box::new(named("number"))),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "setRound",
                    Type::Callback(
                        vec![argument("inFlight", named("boolean"), false, false)],
                        Box::new(named("void")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "observe",
                    Type::Callback(
                        vec![argument("event", named("number"), false, false)],
                        Box::new(named("boolean")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "recordQueued",
                    Type::Callback(
                        vec![argument("extending", named("boolean"), false, false)],
                        Box::new(named("void")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "clearQueued",
                    Type::Callback(vec![], Box::new(named("void"))),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "claimExtending",
                    Type::Callback(vec![], Box::new(named("boolean"))),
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

impl Schema<29> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "SessionBindings",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "hasOutstandingSessionInput",
                    Type::Callback(
                        vec![
                            argument("count", named("number"), false, false),
                            argument(
                                "read",
                                Type::Callback(
                                    vec![argument("address", named("number"), false, false)],
                                    Box::new(named("boolean")),
                                ),
                                false,
                                false,
                            ),
                        ],
                        Box::new(named("boolean")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "SessionInputAdmission",
                    Type::Syntax(Syntax::Constructor(vec![], Box::new(named("SessionInputAdmission")))),
                    false,
                    MemberFormat::Readonly,
                    &[],
                ),
                member(
                    "composeSessionSystem",
                    Type::Callback(
                        vec![
                            argument("base", named("string"), false, false),
                            argument("mode", named("string"), false, false),
                            argument("commentary", named("string"), false, false),
                            argument("overlay", named("string"), true, false),
                        ],
                        Box::new(named("string")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "admitSessionEntry",
                    Type::Callback(
                        vec![argument("packet", named("string"), false, false)],
                        Box::new(named("string")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "sessionHost",
                    Type::Callback(
                        vec![argument("packet", named("string"), false, false)],
                        Box::new(named("string")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "admitRunGuards",
                    Type::Callback(
                        vec![argument("packet", named("string"), false, false)],
                        Box::new(named("boolean")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "validateSessionLimitFacts",
                    Type::Callback(
                        vec![
                            argument("facts", named("Float64Array"), false, false),
                            argument("overflow", named("string"), false, false),
                            argument("exhausted", named("string"), false, false),
                        ],
                        Box::new(named("number")),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
            ],
        }
    }
}
