use super::super::{
    Binding::Value, Body, Function, Module, Parameter, Signature, constants_shape, export_frozen_strings, link, named,
};
use constants_shape::Value as Constant;

#[allow(dead_code)]
#[path = "../../../../rust/core/src/agent_mode/control_names.rs"]
mod control_names;
#[path = "../../../../rust/core/src/accounting/operation_kinds.rs"]
mod operation_kinds;
#[path = "../../../../rust/core/src/tool/limits.rs"]
mod tool_limits;

pub(super) fn accounting(module: &mut Module) {
    let kinds = operation_kinds::OPERATION_KINDS
        .into_iter()
        .map(Constant::Text)
        .collect();
    constants_shape::emit(
        module,
        true,
        "OPERATION_KINDS",
        None,
        Constant::Array(kinds).narrow().freeze(),
    );
}

pub(super) fn control_text(module: &mut Module) {
    module.module_docs(&["Reserved host protocol token; never part of an application answer."]);
    constants_shape::emit(
        module,
        true,
        "UNCHANGED_ANSWER_MARKER",
        None,
        Constant::Text(control_names::UNCHANGED_ANSWER_MARKER),
    );
}

pub(super) fn control_tools(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    export_frozen_strings(
        module,
        "AGENT_CONTROL_TOOLS",
        &[
            ("complete", control_names::COMPLETE, ""),
            ("requestUserInput", control_names::REQUEST_USER_INPUT, ""),
        ],
    );
    for (name, operation) in [("isTopLevelControl", "topLevel"), ("isModeControl", "mode")] {
        Function {
            name,
            comments: &[],
            overloads: vec![],
            signature: Signature::new(vec![Parameter::required("name", named("string"))], named("boolean")),
            body: Body::CoreGlue {
                family: "agentControlName",
                operation,
                extra: &[],
                wrap: None,
            },
        }
        .emit(module);
    }
}

pub(super) fn tool_config(module: &mut Module) {
    super::super::emit_frozen_table(
        module,
        "TOOL_DEFINITION_LIMITS",
        tool_limits::DEFINITION_LIMITS
            .into_iter()
            .map(|(field, value)| (field, value, true)),
    );
    let codes = [
        tool_limits::DUPLICATE_TOOL,
        tool_limits::INVALID_TOOL,
        tool_limits::UNKNOWN_TOOL_FILTER,
    ];
    export_frozen_strings(module, "TOOL_REGISTRY_ERROR_CODES", &codes.map(|code| (code, code, "")));
}
