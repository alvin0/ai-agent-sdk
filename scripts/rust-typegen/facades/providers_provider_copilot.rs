use super::super::Binding::{Type, Value};
use super::super::{Module, Parameter, Signature, applied, field, link, named};
use super::call_shape::{Arg, Call, Target};
use super::checked_bridge::{BridgeAccessor, Requirement, nested_dispatch};
use crate::render::{Argument, Generic, Member, MemberFormat, Syntax, Type as Ty};
use crate::render::{Declaration, Item};

fn copilot_access(module: &mut Module) {
    BridgeAccessor {
        name: "requireCopilotRuntime",
        owner: "ModelAdapter",
        binding: "CopilotBridge",
        symbol: "@alvin0/ai-agent-sdk/provider-http-bridge",
        runtime: "runtime",
        requirements: &[
            Requirement::Enabled("copilot"),
            Requirement::Present(&["policy"]),
            Requirement::Present(&["operate"]),
            Requirement::Function("glue"),
        ],
        missing: "The provider-copilot package requires the core Rust runtime",
        error_code: None,
    }
    .emit(module);
}

pub(super) fn runtime(module: &mut Module) {
    link(
        module,
        false,
        &[Value("AgentSdkError"), Value("ModelAdapter")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[
            Value("CopilotDeviceLoginError"),
            Value("CopilotTokenExchangeError"),
            Value("credentialFailure"),
            Type("CopilotDeviceLoginReason"),
            Type("CopilotErrorCode"),
            Type("CopilotTokenExchangeFailureKind"),
        ],
        "./errors.ts",
    );
    declaration!(
        module,
        Alias {
            exported: true,
            name: "CopilotCallback",
            docs: &[],
            generic: vec![],
            ty: Ty::Callback(
                vec![
                    Argument {
                        name: "payload",
                        ty: named("unknown"),
                        rest: false,
                        optional: false
                    },
                    Argument {
                        name: "signal",
                        ty: named("AbortSignal"),
                        rest: false,
                        optional: false
                    }
                ],
                Box::new(named("unknown"))
            )
        }
    );
    declaration!(
        module,
        Interface {
            exported: false,
            name: "Host",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("fetch", Ty::Query("fetch"), false, true, &[]),
                field(
                    "callbacks",
                    applied("ReadonlyMap", vec![named("string"), named("CopilotCallback")]),
                    false,
                    true,
                    &[]
                ),
                field("preserveResponse", named("boolean"), false, true, &[]),
                field(
                    "responseHeaders",
                    Ty::Callback(
                        vec![Argument {
                            name: "response",
                            ty: named("Response"),
                            rest: false,
                            optional: false
                        }],
                        Box::new(Ty::Array(
                            Box::new(Ty::Syntax(Syntax::Tuple(vec![named("string"), named("string")], false))),
                            false
                        ))
                    ),
                    false,
                    true,
                    &[]
                ),
                field(
                    "takeBody",
                    Ty::Callback(
                        vec![Argument {
                            name: "response",
                            ty: named("Response"),
                            rest: false,
                            optional: false
                        }],
                        Box::new(named("boolean"))
                    ),
                    false,
                    true,
                    &[]
                )
            ]
        }
    );
    declaration!(
        module,
        Interface {
            exported: false,
            name: "TaskOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("signal", named("AbortSignal"), false, true, &[]),
                field("settleAfterAbort", named("boolean"), false, true, &[]),
                field(
                    "errorDetails",
                    Ty::Callback(
                        vec![Argument {
                            name: "error",
                            ty: named("unknown"),
                            rest: false,
                            optional: false
                        }],
                        Box::new(named("object"))
                    ),
                    false,
                    true,
                    &[]
                ),
                field(
                    "rehydrateError",
                    Ty::Callback(
                        vec![
                            Argument {
                                name: "error",
                                ty: named("unknown"),
                                rest: false,
                                optional: false
                            },
                            Argument {
                                name: "resolve",
                                ty: Ty::Callback(
                                    vec![Argument {
                                        name: "value",
                                        ty: named("unknown"),
                                        rest: false,
                                        optional: false
                                    }],
                                    Box::new(named("unknown"))
                                ),
                                rest: false,
                                optional: false
                            }
                        ],
                        Box::new(named("unknown"))
                    ),
                    false,
                    false,
                    &[]
                )
            ]
        }
    );
    declaration!(
        module,
        Interface {
            exported: false,
            name: "CopilotBridge",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("copilot", Ty::Literal("true".to_owned()), true, false, &[]),
                field("plainData", named("object"), true, false, &[]),
                Member {
                    name: "glue",
                    ty: Ty::Callback(
                        vec![
                            Argument {
                                name: "method",
                                ty: named("string"),
                                rest: false,
                                optional: false
                            },
                            Argument {
                                name: "args",
                                ty: Ty::Array(Box::new(named("unknown")), false),
                                rest: false,
                                optional: false
                            },
                            Argument {
                                name: "hooks",
                                ty: named("object"),
                                rest: false,
                                optional: false
                            }
                        ],
                        Box::new(named("unknown"))
                    ),
                    format: MemberFormat::Method,
                    optional: false,
                    docs: &[]
                },
                Member {
                    name: "policy",
                    ty: Ty::Callback(
                        vec![
                            Argument {
                                name: "operation",
                                ty: named("string"),
                                rest: false,
                                optional: false
                            },
                            Argument {
                                name: "input",
                                ty: named("string"),
                                rest: false,
                                optional: false
                            },
                            Argument {
                                name: "effect",
                                ty: Ty::Callback(
                                    vec![
                                        Argument {
                                            name: "kind",
                                            ty: named("string"),
                                            rest: false,
                                            optional: false
                                        },
                                        Argument {
                                            name: "payload",
                                            ty: named("string"),
                                            rest: false,
                                            optional: false
                                        }
                                    ],
                                    Box::new(named("string"))
                                ),
                                rest: false,
                                optional: false
                            }
                        ],
                        Box::new(named("string"))
                    ),
                    format: MemberFormat::Method,
                    optional: false,
                    docs: &[]
                },
                Member {
                    name: "operate",
                    ty: Ty::Callback(
                        vec![
                            Argument {
                                name: "input",
                                ty: named("unknown"),
                                rest: false,
                                optional: false
                            },
                            Argument {
                                name: "host",
                                ty: named("Host"),
                                rest: false,
                                optional: false
                            },
                            Argument {
                                name: "options",
                                ty: named("TaskOptions"),
                                rest: false,
                                optional: false
                            }
                        ],
                        Box::new(applied("Promise", vec![named("unknown")]))
                    ),
                    format: MemberFormat::Method,
                    optional: false,
                    docs: &[]
                }
            ]
        }
    );
    declaration!(
        module,
        Interface {
            exported: false,
            name: "Fault",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("type", named("string"), false, false, &[]),
                field("message", named("string"), false, false, &[]),
                field("code", named("CopilotErrorCode"), false, false, &[]),
                field("kind", named("CopilotTokenExchangeFailureKind"), false, false, &[]),
                field("reason", named("CopilotDeviceLoginReason"), false, false, &[]),
                field("cause", named("unknown"), false, true, &[])
            ]
        }
    );
    // A factory: `./errors.ts` imports this module back, so its classes may not be initialized yet.
    module.line("const hooks = () => ({ AgentSdkError, CopilotDeviceLoginError, CopilotTokenExchangeError, credentialFailure })");
    copilot_access(module);
    module.line("export const copilotContext = () => ({ ...hooks(), runtime: requireCopilotRuntime() })");
    nested_dispatch(module, "glue", "requireCopilotRuntime", "hooks()");
    Call {
        name: "copilotPolicy",
        docs: &[],
        signature: Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("name", named("string")),
                Parameter::required("input", named("unknown")),
                Parameter::optional("cause", named("unknown")),
            ],
            result: named("T"),
        },
        target: Target::Function("glue"),
        args: vec![
            Arg::Text("copilotPolicy"),
            Arg::Array(vec![Arg::Ref("name"), Arg::Ref("input"), Arg::Ref("cause")]),
        ],
        cast: false,
        returns: true,
    }
    .emit(module);
    Call {
        name: "copilotEffects",
        docs: &[],
        signature: Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: Some(named("void")),
            }],
            params: vec![
                Parameter::required("name", named("string")),
                Parameter::required("input", named("unknown")),
                Parameter::required(
                    "effects",
                    applied(
                        "Record",
                        vec![
                            named("string"),
                            Ty::Callback(
                                vec![Argument {
                                    name: "value",
                                    ty: named("any"),
                                    rest: false,
                                    optional: false,
                                }],
                                Box::new(named("unknown")),
                            ),
                        ],
                    ),
                ),
            ],
            result: named("T"),
        },
        target: Target::Function("glue"),
        args: vec![
            Arg::Text("copilotEffects"),
            Arg::Array(vec![Arg::Ref("name"), Arg::Ref("input"), Arg::Ref("effects")]),
        ],
        cast: false,
        returns: true,
    }
    .emit(module);
    Call {
        name: "projectCopilotOptions",
        docs: &[],
        signature: Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("operation", named("string")),
                Parameter::required("source", named("object")),
            ],
            result: named("T"),
        },
        target: Target::Function("glue"),
        args: vec![
            Arg::Text("copilotOptions"),
            Arg::Array(vec![Arg::Ref("operation"), Arg::Ref("source")]),
        ],
        cast: false,
        returns: true,
    }
    .emit(module);
    Call {
        name: "rehydrate",
        docs: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("fault", named("Fault")),
                Parameter::optional(
                    "resolve",
                    Ty::Callback(
                        vec![Argument {
                            name: "value",
                            ty: named("unknown"),
                            rest: false,
                            optional: false,
                        }],
                        Box::new(named("unknown")),
                    ),
                ),
            ],
            result: named("unknown"),
        },
        target: Target::Function("glue"),
        args: vec![
            Arg::Text("copilotRehydrate"),
            Arg::Array(vec![Arg::Ref("fault"), Arg::Ref("resolve")]),
        ],
        cast: false,
        returns: true,
    }
    .emit(module);
    Call {
        name: "runCopilotTask",
        docs: &[],
        signature: Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("input", named("unknown")),
                Parameter::required("host", named("Host")),
                Parameter::optional("signal", named("AbortSignal")),
            ],
            result: applied("Promise", vec![named("T")]),
        },
        target: Target::Function("glue"),
        args: vec![
            Arg::Text("copilotTask"),
            Arg::Array(vec![Arg::Ref("input"), Arg::Ref("host"), Arg::Ref("signal")]),
        ],
        cast: false,
        returns: true,
    }
    .emit(module);
    Call {
        name: "encodeNumber",
        docs: &[],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required(
                "value",
                Ty::Union(vec![named("number"), named("undefined")]),
            )],
            result: Ty::Union(vec![named("number"), named("string"), named("undefined")]),
        },
        target: Target::Function("glue"),
        args: vec![Arg::Text("copilotNumber"), Arg::Array(vec![Arg::Ref("value")])],
        cast: false,
        returns: true,
    }
    .emit(module);
    Call {
        name: "copilotEffect",
        docs: &[],
        signature: Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required(
                    "work",
                    Ty::Callback(
                        vec![],
                        Box::new(Ty::Union(vec![named("T"), applied("Promise", vec![named("T")])])),
                    ),
                ),
                Parameter::optional("signal", named("AbortSignal")),
            ],
            result: applied("Promise", vec![named("T")]),
        },
        target: Target::Function("glue"),
        args: vec![
            Arg::Text("copilotEffect"),
            Arg::Array(vec![Arg::Ref("work"), Arg::Ref("signal")]),
        ],
        cast: false,
        returns: true,
    }
    .emit(module);
}
