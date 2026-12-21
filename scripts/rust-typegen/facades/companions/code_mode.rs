use crate::companions::code_mode;
use crate::facades::{
    Binding::{Type, Value},
    Module, Parameter, Signature, link, named,
};
use crate::render::{Type as TsType, literal};

use super::forward::{Initializer, Operation, ResultView};

#[path = "../../../../rust/core/src/code_mode/default_limits.rs"]
mod default_limits;

pub(super) fn types(module: &mut Module) {
    link(
        module,
        false,
        &[
            Type("ExperimentalNestedCallOptions"),
            Type("ExperimentalNestedLoadResult"),
            Type("ExperimentalNestedToolDescriptor"),
            Type("ExperimentalNestedToolResult"),
        ],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    link(module, false, &[Type("JsonValue")], "@alvin0/ai-agent-sdk-core/tools");
    code_mode::types::emit_0(module);
    super::projection::frozen_numeric_table(
        module,
        "DEFAULT_CODE_MODE_LIMITS",
        "CodeModeLimits",
        &default_limits::DEFAULT_LIMITS,
    );
    code_mode::types::emit_1(module);
}

pub(super) fn normalize(module: &mut Module) {
    link(module, false, &[Value("callCodeMode")], "./runtime.ts");
    Operation {
        entry: "callCodeMode",
        operation: "normalize",
        name: "normalizeCode",
        comments: &[
            "Produce a function body for an executor to evaluate inside its guest. Only",
            "the guest's Function constructors parse source or instantiate model code.",
        ],
        signature: Signature::new(
            vec![
                Parameter::required("source", named("string")),
                Parameter::required("mode", TsType::Union(vec![literal("async"), literal("sync")])),
            ],
            named("string"),
        ),
        view: ResultView::Plain,
    }
    .emit_with_default(module, Some(Initializer::Text("async")));
}

pub(super) fn runtime(module: &mut Module) {
    use super::runtime::{SymbolBinding, async_value, json_call};
    use crate::facades::applied;
    use crate::render::{Argument, Declaration, Generic, Item, Member, MemberFormat};

    fn callback(result: &'static str) -> TsType {
        TsType::Callback(vec![], Box::new(applied("Promise", vec![named(result)])))
    }

    struct Runtime;
    impl Declaration for Runtime {
        fn declaration() -> Item {
            let arg = |name, ty| Argument {
                rest: false,
                name,
                optional: false,
                ty,
            };
            let method = |name, args, result| Member {
                name,
                optional: false,
                format: MemberFormat::Method,
                ty: TsType::Callback(args, Box::new(result)),
                docs: &[],
            };
            Item::Interface {
                exported: false,
                name: "Runtime",
                docs: &[],
                generic: vec![],
                bases: vec![],
                members: vec![
                    method(
                        "codeModeCall",
                        vec![arg("operation", named("string")), arg("args", named("string"))],
                        named("string"),
                    ),
                    method(
                        "codeModeRun",
                        vec![arg("input", named("unknown")), arg("handler", callback("unknown"))],
                        applied("Promise", vec![named("unknown")]),
                    ),
                ],
            }
        }
    }
    link(module, false, &[Value("ToolError")], "@alvin0/ai-agent-sdk-core/tools");
    module.item::<Runtime>();
    SymbolBinding {
        accessor: "runtime",
        owner: "ToolError",
        symbol: "@alvin0/ai-agent-sdk/companion-bridge",
        ty: "Runtime",
        missing: "@alvin0/ai-agent-sdk-code-mode requires a Rust runtime",
        required_method: None,
        reflect: true,
        exported: false,
    }
    .emit(module);
    json_call(module, "callCodeMode", "runtime", "codeModeCall", false);
    async_value(
        module,
        "runCodeMode",
        "runtime",
        "codeModeRun",
        Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("input", named("unknown")),
                Parameter::required("handler", callback("unknown")),
            ],
            result: applied("Promise", vec![named("T")]),
        },
    );
}

pub(super) fn render_types(module: &mut Module) {
    use super::options::NumericOptionCall;
    use crate::facades::{DefaultValue, applied, field};
    use crate::render::{Declaration, Item};

    struct RenderOptions;
    impl Declaration for RenderOptions {
        fn declaration() -> Item {
            Item::Alias {
                exported: false,
                name: "RenderOptions",
                docs: &[],
                generic: vec![],
                ty: TsType::Intersection(vec![
                    applied("Pick", vec![named("CodeModeExecutor"), literal("callStyle")]),
                    TsType::Object(vec![field("maxBytes", named("number"), true, true, &[])]),
                ]),
            }
        }
    }
    link(
        module,
        false,
        &[Type("ExperimentalNestedToolDescriptor")],
        "@alvin0/ai-agent-sdk-core/agent",
    );
    link(module, false, &[Type("CodeModeExecutor")], "./types.ts");
    link(module, false, &[Value("callCodeMode")], "./runtime.ts");
    module.item::<RenderOptions>();
    NumericOptionCall {
        name: "renderCodeModeTypes",
        entry: "callCodeMode",
        operation: "render",
        value: "descriptors",
        options: "options",
        property: "maxBytes",
        range_error: "maxBytes must be a nonnegative safe integer",
        signature: Signature::new(
            vec![
                Parameter::required(
                    "descriptors",
                    TsType::Array(Box::new(named("ExperimentalNestedToolDescriptor")), true),
                ),
                Parameter::defaulted("options", named("RenderOptions"), DefaultValue::EmptyObject),
            ],
            named("string"),
        ),
        comments: &["Render whole TypeScript declarations within a UTF-8 byte budget (default 24 KiB)."],
    }
    .emit(module);
}
