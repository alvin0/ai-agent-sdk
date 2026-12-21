use super::super::{Binding::Value, Generic, Module, Type, export_frozen_strings, link, named};
use super::forward::{
    Forward,
    Slot::{Boolean, Ref, Text},
    Target::Glue,
    array, required, union,
};
use crate::render::{Argument, Syntax};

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
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    let target = Glue("requireRustRuntime", "capabilityData");
    let define = |name, params, result, extra: &[&'static str]| {
        let mut slots = vec![Text(name)];
        slots.extend(extra.iter().map(|name| Ref(name)));
        Forward::new(name, params, result, target, slots)
    };
    define(
        "objectValue",
        vec![required("value", "unknown")],
        named("object"),
        &["value"],
    )
    .emit(module);
    let mut own = define(
        "ownData",
        vec![
            required("value", "object"),
            required("key", "string"),
            required("required", "boolean"),
        ],
        named("unknown"),
        &["value", "key", "required"],
    );
    own.defaults = vec![("required", Boolean(true))];
    own.emit(module);
    define(
        "boundedText",
        vec![required("value", "unknown"), required("maxBytes", "number")],
        named("string"),
        &["value", "maxBytes"],
    )
    .emit(module);
    define(
        "arrayData",
        vec![required("value", "unknown"), required("maxItems", "number")],
        array("unknown", true),
        &["value", "maxItems"],
    )
    .emit(module);
    define(
        "optionalAbortSignal",
        vec![required("value", "unknown")],
        union(&["AbortSignal", "undefined"]),
        &["value"],
    )
    .emit(module);
    for (name, optional) in [("capturedMethod", false), ("capturedOptionalMethod", true)] {
        let result = Type::Callback(
            vec![Argument {
                name: "args",
                rest: true,
                optional: false,
                ty: named("Args"),
            }],
            Box::new(named("Result")),
        );
        let result = if optional {
            Type::Union(vec![Type::Syntax(Syntax::Group(Box::new(result))), named("undefined")])
        } else {
            result
        };
        let mut method = define(
            name,
            vec![required("receiver", "object"), required("key", "string")],
            result,
            &["receiver", "key"],
        );
        method.generic = vec![
            Generic {
                name: "Args",
                constraint: Some(array("unknown", true)),
                default: None,
            },
            super::forward::generic("Result", None),
        ];
        method.emit(module);
    }
}
