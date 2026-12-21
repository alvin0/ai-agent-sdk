use super::shapes::{Argument, Capability, Dispatch, Forward, Hooks, Packet, Parameter, ResultShape, Signature, hooks};
use crate::{
    facades::{Binding::Value, Module, applied, field, link, named},
    render::{Generic, Type},
};

pub(super) fn emit(module: &mut Module) {
    for (module_path, names) in [
        ("node:buffer", &["Buffer"][..]),
        ("node:crypto", &["randomUUID"][..]),
        ("node:fs", &["constants"][..]),
        (
            "node:fs/promises",
            &["chmod", "lstat", "mkdir", "open", "rename", "unlink"][..],
        ),
        ("node:path", &["dirname", "join"][..]),
        ("@alvin0/ai-agent-sdk-core", &["AgentSdkError"][..]),
        ("./bridge.ts", &["credential", "nodeGlue"][..]),
    ] {
        link(
            module,
            false,
            &names.iter().map(|name| Value(name)).collect::<Vec<_>>(),
            module_path,
        );
    }
    let mut table = [
        "Buffer",
        "randomUUID",
        "constants",
        "chmod",
        "lstat",
        "mkdir",
        "open",
        "rename",
        "unlink",
        "dirname",
        "join",
        "AgentSdkError",
    ]
    .into_iter()
    .map(Capability::Binding)
    .collect::<Vec<_>>();
    table.extend([
        Capability::PropertyGetter("pid", "process", "pid"),
        Capability::PropertyIs("windows", "process", "platform", "win32"),
    ]);
    hooks(module, "hooks", &table);
    let path = |name| Parameter::required(name, named("string"));
    let signal = || Parameter::required("signal", named("AbortSignal"));
    let optional_signal = || Parameter::optional("signal", named("AbortSignal"));
    let promise = |ty| applied("Promise", vec![ty]);
    let record = |key| Type::Object(vec![field(key, named("string"), false, false, &[])]);
    for (name, operation, params, value, signal, result) in [
        (
            "readCredential",
            "read",
            vec![
                path("location"),
                Parameter::required("limit", named("number")),
                signal(),
            ],
            Argument::Binding("limit"),
            Argument::Binding("signal"),
            Type::Union(vec![record("data"), record("invalid"), named("undefined")]),
        ),
        (
            "acquireLock",
            "lock",
            vec![path("location")],
            Argument::Undefined,
            Argument::Undefined,
            Type::Callback(vec![], Box::new(promise(named("void")))),
        ),
        (
            "isSymlink",
            "symlink",
            vec![path("path")],
            Argument::Undefined,
            Argument::Undefined,
            named("boolean"),
        ),
        (
            "prepareDirectory",
            "prepare",
            vec![path("directory"), optional_signal()],
            Argument::Undefined,
            Argument::Binding("signal"),
            named("void"),
        ),
        (
            "replaceCredentialText",
            "replace",
            vec![
                path("location"),
                Parameter::required("payload", named("string")),
                optional_signal(),
            ],
            Argument::Binding("payload"),
            Argument::Binding("signal"),
            named("void"),
        ),
    ] {
        let location = params.first().map_or("location", |p| p.name);
        forward(
            module,
            name,
            Signature::new(params, promise(result)),
            vec![Argument::Text(operation), Argument::Binding(location), value, signal],
            Hooks::Named("hooks"),
        );
    }
    forward(
        module,
        "withCredentialFileLock",
        Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                path("location"),
                Parameter::required("signal", Type::Union(vec![named("AbortSignal"), named("undefined")])),
                Parameter::required("task", Type::Callback(vec![], Box::new(promise(named("T"))))),
            ],
            result: promise(named("T")),
        },
        vec![
            Argument::Text("withLock"),
            Argument::Binding("location"),
            Argument::Binding("task"),
            Argument::Binding("signal"),
        ],
        Hooks::Inline(vec![Capability::Binding("credential")]),
    );
}

fn forward(module: &mut Module, name: &'static str, signature: Signature, args: Vec<Argument>, hooks: Hooks) {
    Forward {
        name,
        comments: &[],
        signature,
        exported: true,
        asynchronous: true,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation: "authFile",
            packet: Packet::Array(args),
            hooks,
            tail: vec![],
        },
        result: ResultShape::Cast,
    }
    .emit(module);
}
