use super::runtime::sdk_glue;
use super::shapes::{Argument, Capability, Dispatch, Forward, Hooks, Packet, Parameter, ResultShape, Signature, hooks};
use crate::{
    facades::{
        Binding::{Type, Value},
        Module, applied, field, link, named,
    },
    render::{Declaration, Generic, Item, Member, Type as TsType},
};

fn event_generic() -> Generic {
    Generic {
        name: "E",
        constraint: Some(named("HookEventName")),
        default: Some(named("HookEventName")),
    }
}

fn protocol(module: &mut Module, bindings: &[&'static str], types: &[&'static str]) -> Vec<Capability> {
    let imports = bindings
        .iter()
        .copied()
        .map(Value)
        .chain(types.iter().copied().map(Type))
        .collect::<Vec<_>>();
    link(module, false, &imports, "./protocol.ts");
    bindings.iter().copied().map(Capability::Binding).collect()
}

struct HttpOptions;
impl Declaration for HttpOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "HttpHookOptions",
            docs: &[],
            generic: vec![],
            bases: vec![named("HookTransportOptions")],
            members: vec![
                field(
                    "url",
                    TsType::Union(vec![named("string"), named("URL")]),
                    true,
                    false,
                    &[],
                ),
                field(
                    "headers",
                    applied(
                        "Readonly",
                        vec![applied("Record", vec![named("string"), named("string")])],
                    ),
                    true,
                    true,
                    &[],
                ),
                field(
                    "allowedEnvVars",
                    TsType::Array(Box::new(named("string")), true),
                    true,
                    true,
                    &[],
                ),
                field("fetch", TsType::Query("globalThis.fetch"), true, true, &[]),
                field(
                    "maxOutputBytes",
                    named("number"),
                    true,
                    true,
                    &["Maximum response body size in bytes. Defaults to 1 MiB."],
                ),
            ],
        }
    }
}

const HTTP_BINDINGS: [&str; 7] = [
    "bridge",
    "HookHandlerError",
    "mapOutput",
    "maxOutputBytes",
    "policy",
    "timeoutMs",
    "wireJson",
];

pub(super) fn http(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    link(module, false, &[Value("resolve")], "node:path");
    link(
        module,
        false,
        &[Type("HookEventName"), Type("HookHandler")],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    let bindings = protocol(module, &HTTP_BINDINGS, &["HookTransportOptions"]);
    module.item::<HttpOptions>();
    sdk_glue(module, "hooks-node", false, false);
    let capabilities = ["resolve", "process"]
        .into_iter()
        .map(Capability::Binding)
        .chain(bindings)
        .collect::<Vec<_>>();
    hooks(module, "hooks", &capabilities);
    Forward {
        name: "httpHook",
        comments: &[],
        signature: Signature {
            generic: vec![event_generic()],
            params: vec![Parameter::required("options", named("HttpHookOptions"))],
            result: applied("HookHandler", vec![named("E")]),
        },
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "hookHttp",
            packet: Packet::Array(vec![Argument::Binding("options"), Argument::Boolean(false)]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}

struct SettingsOptions;
impl Declaration for SettingsOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "LoadHooksSettingsOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "files",
                    TsType::Array(Box::new(named("string")), true),
                    true,
                    false,
                    &[],
                ),
                field("projectDir", named("string"), true, true, &[]),
                Member {
                    name: "onDiagnostic",
                    optional: true,
                    format: crate::render::MemberFormat::Readonly,
                    ty: TsType::Callback(
                        vec![crate::render::Argument {
                            rest: false,
                            name: "diagnostic",
                            optional: false,
                            ty: named("HookDiagnostic"),
                        }],
                        Box::new(named("void")),
                    ),
                    docs: &[],
                },
            ],
        }
    }
}

pub(super) fn settings(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    link(module, false, &[Value("readFileSync")], "node:fs");
    link(module, false, &[Value("resolve")], "node:path");
    link(
        module,
        false,
        &[Value("HOOK_EVENT_NAMES"), Type("HooksConfig")],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    link(module, false, &[Value("commandHook")], "./command.ts");
    let bindings = protocol(module, &HTTP_BINDINGS, &["HookDiagnostic"]);
    module.item::<SettingsOptions>();
    sdk_glue(module, "hooks-node", false, false);
    let capabilities = ["readFileSync", "resolve", "process", "HOOK_EVENT_NAMES", "commandHook"]
        .into_iter()
        .map(Capability::Binding)
        .chain(bindings)
        .collect::<Vec<_>>();
    hooks(module, "hooks", &capabilities);
    Forward {
        name: "loadHooksSettings",
        comments: &[],
        signature: Signature::new(
            vec![Parameter::required("options", named("LoadHooksSettingsOptions"))],
            named("HooksConfig"),
        ),
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "hookSettings",
            packet: Packet::Array(vec![Argument::Binding("options")]),
            hooks: Hooks::Named("hooks"),
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}
