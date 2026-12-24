use super::{
    Binding::{Type, Value},
    Body, DefaultValue, Function, Module, Parameter, Registry, Signature, applied, field, hooks, link, named,
};
use crate::render::{Declaration, Item, Type as TsType};

mod select;

pub(super) const OUTPUTS: Registry = &[
    ("packages/sandbox-node/src/open.ts", open),
    ("packages/sandbox-node/src/select.ts", select::emit),
];

struct OpenOptions;
impl Declaration for OpenOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "ConfinedOpenOptions",
            docs: &["How a confined write should be opened."],
            generic: vec![],
            bases: vec![],
            members: vec![
                field(
                    "truncate",
                    named("boolean"),
                    true,
                    true,
                    &["Truncate an existing file rather than appending. Default `true`."],
                ),
                field(
                    "mode",
                    named("Mode"),
                    true,
                    true,
                    &["File mode for a newly created file."],
                ),
                field(
                    "resolver",
                    named("PathResolver"),
                    true,
                    true,
                    &["Filesystem facts; defaults to the real filesystem."],
                ),
            ],
        }
    }
}

fn open(module: &mut Module) {
    link(module, false, &[Value("constants"), Type("Mode")], "node:fs");
    link(module, false, &[Value("open"), Type("FileHandle")], "node:fs/promises");
    link(module, false, &[Value("dirname")], "node:path");
    link(
        module,
        false,
        &[Value("SandboxDeniedError"), Type("FsFence"), Type("PathResolver")],
        "@alvin0/ai-agent-sdk-sandbox",
    );
    link(module, false, &[Value("nodePathResolver")], "./fs/resolver.ts");
    link(module, false, &[Value("sandboxGlue")], "./internal/bridge.ts");
    module.item::<OpenOptions>();
    hooks(
        module,
        "hooks",
        &["constants", "open", "dirname", "SandboxDeniedError", "nodePathResolver"],
    );
    confined(
        module,
        "openConfinedWrite",
        "FileHandle",
        false,
        &[
            "Open a path for writing only if the fence permits it, refusing to follow a",
            "symlink placed on the final component after the check.",
            "",
            "@param fence - the fence for this call's policy.",
            "@param path - the file to open.",
            "@throws SandboxDeniedError when the fence refuses the path or the final component becomes a symlink.",
        ],
    );
    confined(
        module,
        "writeConfinedFile",
        "void",
        true,
        &[
            "Write a whole file through {@link openConfinedWrite}.",
            "@returns nothing; the handle is closed before returning.",
        ],
    );
}

fn confined(module: &mut Module, name: &'static str, result: &'static str, write: bool, comments: crate::render::Docs) {
    let mut params = vec![
        Parameter::required("fence", named("FsFence")),
        Parameter::required("path", named("string")),
    ];
    if write {
        params.push(Parameter::required(
            "data",
            TsType::Union(vec![named("string"), named("Uint8Array")]),
        ));
    }
    params.push(Parameter::defaulted(
        "options",
        named("ConfinedOpenOptions"),
        DefaultValue::EmptyObject,
    ));
    Function {
        name,
        comments,
        overloads: vec![],
        signature: Signature::new(params, applied("Promise", vec![named(result)])),
        body: Body::AsyncGlue {
            entry: "sandboxGlue",
            operation: name,
            hooks: "hooks",
        },
    }
    .emit(module);
}
