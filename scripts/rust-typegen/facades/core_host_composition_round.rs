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
    module.item::<Decl<10>>();
    module.item::<Decl<11>>();
    module.link("export type", &["Properties"], None);
    constant_hooks(
        module,
        "hooks",
        &[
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

pub(super) fn rust_host_final_round(module: &mut Module) {
    link(module, false, &[Binding::Value("createRustHost")], "./host.ts");
    link(module, false, &[Binding::Value("runRustTask")], "./executor.ts");
    link(
        module,
        false,
        &[Binding::Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("createUserMessage")],
        "../../message/index.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("ExhaustedBudget"), Binding::Type("TurnOutcome")],
        "../../agent/loop/types.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("RoundResult")],
        "../../agent/loop/turn/types.ts",
    );
    link(
        module,
        false,
        &[Binding::Type("FinalRoundContext")],
        "../../agent/loop/turn/final-round.ts",
    );
    link(
        module,
        false,
        &[
            Binding::Value("emitAssistantContent"),
            Binding::Value("hasImageOutput"),
            Binding::Value("recordAssistant"),
            Binding::Value("textOf"),
        ],
        "../../agent/loop/turn/content.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("requestModelRound")],
        "../../agent/loop/turn/request-round.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("requestRetryDecision")],
        "../../agent/loop/turn/request-retry.ts",
    );
    link(
        module,
        false,
        &[Binding::Value("accountingUsageStop")],
        "../../agent/loop/turn/usage-stop.ts",
    );
    module.item::<Decl<12>>();
    module.item::<Decl<13>>();
    constant_hooks(
        module,
        "hooks",
        &[
            ("requireRustRuntime", Packet::Argument("requireRustRuntime")),
            ("createRustHost", Packet::Argument("createRustHost")),
            ("runRustTask", Packet::Argument("runRustTask")),
            ("createUserMessage", Packet::Argument("createUserMessage")),
            ("emitAssistantContent", Packet::Argument("emitAssistantContent")),
            ("hasImageOutput", Packet::Argument("hasImageOutput")),
            ("recordAssistant", Packet::Argument("recordAssistant")),
            ("textOf", Packet::Argument("textOf")),
            ("requestModelRound", Packet::Argument("requestModelRound")),
            ("requestRetryDecision", Packet::Argument("requestRetryDecision")),
            ("accountingUsageStop", Packet::Argument("accountingUsageStop")),
        ],
        false,
    );
    forward(
        module,
        "driveFinal",
        FunctionKind::Async,
        Signature::new(
            vec![
                Parameter::required("ctx", named("FinalRoundContext")),
                Parameter::required("operation", named("FinalOperation")),
                Parameter::required("phase", Type::Union(vec![literal("final"), literal("forced-final")])),
                Parameter::optional("first", named("RoundResult")),
                Parameter::optional("forced", named("ForcedBudget")),
            ],
            Type::Apply(
                "Promise",
                vec![Type::Object(vec![
                    member("final", named("RoundResult"), false, MemberFormat::Mutable, &[]),
                    member(
                        "reason",
                        Type::Union(vec![
                            Type::Indexed(Box::new(named("TurnOutcome")), Box::new(literal("reason"))),
                            named("undefined"),
                        ]),
                        false,
                        MemberFormat::Mutable,
                        &[],
                    ),
                ])],
            ),
        ),
        vec![],
        &[],
        Invoke::Glue("requireRustRuntime", "driveFinalRound"),
        &[
            Packet::Argument("ctx"),
            Packet::Argument("operation"),
            Packet::Argument("phase"),
            Packet::Argument("first"),
            Packet::Argument("forced"),
            Packet::Argument("hooks"),
        ],
    );
    forward(
        module,
        "driveFinalField",
        FunctionKind::Async,
        Signature::new(
            vec![
                Parameter::required("ctx", named("FinalRoundContext")),
                Parameter::required("operation", named("FinalOperation")),
                Parameter::required("phase", Type::Union(vec![literal("final"), literal("forced-final")])),
                Parameter::required("first", Type::Union(vec![named("RoundResult"), named("undefined")])),
                Parameter::required("forced", Type::Union(vec![named("ForcedBudget"), named("undefined")])),
                Parameter::required("field", Type::Union(vec![literal("final"), literal("reason")])),
            ],
            Type::Apply("Promise", vec![named("unknown")]),
        ),
        vec![],
        &["The `final` round or the turn `reason` once the final round settles."],
        Invoke::Glue("requireRustRuntime", "driveFinalRound"),
        &[
            Packet::Argument("ctx"),
            Packet::Argument("operation"),
            Packet::Argument("phase"),
            Packet::Argument("first"),
            Packet::Argument("forced"),
            Packet::Argument("hooks"),
            Packet::Argument("field"),
        ],
    );
}

impl Schema<12> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "FinalOperation",
            docs: &[],
            generic: vec![],
            ty: Type::Union(vec![
                literal("retry-final"),
                literal("force-final"),
                literal("structured-final"),
            ]),
        }
    }
}

impl Schema<13> for () {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "ForcedBudget",
            docs: &[],
            generic: vec![],
            ty: Type::Object(vec![
                member(
                    "exhausted",
                    named("ExhaustedBudget"),
                    false,
                    MemberFormat::Readonly,
                    &[],
                ),
                member("reserveTrigger", named("boolean"), false, MemberFormat::Readonly, &[]),
            ]),
        }
    }
}
