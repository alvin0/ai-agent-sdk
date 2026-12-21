use super::runtime::sdk_glue;
use super::shapes::{Argument, Capability, Dispatch, Forward, Hooks, Packet, Parameter, ResultShape, Signature};
use crate::{
    companions::instructions_node::config,
    facades::{
        Binding::{Type, Value},
        DefaultValue, Module, export_string, field, link, named,
    },
    render::{Argument as TsArgument, Declaration, Item, Member, MemberFormat, Type as TsType},
};

#[path = "../../../../rust/core/src/node/instructions_defaults.rs"]
mod defaults;

pub(super) fn bridge(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
    sdk_glue(module, "instructions-node", true, true);
}

pub(super) fn configuration(module: &mut Module) {
    imports(module, &[Value("policy")]);
    for (name, values) in [
        ("DEFAULT_FILE_NAMES", defaults::FILE_NAMES),
        ("DEFAULT_PROJECT_ROOT_MARKERS", defaults::ROOT_MARKERS),
    ] {
        crate::facades::constants_shape::emit(
            module,
            true,
            name,
            None,
            crate::facades::constants_shape::Value::Array(
                values
                    .iter()
                    .map(|text| crate::facades::constants_shape::Value::Text(text))
                    .collect(),
            )
            .freeze(),
        );
    }
    module.line(&format!("export const DEFAULT_MAX_BYTES = {}", defaults::MAX_BYTES));
    export_string(module, "DEFAULT_SECTION_ID", defaults::SECTION_ID);
    for (name, value) in [
        ("DEFAULT_MAX_NESTED_DIRS", defaults::MAX_NESTED_DIRS),
        ("DEFAULT_MAX_TRACKED_SCOPES", defaults::MAX_TRACKED_SCOPES),
    ] {
        module.line(&format!("export const {name} = {value}"));
    }
    config::emit_0(module);
    for (name, value) in [
        ("DEFAULT_INTRO", defaults::INTRO),
        ("DEFAULT_RETRACTION", defaults::RETRACTION),
    ] {
        crate::facades::export_typed_string(module, name, "string", value);
    }
    Forward {
        name: "defaultFilePathFromTouch",
        comments: &[
            "Read a filesystem path out of one committed tool call.",
            "",
            "Only successful calls are considered: a failed read did not enter a",
            "directory, so it must not pull that directory's instructions into context.",
            "@param touch - the committed call.",
            "@returns the touched path, when the arguments carry a recognizable one.",
        ],
        signature: Signature::new(
            vec![Parameter::required("touch", named("InstructionToolTouch"))],
            TsType::Union(vec![named("string"), named("undefined")]),
        ),
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "policy",
            operation: "touch",
            packet: Packet::Flat(vec![Argument::Binding("touch")]),
            hooks: Hooks::Omit,
            tail: vec![],
        },
        result: ResultShape::Optional,
    }
    .emit(module);
    forward(
        module,
        "resolveInstructionsConfig",
        "instructionsConfig",
        &[],
        vec![
            Parameter::required("options", named("ProjectInstructionsOptions")),
            Parameter::required("cwd", named("string")),
        ],
        named("ResolvedInstructionsConfig"),
        &["policy", "defaultFilePathFromTouch"],
    );
}

struct Rendered;
impl Declaration for Rendered {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "RenderedInstructions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("text", named("string"), true, false, &[]),
                field("revision", named("string"), true, false, &[]),
                field("included", files(true), true, false, &[]),
                field("omitted", files(true), true, false, &[]),
            ],
        }
    }
}

fn files(readonly: bool) -> TsType {
    TsType::Array(Box::new(named("LoadedInstructionFile")), readonly)
}

pub(super) fn render(module: &mut Module) {
    imports(module, &[Value("policy")]);
    link(module, false, &[Type("ResolvedInstructionsConfig")], "./config.ts");
    link(module, false, &[Type("LoadedInstructionFile")], "./discovery.ts");
    module.item::<Rendered>();
    forward(
        module,
        "dedupeByContent",
        "instructionsDedupe",
        &[],
        vec![Parameter::required("files", files(true))],
        files(false),
        &["policy"],
    );
    forward(
        module,
        "renderInstructions",
        "instructionsRender",
        &[],
        vec![
            Parameter::required("files", files(true)),
            Parameter::required("config", named("ResolvedInstructionsConfig")),
        ],
        TsType::Union(vec![named("RenderedInstructions"), named("undefined")]),
        &["policy"],
    );
}

struct Section;
impl Declaration for Section {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "ProjectInstructionsSection",
            docs: &[],
            generic: vec![],
            bases: vec![named("ContextSection")],
            members: vec![Member {
                name: "loadedPaths",
                optional: false,
                format: MemberFormat::Method,
                ty: TsType::Callback(
                    vec![TsArgument {
                        name: "scope",
                        optional: true,
                        rest: false,
                        ty: named("ContextSectionScope"),
                    }],
                    Box::new(TsType::Array(Box::new(named("string")), true)),
                ),
                docs: &[],
            }],
        }
    }
}

pub(super) fn section(module: &mut Module) {
    imports(module, &[Value("policy"), Value("run")]);
    link(
        module,
        false,
        &[
            Value("defineContextSection"),
            Type("ContextSection"),
            Type("ContextSectionScope"),
        ],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[Value("defaultFilePathFromTouch"), Type("ProjectInstructionsOptions")],
        "./config.ts",
    );
    module.item::<Section>();
    forward(
        module,
        "createProjectInstructionsSection",
        "instructionsSection",
        &[],
        vec![Parameter::defaulted(
            "options",
            named("ProjectInstructionsOptions"),
            DefaultValue::EmptyObject,
        )],
        named("ProjectInstructionsSection"),
        &[
            "policy",
            "run",
            "defineContextSection",
            "defaultFilePathFromTouch",
            "process",
        ],
    );
}

fn imports(module: &mut Module, bindings: &[crate::facades::Binding]) {
    link(module, false, &[Value("nodeGlue")], "./rust.ts");
    link(module, false, bindings, "./bridge.ts");
}

fn forward(
    module: &mut Module,
    name: &'static str,
    operation: &'static str,
    comments: crate::facades::Docs,
    params: Vec<Parameter>,
    result: TsType,
    hooks: &[&'static str],
) {
    let packet = params.iter().map(|param| Argument::Binding(param.name)).collect();
    Forward {
        name,
        comments,
        signature: Signature::new(params, result),
        exported: true,
        asynchronous: false,
        dispatch: Dispatch {
            entry: "nodeGlue",
            operation,
            packet: Packet::Array(packet),
            hooks: Hooks::Inline(hooks.iter().map(|name| Capability::Binding(name)).collect()),
            tail: vec![],
        },
        result: ResultShape::Value,
    }
    .emit(module);
}

pub(super) fn host(module: &mut Module) {
    link(module, false, &[Value("open"), Value("stat")], "node:fs/promises");
    link(
        module,
        false,
        &[Value("join"), Value("resolve"), Value("sep")],
        "node:path",
    );
    link(module, false, &[Value("nodeGlue")], "./rust.ts");
    super::shapes::hooks(
        module,
        "hooks",
        &[
            Capability::Binding("open"),
            Capability::Binding("stat"),
            Capability::Binding("join"),
            Capability::Binding("resolve"),
            Capability::Binding("sep"),
            Capability::Binding("Buffer"),
        ],
    );
    for (name, operation, extra, result) in [
        (
            "policy",
            "instructionsPolicy",
            Parameter::optional(
                "effect",
                TsType::Callback(
                    vec![
                        TsArgument {
                            name: "kind",
                            ty: named("string"),
                            rest: false,
                            optional: false,
                        },
                        TsArgument {
                            name: "payload",
                            ty: named("unknown"),
                            rest: false,
                            optional: false,
                        },
                    ],
                    Box::new(named("unknown")),
                ),
            ),
            named("T"),
        ),
        (
            "run",
            "instructionsTask",
            Parameter::optional("signal", named("AbortSignal")),
            crate::facades::applied("Promise", vec![named("T")]),
        ),
    ] {
        let packet = ["operation", "input", extra.name]
            .into_iter()
            .map(Argument::Binding)
            .collect();
        let signature = Signature {
            generic: vec![crate::render::Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("operation", named("string")),
                Parameter::required("input", named("object")),
                extra,
            ],
            result,
        };
        Forward {
            name,
            comments: &[],
            signature,
            exported: true,
            asynchronous: false,
            dispatch: Dispatch {
                entry: "nodeGlue",
                operation,
                packet: Packet::Array(packet),
                hooks: Hooks::Named("hooks"),
                tail: vec![],
            },
            result: ResultShape::Value,
        }
        .emit(module);
    }
}
