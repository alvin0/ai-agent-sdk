use super::super::{Binding::Value, Module, Parameter, applied, link, named};
use super::forward::{Forward, Slot::Ref, Target::Glue, required};

pub(super) fn settlement(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    Forward::new(
        "waitForSettlement",
        vec![
            Parameter::required("promise", applied("Promise", vec![named("unknown")])),
            required("timeoutMs", "number"),
        ],
        applied("Promise", vec![named("boolean")]),
        Glue("requireRustRuntime", "waitForSettlement"),
        vec![Ref("promise"), Ref("timeoutMs")],
    )
    .emit(module);
}
