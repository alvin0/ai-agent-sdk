use super::super::Binding::{Type, Value};
use super::super::{DefaultValue, Module, Parameter, Signature, applied, field, link, named};
use super::call_shape::{Arg, Call, Target};
use crate::render::{Argument, Generic, Member, MemberFormat, Type as Ty, literal};
use crate::render::{Declaration, Item};

pub(super) fn async_facade(module: &mut Module) {
    link(module, false, &[Value("glue")], "./bridge.ts");
    Call {
        name: "throwIfAborted",
        docs: &[],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("signal", named("AbortSignal"))],
            result: named("void"),
        },
        target: Target::Function("glue"),
        args: vec![Arg::Text("checkAbort"), Arg::Ref("signal")],
        cast: false,
        returns: false,
    }
    .emit(module);
    Call {
        name: "abortable",
        docs: &[],
        signature: Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("work", applied("Promise", vec![named("T")])),
                Parameter::required("signal", named("AbortSignal")),
            ],
            result: applied("Promise", vec![named("T")]),
        },
        target: Target::Function("glue"),
        args: vec![Arg::Text("abortable"), Arg::Ref("work"), Arg::Ref("signal")],
        cast: false,
        returns: true,
    }
    .emit(module);
}

pub(super) fn runtime(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ModelInvocationContext"), Type("RetryPolicyConfig")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(module, false, &[Value("glue")], "./bridge.ts");
    link(
        module,
        false,
        &[Type("DecisionProviderPlugin"), Type("DecisionProviderRegistrar")],
        "./plugin.ts",
    );
    link(
        module,
        false,
        &[Type("DecisionModelHandle"), Type("DecisionModelTarget")],
        "./types.ts",
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "DecisionRuntimeOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "providers",
                    Ty::Array(Box::new(named("DecisionProviderPlugin")), true),
                    true,
                    true,
                    &[]
                ),
                field("retryPolicy", named("RetryPolicyConfig"), true, true, &[]),
                field(
                    "timeoutMs",
                    named("number"),
                    true,
                    true,
                    &["Opt-in decision deadline; none by default."]
                ),
                field("context", named("ModelInvocationContext"), true, true, &[])
            ]
        }
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "DecisionRuntime",
            docs: &[],
            generic: vec![],
            bases: vec![named("DecisionProviderRegistrar")],
            members: vec![
                Member {
                    name: "decisionModel",
                    ty: Ty::Callback(
                        vec![Argument {
                            name: "target",
                            ty: named("DecisionModelTarget"),
                            rest: false,
                            optional: false
                        }],
                        Box::new(named("DecisionModelHandle"))
                    ),
                    format: MemberFormat::Method,
                    optional: false,
                    docs: &[]
                },
                Member {
                    name: "close",
                    ty: Ty::Callback(vec![], Box::new(applied("Promise", vec![named("void")]))),
                    format: MemberFormat::Method,
                    optional: false,
                    docs: &[]
                }
            ]
        }
    );
    Call {
        name: "createDecisionRuntime",
        docs: &["Companion runtime: never registers decision models as chat/embedding models."],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::defaulted(
                "options",
                named("DecisionRuntimeOptions"),
                DefaultValue::EmptyObject,
            )],
            result: named("DecisionRuntime"),
        },
        target: Target::Function("glue"),
        args: vec![Arg::Text("runtime"), Arg::Ref("options")],
        cast: false,
        returns: true,
    }
    .emit(module);
}

pub(super) fn question_types(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ModelInvocationContext"), Type("UsageCounters")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(module, false, &[Value("glue")], "./bridge.ts");
    crate::companions::decision_adapter::types::emit_0(module);
    question(
        module,
        "choiceQuestion",
        "choice",
        Parameter::required(
            "options",
            applied(
                "Readonly",
                vec![applied(
                    "Record",
                    vec![named("O"), Ty::Union(vec![named("DecisionDescription"), named("null")])],
                )],
            ),
        ),
        applied("ChoiceQuestion", vec![named("O")]),
        vec![Generic {
            name: "const O",
            constraint: Some(named("string")),
            default: None,
        }],
    );
    question(
        module,
        "scoreQuestion",
        "score",
        Parameter::required("levels", Ty::Array(Box::new(named("DecisionDescription")), true)),
        named("ScoreQuestion"),
        vec![],
    );
    question(
        module,
        "booleanQuestion",
        "boolean",
        Parameter::optional(
            "criteria",
            Ty::Indexed(Box::new(named("BooleanQuestion")), Box::new(literal("criteria"))),
        ),
        named("BooleanQuestion"),
        vec![],
    );
}

fn question(
    module: &mut Module,
    name: &'static str,
    kind: &'static str,
    detail: Parameter,
    result: Ty,
    generic: Vec<Generic>,
) {
    let detail_name = detail.name;
    Call {
        name,
        docs: &[],
        signature: Signature {
            generic,
            params: vec![
                Parameter::required("instructions", named("DecisionDescription")),
                detail,
            ],
            result,
        },
        target: Target::Function("glue"),
        args: vec![
            Arg::Text("question"),
            Arg::Text(kind),
            Arg::Ref("instructions"),
            Arg::Ref(detail_name),
        ],
        cast: false,
        returns: true,
    }
    .emit(module);
}
