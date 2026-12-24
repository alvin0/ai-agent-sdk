use super::super::{
    Binding::{Type, Value},
    DefaultValue, Docs, Module, Parameter, Signature, applied, field, link, named,
};
use super::call_shape::{Arg, Call, Target};
use crate::render::{Argument, Declaration, Generic, Item, Member, MemberFormat, Type as Ty, literal};

const PROVIDER: &str = "@alvin0/ai-agent-sdk-core/provider";

fn generic(name: &'static str, constraint: &'static str) -> Generic {
    Generic {
        name,
        constraint: Some(named(constraint)),
        default: None,
    }
}

fn argument(name: &'static str, ty: Ty, optional: bool) -> Argument {
    Argument {
        rest: false,
        name,
        optional,
        ty,
    }
}

fn method(name: &'static str, args: Vec<Argument>, result: Ty, docs: Docs) -> Member {
    Member {
        name,
        optional: false,
        format: MemberFormat::Method,
        ty: Ty::Callback(args, Box::new(result)),
        docs,
    }
}

fn readonly(name: &'static str, ty: Ty, optional: bool, docs: Docs) -> Member {
    field(name, ty, true, optional, docs)
}

fn status(value: &str) -> Member {
    readonly("status", literal(value), false, &[])
}

fn promise(ty: Ty) -> Ty {
    applied("Promise", vec![ty])
}

/// One `glue` forward: the operation name, then the given arguments.
fn forward(module: &mut Module, name: &'static str, docs: Docs, signature: Signature, args: Vec<Arg>) {
    Call {
        name,
        docs,
        signature,
        target: Target::Function("glue"),
        args,
        cast: false,
        returns: true,
    }
    .emit(module);
}

pub(super) fn gates(module: &mut Module) {
    link(
        module,
        false,
        &[
            Type("BooleanAnswer"),
            Type("ChoiceAnswer"),
            Type("DecisionProbabilitySource"),
        ],
        "./types.ts",
    );
    link(module, false, &[Value("glue")], "./bridge.ts");
    declaration!(
        module,
        Alias {
            exported: true,
            name: "DecisionGateResult",
            docs: &[],
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None
            }],
            ty: Ty::Union(vec![
                Ty::Object(vec![status("accepted"), readonly("value", named("T"), false, &[])]),
                Ty::Object(vec![
                    status("abstained"),
                    readonly(
                        "reason",
                        Ty::Union(vec![
                            literal("missing-evidence"),
                            literal("untrusted-evidence"),
                            literal("below-threshold"),
                        ]),
                        false,
                        &[],
                    ),
                ]),
            ]),
        }
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "DecisionEvidencePolicy",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![readonly(
                "allowedSources",
                Ty::Array(Box::new(named("DecisionProbabilitySource")), true),
                true,
                &["Defaults to native provider evidence only. No source implies abstention."],
            )],
        }
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "ChoiceGatePolicy",
            docs: &[],
            generic: vec![],
            bases: vec![named("DecisionEvidencePolicy")],
            members: vec![
                readonly("minConfidence", named("number"), true, &[]),
                readonly("minProbability", named("number"), true, &[]),
                readonly(
                    "minMargin",
                    named("number"),
                    true,
                    &["Selected probability minus the largest competing probability."],
                ),
            ],
        }
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "BooleanGatePolicy",
            docs: &[],
            generic: vec![],
            bases: vec![named("DecisionEvidencePolicy")],
            members: vec![
                readonly("falseMax", named("number"), false, &[]),
                readonly("trueMin", named("number"), false, &[]),
            ],
        }
    );
    forward(
        module,
        "gateChoice",
        &["Thresholds are application policy, never a provider-independent calibration guarantee."],
        Signature {
            generic: vec![generic("O", "string")],
            params: vec![
                Parameter::required("answer", applied("ChoiceAnswer", vec![named("O")])),
                Parameter::required("policy", named("ChoiceGatePolicy")),
            ],
            result: applied("DecisionGateResult", vec![named("O")]),
        },
        vec![
            Arg::Text("gate"),
            Arg::Text("choice"),
            Arg::Ref("answer"),
            Arg::Ref("policy"),
        ],
    );
    forward(
        module,
        "gateBoolean",
        &["A deliberate uncertainty interval replaces an implicit 0.5 action threshold."],
        Signature::new(
            vec![
                Parameter::required("answer", named("BooleanAnswer")),
                Parameter::required("policy", named("BooleanGatePolicy")),
            ],
            applied("DecisionGateResult", vec![named("boolean")]),
        ),
        vec![
            Arg::Text("gate"),
            Arg::Text("boolean"),
            Arg::Ref("answer"),
            Arg::Ref("policy"),
        ],
    );
}

pub(super) fn plugin(module: &mut Module) {
    link(module, false, &[Type("DecisionAdapter")], "./adapter.ts");
    link(module, false, &[Value("glue")], "./bridge.ts");
    super::super::constants_shape::emit(
        module,
        true,
        "DECISION_PROVIDER_PLUGIN_API_VERSION",
        None,
        super::super::constants_shape::Value::Number(1).narrow(),
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "DecisionRegistrationHandle",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![method("dispose", vec![], named("void"), &[])],
        }
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "DecisionProviderRegistrar",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![method(
                "registerAdapter",
                vec![
                    argument("routes", Ty::Array(Box::new(named("string")), true), false),
                    argument("adapter", named("DecisionAdapter"), false),
                ],
                named("DecisionRegistrationHandle"),
                &[],
            )],
        }
    );
    declaration!(
        module,
        Interface {
            exported: true,
            name: "DecisionProviderPlugin",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                readonly("kind", literal("decision-provider-plugin"), false, &[]),
                readonly(
                    "apiVersion",
                    Ty::Query("DECISION_PROVIDER_PLUGIN_API_VERSION"),
                    false,
                    &[]
                ),
                readonly("id", named("string"), false, &[]),
                readonly("routes", Ty::Array(Box::new(named("string")), true), false, &[]),
                readonly(
                    "setup",
                    Ty::Callback(
                        vec![argument("registrar", named("DecisionProviderRegistrar"), false)],
                        Box::new(Ty::Union(vec![
                            named("void"),
                            Ty::Callback(vec![], Box::new(named("void"))),
                        ])),
                    ),
                    false,
                    &[],
                ),
            ],
        }
    );
    forward(
        module,
        "defineDecisionProviderPlugin",
        &[],
        Signature::new(
            vec![Parameter::required(
                "definition",
                applied(
                    "Omit",
                    vec![
                        named("DecisionProviderPlugin"),
                        Ty::Union(vec![literal("kind"), literal("apiVersion")]),
                    ],
                ),
            )],
            named("DecisionProviderPlugin"),
        ),
        vec![Arg::Text("definePlugin"), Arg::Ref("definition")],
    );
}

pub(super) fn validation(module: &mut Module) {
    link(
        module,
        false,
        &[
            Type("DecisionCapabilities"),
            Type("DecisionInput"),
            Type("DecisionQuestions"),
            Type("DecisionResult"),
        ],
        "./types.ts",
    );
    link(module, false, &[Value("glue")], "./bridge.ts");
    let q = || applied("DecisionInput", vec![named("Q")]);
    forward(
        module,
        "snapshotDecisionInput",
        &[],
        Signature {
            generic: vec![generic("Q", "DecisionQuestions")],
            params: vec![
                Parameter::required("input", q()),
                Parameter::defaulted("capabilities", named("DecisionCapabilities"), DefaultValue::EmptyObject),
            ],
            result: q(),
        },
        vec![Arg::Text("snapshotInput"), Arg::Ref("input"), Arg::Ref("capabilities")],
    );
    forward(
        module,
        "validateDecisionResult",
        &[],
        Signature {
            generic: vec![generic("Q", "DecisionQuestions")],
            params: vec![
                Parameter::required("value", named("unknown")),
                Parameter::required("questions", named("Q")),
                Parameter::defaulted(
                    "options",
                    Ty::Object(vec![readonly("probabilityPrecision", literal("hundredths"), true, &[])]),
                    DefaultValue::EmptyObject,
                ),
            ],
            result: applied("DecisionResult", vec![named("Q")]),
        },
        vec![
            Arg::Text("validateResult"),
            Arg::Ref("value"),
            Arg::Ref("questions"),
            Arg::Ref("options"),
        ],
    );
}

pub(super) fn adapter(module: &mut Module) {
    use super::super::abstract_shape::{self, Argument as Slot, Method, MethodBody};
    link(
        module,
        false,
        &[Type("ModelInvocationContext"), Type("ResolvedRetryPolicy")],
        PROVIDER,
    );
    link(
        module,
        false,
        &[
            Type("DecisionModelInfo"),
            Type("DecisionRequest"),
            Type("DecisionResult"),
        ],
        "./types.ts",
    );
    link(module, false, &[Value("glue"), Value("requireGlue")], "./bridge.ts");
    let context = || Parameter::optional("context", named("ModelInvocationContext"));
    declaration!(
        module,
        Interface {
            exported: true,
            name: "PreparedDecisionCall",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                readonly("model", named("DecisionModelInfo"), false, &[]),
                method(
                    "evaluate",
                    vec![
                        argument("request", named("DecisionRequest"), false),
                        argument("context", named("ModelInvocationContext"), true),
                    ],
                    promise(named("DecisionResult")),
                    &[],
                ),
            ],
        }
    );
    let glue = |operation, args| MethodBody::Glue {
        entry: "glue",
        operation,
        args,
    };
    abstract_shape::emit_documented(
        module,
        &["One evaluate is one physical attempt. Retry belongs to the decision runtime."],
        "DecisionAdapter",
        vec![
            Method {
                name: "listModels",
                signature: Signature::new(
                    vec![
                        Parameter::required("_provider", named("string")),
                        Parameter::optional("_signal", named("AbortSignal")),
                    ],
                    promise(Ty::Array(Box::new(named("DecisionModelInfo")), true)),
                ),
                comments: &[],
                // Rust's default model catalog is empty. Materialize a fresh list
                // and promise on the host without a round trip for either.
                body: MethodBody::ResolvedEmptyList { require: "requireGlue" },
            },
            Method {
                name: "resolveModel",
                signature: Signature::new(
                    vec![
                        Parameter::required("provider", named("string")),
                        Parameter::required("model", named("string")),
                        Parameter::optional("_signal", named("AbortSignal")),
                    ],
                    promise(named("DecisionModelInfo")),
                ),
                comments: &[],
                body: glue("adapterResolve", vec![Slot::Name("provider"), Slot::Name("model")]),
            },
            Method {
                name: "providerRetryPolicy",
                signature: Signature::new(
                    vec![Parameter::required("_provider", named("string"))],
                    Ty::Union(vec![named("ResolvedRetryPolicy"), named("undefined")]),
                ),
                comments: &[],
                body: MethodBody::Undefined,
            },
            Method {
                name: "prepareDecisionCall",
                signature: Signature::new(
                    vec![
                        Parameter::required("provider", named("string")),
                        Parameter::required("model", named("string")),
                        Parameter::optional("signal", named("AbortSignal")),
                        context(),
                    ],
                    promise(named("PreparedDecisionCall")),
                ),
                comments: &[],
                body: glue(
                    "adapterPrepare",
                    vec![
                        Slot::Receiver,
                        Slot::Name("provider"),
                        Slot::Name("model"),
                        Slot::Name("signal"),
                        Slot::Name("context"),
                    ],
                ),
            },
            Method {
                name: "evaluate",
                signature: Signature::new(
                    vec![Parameter::required("request", named("DecisionRequest")), context()],
                    promise(named("DecisionResult")),
                ),
                comments: &[],
                body: MethodBody::Abstract,
            },
        ],
    );
}

pub(super) fn bridge(module: &mut Module) {
    use super::super::module_shapes::{Hook, emit_hooks};
    link(
        module,
        false,
        &[
            Value("assertUsableApiKey"),
            Value("attributionHeaders"),
            Value("createTextMessage"),
            Value("ModelAdapter"),
            Value("ModelError"),
            Value("resolveRetryPolicy"),
        ],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Value("CREDENTIAL_CAPABILITY_API_VERSION")], PROVIDER);
    link(module, false, &[Value("registerDecisionRoute")], "./route.ts");
    link(module, false, &[Value("descriptorRows")], "./descriptor-rows.ts");
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("registerDecisionRoute"),
            Hook::Value("descriptorRows"),
            Hook::Value("ModelError"),
            Hook::Value("resolveRetryPolicy"),
            Hook::Value("createTextMessage"),
            Hook::Value("attributionHeaders"),
            Hook::Value("assertUsableApiKey"),
            Hook::Alias("credentialVersion", "CREDENTIAL_CAPABILITY_API_VERSION"),
        ],
    );
    super::glue_shape::CachedGlue {
        name: "requireGlue",
        owner: "ModelAdapter",
        symbol: "@alvin0/ai-agent-sdk/decision-bridge",
        package: "decision-adapter",
        factory: "decisionFactory",
        hooks: "hooks",
    }
    .emit(module);
}
