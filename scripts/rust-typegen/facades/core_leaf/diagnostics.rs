use super::super::{Binding::Value, Module, Parameter, Type, link, named};
use super::forward::{
    Forward,
    Slot::{Ref, Text, Undefined},
    Target::{Call, Glue},
    required, union,
};
use crate::render::literal;

const RUNTIME: &str = "../internal/rust-runtime/index.ts";
const TARGET: super::forward::Target = Glue("requireRustRuntime", "diagnosticError");

pub(super) fn code(module: &mut Module) {
    link(
        module,
        false,
        &[Value("errorPolicy")],
        "../internal/rust-host/errors.ts",
    );
    link(module, false, &[Value("requireRustRuntime")], RUNTIME);
    let mut diagnostic = Forward::new(
        "diagnosticErrorCode",
        vec![required("value", "unknown")],
        union(&["string", "undefined"]),
        Call("errorPolicy"),
        vec![Text("diagnosticCode"), Ref("value")],
    );
    diagnostic.nullish = Some(Undefined);
    diagnostic.emit(module);
    let key_type = Type::Union(vec![literal("code"), literal("cause")]);
    Forward::new(
        "ownErrorField",
        vec![required("value", "object"), Parameter::required("key", key_type)],
        named("unknown"),
        TARGET,
        vec![Text("own"), Ref("value"), Ref("key")],
    )
    .emit(module);
}

pub(super) fn thrown_value(module: &mut Module) {
    link(module, false, &[Value("requireRustRuntime")], RUNTIME);
    link(module, false, &[Value("diagnosticErrorCode")], "./diagnostic-code.ts");
    Forward::new(
        "messageOf",
        vec![required("error", "unknown")],
        named("string"),
        TARGET,
        vec![Text("message"), Ref("error")],
    )
    .emit(module);
    Forward::new(
        "errorCodeOf",
        vec![required("error", "unknown")],
        union(&["string", "undefined"]),
        TARGET,
        vec![Text("code"), Ref("error"), Ref("diagnosticErrorCode")],
    )
    .emit(module);
}
