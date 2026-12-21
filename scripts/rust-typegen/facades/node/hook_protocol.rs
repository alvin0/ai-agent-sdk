use super::{
    runtime::{PolicyFault, factory},
    shapes::{Argument, Dispatch, Forward, Hooks, Packet, Parameter, ResultShape, Signature},
};
use crate::{
    companions::hooks_node::protocol,
    facades::{
        Binding::{Type, Value},
        Module, applied, link, named, quote,
    },
    render::{Argument as TsArgument, Generic, Type as TsType},
};

fn generic_event() -> Vec<Generic> {
    vec![Generic {
        name: "E",
        constraint: Some(named("HookEventName")),
        default: None,
    }]
}

fn types_generic(ty: &'static str) -> Vec<Generic> {
    vec![Generic {
        name: ty,
        constraint: None,
        default: None,
    }]
}

pub(super) fn emit(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Type("HookEventName"), Type("HookInput"), Type("HookOutput")],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    let error = "HookHandlerError";
    module.line(&format!("export class {error} extends Error {{"));
    module.line(&format!("  override readonly name = {}", quote(error)));
    module.line("}");
    protocol::emit_0(module);
    protocol::emit_1(module);
    factory(module, "bridge", true, "hooks-node", "Bridge");
    PolicyFault {
        entry: "bridge",
        namespace: "hooks.",
        field: "hookError",
        error,
        operations: &["output", "timeout", "maxBytes", "capture", "commandOutput"],
    }
    .emit(
        module,
        &Signature {
            generic: types_generic("T"),
            params: vec![
                Parameter::required("operation", named("string")),
                Parameter::required("input", named("object")),
                Parameter::optional(
                    "effect",
                    TsType::Callback(
                        vec![
                            TsArgument {
                                name: "kind",
                                ty: named("string"),
                                optional: false,
                                rest: false,
                            },
                            TsArgument {
                                name: "input",
                                ty: named("any"),
                                optional: false,
                                rest: false,
                            },
                        ],
                        Box::new(named("unknown")),
                    ),
                ),
            ],
            result: named("T"),
        },
    );
    let record = applied("Record", vec![named("string"), named("unknown")]);

    super::runtime::object_guard(module, "isObject", "JsonObject");
    Forward {
        name: "parseObject",
        comments: &[],
        signature: Signature::new(
            vec![Parameter::required("text", named("string"))],
            TsType::Union(vec![named("JsonObject"), named("undefined")]),
        ),
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "policy",
            operation: "parse",
            packet: Packet::Record(vec![("text", Argument::Binding("text"))]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Optional,
    }
    .emit(module);
    for (name, operation, argument) in [("plainOutput", "plain", "text"), ("exitTwoOutput", "exit", "reason")] {
        Forward {
            name,
            comments: &[],
            signature: Signature {
                generic: generic_event(),
                params: vec![
                    Parameter::required("event", named("E")),
                    Parameter::required(argument, named("string")),
                ],
                result: TsType::Union(vec![applied("HookOutput", vec![named("E")]), named("undefined")]),
            },
            exported: true,
            asynchronous: false,
            dispatch: Dispatch {
                entry: "policy",
                operation,
                packet: Packet::Record(vec![
                    ("event", Argument::Binding("event")),
                    (argument, Argument::Binding(argument)),
                ]),
                hooks: Hooks::Omit,
                tail: vec![],
            },
            result: ResultShape::Optional,
        }
        .emit(module);
    }
    let number = |name, operation, result| Forward {
        name,
        comments: &[],
        signature: Signature::new(vec![Parameter::optional("limit", named("number"))], named("number")),
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "policy",
            operation,
            packet: Packet::Record(vec![("limit", result)]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    };
    number("timeoutMs", "timeout", Argument::Binding("limit")).emit(module);
    number("maxOutputBytes", "maxBytes", Argument::NullishUndefined("limit")).emit(module);
    super::runtime::serialized_policy(
        module,
        "wireJson",
        "policy",
        "wire",
        &Signature::new(
            vec![
                Parameter::required("input", named("HookInput")),
                Parameter::required("cwd", named("string")),
            ],
            named("string"),
        ),
        "signal",
        "fields",
        &["fields", "cwd"],
    );
    super::runtime::diagnostic_policy(
        module,
        "mapOutput",
        "policy",
        "output",
        &Signature {
            generic: generic_event(),
            params: vec![
                Parameter::required("event", named("E")),
                Parameter::required("output", record),
                Parameter::required(
                    "diagnostic",
                    TsType::Indexed(
                        Box::new(named("HookTransportOptions")),
                        Box::new(crate::render::literal("onDiagnostic")),
                    ),
                ),
            ],
            result: applied("HookOutput", vec![named("E")]),
        },
        &["event", "output"],
    );
}
