use super::runtime::sdk_glue;
use super::{
    classes::{MemberKind, Operation, StateClass},
    shapes::{Capability, Parameter, Signature, hooks},
};
use crate::{
    facades::{
        Binding::{Type, Value},
        Module, applied, field, link, named,
    },
    render::{Argument, Generic, Syntax, Type as TsType},
};

pub(super) fn transport(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[
            Type("JSONRPCMessage"),
            Type("MessageExtraInfo"),
            Type("Transport"),
            Type("TransportSendOptions"),
        ],
        "@modelcontextprotocol/server",
    );
    link(
        module,
        false,
        &[Type("SdkLogger")],
        "@alvin0/ai-agent-sdk-core/observability",
    );
    link(
        module,
        false,
        &[Value("beginStdioServerOperation"), Value("safeChildLogger")],
        "../common/evidence.ts",
    );
    sdk_glue(module, "mcp-node-server", false, false);
    hooks(
        module,
        "hooks",
        &[
            Capability::Binding("beginStdioServerOperation"),
            Capability::Binding("safeChildLogger"),
        ],
    );
    let argument = |name, ty, optional| Argument {
        name,
        ty: named(ty),
        optional,
        rest: false,
    };
    let property = |name, ty| field(name, ty, false, true, &[]);
    let session_id = || TsType::Union(vec![named("string"), named("undefined")]);
    let promise = || applied("Promise", vec![named("void")]);
    let signature = |params, result| Signature::new(params, result);
    let required = |name, ty| Parameter::required(name, named(ty));
    let method = |name, kind, params, result| Operation {
        name,
        kind,
        action: name,
        signature: signature(params, result),
    };
    StateClass {
        name: "ObservedStdioTransport",
        comments: &["Transport decorator that pairs each physical stdio request with its actual response write."],
        interface: "Transport",
        properties: vec![
            property("onclose", TsType::Callback(vec![], Box::new(named("void")))),
            property(
                "onerror",
                TsType::Callback(vec![argument("error", "Error", false)], Box::new(named("void"))),
            ),
            property(
                "onmessage",
                TsType::Syntax(Syntax::GenericCallback(
                    vec![Generic {
                        name: "T",
                        constraint: Some(named("JSONRPCMessage")),
                        default: None,
                    }],
                    vec![
                        argument("message", "T", false),
                        argument("extra", "MessageExtraInfo", true),
                    ],
                    Box::new(named("void")),
                )),
            ),
        ],
        flags: &[("hasPerRequestStream", false)],
        state: named("object"),
        constructor: signature(
            vec![
                required("inner", "Transport"),
                Parameter::optional("logger", named("SdkLogger")),
            ],
            named("void"),
        ),
        entry: "nodeGlue",
        operation_family: "mcpStdioTransport",
        hooks: "hooks",
        methods: vec![
            Operation {
                name: "activeRequests",
                kind: MemberKind::Getter,
                action: "activeRequests",
                signature: signature(vec![], named("number")),
            },
            Operation {
                name: "sessionId",
                kind: MemberKind::Getter,
                action: "sessionId",
                signature: signature(vec![], session_id()),
            },
            Operation {
                name: "sessionId",
                kind: MemberKind::Setter,
                action: "setSessionId",
                signature: signature(vec![Parameter::required("value", session_id())], named("void")),
            },
            method(
                "setProtocolVersion",
                MemberKind::Procedure,
                vec![required("version", "string")],
                named("void"),
            ),
            method(
                "setSupportedProtocolVersions",
                MemberKind::Procedure,
                vec![Parameter::required(
                    "versions",
                    TsType::Array(Box::new(named("string")), false),
                )],
                named("void"),
            ),
            method("start", MemberKind::Method, vec![], promise()),
            method(
                "send",
                MemberKind::Method,
                vec![
                    required("message", "JSONRPCMessage"),
                    Parameter::optional("options", named("TransportSendOptions")),
                ],
                promise(),
            ),
            method("close", MemberKind::Method, vec![], promise()),
            method("whenIdle", MemberKind::Method, vec![], promise()),
        ],
    }
    .emit(module);
}

struct Bridge;
impl crate::render::Declaration for Bridge {
    fn declaration() -> crate::render::Item {
        use crate::render::{Item, Member, MemberFormat};
        let method = |name, extra: Vec<Argument>, result| Member {
            name,
            optional: false,
            docs: &[],
            format: MemberFormat::Method,
            ty: TsType::Syntax(Syntax::GenericCallback(
                vec![Generic {
                    name: "T",
                    constraint: None,
                    default: None,
                }],
                [
                    Argument {
                        name: "operation",
                        ty: named("string"),
                        optional: false,
                        rest: false,
                    },
                    Argument {
                        name: "input",
                        ty: named("unknown"),
                        optional: false,
                        rest: false,
                    },
                ]
                .into_iter()
                .chain(extra)
                .collect(),
                Box::new(result),
            )),
        };
        let callbacks = applied(
            "ReadonlyMap",
            vec![named("string"), TsType::Callback(vec![], Box::new(named("unknown")))],
        );
        let methods = vec![
            method("policy", vec![], named("T")),
            method(
                "glue",
                vec![Argument {
                    name: "hooks",
                    ty: named("object"),
                    optional: false,
                    rest: false,
                }],
                named("T"),
            ),
            method(
                "run",
                vec![
                    Argument {
                        name: "options",
                        ty: TsType::Object(vec![field("callbacks", callbacks, false, false, &[])]),
                        optional: false,
                        rest: false,
                    },
                    Argument {
                        name: "signal",
                        ty: named("AbortSignal"),
                        optional: true,
                        rest: false,
                    },
                ],
                applied("Promise", vec![named("T")]),
            ),
        ];
        Item::Interface {
            exported: false,
            name: "Bridge",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: methods,
        }
    }
}

pub(super) fn bridge(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    module.item::<Bridge>();
    super::runtime::factory(module, "bridge", true, "mcp-node-server", "Bridge");
}
