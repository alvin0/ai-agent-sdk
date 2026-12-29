use super::super::{Binding::Value, Module, Parameter, Type, applied, link, named};
use super::forward::{
    Forward,
    Slot::{Ref, Text},
    Target::Call,
    required,
};
use crate::render::literal;

pub(super) fn context(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("runScope"),
            Value("checkedId"),
            Value("header"),
            Value("copyCorrelation"),
        ],
        "./context-host.ts",
    );
    link(
        module,
        false,
        &[Value("systemMonotonicNow"), Value("systemRandomHex")],
        "../platform/adapter.ts",
    );
    crate::contracts::observation::context::emit(module);
    Forward::new(
        "createObservationRunScope",
        vec![],
        named("ObservationRunScope"),
        Call("runScope"),
        vec![Ref("systemMonotonicNow")],
    )
    .emit(module);
    for (name, ty, width) in [
        ("createTraceId", "TraceId", 16),
        ("createSpanId", "SpanId", 8),
        ("createOperationId", "string", 16),
    ] {
        module.line(&format!(
            "export function {name}(): {ty} {{ return systemRandomHex({width}) as {ty} }}"
        ));
    }
    for (name, action, ty) in [("isTraceId", "traceId", "TraceId"), ("isSpanId", "spanId", "SpanId")] {
        let mut check = Forward::new(
            name,
            vec![required("value", "unknown")],
            named(ty),
            Call("checkedId"),
            vec![Text(action), Ref("value")],
        );
        check.predicate = Some("value");
        check.emit(module);
    }
    let context = applied(
        "Pick",
        vec![
            named("CorrelationContext"),
            Type::Union(vec![literal("traceId"), literal("spanId")]),
        ],
    );
    Forward::new(
        "traceparent",
        vec![Parameter::required("context", context)],
        named("string"),
        Call("header"),
        vec![Ref("context")],
    )
    .emit(module);
    Forward::new(
        "freezeCorrelation",
        vec![required("context", "CorrelationContext")],
        named("CorrelationContext"),
        Call("copyCorrelation"),
        vec![Ref("context")],
    )
    .emit(module);
}
