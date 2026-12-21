use super::shapes::*;
use crate::facades::{
    Binding::{Type, Value},
    Module, applied, field, link, named,
};
use crate::render::{Declaration, Item, Type as TsType};

struct LoadedInstructionFile;
impl Declaration for LoadedInstructionFile {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "LoadedInstructionFile",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("absolutePath", named("string"), true, false, &[]),
                field("displayPath", named("string"), true, false, &[]),
                field("content", named("string"), true, false, &[]),
                field("mtimeMs", named("number"), true, false, &[]),
                field("size", named("number"), true, false, &[]),
            ],
        }
    }
}

pub(super) fn instructions_node_discovery(module: &mut Module) {
    link(module, false, &[Value("policy"), Value("run")], "./bridge.ts");
    link(module, false, &[Type("ResolvedInstructionsConfig")], "./config.ts");
    module.item::<LoadedInstructionFile>();
    Forward {
        name: "findProjectRoot",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("cwd", named("string")),
                Parameter::required("markers", TsType::Array(Box::new(named("string")), true)),
                Parameter::optional("signal", named("AbortSignal")),
            ],
            result: applied("Promise", vec![named("string")]),
        },
        exported: true,
        asynchronous: true,
        dispatch: Dispatch {
            entry: "run",
            operation: "root",
            packet: Packet::Record(vec![
                ("cwd", Argument::Binding("cwd")),
                ("markers", Argument::Binding("markers")),
            ]),
            hooks: Hooks::Omit,
            tail: vec![Argument::Binding("signal")],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "ancestorChain",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("root", named("string")),
                Parameter::required("cwd", named("string")),
            ],
            result: TsType::Array(Box::new(named("string")), false),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "policy",
            operation: "ancestors",
            packet: Packet::Record(vec![
                ("base", Argument::Binding("root")),
                ("path", Argument::Binding("cwd")),
            ]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "descendantDirsBetween",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("base", named("string")),
                Parameter::required("touchedPath", named("string")),
            ],
            result: TsType::Array(Box::new(named("string")), false),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "policy",
            operation: "descendants",
            packet: Packet::Record(vec![
                ("base", Argument::Binding("base")),
                ("path", Argument::Binding("touchedPath")),
            ]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "byDepthThenPath",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("left", named("string")),
                Parameter::required("right", named("string")),
            ],
            result: named("number"),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "policy",
            operation: "compare",
            packet: Packet::Record(vec![
                ("left", Argument::Binding("left")),
                ("right", Argument::Binding("right")),
            ]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
    Forward {
        name: "readInstructionFile",
        comments: &[],
        signature: Signature {
            generic: vec![],
            params: vec![
                Parameter::required("path", named("string")),
                Parameter::required("root", named("string")),
                Parameter::required("config", named("ResolvedInstructionsConfig")),
                Parameter::required(
                    "info",
                    TsType::Object(vec![
                        field("mtimeMs", named("number"), false, false, &[]),
                        field("size", named("number"), false, false, &[]),
                    ]),
                ),
            ],
            result: applied(
                "Promise",
                vec![TsType::Union(vec![named("LoadedInstructionFile"), named("undefined")])],
            ),
        },
        exported: true,
        asynchronous: true,
        dispatch: Dispatch {
            entry: "run",
            operation: "read",
            packet: Packet::Record(vec![
                ("path", Argument::Binding("path")),
                ("root", Argument::Binding("root")),
                ("config", Argument::Binding("config")),
                ("info", Argument::Binding("info")),
            ]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::AwaitOptional,
    }
    .emit(module);
}
