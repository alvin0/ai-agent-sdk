use super::super::{Binding::Value, Module, Parameter, Type, applied, link, named};
use super::forward::{
    Forward,
    Slot::{Ref, Text},
    Target::Glue,
    required,
};
use crate::render::literal;

pub(super) fn context(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Value("systemMonotonicNow"), Value("systemRandomHex")],
        "../platform/adapter.ts",
    );
    crate::contracts::observation::context::emit(module);
    let target = Glue("requireRustRuntime", "observationContext");
    Forward::new(
        "createObservationRunScope",
        vec![],
        named("ObservationRunScope"),
        target,
        vec![Text("scope"), Ref("systemMonotonicNow")],
    )
    .emit(module);
    for (name, ty, width) in [
        ("createTraceId", "TraceId", 16),
        ("createSpanId", "SpanId", 8),
        ("createOperationId", "string", 16),
    ] {
        module.line(&format!("export function {name}(): {ty} {{ return systemRandomHex({width}) as {ty} }}"));
    }
    for (name, action, ty) in [("isTraceId", "traceId", "TraceId"), ("isSpanId", "spanId", "SpanId")] {
        let mut check = Forward::new(
            name,
            vec![required("value", "unknown")],
            named(ty),
            target,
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
        target,
        vec![Text("traceparent"), Ref("context")],
    )
    .emit(module);
    Forward::new(
        "freezeCorrelation",
        vec![required("context", "CorrelationContext")],
        named("CorrelationContext"),
        target,
        vec![Text("freezeCorrelation"), Ref("context")],
    )
    .emit(module);
}
