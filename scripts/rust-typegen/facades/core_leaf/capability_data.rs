use super::super::{Binding::Value, Module, export_frozen_strings, link, named};
use super::forward::{
    Forward,
    Slot::{Boolean, Ref},
    Target::Call,
    required,
};

#[path = "../../../../rust/core/src/leaf/capability_constants.rs"]
mod constants;

pub(super) fn config(module: &mut Module) {
    module.line("export const COMPOSITION_LIMITS = Object.freeze({");
    for &(name, limit) in constants::COMPOSITION_LIMITS {
        module.line(&format!("  {name}: {limit},"));
    }
    module.line("})");
    export_frozen_strings(
        module,
        "MODEL_BINDING_ERROR_CODES",
        &[
            (
                "INVALID",
                constants::MODEL_TARGET_INVALID,
                "The model target is invalid.",
            ),
            (
                "UNKNOWN_ROUTE",
                constants::MODEL_ROUTE_UNAVAILABLE,
                "The requested route is unavailable.",
            ),
            (
                "MISSING_DEFAULT",
                constants::MODEL_DEFAULT_MISSING,
                "A default model is required.",
            ),
            (
                "AMBIGUOUS_DEFAULT",
                constants::MODEL_DEFAULT_AMBIGUOUS,
                "More than one default matches.",
            ),
        ],
    );
}

pub(super) fn data(module: &mut Module) {
    let methods = [
        Value("objectValue"),
        Value("boundedText"),
        Value("arrayData"),
        Value("optionalAbortSignal"),
        Value("capturedMethod"),
        Value("capturedOptionalMethod"),
    ];
    link(module, true, &methods, "./data-host.ts");
    link(module, false, &[Value("ownField")], "./data-host.ts");
    let mut own = Forward::new(
        "ownData",
        vec![
            required("value", "object"),
            required("key", "string"),
            required("required", "boolean"),
        ],
        named("unknown"),
        Call("ownField"),
        vec![Ref("value"), Ref("key"), Ref("required")],
    );
    own.defaults = vec![("required", Boolean(true))];
    own.emit(module);
}
