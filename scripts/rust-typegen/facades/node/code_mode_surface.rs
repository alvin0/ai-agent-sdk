use super::runtime::sdk_glue;
use super::shapes::{Argument, Capability, Dispatch, Forward, Hooks, Packet, Parameter, ResultShape, Signature, hooks};
use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Docs, Module, applied, export_string, field, link, named,
};
use crate::render::{Declaration, Item, Type as TsType, literal};

const AGENT: &str = "@alvin0/ai-agent-sdk-core/agent";
const TOOLS: &str = "@alvin0/ai-agent-sdk-core/tools";
const PACKAGE: &str = "code-mode";

/// One `nodeGlue` forward; the packet is every parameter, then any fixed arguments.
fn forward(
    module: &mut Module,
    (name, comments): (&'static str, Docs),
    signature: Signature,
    (operation, extra): (&'static str, Vec<Argument>),
) {
    let mut packet = signature
        .params
        .iter()
        .map(|param| Argument::Binding(param.name))
        .collect::<Vec<_>>();
    packet.extend(extra);
    Forward {
        name,
        comments,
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

fn core(module: &mut Module) {
    link(module, false, &[Value("ModelAdapter")], "@alvin0/ai-agent-sdk-core");
}

fn bridge(module: &mut Module, capabilities: &[&'static str]) {
    sdk_glue(module, PACKAGE, false, false);
    let fields = capabilities
        .iter()
        .map(|name| Capability::Binding(name))
        .collect::<Vec<_>>();
    hooks(module, "hooks", &fields);
}

const TOOL_HOOKS: [&str; 6] = [
    "defineTool",
    "experimentalNestedToolPort",
    "ToolError",
    "callCodeMode",
    "runCodeMode",
    "renderCodeModeTypes",
];

fn tool_runtime(module: &mut Module) {
    link(
        module,
        false,
        &[Value("callCodeMode"), Value("runCodeMode")],
        "./runtime.ts",
    );
    link(module, false, &[Value("renderCodeModeTypes")], "./render-types.ts");
}

fn picked(keys: &[&'static str]) -> TsType {
    applied(
        "Pick",
        vec![
            named("CodeModeToolOptions"),
            TsType::Union(keys.iter().map(|key| literal(key)).collect()),
        ],
    )
}

struct ToolOptions;
impl Declaration for ToolOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "CodeModeToolOptions",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("executor", named("CodeModeExecutor"), true, false, &[]),
                field(
                    "name",
                    named("string"),
                    true,
                    true,
                    &["Defaults to `run_code`. Grant it in `experimentalPrograms` under the same name."],
                ),
                field("description", named("string"), true, true, &[]),
                field("types", TsType::Literal("false".into()), true, true, &[]),
                field(
                    "limits",
                    applied("Partial", vec![named("CodeModeLimits")]),
                    true,
                    true,
                    &[],
                ),
                field(
                    "prelude",
                    named("string"),
                    true,
                    true,
                    &["Host-supplied code run before the model's code."],
                ),
            ],
        }
    }
}

pub(super) fn tool(module: &mut Module) {
    core(module);
    link(
        module,
        false,
        &[
            Value("defineTool"),
            Value("experimentalNestedToolPort"),
            Value("ToolError"),
            Type("ToolDefinition"),
        ],
        AGENT,
    );
    tool_runtime(module);
    link(
        module,
        false,
        &[Type("CodeModeExecutor"), Type("CodeModeLimits")],
        "./types.ts",
    );
    export_string(module, "DEFAULT_CODE_MODE_TOOL_NAME", "run_code");
    module.item::<ToolOptions>();
    bridge(module, &TOOL_HOOKS);
    forward(
        module,
        (
            "resolveCodeModeLimits",
            &[
                "Resolve partial limits against the defaults.",
                "@throws RangeError when a limit is not a positive safe integer.",
            ],
        ),
        Signature::new(
            vec![Parameter::defaulted(
                "limits",
                applied("Partial", vec![named("CodeModeLimits")]),
                DefaultValue::EmptyObject,
            )],
            named("CodeModeLimits"),
        ),
        ("codeModeLimits", vec![]),
    );
    forward(
        module,
        (
            "createCodeModeTool",
            &[
                "A tool that runs model-written code through `executor`. The code reaches",
                "other tools only through the port the scheduler grants this tool; without a",
                "grant in `experimentalPrograms` it refuses to run.",
            ],
        ),
        Signature::new(
            vec![Parameter::required("options", named("CodeModeToolOptions"))],
            named("ToolDefinition"),
        ),
        ("codeModeTool", vec![Argument::Boolean(false)]),
    );
    forward(
        module,
        ("createProgramTool", &[]),
        Signature::new(
            vec![
                Parameter::required("options", named("CodeModeToolOptions")),
                Parameter::required("resultOnly", named("boolean")),
            ],
            named("ToolDefinition"),
        ),
        ("codeModeTool", vec![]),
    );
}

fn object(members: Vec<crate::render::Member>) -> TsType {
    TsType::Object(members)
}

struct UsageKey;
impl Declaration for UsageKey {
    fn declaration() -> Item {
        Item::Alias {
            exported: false,
            name: "UsageKey",
            docs: &[],
            generic: vec![],
            ty: TsType::Union(vec![named("string"), named("symbol")]),
        }
    }
}

struct Count;
impl Declaration for Count {
    fn declaration() -> Item {
        let row = TsType::Union(vec![
            object(vec![field("name", named("string"), false, false, &[])]),
            object(vec![field(
                "bucket",
                TsType::Union(vec![literal("not-granted"), literal("other-granted")]),
                false,
                false,
                &[],
            )]),
        ]);
        let tally = object(vec![
            field("calls", named("number"), false, false, &[]),
            field("failed", named("number"), false, false, &[]),
        ]);
        Item::Alias {
            exported: false,
            name: "Count",
            docs: &[],
            generic: vec![],
            ty: TsType::Intersection(vec![row, tally]),
        }
    }
}

pub(super) fn output(module: &mut Module) {
    core(module);
    link(module, false, &[Value("callCodeMode")], "./runtime.ts");
    link(module, false, &[Type("CodeModeBridge")], "./types.ts");
    module.item::<UsageKey>();
    module.item::<Count>();
    bridge(module, &["callCodeMode"]);
    forward(
        module,
        ("countedBridge", &[]),
        Signature::new(
            vec![
                Parameter::required("port", named("CodeModeBridge")),
                Parameter::required(
                    "catalog",
                    TsType::Array(
                        Box::new(object(vec![field("name", named("string"), true, false, &[])])),
                        true,
                    ),
                ),
            ],
            object(vec![
                field("bridge", named("CodeModeBridge"), false, false, &[]),
                field(
                    "counts",
                    applied("Map", vec![named("UsageKey"), named("Count")]),
                    false,
                    false,
                    &[],
                ),
            ]),
        ),
        ("codeModeCountedBridge", vec![]),
    );
}

pub(super) fn provider(module: &mut Module) {
    link(
        module,
        false,
        &[Value("ModelAdapter"), Type("ExperimentalCodeModeProvider")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[
            Value("defineTool"),
            Value("experimentalNestedToolPort"),
            Value("ToolError"),
        ],
        AGENT,
    );
    tool_runtime(module);
    link(module, false, &[Type("CodeModeToolOptions")], "./tool.ts");
    bridge(module, &TOOL_HOOKS);
    forward(
        module,
        (
            "codeMode",
            &["Supply shared executor infrastructure to a runtime or a single agent."],
        ),
        Signature::new(
            vec![Parameter::required(
                "options",
                picked(&["executor", "limits", "prelude", "types"]),
            )],
            named("ExperimentalCodeModeProvider"),
        ),
        ("codeModeProvider", vec![]),
    );
}

struct McpOptions;
impl Declaration for McpOptions {
    fn declaration() -> Item {
        Item::Interface {
            exported: true,
            name: "ExperimentalMcpCodeOptions",
            docs: &[],
            generic: vec![],
            bases: vec![
                named("ExperimentalProgramHostOptions"),
                picked(&["executor", "description", "name", "limits", "prelude"]),
            ],
            members: vec![],
        }
    }
}

pub(super) fn mcp(module: &mut Module) {
    core(module);
    link(
        module,
        false,
        &[
            Value("experimentalCreateProgramHost"),
            Value("ToolError"),
            Value("ToolRegistry"),
            Type("ExperimentalProgramHostOptions"),
            Type("ToolCatalog"),
        ],
        TOOLS,
    );
    link(
        module,
        false,
        &[Value("defineTool"), Value("experimentalNestedToolPort")],
        AGENT,
    );
    tool_runtime(module);
    link(module, false, &[Type("CodeModeToolOptions")], "./tool.ts");
    module.item::<McpOptions>();
    let mut capabilities = TOOL_HOOKS.to_vec();
    capabilities.extend(["experimentalCreateProgramHost", "ToolRegistry"]);
    bridge(module, &capabilities);
    forward(
        module,
        (
            "experimentalMcpCodeTools",
            &["A single MCP-facing tool. Each request shares its catalog between registration and execution."],
        ),
        Signature::new(
            vec![Parameter::required("options", named("ExperimentalMcpCodeOptions"))],
            named("ToolCatalog"),
        ),
        ("codeModeMcp", vec![]),
    );
}
