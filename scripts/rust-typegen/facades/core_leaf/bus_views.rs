use super::super::Parameter;
use super::super::{
    Binding::{Type as ImportType, Value},
    Module, field, hooks, link, named,
};
use super::forward::{
    Forward,
    Slot::{Ref, Text},
    Target::Glue,
    array, callback, required, union,
};
use crate::render::MemberFormat;

const RUNTIME: &str = "requireObservationRuntime";
const HOST: &str = "../internal/rust-host/observation.ts";

struct LoggerTarget;
impl crate::render::Declaration for LoggerTarget {
    fn declaration() -> crate::render::Item {
        let mut emit = field(
            "emit",
            callback(vec![("event", named("ObservationEvent"))], named("void")),
            false,
            false,
            &[],
        );
        emit.format = MemberFormat::Method;
        crate::render::Item::Interface {
            exported: false,
            name: "LoggerTarget",
            docs: &[],
            generic: vec![],
            bases: vec![],
            members: vec![
                field("minimumLevel", named("LogLevel"), true, false, &[]),
                field("resource", named("ObservationResource"), true, false, &[]),
                emit,
            ],
        }
    }
}

pub(super) fn logger(module: &mut Module) {
    link(module, false, &[Value("observationTimestamp"), Value(RUNTIME)], HOST);
    link(module, false, &[Value("deepFreeze")], "../primitives/index.ts");
    link(
        module,
        false,
        &[
            Value("createCoreSpan"),
            Value("createObservationRunScope"),
            Value("createOperationId"),
            ImportType("ObservationEvent"),
            ImportType("ObservationResource"),
        ],
        "../observation/index.ts",
    );
    link(
        module,
        false,
        &[
            ImportType("LoggerContext"),
            ImportType("LogLevel"),
            ImportType("SdkLogger"),
        ],
        "./types.ts",
    );
    module.item::<LoggerTarget>();
    hooks(
        module,
        "hooks",
        &[
            "observationTimestamp",
            "deepFreeze",
            "createCoreSpan",
            "createOperationId",
            "createObservationRunScope",
        ],
    );
    Forward::new(
        "createBusLogger",
        vec![
            required("target", "LoggerTarget"),
            Parameter::optional("context", named("LoggerContext")),
        ],
        named("SdkLogger"),
        Glue(RUNTIME, "newBusLogger"),
        vec![Ref("target"), Ref("context"), Ref("hooks")],
    )
    .emit(module);
}

pub(super) fn projections(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[ImportType("ObservationEvent")],
        "../observation/index.ts",
    );
    link(
        module,
        false,
        &[
            ImportType("LogProjection"),
            ImportType("MetricProjection"),
            ImportType("TraceProjection"),
        ],
        "./types.ts",
    );
    for (name, operation, result) in [
        (
            "projectTrace",
            "projectTraceHost",
            union(&["TraceProjection", "undefined"]),
        ),
        ("projectLog", "projectLogHost", union(&["LogProjection", "undefined"])),
        ("projectMetrics", "projectMetricsHost", array("MetricProjection", true)),
    ] {
        Forward::new(
            name,
            vec![required("event", "ObservationEvent")],
            result,
            Glue("requireRustRuntime", "observationProjection"),
            vec![Text(operation), Ref("event")],
        )
        .emit(module);
    }
}
