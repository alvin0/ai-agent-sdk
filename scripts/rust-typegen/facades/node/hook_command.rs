use super::runtime::sdk_glue;
use super::shapes::{Argument, Capability, Dispatch, Forward, Hooks, Packet, Parameter, ResultShape, Signature, hooks};
use crate::{
    facades::{
        Binding::{Type, Value},
        Module, applied, field, link, named,
    },
    render::{Declaration, Generic, Item, Type as TsType, literal},
};

struct Options;
impl Declaration for Options {
    fn declaration() -> Item {
        let command = || field("command", named("string"), true, false, &[]);
        Item::Alias {
            exported: true,
            name: "CommandHookOptions",
            docs: &[],
            generic: vec![],
            ty: TsType::Intersection(vec![
                named("HookTransportOptions"),
                TsType::Object(vec![field(
                    "maxOutputBytes",
                    named("number"),
                    true,
                    true,
                    &["Maximum retained bytes per stream. Overflow fails the handler unless it exits with code 2."],
                )]),
                TsType::Union(vec![
                    TsType::Object(vec![
                        command(),
                        field(
                            "shell",
                            TsType::Union(vec![
                                TsType::Literal("true".into()),
                                literal("bash"),
                                literal("powershell"),
                            ]),
                            true,
                            false,
                            &[],
                        ),
                        field("args", named("never"), true, true, &[]),
                    ]),
                    TsType::Object(vec![
                        command(),
                        field("args", TsType::Array(Box::new(named("string")), true), true, true, &[]),
                        field("shell", TsType::Literal("false".into()), true, true, &[]),
                    ]),
                ]),
            ]),
        }
    }
}

pub(super) fn emit(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    link(
        module,
        false,
        &[Value("execFile"), Value("spawn")],
        "node:child_process",
    );
    link(module, false, &[Value("join"), Value("resolve")], "node:path");
    link(
        module,
        false,
        &[Type("HookEventName"), Type("HookHandler")],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    let bindings = [
        "HookHandlerError",
        "mapOutput",
        "maxOutputBytes",
        "policy",
        "timeoutMs",
        "wireJson",
    ];
    let imports = bindings
        .into_iter()
        .map(Value)
        .chain([Type("HookTransportOptions")])
        .collect::<Vec<_>>();
    link(module, false, &imports, "./protocol.ts");
    module.item::<Options>();
    sdk_glue(module, "hooks-node", false, false);
    let capabilities = ["execFile", "spawn", "join", "resolve", "Buffer", "process"]
        .into_iter()
        .chain(bindings)
        .map(Capability::Binding)
        .collect::<Vec<_>>();
    hooks(module, "hooks", &capabilities);
    Forward {
        name: "commandHook",
        comments: &[],
        signature: Signature {
            generic: vec![Generic {
                name: "E",
                constraint: Some(named("HookEventName")),
                default: Some(named("HookEventName")),
            }],
            params: vec![Parameter::required("options", named("CommandHookOptions"))],
            result: applied("HookHandler", vec![named("E")]),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "hookCommand",
            packet: Packet::Array(vec![Argument::Binding("options")]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}
