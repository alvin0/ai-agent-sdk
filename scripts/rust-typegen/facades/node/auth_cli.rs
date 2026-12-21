use super::shapes::*;
use crate::facades::{
    Binding::{Type, Value},
    Module, applied, field, link, named,
};
use crate::render::{Argument as TsArgument, Declaration, Generic, Item, Member, MemberFormat, Syntax, Type as TsType};

struct Flags;
impl Declaration for Flags {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "Flags",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("path", named("string"), false, true, &[]),
                field("account", named("string"), false, true, &[]),
                field("issuer", named("string"), false, true, &[]),
                field("githubApi", named("string"), false, true, &[]),
                field("projectId", named("string"), false, true, &[]),
                field("port", named("number"), false, true, &[]),
                field("noOpen", named("boolean"), false, true, &[]),
            ],
        }
    }
}

pub(super) fn emit(module: &mut Module) {
    link(
        module,
        false,
        &[Value("AgentSdkError"), Type("SdkLogger")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[Value("nodeGlue"), Value("policy"), Value("task"), Type("Provider")],
        "./bridge.ts",
    );
    link(module, false, &[Value("openBrowser")], "./browser.ts");
    module.item::<Flags>();
    super::classes::inert_host(
        module,
        "logger",
        "SdkLogger",
        "child",
        &["trace", "debug", "info", "warn", "error", "fatal"],
    );
    hooks(
        module,
        "hooks",
        &vec![
            Capability::Binding("AgentSdkError"),
            Capability::Binding("process"),
            Capability::Binding("policy"),
            Capability::Binding("task"),
            Capability::Binding("openBrowser"),
        ],
    );
    Forward {
        name: "message",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![Parameter::required("error", named("unknown"))],
            result: named("string"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authCliMessage",
            packet: Packet::Array(vec![Argument::Binding("error")]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    Forward {
        name: "progress",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("provider", named("Provider")),
                Parameter::optional("noOpen", named("boolean")),
            ],
            result: TsType::Object(vec![
                Member {
                    name: "onBrowser",
                    ty: TsType::Callback(
                        vec![TsArgument {
                            rest: false,
                            name: "prompt",
                            optional: false,
                            ty: TsType::Object(vec![field("url", named("string"), true, false, &[])]),
                        }],
                        Box::new(named("void")),
                    ),
                    optional: false,
                    docs: &[],
                    format: MemberFormat::Method,
                },
                Member {
                    name: "onPrompt",
                    ty: TsType::Callback(
                        vec![
                            TsArgument {
                                rest: false,
                                name: "code",
                                optional: false,
                                ty: TsType::Object(vec![
                                    field("verificationUrl", named("string"), true, false, &[]),
                                    field("userCode", named("string"), true, false, &[]),
                                    field("expiresInSeconds", named("number"), true, true, &[]),
                                ]),
                            },
                            TsArgument {
                                rest: false,
                                name: "warning",
                                optional: true,
                                ty: named("string"),
                            },
                        ],
                        Box::new(named("void")),
                    ),
                    optional: false,
                    docs: &[],
                    format: MemberFormat::Method,
                },
                Member {
                    name: "onPoll",
                    ty: TsType::Callback(
                        vec![
                            TsArgument {
                                rest: false,
                                name: "elapsed",
                                optional: false,
                                ty: named("number"),
                            },
                            TsArgument {
                                rest: false,
                                name: "interval",
                                optional: true,
                                ty: named("number"),
                            },
                        ],
                        Box::new(named("void")),
                    ),
                    optional: false,
                    docs: &[],
                    format: MemberFormat::Method,
                },
            ]),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authCliProgress",
            packet: Packet::Array(vec![Argument::Binding("provider"), Argument::Binding("noOpen")]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    Forward {
        name: "withSignals",
        comments: &[],
        signature: Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("provider", named("Provider")),
                Parameter::required(
                    "action",
                    TsType::Callback(
                        vec![TsArgument {
                            rest: false,
                            name: "signal",
                            optional: false,
                            ty: named("AbortSignal"),
                        }],
                        Box::new(applied("Promise", vec![named("T")])),
                    ),
                ),
            ],
            result: applied("Promise", vec![named("T")]),
        },
        exported: true,
        asynchronous: true,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authCliSignals",
            packet: Packet::Array(vec![Argument::Binding("provider"), Argument::Binding("action")]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
    Forward {
        name: "cli",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("provider", named("Provider")),
                Parameter::required(
                    "effects",
                    TsType::Callback(
                        vec![
                            TsArgument {
                                rest: false,
                                name: "flags",
                                optional: false,
                                ty: named("Flags"),
                            },
                            TsArgument {
                                rest: false,
                                name: "signal",
                                optional: false,
                                ty: named("AbortSignal"),
                            },
                        ],
                        Box::new(TsType::Array(
                            Box::new(TsType::Syntax(Syntax::Tuple(
                                vec![
                                    named("string"),
                                    TsType::Callback(
                                        vec![TsArgument {
                                            rest: false,
                                            name: "input",
                                            optional: false,
                                            ty: named("any"),
                                        }],
                                        Box::new(named("unknown")),
                                    ),
                                ],
                                false,
                            ))),
                            false,
                        )),
                    ),
                ),
            ],
            result: applied("Promise", vec![named("void")]),
        },
        exported: true,
        asynchronous: true,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authCli",
            packet: Packet::Array(vec![Argument::Binding("provider"), Argument::Binding("effects")]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
}
