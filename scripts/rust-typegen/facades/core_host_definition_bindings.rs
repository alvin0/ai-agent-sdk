use super::*;

pub(super) fn rust_runtime_agent_config(module: &mut Module) {
    module.item::<Decl<20>>();
}

impl Schema<20> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "AgentConfigBindings",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "validateTurnBoundFacts",
                    Type::Callback(
                        vec![
                            argument("facts", named("Float64Array"), false, false),
                            argument("overflow", named("string"), false, false),
                            argument("exhausted", named("string"), false, false),
                        ],
                        Box::new(named("number")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "validateCompactionConfig",
                    Type::Callback(
                        vec![argument(
                            "read",
                            Type::Callback(
                                vec![
                                    argument("fact", named("number"), false, false),
                                    argument("fallback", named("number"), false, false),
                                ],
                                Box::new(named("number")),
                            ),
                            false,
                            false,
                        )],
                        Box::new(named("number")),
                    ),
                    false,
                    MemberFormat::Method,
                    &[],
                ),
            ],
        }
    }
}

pub(super) fn rust_runtime_agent_definition(module: &mut Module) {
    module.item::<Decl<21>>();
}

impl Schema<21> for () {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "AgentDefinitionBindings",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                member(
                    "agentDefinitionError",
                    Type::Callback(
                        vec![argument(
                            "read",
                            Type::Callback(
                                vec![
                                    argument("field", named("number"), false, false),
                                    argument("operation", named("number"), false, false),
                                ],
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
                    "agentDefinitionTextValid",
                    Type::Callback(
                        vec![
                            argument("units", named("Uint16Array"), false, false),
                            argument("identifier", named("boolean"), false, false),
                        ],
                        Box::new(named("boolean")),
                    ),
                    true,
                    MemberFormat::Method,
                    &[],
                ),
                member(
                    "agentDefinitionStringValid",
                    Type::Callback(
                        vec![
                            argument("value", named("string"), false, false),
                            argument("identifier", named("boolean"), false, false),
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
