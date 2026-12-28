use super::super::{Binding::Value, DefaultValue, Module, Parameter, applied, emit_frozen_table, link, named};
use super::constants::{
    DRAIN_BACKGROUND_ATTEMPTS, DRAIN_BACKOFF_MAX_MS, DRAIN_BACKOFF_MIN_MS, DRAIN_BATCHES_PER_STEP, DRAIN_SHED_PRESSURE,
};
use super::forward::{
    Slot::{Ref, Text, Undefined},
    callback, generic, required, union,
};
use super::handle::{BoundClass, Method};

pub(super) fn emit(module: &mut Module) {
    link(
        module,
        false,
        &[Value("backgroundDrain")],
        "../internal/rust-host/leaf.ts",
    );
    emit_frozen_table(
        module,
        "DRAIN_POLICY",
        [
            ("batchesPerStep", DRAIN_BATCHES_PER_STEP.to_string(), false),
            ("backoffMinMs", DRAIN_BACKOFF_MIN_MS.to_string(), false),
            ("backoffMaxMs", DRAIN_BACKOFF_MAX_MS.to_string(), false),
            ("backgroundAttempts", DRAIN_BACKGROUND_ATTEMPTS.to_string(), false),
            ("shedPressure", DRAIN_SHED_PRESSURE.to_string(), false),
        ]
        .into_iter(),
    );
    let now = || Parameter::required("now", callback(vec![], named("number")));
    crate::contracts::primitives::background_drain::emit(module);
    BoundClass {
        name: "DrainBackoff",
        generic: vec![],
        constructor: Some(vec![now()]),
        readonly_param: None,
        constructor_defaults: vec![],
        binding: named("Binding"),
        operation: "backgroundDrain",
        slots: vec![Text("backoff"), Ref("now"), Undefined],
        packet: false,
        interfaces: vec![],
        fields: vec![],
        methods: vec![
            Method::getter("paused", named("boolean")),
            Method::getter("failures", named("number")),
            Method::getter("resumesAt", union(&["number", "undefined"])),
            Method::new("fail", vec![], named("void")),
            Method::new("succeed", vec![], named("void")),
        ],
    }
    .bind_host(module);
    let iterable = || applied("Iterable", vec![named("Key")]);
    let key = || required("key", "Key");
    BoundClass {
        name: "ExporterPacing",
        generic: vec![generic("Key", None)],
        constructor: Some(vec![now()]),
        readonly_param: None,
        constructor_defaults: vec![],
        binding: named("Binding"),
        operation: "backgroundDrain",
        slots: vec![Text("pacing"), Ref("now"), Undefined],
        packet: false,
        interfaces: vec![],
        fields: vec![],
        methods: vec![
            Method::new("failing", vec![key()], named("boolean")),
            Method::new("paused", vec![key()], named("boolean")),
            Method::new(
                "earliestResume",
                vec![
                    Parameter::required("keys", iterable()),
                    Parameter::required("hasWork", callback(vec![("key", named("Key"))], named("boolean"))),
                ],
                union(&["number", "undefined"]),
            ),
            Method::new("tentative", vec![key()], named("boolean")),
            Method::new("down", vec![key()], named("boolean")),
            Method::new("failed", vec![Parameter::required("keys", iterable())], named("void")),
            Method::new("delivered", vec![key()], named("void")),
        ],
    }
    .bind_host(module);
    BoundClass {
        name: "BackgroundDrain",
        generic: vec![generic("Targets", None)],
        constructor: Some(vec![
            Parameter::required("host", applied("BackgroundDrainHost", vec![named("Targets")])),
            now(),
        ]),
        readonly_param: None,
        constructor_defaults: vec![],
        binding: named("Binding"),
        operation: "backgroundDrain",
        slots: vec![Text("drain"), Ref("now"), Ref("host")],
        packet: false,
        interfaces: vec![],
        fields: vec![],
        methods: vec![
            Method::new(
                "request",
                vec![Parameter::defaulted(
                    "request",
                    named("BackgroundDrainRequest"),
                    DefaultValue::EmptyObject,
                )],
                named("void"),
            ),
            Method::new("stop", vec![], named("void")),
        ],
    }
    .bind_host(module);
}
