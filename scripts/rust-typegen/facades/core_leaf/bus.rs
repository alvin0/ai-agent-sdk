use super::super::{
    Binding::{Type as ImportType, Value},
    Module, Parameter, Type, applied, hooks, link, named,
};
use super::forward::{
    Forward,
    Slot::{Ref, Text, Undefined},
    Target::Glue,
    callback, generic, required, union,
};
use crate::render::MemberFormat;

const RUNTIME: &str = "requireObservationRuntime";
const HOST: &str = "../internal/rust-host/observation.ts";

pub(super) fn helpers(module: &mut Module) {
    link(module, false, &[Value("observationTask"), Value(RUNTIME)], HOST);
    link(
        module,
        false,
        &[Value("SDK_VERSION"), Value("deepFreeze")],
        "../primitives/index.ts",
    );
    link(
        module,
        false,
        &[
            Value("createOperationId"),
            Value("safeErrorRecord"),
            ImportType("ObservationBoundary"),
            ImportType("ObservationEvent"),
            ImportType("ObservationResource"),
            ImportType("SafeErrorRecord"),
        ],
        "../observation/index.ts",
    );
    link(
        module,
        false,
        &[
            ImportType("FlushResult"),
            ImportType("ObservationExporterRegistration"),
            ImportType("ObservabilityOptions"),
        ],
        "./types.ts",
    );
    link(module, false, &[ImportType("FlushOutcome")], "./bus-types.ts");
    hooks(
        module,
        "hooks",
        &["observationTask", "deepFreeze", "createOperationId", "safeErrorRecord"],
    );
    let target = Glue(RUNTIME, "busHelpers");
    let define = |name, operation, params, result, first, second| {
        Forward::new(
            name,
            params,
            result,
            target,
            vec![Text(operation), Ref(first), second, Ref("hooks")],
        )
    };
    define(
        "safeFailure",
        "safeFailure",
        vec![required("error", "unknown"), required("message", "string")],
        named("SafeErrorRecord"),
        "error",
        Ref("message"),
    )
    .emit(module);
    define(
        "eventIdOf",
        "eventId",
        vec![required("event", "unknown")],
        named("string"),
        "event",
        Undefined,
    )
    .emit(module);
    define(
        "requiredBoundary",
        "requiredBoundary",
        vec![Parameter::required(
            "registrations",
            super::forward::array("ObservationExporterRegistration", true),
        )],
        named("ObservationBoundary"),
        "registrations",
        Undefined,
    )
    .emit(module);
    let mut clear = super::super::field("clear", callback(vec![], named("void")), false, false, &[]);
    clear.format = MemberFormat::Method;
    let signal_fields = vec![
        super::super::field("signal", named("AbortSignal"), false, false, &[]),
        clear,
    ];
    define(
        "deadlineSignal",
        "deadline",
        vec![
            required("timeoutMs", "number"),
            Parameter::optional("external", named("AbortSignal")),
        ],
        Type::Object(signal_fields),
        "timeoutMs",
        Ref("external"),
    )
    .emit(module);
    let promise = || applied("Promise", vec![named("T")]);
    let mut race = define(
        "raceAbort",
        "race",
        vec![
            Parameter::required("pending", promise()),
            required("signal", "AbortSignal"),
        ],
        promise(),
        "pending",
        Ref("signal"),
    );
    race.generic = vec![generic("T", None)];
    race.emit(module);
    define(
        "isTimeoutAbort",
        "timeout",
        vec![required("signal", "AbortSignal")],
        named("boolean"),
        "signal",
        Undefined,
    )
    .emit(module);
    define(
        "publicFlushResult",
        "publicFlushResult",
        vec![required("outcome", "FlushOutcome")],
        named("FlushResult"),
        "outcome",
        Undefined,
    )
    .emit(module);
    define(
        "sameEnvelope",
        "sameEnvelope",
        vec![
            required("left", "ObservationEvent"),
            required("right", "ObservationEvent"),
        ],
        named("boolean"),
        "left",
        Ref("right"),
    )
    .emit(module);
    define(
        "busResource",
        "resource",
        vec![required("input", "ObservabilityOptions")],
        named("ObservationResource"),
        "input",
        Ref("SDK_VERSION"),
    )
    .emit(module);
}

pub(super) fn delivery(module: &mut Module) {
    link(module, false, &[Value("observationTimestamp"), Value(RUNTIME)], HOST);
    link(module, false, &[Value("deepFreeze")], "../primitives/freeze.ts");
    link(module, false, &[Value("createOperationId")], "../observation/index.ts");
    link(
        module,
        false,
        &[
            Value("deadlineSignal"),
            Value("isTimeoutAbort"),
            Value("raceAbort"),
            Value("safeFailure"),
        ],
        "./bus-helpers.ts",
    );
    crate::contracts::observability::bus_delivery::emit(module);
    hooks(
        module,
        "hooks",
        &[
            "observationTimestamp",
            "deepFreeze",
            "createOperationId",
            "deadlineSignal",
            "isTimeoutAbort",
            "raceAbort",
            "safeFailure",
        ],
    );
    let mut flush = Forward::new(
        "flushBus",
        vec![
            required("resources", "DeliveryResources"),
            Parameter::required("targetIds", applied("ReadonlySet", vec![named("string")])),
            required("timeoutMs", "number"),
            required("control", "FlushControl"),
        ],
        applied("Promise", vec![named("FlushOutcome")]),
        super::forward::Target::RuntimeHooks {
            accessor: RUNTIME,
            family: "busFlush",
            hooks: "hooks",
            runtime_hook: "observationTask",
            missing_sdk_glue: None,
        },
        vec![
            Text("flush"),
            Ref("resources"),
            Ref("targetIds"),
            Ref("timeoutMs"),
            Ref("control"),
        ],
    );
    flush.defaults = vec![("control", super::forward::Slot::EmptyObject)];
    flush.emit(module);
    let registrations = || {
        Parameter::required(
            "registrations",
            super::forward::array("ObservationExporterRegistration", true),
        )
    };
    let pacing = || Parameter::required("pacing", applied("ExporterPacing", vec![named("string")]));
    for (name, name_param, ty, result) in [
        (
            "stepExporterIds",
            "pressured",
            "boolean",
            super::forward::array("string", false),
        ),
        ("pausedResumeAt", "queue", "BusQueue", union(&["number", "undefined"])),
    ] {
        Forward::new(
            name,
            vec![registrations(), pacing(), required(name_param, ty)],
            result,
            Glue(RUNTIME, "busFlush"),
            vec![Text(name), Ref("registrations"), Ref("pacing"), Ref(name_param)],
        )
        .emit(module);
    }
}

pub(super) fn bus(module: &mut Module) {
    for (path, bindings) in [
        (
            "../internal/rust-host/bus-config.ts",
            &["busProcessors", "busOptions", "validateRegistrations"][..],
        ),
        (
            HOST,
            &[
                "observationEffect",
                "observationPolicy",
                "observationTimestamp",
                RUNTIME,
            ],
        ),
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
        ("./privacy.ts", &["sanitizeObservationEvent", "serializedEventBytes"]),
        (
            "./bus-helpers.ts",
            &[
                "busResource",
                "eventIdOf",
                "safeFailure",
                "requiredBoundary",
                "deadlineSignal",
                "raceAbort",
                "publicFlushResult",
                "sameEnvelope",
            ],
        ),
        ("./bus-delivery.ts", &["flushBus", "pausedResumeAt", "stepExporterIds"]),
        (
            "../primitives/background-drain.ts",
            &["BackgroundDrain", "DRAIN_POLICY", "ExporterPacing"],
        ),
        ("../platform/adapter.ts", &["systemMonotonicNow"]),
        ("./bus-queue.ts", &["BusQueue"]),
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
        "observationEffect",
        "observationTimestamp",
        "deepFreeze",
        "createCoreSpan",
        "createObservationRunScope",
        "createOperationId",
        "snapshotObservationSpan",
        "createBusLogger",
        "sanitizeObservationEvent",
        "serializedEventBytes",
        "busResource",
        "eventIdOf",
        "safeFailure",
        "requiredBoundary",
        "deadlineSignal",
        "raceAbort",
        "publicFlushResult",
        "sameEnvelope",
        "flushBus",
        "pausedResumeAt",
        "stepExporterIds",
        "BackgroundDrain",
        "DRAIN_POLICY",
        "ExporterPacing",
        "BusQueue",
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
