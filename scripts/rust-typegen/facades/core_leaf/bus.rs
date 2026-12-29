use super::super::{
    Binding::{Type as ImportType, Value},
    Module, link, named,
};
use super::forward::{Forward, Slot::Ref, required};

const RUNTIME: &str = "requireObservationRuntime";
const HOST: &str = "../internal/rust-host/observation.ts";

pub(super) fn helpers(module: &mut Module) {
    link(module, true, &[], "./helpers-host.ts");
}

pub(super) fn bus(module: &mut Module) {
    for (path, bindings) in [
        (
            "../internal/rust-host/bus-config.ts",
            &["busProcessors", "busOptions", "validateRegistrations"][..],
        ),
        (HOST, &["bindBus", "observationPolicy", "observationTimestamp", RUNTIME]),
        ("../primitives/index.ts", &["deepFreeze"]),
        (
            "../observation/index.ts",
            &[
                "createCoreSpan",
                "createObservationRunScope",
                "createOperationId",
                "snapshotObservationSpan",
            ],
        ),
        ("./logger.ts", &["createBusLogger"]),
        (
            "./privacy.ts",
            &[
                "sanitizeObservationEvent",
                "serializedEventBytes",
                "usesDefaultEventSerializer",
            ],
        ),
        (
            "./bus-helpers.ts",
            &[
                "busResource",
                "eventIdOf",
                "safeFailure",
                "requiredBoundary",
                "deadlineSignal",
                "isTimeoutAbort",
                "raceAbort",
                "publicFlushResult",
                "sameEnvelope",
            ],
        ),
        ("../platform/adapter.ts", &["systemMonotonicNow"]),
    ] {
        let imports = bindings.iter().map(|name| Value(name)).collect::<Vec<_>>();
        link(module, false, &imports, path);
    }
    link(
        module,
        false,
        &[ImportType("Observability"), ImportType("ObservabilityOptions")],
        "./types.ts",
    );
    use super::super::{
        Hook::{Alias, Value as HookValue},
        emit_hooks,
    };
    let mut bindings = [
        "busProcessors",
        "busOptions",
        "validateRegistrations",
        "observationPolicy",
        "bindBus",
        "observationTimestamp",
        "deepFreeze",
        "createCoreSpan",
        "createObservationRunScope",
        "createOperationId",
        "snapshotObservationSpan",
        "createBusLogger",
        "sanitizeObservationEvent",
        "serializedEventBytes",
        "usesDefaultEventSerializer",
        "busResource",
        "eventIdOf",
        "safeFailure",
        "requiredBoundary",
        "deadlineSignal",
        "isTimeoutAbort",
        "raceAbort",
        "publicFlushResult",
        "sameEnvelope",
    ]
    .into_iter()
    .map(HookValue)
    .collect::<Vec<_>>();
    bindings.push(Alias("now", "systemMonotonicNow"));
    emit_hooks(module, "hooks", &bindings);
    let mut bus = Forward::new(
        "createObservability",
        vec![required("options", "ObservabilityOptions")],
        named("Observability"),
        super::forward::Target::RuntimeHooks {
            accessor: RUNTIME,
            family: "observationBus",
            hooks: "hooks",
            runtime_hook: "observationTask",
            missing_sdk_glue: Some("@alvin0/ai-agent-sdk-core requires a Rust runtime with observation bus glue"),
        },
        vec![Ref("options")],
    );
    bus.defaults = vec![("options", super::forward::Slot::EmptyObject)];
    bus.comments = &["Create one Universal observation bus and validate its durability claims."];
    bus.emit(module);
}
