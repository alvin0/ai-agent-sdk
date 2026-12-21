use super::shapes::*;
use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Module, applied, field, link, named,
};
use crate::render::{Argument as TsArgument, Declaration, Generic, Item, Type as TsType};

struct Authorization;
impl Declaration for Authorization {
    fn declaration() -> Item {
        Item::Interface {
            exported: false,
            name: "Authorization",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("url", named("string"), true, false, &[]),
                field("state", named("string"), true, false, &[]),
            ],
        }
    }
}

pub(super) fn emit(module: &mut Module) {
    link(module, false, &[Value("createServer")], "node:http");
    link(module, false, &[Value("AgentSdkError")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Value("nodeGlue"), Value("policy"), Value("task"), Type("Provider")],
        "./bridge.ts",
    );
    module.item::<Authorization>();
    super::runtime::contextual_policy(
        module,
        "browserPolicy",
        "policy",
        "browser.",
        "provider",
        &Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("operation", named("string")),
                Parameter::required("provider", named("Provider")),
                Parameter::defaulted("input", named("object"), DefaultValue::EmptyObject),
                Parameter::optional("effect", TsType::Callback(vec![], Box::new(named("unknown")))),
            ],
            result: named("T"),
        },
    );
    super::runtime::nonfinite_number(
        module,
        "browserNumber",
        &Signature::new(
            vec![Parameter::required(
                "value",
                TsType::Union(vec![named("number"), named("undefined")]),
            )],
            TsType::Union(vec![named("number"), named("string"), named("undefined")]),
        ),
    );
    Forward {
        name: "loopback",
        comments: &[],
        signature: Signature {
            generic: vec![
                Generic {
                    name: "Auth",
                    constraint: Some(named("Authorization")),
                    default: None,
                },
                Generic {
                    name: "Result",
                    constraint: None,
                    default: None,
                },
            ],
            params: vec![Parameter::required(
                "options",
                TsType::Object(vec![
                    field("provider", named("Provider"), false, false, &[]),
                    field("callbackPath", named("string"), false, false, &[]),
                    field("port", named("number"), false, false, &[]),
                    field(
                        "waitMs",
                        TsType::Callback(vec![], Box::new(named("number"))),
                        false,
                        false,
                        &[],
                    ),
                    field(
                        "signal",
                        TsType::Union(vec![named("AbortSignal"), named("undefined")]),
                        false,
                        false,
                        &[],
                    ),
                    field(
                        "prompt",
                        TsType::Union(vec![
                            TsType::Callback(
                                vec![TsArgument {
                                    rest: false,
                                    name: "prompt",
                                    optional: false,
                                    ty: TsType::Object(vec![field("url", named("string"), true, false, &[])]),
                                }],
                                Box::new(named("void")),
                            ),
                            named("undefined"),
                        ]),
                        false,
                        false,
                        &[],
                    ),
                    field(
                        "authorize",
                        TsType::Callback(
                            vec![TsArgument {
                                rest: false,
                                name: "uri",
                                optional: false,
                                ty: named("string"),
                            }],
                            Box::new(applied("Promise", vec![named("Auth")])),
                        ),
                        false,
                        false,
                        &[],
                    ),
                    field(
                        "complete",
                        TsType::Callback(
                            vec![
                                TsArgument {
                                    rest: false,
                                    name: "authorization",
                                    optional: false,
                                    ty: named("Auth"),
                                },
                                TsArgument {
                                    rest: false,
                                    name: "params",
                                    optional: false,
                                    ty: named("URLSearchParams"),
                                },
                                TsArgument {
                                    rest: false,
                                    name: "signal",
                                    optional: false,
                                    ty: named("AbortSignal"),
                                },
                            ],
                            Box::new(applied("Promise", vec![named("Result")])),
                        ),
                        false,
                        false,
                        &[],
                    ),
                ]),
            )],
            result: applied("Promise", vec![named("Result")]),
        },
        exported: true,
        asynchronous: true,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authLoopback",
            packet: Packet::Array(vec![Argument::Binding("options")]),
            hooks: Hooks::Inline(vec![
                Capability::Binding("createServer"),
                Capability::Binding("AgentSdkError"),
                Capability::Binding("browserPolicy"),
                Capability::Binding("task"),
            ]),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
}
