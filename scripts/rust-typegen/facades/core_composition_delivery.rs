use super::*;

pub(in crate::facades) fn emit_composition_delivery_accounting_data(module: &mut Module) {
    link(module, true, &[], "../../agent/accounting/delivery/accounting-data.ts");
}

pub(in crate::facades) fn emit_composition_delivery_attempt(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("ObservationBoundary")],
        "../../observation/index.ts",
    );
    link(module, false, &[Ty("RuntimeResources")], "../../platform/resources.ts");
    link(
        module,
        false,
        &[Ty("ObservationDeliveryBatch")],
        "../exporter/delivery-types.ts",
    );
    link(
        module,
        false,
        &[Ty("RuntimeObservationExporterRegistration")],
        "../exporter/types.ts",
    );
    link(
        module,
        false,
        &[Val("bindAttempt")],
        "../../internal/rust-host/composition-delivery.ts",
    );
    declare_interface(
        module,
        true,
        "DeliveryAttemptReport",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "status",
                Type::Union(vec![
                    crate::render::literal("complete"),
                    crate::render::literal("partial"),
                    crate::render::literal("failed"),
                    crate::render::literal("timed-out"),
                    crate::render::literal("aborted"),
                    crate::render::literal("closed"),
                    crate::render::literal("deferred"),
                ]),
                true,
                false,
                &[],
            ),
            field("complete", named("boolean"), true, false, &[]),
            field("boundary", named("ObservationBoundary"), true, false, &[]),
            field(
                "acceptedEventIds",
                Type::Array(Box::new(named("string")), true),
                true,
                false,
                &[],
            ),
            field(
                "acceptedRunIds",
                Type::Array(Box::new(named("string")), true),
                true,
                false,
                &[],
            ),
            field(
                "error",
                Type::Object(vec![
                    field("code", named("string"), true, false, &[]),
                    field(
                        "stage",
                        Type::Union(vec![crate::render::literal("export"), crate::render::literal("ack")]),
                        true,
                        false,
                        &[],
                    ),
                    field("message", named("string"), true, false, &[]),
                ]),
                true,
                true,
                &[],
            ),
        ],
    );
    {
        use core_composition_shapes::{Class, Initializer, Method, MethodCall};
        Class {
            name: "DeliveryAttempt",
            exported: true,
            parent: None,
            contract: None,
            comments: &["One exporter/batch checkpoint. Retries retain the original batch."],
            fields: vec![],
            signature: Signature::new(
                vec![
                    Parameter::required("batch", named("ObservationDeliveryBatch")),
                    Parameter::required("registration", named("RuntimeObservationExporterRegistration")),
                    Parameter::required("resources", named("RuntimeResources")),
                ],
                named("void"),
            ),
            parameter_properties: &[],
            load: None,
            initializer: Initializer::Bind {
                field: "host",
                ty: applied("ReturnType", vec![Type::Query("bindAttempt")]),
                call: Call::Forward("bindAttempt"),
            },
            methods: vec![
                Method {
                    name: "send",
                    signature: Signature::new(
                        vec![
                            Parameter::required("deadlineAt", named("number")),
                            Parameter::optional("caller", named("AbortSignal")),
                        ],
                        applied("Promise", vec![named("DeliveryAttemptReport")]),
                    ),
                    call: MethodCall::Forward {
                        field: "host",
                        method: "send",
                    },
                    comments: &[],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "current",
                    signature: Signature::new(vec![], named("DeliveryAttemptReport")),
                    call: MethodCall::Forward {
                        field: "host",
                        method: "current",
                    },
                    comments: &[],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "seal",
                    signature: Signature::new(vec![], named("void")),
                    call: MethodCall::Forward {
                        field: "host",
                        method: "seal",
                    },
                    comments: &[],
                    getter: false,
                    returns: false,
                },
            ],
        }
        .emit(module);
    }
}

pub(in crate::facades) fn emit_composition_delivery_checkpoint(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("ObservationBoundary")],
        "../../observation/index.ts",
    );
    link(module, false, &[Ty("RuntimeResources")], "../../platform/resources.ts");
    link(
        module,
        false,
        &[Val("bindCheckpoint")],
        "../../internal/rust-host/composition-delivery.ts",
    );
    link(
        module,
        false,
        &[Ty("ObservationDeliveryBatch")],
        "../exporter/delivery-types.ts",
    );
    link(
        module,
        false,
        &[Ty("RuntimeObservationExporterRegistration")],
        "../exporter/types.ts",
    );
    link(module, false, &[Ty("DeliveryAttemptReport")], "./attempt.ts");
    declare_interface(
        module,
        true,
        "ExporterCheckpointReport",
        &[],
        vec![],
        vec![],
        vec![
            field("exporterIndex", named("number"), true, false, &[]),
            field(
                "requirement",
                Type::Union(vec![
                    crate::render::literal("required"),
                    crate::render::literal("best-effort"),
                ]),
                true,
                false,
                &[],
            ),
            field("selectedBoundary", named("ObservationBoundary"), true, false, &[]),
            field("delivery", named("DeliveryAttemptReport"), true, false, &[]),
        ],
    );
    declare_interface(
        module,
        true,
        "BatchCheckpointReport",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "status",
                Type::Union(vec![
                    crate::render::literal("complete"),
                    crate::render::literal("required-complete"),
                    crate::render::literal("incomplete"),
                    crate::render::literal("closed"),
                ]),
                true,
                false,
                &[],
            ),
            field("requiredComplete", named("boolean"), true, false, &[]),
            field("complete", named("boolean"), true, false, &[]),
            field("reachedBoundary", named("ObservationBoundary"), true, false, &[]),
            field(
                "exporters",
                Type::Array(Box::new(named("ExporterCheckpointReport")), true),
                true,
                false,
                &[],
            ),
        ],
    );
    {
        use core_composition_shapes::{Class, Initializer, Method, MethodCall};
        Class {
            name: "DeliveryCheckpoint",
            exported: true,
            parent: None,
            contract: None,
            comments: &[],
            fields: vec![],
            signature: Signature::new(
                vec![
                    Parameter::required("batch", named("ObservationDeliveryBatch")),
                    Parameter::required(
                        "registrations",
                        Type::Array(Box::new(named("RuntimeObservationExporterRegistration")), true),
                    ),
                    Parameter::required("resources", named("RuntimeResources")),
                ],
                named("void"),
            ),
            parameter_properties: &[],
            load: None,
            initializer: Initializer::Bind {
                field: "host",
                ty: applied(
                    "Pick",
                    vec![
                        named("DeliveryCheckpoint"),
                        Type::Union(vec![crate::render::literal("seal"), crate::render::literal("run")]),
                    ],
                ),
                call: Call::Forward("bindCheckpoint"),
            },
            methods: vec![
                Method {
                    name: "run",
                    signature: Signature::new(
                        vec![
                            Parameter::required("deadlineAt", named("number")),
                            Parameter::optional("caller", named("AbortSignal")),
                            Parameter::optional(
                                "defer",
                                Type::Callback(
                                    vec![crate::render::Argument {
                                        name: "exporterIndex",
                                        ty: named("number"),
                                        rest: false,
                                        optional: false,
                                    }],
                                    Box::new(named("boolean")),
                                ),
                            ),
                        ],
                        applied("Promise", vec![named("BatchCheckpointReport")]),
                    ),
                    call: MethodCall::Forward {
                        field: "host",
                        method: "run",
                    },
                    comments: &[],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "seal",
                    signature: Signature::new(vec![], named("void")),
                    call: MethodCall::Forward {
                        field: "host",
                        method: "seal",
                    },
                    comments: &[],
                    getter: false,
                    returns: false,
                },
            ],
        }
        .emit(module);
    }
}

pub(in crate::facades) fn emit_composition_delivery_config(module: &mut Module) {
    link(module, true, &[], "../../agent/accounting/delivery/config.ts");
}

pub(in crate::facades) fn emit_composition_delivery_data(module: &mut Module) {
    link(module, true, &[], "../../agent/accounting/delivery/data.ts");
}

pub(in crate::facades) fn emit_composition_delivery_resource(module: &mut Module) {
    link(module, false, &[Ty("JsonValue")], "../../primitives/index.ts");
    link(
        module,
        false,
        &[Ty("ObservationResource")],
        "../../observation/index.ts",
    );
    link(module, false, &[Ty("RuntimePlatform")], "../../platform/adapter.ts");
    link(
        module,
        false,
        &[Val("makeResource")],
        "../../internal/rust-host/composition-delivery.ts",
    );
    declare_interface(
        module,
        true,
        "RuntimeObservationResource",
        &[],
        vec![],
        vec![named("ObservationResource")],
        vec![
            field("runtimeId", named("string"), true, false, &[]),
            field("environment", named("string"), true, true, &[]),
            field(
                "attributes",
                applied(
                    "Readonly",
                    vec![applied("Record", vec![named("string"), named("JsonValue")])],
                ),
                true,
                true,
                &[],
            ),
        ],
    );
    core_composition_shapes::weak_brand(
        module,
        "isRuntimeResource",
        "RuntimeObservationResource",
        "createRuntimeResource",
        Signature::new(
            vec![
                Parameter::required("input", named("unknown")),
                Parameter::required("platform", named("RuntimePlatform")),
            ],
            named("RuntimeObservationResource"),
        ),
        "makeResource",
    );
}

pub(in crate::facades) fn emit_composition_delivery_terminal(module: &mut Module) {
    link(module, true, &[], "../../agent/accounting/delivery/terminal.ts");
}

pub(in crate::facades) fn emit_composition_diagnostics_config(module: &mut Module) {
    core_composition_shapes::frozen_number_defaults(
        module,
        "DIAGNOSTIC_LIMITS",
        core_composition_constants::DIAGNOSTIC_LIMITS
            .into_iter()
            .map(|(key, value)| (key, value, matches!(key, "bytes" | "maxBytes"))),
    );
}

pub(in crate::facades) fn emit_composition_diagnostics_ring(module: &mut Module) {
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Ty("ObservationEvent")], "../../observation/index.ts");
    link(
        module,
        false,
        &[Val("serializedEventBytes")],
        "../../observation/privacy.ts",
    );
    link(
        module,
        false,
        &[Val("isPreparedEvent"), Val("reusablePreparedEventBytes")],
        "../delivery/event.ts",
    );
    link(
        module,
        false,
        &[Val("count"), Val("DeliveryDataError")],
        "../delivery/data.ts",
    );
    link(module, false, &[Val("DIAGNOSTIC_LIMITS")], "./config.ts");
    declare_interface(
        module,
        true,
        "DiagnosticRingOptions",
        &[],
        vec![],
        vec![],
        vec![
            field("maxEvents", named("number"), true, true, &[]),
            field("maxBytes", named("number"), true, true, &[]),
        ],
    );
    declare_interface(
        module,
        true,
        "DiagnosticRingSnapshot",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "events",
                Type::Array(Box::new(named("ObservationEvent")), true),
                true,
                false,
                &[],
            ),
            field("retainedEvents", named("number"), true, false, &[]),
            field("retainedBytes", named("number"), true, false, &[]),
            field("evictedEvents", named("number"), true, false, &[]),
            field("evictedBytes", named("number"), true, false, &[]),
        ],
    );
    declare_interface(
        module,
        true,
        "DiagnosticRing",
        &[],
        vec![],
        vec![],
        vec![
            crate::render::Member {
                name: "record",
                ty: Type::Callback(
                    vec![crate::render::Argument {
                        name: "event",
                        ty: named("ObservationEvent"),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(named("boolean")),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "seal",
                ty: Type::Callback(vec![], Box::new(named("void"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "snapshot",
                ty: Type::Callback(vec![], Box::new(named("DiagnosticRingSnapshot"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
        ],
    );
    {
        use core_composition_shapes::{Class, Initializer};
        Class {
            name: "DiagnosticRing",
            exported: true,
            parent: None,
            contract: None,
            comments: &[],
            fields: vec![],
            signature: Signature::new(
                vec![Parameter::defaulted(
                    "options",
                    named("DiagnosticRingOptions"),
                    DefaultValue::EmptyObject,
                )],
                named("void"),
            ),
            parameter_properties: &[],
            load: Some("requireCompositionRuntime"),
            initializer: Initializer::Receiver(Call::Glue {
                loader: "runtime",
                loaded: true,
                family: "compositionDiagnosticRing",
                operation: None,
                nested: false,
                hooks: Some(core_composition_shapes::Hooks::Inline(&[
                    core_composition_shapes::HostHook::Property(
                        "DiagnosticRingBudget",
                        "runtime",
                        "DiagnosticRingBudget",
                    ),
                    core_composition_shapes::HostHook::Link(Hook::Value("serializedEventBytes")),
                    core_composition_shapes::HostHook::Link(Hook::Value("isPreparedEvent")),
                    core_composition_shapes::HostHook::Link(Hook::Value("reusablePreparedEventBytes")),
                    core_composition_shapes::HostHook::Link(Hook::Value("count")),
                    core_composition_shapes::HostHook::Link(Hook::Value("DeliveryDataError")),
                    core_composition_shapes::HostHook::Link(Hook::Value("DIAGNOSTIC_LIMITS")),
                ])),
            }),
            methods: vec![],
        }
        .emit(module);
    }
}

pub(in crate::facades) fn emit_composition_exporter_config(module: &mut Module) {
    link(
        module,
        true,
        &[Val("EXPORTER_BOUNDARIES")],
        "../../observation/boundaries.ts",
    );
}

pub(in crate::facades) fn emit_composition_exporter_delivery_types(module: &mut Module) {
    link(module, true, &[], "../../agent/accounting/delivery-types.ts");
}

pub(in crate::facades) fn emit_composition_exporter_lifecycle(module: &mut Module) {
    link(
        module,
        false,
        &[Val("compositionTask"), Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Ty("RuntimeResources")], "../../platform/resources.ts");
    link(
        module,
        false,
        &[Val("AgentRuntimeConstructionError"), Ty("RuntimeComponentCloseReport")],
        "../common/errors.ts",
    );
    link(
        module,
        false,
        &[Val("atDeadline"), Val("BoundaryFailure")],
        "../lifecycle/bounded.ts",
    );
    link(
        module,
        false,
        &[Ty("RuntimeObservationExporterRegistration")],
        "./types.ts",
    );
    declare_interface(
        module,
        false,
        "ExportersHost",
        &[],
        vec![],
        vec![],
        vec![
            crate::render::Member {
                name: "ready",
                ty: Type::Callback(
                    vec![
                        crate::render::Argument {
                            name: "deadlineAt",
                            ty: named("number"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "caller",
                            ty: named("AbortSignal"),
                            rest: false,
                            optional: true,
                        },
                    ],
                    Box::new(applied("Promise", vec![named("void")])),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "close",
                ty: Type::Callback(
                    vec![crate::render::Argument {
                        name: "deadlineAt",
                        ty: named("number"),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(applied(
                        "Promise",
                        vec![Type::Array(Box::new(named("RuntimeComponentCloseReport")), true)],
                    )),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
        ],
    );
    hooks(
        module,
        "hooks",
        &[
            "compositionTask",
            "AgentRuntimeConstructionError",
            "atDeadline",
            "BoundaryFailure",
        ],
    );
    {
        use core_composition_shapes::{Class, Initializer, Method, MethodCall};
        Class {
            name: "RuntimeExporters",
            exported: true,
            parent: None,
            contract: None,
            comments: &[],
            fields: vec![],
            signature: Signature::new(
                vec![
                    Parameter::required(
                        "registrations",
                        Type::Array(Box::new(named("RuntimeObservationExporterRegistration")), true),
                    ),
                    Parameter::required("resources", named("RuntimeResources")),
                ],
                named("void"),
            ),
            parameter_properties: &["registrations"],
            load: None,
            initializer: Initializer::Bind {
                field: "host",
                ty: named("ExportersHost"),
                call: Call::Glue {
                    loader: "requireCompositionRuntime",
                    loaded: false,
                    family: "compositionExporterLifecycle",
                    operation: None,
                    nested: false,
                    hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
                },
            },
            methods: vec![
                Method {
                    name: "ready",
                    signature: Signature::new(
                        vec![
                            Parameter::required("deadlineAt", named("number")),
                            Parameter::optional("caller", named("AbortSignal")),
                        ],
                        applied("Promise", vec![named("void")]),
                    ),
                    call: MethodCall::Forward {
                        field: "host",
                        method: "ready",
                    },
                    comments: &[],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "close",
                    signature: Signature::new(
                        vec![Parameter::required("deadlineAt", named("number"))],
                        applied(
                            "Promise",
                            vec![Type::Array(Box::new(named("RuntimeComponentCloseReport")), true)],
                        ),
                    ),
                    call: MethodCall::Forward {
                        field: "host",
                        method: "close",
                    },
                    comments: &[],
                    getter: false,
                    returns: true,
                },
            ],
        }
        .emit(module);
    }
}

pub(in crate::facades) fn emit_composition_exporter_preflight(module: &mut Module) {
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[
            Val("arrayData"),
            Val("capturedMethod"),
            Val("capturedOptionalMethod"),
            Val("objectValue"),
            Val("ownData"),
        ],
        "../common/data.ts",
    );
    link(
        module,
        false,
        &[
            Val("AgentRuntimeConstructionError"),
            Val("checkPreflightAbort"),
            Val("invalidPreflight"),
        ],
        "../common/errors.ts",
    );
    link(
        module,
        false,
        &[
            Val("OBSERVATION_EXPORTER_API_VERSION"),
            Ty("ExporterMetadata"),
            Ty("ExporterRegistrationMetadata"),
            Ty("ObservationExporterPlugin"),
            Ty("RuntimeObservationExporterRegistration"),
        ],
        "./types.ts",
    );
    declare_interface(
        module,
        true,
        "ExporterIdentityPlan",
        &[],
        vec![],
        vec![],
        vec![field(
            "registrations",
            Type::Array(Box::new(named("ExporterRegistrationMetadata")), true),
            true,
            false,
            &[],
        )],
    );
    hooks(
        module,
        "hooks",
        &[
            "arrayData",
            "capturedMethod",
            "capturedOptionalMethod",
            "objectValue",
            "ownData",
            "AgentRuntimeConstructionError",
            "checkPreflightAbort",
            "invalidPreflight",
            "OBSERVATION_EXPORTER_API_VERSION",
        ],
    );
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionExporterPreflight",
        slots: &[
            core_composition_shapes::Slot::Text("define"),
            core_composition_shapes::Slot::Value("definition"),
            core_composition_shapes::Slot::Value("hooks"),
        ],
    }
    .emit(
        module,
        "defineExporter",
        &[],
        Signature::new(
            vec![Parameter::required("definition", named("unknown"))],
            named("ObservationExporterPlugin"),
        ),
    );
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionExporterPreflight",
        slots: &[
            core_composition_shapes::Slot::Text("metadata"),
            core_composition_shapes::Slot::Value("source"),
            core_composition_shapes::Slot::Value("hooks"),
            core_composition_shapes::Slot::Value("undefined"),
            core_composition_shapes::Slot::Value("undefined"),
        ],
    }
    .emit(
        module,
        "exporterMetadata",
        &[],
        Signature::new(
            vec![Parameter::required("source", named("object"))],
            named("ExporterMetadata"),
        ),
    );
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionExporterPreflight",
        slots: &[
            core_composition_shapes::Slot::Text("exporter"),
            core_composition_shapes::Slot::Value("source"),
            core_composition_shapes::Slot::Value("hooks"),
            core_composition_shapes::Slot::Value("signal"),
            core_composition_shapes::Slot::Value("metadata"),
        ],
    }
    .emit(
        module,
        "captureExporter",
        &[],
        Signature::new(
            vec![
                Parameter::required("source", named("object")),
                Parameter::required("metadata", named("ExporterMetadata")),
                Parameter::optional("signal", named("AbortSignal")),
            ],
            named("ObservationExporterPlugin"),
        ),
    );
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionExporterPreflight",
        slots: &[
            core_composition_shapes::Slot::Text("identities"),
            core_composition_shapes::Slot::Value("input"),
            core_composition_shapes::Slot::Value("hooks"),
            core_composition_shapes::Slot::Value("signal"),
            core_composition_shapes::Slot::Value("undefined"),
        ],
    }
    .emit(
        module,
        "preflightExporterIdentities",
        &[],
        Signature::new(
            vec![
                Parameter::required("input", named("unknown")),
                Parameter::optional("signal", named("AbortSignal")),
            ],
            named("ExporterIdentityPlan"),
        ),
    );
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionExporterPreflight",
        slots: &[
            core_composition_shapes::Slot::Text("methods"),
            core_composition_shapes::Slot::Value("plan"),
            core_composition_shapes::Slot::Value("hooks"),
            core_composition_shapes::Slot::Value("signal"),
            core_composition_shapes::Slot::Value("undefined"),
        ],
    }
    .emit(
        module,
        "captureExporterMethods",
        &[],
        Signature::new(
            vec![
                Parameter::required("plan", named("ExporterIdentityPlan")),
                Parameter::optional("signal", named("AbortSignal")),
            ],
            Type::Array(Box::new(named("RuntimeObservationExporterRegistration")), true),
        ),
    );
}

pub(in crate::facades) fn emit_composition_exporter_types(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("ObservationBoundary")],
        "../../observation/index.ts",
    );
    link(
        module,
        false,
        &[
            Ty("ObservationDeliveryAck"),
            Ty("ObservationDeliveryBatch"),
            Ty("ObservationExportItem"),
        ],
        "./delivery-types.ts",
    );
    core_composition_shapes::version(
        module,
        "OBSERVATION_EXPORTER_API_VERSION",
        core_composition_constants::OBSERVATION_EXPORTER_API_VERSION,
    );
    module.item::<crate::contracts::composition::exporter::types::ObservationExporterPlugin>();
    module.item::<crate::contracts::composition::exporter::types::ObservationExporterPluginDefinition>();
    module.item::<crate::contracts::composition::exporter::types::RuntimeObservationExporterRegistration>();
    module.item::<crate::contracts::composition::exporter::types::ExporterMetadata>();
    module.item::<crate::contracts::composition::exporter::types::ExporterRegistrationMetadata>();
}

pub(in crate::facades) fn emit_composition_observation_config(module: &mut Module) {
    core_composition_shapes::frozen_number_defaults(
        module,
        "RUNTIME_OBSERVATION_DEFAULTS",
        core_composition_constants::OBSERVATION_DEFAULTS
            .into_iter()
            .map(|(key, value)| (key, value, false)),
    );
}

pub(in crate::facades) fn emit_composition_observation_extensions(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("ContentRedactor"), Ty("ObservationProcessor")],
        "../../observation/telemetry-types.ts",
    );
    link(
        module,
        false,
        &[Ty("ObservationSpan"), Ty("OpenObservationSpanInput")],
        "../../observation/index.ts",
    );
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[
            Val("arrayData"),
            Val("capturedMethod"),
            Val("objectValue"),
            Val("ownData"),
        ],
        "../common/data.ts",
    );
    hooks(
        module,
        "hooks",
        &["arrayData", "capturedMethod", "objectValue", "ownData"],
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionObservationExtensions",
        operation: Some("processor"),
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "captureProcessors",
        &[],
        Signature::new(
            vec![Parameter::required("value", named("unknown"))],
            Type::Array(Box::new(named("ObservationProcessor")), true),
        ),
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionObservationExtensions",
        operation: Some("redactor"),
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "captureRedactors",
        &[],
        Signature::new(
            vec![Parameter::required("value", named("unknown"))],
            Type::Array(Box::new(named("ContentRedactor")), true),
        ),
    );
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionObservationExtensions",
        slots: &[
            core_composition_shapes::Slot::Text("span"),
            core_composition_shapes::Slot::Value("value"),
            core_composition_shapes::Slot::Value("receiver"),
        ],
    }
    .emit(
        module,
        "captureOpenSpan",
        &[],
        Signature::new(
            vec![
                Parameter::required("receiver", named("object")),
                Parameter::required("value", named("unknown")),
            ],
            Type::Union(vec![
                Type::Callback(
                    vec![crate::render::Argument {
                        name: "input",
                        ty: named("OpenObservationSpanInput"),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(named("ObservationSpan")),
                ),
                named("undefined"),
            ]),
        ),
    );
}

pub(in crate::facades) fn emit_composition_observation_health(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("ObservationHealthSnapshot")],
        "../../observation/telemetry-types.ts",
    );
    declare_interface(
        module,
        true,
        "RuntimeObservationHealthSnapshot",
        &[],
        vec![],
        vec![named("ObservationHealthSnapshot")],
        vec![field(
            "integrationEvidence",
            Type::Object(vec![
                field("accepted", named("number"), true, false, &[]),
                field("filtered", named("number"), true, false, &[]),
                field("dropped", named("number"), true, false, &[]),
                field("rejected", named("number"), true, false, &[]),
            ]),
            true,
            false,
            &[],
        )],
    );
}

pub(in crate::facades) fn emit_composition_observation_port(module: &mut Module) {
    link(module, false, &[Val("bindLocalDiagnostics")], "../../internal/rust-host/local-observation.ts");
    link(module, false, &[Val("inactiveObservationPorts")], "../../internal/rust-host/inactive-observation.ts");
    link(
        module,
        false,
        &[Val("requireAgentRuntime")],
        "../../internal/rust-host/agent-policy.ts",
    );
    link(
        module,
        false,
        &[
            Val("createCoreSpan"),
            Val("snapshotObservationSpan"),
            Ty("CaptureReceipt"),
            Ty("DeliveryMode"),
            Ty("ObservationBoundary"),
            Ty("ObservationEvent"),
            Ty("ObservationPort"),
            Ty("ObservationSpan"),
            Ty("OpenObservationSpanInput"),
            Ty("CorrelationContext"),
        ],
        "../../observation/index.ts",
    );
    link(module, false, &[Val("timeoutValue")], "../../platform/config.ts");
    link(
        module,
        false,
        &[
            Val("DiagnosticRing"),
            Ty("DiagnosticRingOptions"),
            Ty("DiagnosticRingSnapshot"),
        ],
        "../diagnostics/ring.ts",
    );
    link(
        module,
        false,
        &[Ty("RunTerminalRecord")],
        "../exporter/delivery-types.ts",
    );
    link(
        module,
        false,
        &[Ty("RuntimeObservationExporterRegistration")],
        "../exporter/types.ts",
    );
    link(
        module,
        false,
        &[Val("DeliveryStaging"), Ty("StagingFailure")],
        "../delivery/staging.ts",
    );
    link(
        module,
        false,
        &[Ty("RuntimeObservationResource")],
        "../delivery/resource.ts",
    );
    link(
        module,
        false,
        &[Val("DeliveryQueueScheduler"), Ty("QueueFlushReport")],
        "../queue/scheduler.ts",
    );
    link(
        module,
        false,
        &[Val("DeliveryQueueStore"), Ty("DeliveryQueueOptions")],
        "../queue/store.ts",
    );
    link(
        module,
        false,
        &[
            Val("CLOSED_RUNTIME_LOGGER"),
            Val("createCorrelatedRuntimeLogger"),
            Val("createRuntimeLogger"),
            Ty("RuntimeLoggerContext"),
        ],
        "../logging/logger.ts",
    );
    link(
        module,
        false,
        &[Val("eventHasIntegrationEvidence")],
        "../logging/integration.ts",
    );
    link(module, false, &[Val("LOG_LEVEL_RANK")], "../logging/config.ts");
    link(
        module,
        false,
        &[Ty("LogLevel"), Ty("SdkLogger")],
        "../../logging/types.ts",
    );
    link(
        module,
        false,
        &[Ty("ContentRedactor"), Ty("ObservationProcessor")],
        "../../observation/telemetry-types.ts",
    );
    link(
        module,
        false,
        &[Val("sanitizeForDelivery"), Val("sanitizeObservationEvent")],
        "../../observation/privacy.ts",
    );
    link(module, false, &[Val("RUNTIME_OBSERVATION_DEFAULTS")], "./config.ts");
    link(module, false, &[Ty("RuntimeObservationHealthSnapshot")], "./health.ts");
    declare_interface(
        module,
        true,
        "RuntimeObservationPortOptions",
        &[],
        vec![],
        vec![named("DeliveryQueueOptions")],
        vec![
            field("mode", named("DeliveryMode"), true, true, &[]),
            field("flushTimeoutMs", named("number"), true, true, &[]),
            field("shutdownTimeoutMs", named("number"), true, true, &[]),
            field(
                "diagnosticMaxEvents",
                Type::Indexed(
                    Box::new(named("DiagnosticRingOptions")),
                    Box::new(crate::render::literal("maxEvents")),
                ),
                true,
                true,
                &[],
            ),
            field(
                "diagnosticMaxBytes",
                Type::Indexed(
                    Box::new(named("DiagnosticRingOptions")),
                    Box::new(crate::render::literal("maxBytes")),
                ),
                true,
                true,
                &[],
            ),
            field("minimumLogLevel", named("LogLevel"), true, true, &[]),
            field(
                "processors",
                Type::Array(Box::new(named("ObservationProcessor")), true),
                true,
                true,
                &[],
            ),
            field(
                "redactors",
                Type::Array(Box::new(named("ContentRedactor")), true),
                true,
                true,
                &[],
            ),
            field("includeErrorStacks", named("boolean"), true, true, &[]),
            field(
                "openSpan",
                Type::Callback(
                    vec![crate::render::Argument {
                        name: "input",
                        ty: named("OpenObservationSpanInput"),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(named("ObservationSpan")),
                ),
                true,
                true,
                &[],
            ),
        ],
    );
    declare_interface(
        module,
        true,
        "TerminalCheckpointResult",
        &[],
        vec![],
        vec![],
        vec![
            field("runId", named("string"), true, false, &[]),
            field(
                "status",
                Type::Union(vec![
                    crate::render::literal("accepted"),
                    crate::render::literal("rejected"),
                    crate::render::literal("closed"),
                ]),
                true,
                false,
                &[],
            ),
            field("durable", named("boolean"), true, false, &[]),
            field("boundary", named("ObservationBoundary"), true, false, &[]),
            field(
                "reason",
                Type::Union(vec![
                    crate::render::literal("capacity"),
                    crate::render::literal("closed"),
                    crate::render::literal("exporter-unavailable"),
                ]),
                true,
                true,
                &[],
            ),
            field("delivery", named("QueueFlushReport"), true, true, &[]),
        ],
    );
    declare_interface(
        module,
        true,
        "RuntimeDiagnosticSnapshot",
        &[],
        vec![],
        vec![named("DiagnosticRingSnapshot")],
        vec![
            field("resource", named("RuntimeObservationResource"), true, false, &[]),
            field(
                "observationHealth",
                named("RuntimeObservationHealthSnapshot"),
                true,
                false,
                &[],
            ),
        ],
    );
    declare_interface(
        module,
        true,
        "RuntimeObservationPort",
        &[],
        vec![],
        vec![named("ObservationPort")],
        vec![
            crate::render::Member {
                name: "checkpoint",
                ty: Type::Callback(
                    vec![
                        crate::render::Argument {
                            name: "event",
                            ty: named("ObservationEvent"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "signal",
                            ty: named("AbortSignal"),
                            rest: false,
                            optional: true,
                        },
                    ],
                    Box::new(applied("Promise", vec![named("CaptureReceipt")])),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "admitTerminal",
                ty: Type::Callback(
                    vec![crate::render::Argument {
                        name: "record",
                        ty: named("RunTerminalRecord"),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(Type::Import("../queue/types.ts", "QueueAdmission", vec![])),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "checkpointTerminal",
                ty: Type::Callback(
                    vec![
                        crate::render::Argument {
                            name: "record",
                            ty: named("RunTerminalRecord"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "signal",
                            ty: named("AbortSignal"),
                            rest: false,
                            optional: true,
                        },
                    ],
                    Box::new(applied("Promise", vec![named("TerminalCheckpointResult")])),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "flush",
                ty: Type::Callback(
                    vec![crate::render::Argument {
                        name: "signal",
                        ty: named("AbortSignal"),
                        rest: false,
                        optional: true,
                    }],
                    Box::new(applied("Promise", vec![named("QueueFlushReport")])),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "flushUntil",
                ty: Type::Callback(
                    vec![crate::render::Argument {
                        name: "deadlineAt",
                        ty: named("number"),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(applied("Promise", vec![named("QueueFlushReport")])),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "diagnostics",
                ty: Type::Callback(vec![], Box::new(named("RuntimeDiagnosticSnapshot"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "health",
                ty: Type::Callback(vec![], Box::new(named("RuntimeObservationHealthSnapshot"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "logger",
                ty: Type::Callback(
                    vec![crate::render::Argument {
                        name: "context",
                        ty: named("RuntimeLoggerContext"),
                        rest: false,
                        optional: true,
                    }],
                    Box::new(named("SdkLogger")),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "correlatedLogger",
                ty: Type::Callback(
                    vec![
                        crate::render::Argument {
                            name: "correlation",
                            ty: named("CorrelationContext"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "context",
                            ty: named("RuntimeLoggerContext"),
                            rest: false,
                            optional: true,
                        },
                    ],
                    Box::new(named("SdkLogger")),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "integrationEvidenceSnapshot",
                ty: Type::Callback(
                    vec![],
                    Box::new(applied(
                        "Readonly",
                        vec![Type::Object(vec![
                            field("accepted", named("number"), false, false, &[]),
                            field("filtered", named("number"), false, false, &[]),
                            field("dropped", named("number"), false, false, &[]),
                            field("rejected", named("number"), false, false, &[]),
                        ])],
                    )),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "stagingFailureSnapshot",
                ty: Type::Callback(vec![], Box::new(Type::Array(Box::new(named("StagingFailure")), true))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "observationDeadline",
                ty: Type::Callback(
                    vec![crate::render::Argument {
                        name: "sharedDeadlineAt",
                        ty: named("number"),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(named("number")),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "stopAdmission",
                ty: Type::Callback(vec![], Box::new(named("void"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "seal",
                ty: Type::Callback(vec![], Box::new(named("void"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
        ],
    );
    {
        use core_composition_shapes::{Class, Initializer};
        Class {
            name: "RuntimeObservationPort",
            exported: true,
            parent: None,
            contract: None,
            comments: &[],
            fields: vec![
                field("resource", named("RuntimeObservationResource"), true, false, &[]),
                field("mode", named("DeliveryMode"), true, false, &[]),
                field("requiredBoundary", named("ObservationBoundary"), true, false, &[]),
            ],
            signature: Signature::new(
                vec![
                    Parameter::required("resource", named("RuntimeObservationResource")),
                    Parameter::required(
                        "registrations",
                        Type::Array(Box::new(named("RuntimeObservationExporterRegistration")), true),
                    ),
                    Parameter::required(
                        "runtime",
                        Type::Object(vec![
                            field(
                                "platform",
                                Type::Import("../../platform/adapter.ts", "RuntimePlatform", vec![]),
                                true,
                                false,
                                &[],
                            ),
                            field(
                                "resources",
                                Type::Import("../../platform/resources.ts", "RuntimeResources", vec![]),
                                true,
                                false,
                                &[],
                            ),
                        ]),
                    ),
                    Parameter::defaulted(
                        "options",
                        named("RuntimeObservationPortOptions"),
                        DefaultValue::EmptyObject,
                    ),
                ],
                named("void"),
            ),
            parameter_properties: &[],
            load: None,
            initializer: Initializer::Receiver(Call::Glue {
                loader: "requireAgentRuntime",
                loaded: false,
                family: "compositionObservationPort",
                operation: None,
                nested: false,
                hooks: Some(core_composition_shapes::Hooks::Inline(&[
                    core_composition_shapes::HostHook::Link(Hook::Value("bindLocalDiagnostics")),
                    core_composition_shapes::HostHook::Link(Hook::Value("inactiveObservationPorts")),
                    core_composition_shapes::HostHook::Link(Hook::Value("createCoreSpan")),
                    core_composition_shapes::HostHook::Link(Hook::Value("snapshotObservationSpan")),
                    core_composition_shapes::HostHook::Link(Hook::Value("timeoutValue")),
                    core_composition_shapes::HostHook::Link(Hook::Value("DiagnosticRing")),
                    core_composition_shapes::HostHook::Link(Hook::Value("DeliveryStaging")),
                    core_composition_shapes::HostHook::Link(Hook::Value("DeliveryQueueScheduler")),
                    core_composition_shapes::HostHook::Link(Hook::Value("DeliveryQueueStore")),
                    core_composition_shapes::HostHook::Link(Hook::Value("CLOSED_RUNTIME_LOGGER")),
                    core_composition_shapes::HostHook::Link(Hook::Value("createCorrelatedRuntimeLogger")),
                    core_composition_shapes::HostHook::Link(Hook::Value("createRuntimeLogger")),
                    core_composition_shapes::HostHook::Link(Hook::Value("eventHasIntegrationEvidence")),
                    core_composition_shapes::HostHook::Link(Hook::Value("LOG_LEVEL_RANK")),
                    core_composition_shapes::HostHook::Link(Hook::Value("sanitizeForDelivery")),
                    core_composition_shapes::HostHook::Link(Hook::Value("sanitizeObservationEvent")),
                    core_composition_shapes::HostHook::Link(Hook::Value("RUNTIME_OBSERVATION_DEFAULTS")),
                ])),
            }),
            methods: vec![],
        }
        .emit(module);
    }
}

pub(in crate::facades) fn emit_composition_queue_config(module: &mut Module) {
    core_composition_shapes::frozen_number_defaults(
        module,
        "DELIVERY_QUEUE_DEFAULTS",
        core_composition_constants::QUEUE_DEFAULTS
            .into_iter()
            .map(|(key, value)| (key, value, key.ends_with("Bytes"))),
    );
}

pub(in crate::facades) fn emit_composition_queue_scheduler_policy(module: &mut Module) {
    link(
        module,
        true,
        &[
            Val("EXPORTER_ACTION"),
            Val("RETRY_ACTION"),
            Val("SETTLEMENT_ACTION"),
            Val("deliverySchedulerPolicy"),
            Ty("DeliverySchedulerPolicy"),
        ],
        "../../internal/rust-runtime/delivery-policy.ts",
    );
}

pub(in crate::facades) fn emit_composition_queue_scheduler(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("ObservationBoundary")],
        "../../observation/index.ts",
    );
    link(module, false, &[Val("RuntimeResources")], "../../platform/resources.ts");
    link(
        module,
        false,
        &[Val("requireAgentRuntime")],
        "../../internal/rust-host/agent-policy.ts",
    );
    link(module, false, &[Val("createDeliveryBatch")], "../delivery/batch.ts");
    link(
        module,
        false,
        &[Val("DeliveryCheckpoint"), Ty("BatchCheckpointReport")],
        "../delivery/checkpoint.ts",
    );
    link(
        module,
        false,
        &[Ty("RuntimeObservationResource")],
        "../delivery/resource.ts",
    );
    link(
        module,
        false,
        &[Ty("RuntimeObservationExporterRegistration")],
        "../exporter/types.ts",
    );
    link(module, false, &[Ty("DeliveryQueueStore")], "./store.ts");
    link(module, false, &[Val("selectBatch")], "./select-batch.ts");
    link(module, false, &[Val("saturatingCounterAdd")], "../common/counter.ts");
    link(
        module,
        false,
        &[
            Val("BackgroundDrain"),
            Val("DRAIN_POLICY"),
            Val("ExporterPacing"),
            Ty("BackgroundDrainRequest"),
        ],
        "../../primitives/background-drain.ts",
    );
    declare_interface(
        module,
        true,
        "QueueFlushReport",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "status",
                Type::Union(vec![
                    crate::render::literal("complete"),
                    crate::render::literal("required-complete"),
                    crate::render::literal("incomplete"),
                    crate::render::literal("timed-out"),
                    crate::render::literal("aborted"),
                    crate::render::literal("closed"),
                ]),
                true,
                false,
                &[],
            ),
            field("requiredComplete", named("boolean"), true, false, &[]),
            field("complete", named("boolean"), true, false, &[]),
            field("reachedBoundary", named("ObservationBoundary"), true, false, &[]),
            field("targetItems", named("number"), true, false, &[]),
            field("pendingRequired", named("number"), true, false, &[]),
            field("pendingItems", named("number"), true, false, &[]),
            field(
                "batches",
                Type::Array(Box::new(named("BatchCheckpointReport")), true),
                true,
                false,
                &[],
            ),
        ],
    );
    declare_interface(
        module,
        true,
        "DeliverySchedulerHealth",
        &[],
        vec![],
        vec![],
        vec![
            field("exported", named("number"), true, false, &[]),
            field("exporterFailures", named("number"), true, false, &[]),
            field("flushTimeouts", named("number"), true, false, &[]),
            field("requiredFailure", named("boolean"), true, false, &[]),
            field("lastExportAt", named("string"), true, true, &[]),
        ],
    );
    declare_interface(
        module,
        true,
        "DeliverySchedulerRuntime",
        &[],
        vec![],
        vec![],
        vec![
            field("resources", named("RuntimeResources"), true, false, &[]),
            field("drainTimeoutMs", named("number"), true, true, &[]),
        ],
    );
    declare_alias(
        module,
        true,
        "DrainRequest",
        &[],
        vec![],
        named("BackgroundDrainRequest"),
    );
    core_composition_shapes::extend_frozen(
        module,
        "DELIVERY_DRAIN_POLICY",
        "DRAIN_POLICY",
        "timeoutMs",
        core_composition_constants::DELIVERY_DRAIN_TIMEOUT_MS,
    );
    declare_interface(
        module,
        true,
        "DeliveryQueueScheduler",
        &[],
        vec![],
        vec![],
        vec![
            crate::render::Member {
                name: "requestDrain",
                ty: Type::Callback(
                    vec![crate::render::Argument {
                        name: "request",
                        ty: named("DrainRequest"),
                        rest: false,
                        optional: true,
                    }],
                    Box::new(named("void")),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "flush",
                ty: Type::Callback(
                    vec![
                        crate::render::Argument {
                            name: "deadlineAt",
                            ty: named("number"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "caller",
                            ty: named("AbortSignal"),
                            rest: false,
                            optional: true,
                        },
                    ],
                    Box::new(applied("Promise", vec![named("QueueFlushReport")])),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "checkpointRun",
                ty: Type::Callback(
                    vec![
                        crate::render::Argument {
                            name: "runId",
                            ty: named("string"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "throughSequence",
                            ty: Type::Union(vec![named("number"), named("undefined")]),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "deadlineAt",
                            ty: named("number"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "caller",
                            ty: named("AbortSignal"),
                            rest: false,
                            optional: true,
                        },
                    ],
                    Box::new(applied("Promise", vec![named("QueueFlushReport")])),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "stopAdmission",
                ty: Type::Callback(vec![], Box::new(named("void"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "seal",
                ty: Type::Callback(vec![], Box::new(named("void"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "health",
                ty: Type::Callback(vec![], Box::new(named("DeliverySchedulerHealth"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
        ],
    );
    {
        use core_composition_shapes::{Class, Initializer};
        Class {
            name: "DeliveryQueueScheduler",
            exported: true,
            parent: None,
            contract: None,
            comments: &[],
            fields: vec![],
            signature: Signature::new(
                vec![
                    Parameter::required("store", named("DeliveryQueueStore")),
                    Parameter::required("resource", named("RuntimeObservationResource")),
                    Parameter::required(
                        "registrations",
                        Type::Array(Box::new(named("RuntimeObservationExporterRegistration")), true),
                    ),
                    Parameter::required(
                        "runtime",
                        Type::Union(vec![named("RuntimeResources"), named("DeliverySchedulerRuntime")]),
                    ),
                ],
                named("void"),
            ),
            parameter_properties: &[],
            load: None,
            initializer: Initializer::Receiver(Call::Glue {
                loader: "requireAgentRuntime",
                loaded: false,
                family: "compositionQueue",
                operation: None,
                nested: false,
                hooks: Some(core_composition_shapes::Hooks::Inline(&[
                    core_composition_shapes::HostHook::Link(Hook::Value("RuntimeResources")),
                    core_composition_shapes::HostHook::Link(Hook::Value("createDeliveryBatch")),
                    core_composition_shapes::HostHook::Link(Hook::Value("DeliveryCheckpoint")),
                    core_composition_shapes::HostHook::Link(Hook::Value("selectBatch")),
                    core_composition_shapes::HostHook::Link(Hook::Value("saturatingCounterAdd")),
                    core_composition_shapes::HostHook::Link(Hook::Value("BackgroundDrain")),
                    core_composition_shapes::HostHook::Link(Hook::Value("ExporterPacing")),
                    core_composition_shapes::HostHook::Spread("DELIVERY_DRAIN_POLICY"),
                ])),
            }),
            methods: vec![],
        }
        .emit(module);
    }
}

pub(in crate::facades) fn emit_composition_queue_store(module: &mut Module) {
    link(module, false, &[Val("retainLocalQueue")], "../../internal/rust-host/local-observation.ts");
    use crate::contracts::composition::queue::store::{
        DeliveryQueueOptions, DeliveryQueueStore, DeliveryQueueStoreFields, DeliveryQueueStoreHooks,
    };
    use crate::render::RecordShape;
    use core_composition_shapes::{Class, Hooks, HostHook, Initializer, Method, MethodCall};
    link(module, false, &[Ty("ObservationEvent")], "../../observation/index.ts");
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Val("prepareDeliveryEvent"), Val("preparedEventBytes")],
        "../delivery/event.ts",
    );
    link(
        module,
        false,
        &[Ty("RuntimeObservationResource")],
        "../delivery/resource.ts",
    );
    link(module, false, &[Val("DeliveryDataError")], "../delivery/data.ts");
    link(
        module,
        false,
        &[Val("preparedTerminalBytes")],
        "../delivery/terminal.ts",
    );
    link(
        module,
        false,
        &[Val("deliveryBatchEnvelopeBytes")],
        "../delivery/batch.ts",
    );
    link(
        module,
        false,
        &[Ty("RunTerminalRecord")],
        "../exporter/delivery-types.ts",
    );
    link(module, false, &[Ty("DeliveryStaging")], "../delivery/staging.ts");
    link(
        module,
        false,
        &[
            Ty("DeliveryQueueEntry"),
            Ty("DeliveryQueueSnapshot"),
            Ty("QueueAdmission"),
        ],
        "./types.ts",
    );
    module.item::<DeliveryQueueOptions>();
    module.item::<DeliveryQueueStoreHooks>();
    module.item::<DeliveryQueueStore>();
    Class {
        name: "DeliveryQueueStore",
        exported: true,
        parent: None,
        contract: None,
        comments: &[],
        fields: DeliveryQueueStoreFields::members(),
        parameter_properties: &[],
        signature: Signature::new(
            vec![
                Parameter::required("resource", named("RuntimeObservationResource")),
                Parameter::required("staging", named("DeliveryStaging")),
                Parameter::defaulted("options", named("DeliveryQueueOptions"), DefaultValue::EmptyObject),
                Parameter::defaulted("hooks", named("DeliveryQueueStoreHooks"), DefaultValue::EmptyObject),
            ],
            named("void"),
        ),
        load: Some("requireCompositionRuntime"),
        initializer: Initializer::Receiver(Call::Glue {
            loader: "runtime",
            loaded: true,
            family: "compositionQueueStore",
            operation: None,
            nested: false,
            hooks: Some(Hooks::Inline(&[
                HostHook::Property("CompositionQueue", "runtime", "CompositionQueue"),
                HostHook::Link(Hook::Value("retainLocalQueue")),
                HostHook::Link(Hook::Value("prepareDeliveryEvent")),
                HostHook::Link(Hook::Value("preparedEventBytes")),
                HostHook::Link(Hook::Value("DeliveryDataError")),
                HostHook::Link(Hook::Value("preparedTerminalBytes")),
                HostHook::Link(Hook::Value("deliveryBatchEnvelopeBytes")),
            ])),
        }),
        methods: vec![Method {
            name: "admitRunRecord",
            signature: Signature::new(
                vec![Parameter::required("record", named("RunTerminalRecord"))],
                named("QueueAdmission"),
            ),
            call: MethodCall::CallableField("admitRecord"),
            comments: &[],
            getter: false,
            returns: true,
        }],
    }
    .emit(module);
}

pub(in crate::facades) fn emit_composition_delivery_checkpoint_policy(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("ObservationBoundary")],
        "../../observation/index.ts",
    );
    link(module, false, &[Ty("BatchCheckpointReport")], "./checkpoint.ts");
    link(
        module,
        false,
        &[Val("compositionPolicy")],
        "../../internal/rust-host/composition.ts",
    );
    core_composition_shapes::declare_alias(
        module,
        false,
        "OpenStatus",
        &[],
        vec![],
        applied(
            "Exclude",
            vec![
                Type::Indexed(
                    Box::new(named("BatchCheckpointReport")),
                    Box::new(crate::render::literal("status")),
                ),
                crate::render::literal("closed"),
            ],
        ),
    );
    Call::Policy {
        entry: "compositionPolicy",
        operation: "checkpointReportStatus",
    }
    .emit(
        module,
        "reportStatus",
        &[],
        Signature::new(
            vec![
                Parameter::required("complete", named("boolean")),
                Parameter::required("requiredComplete", named("boolean")),
            ],
            named("OpenStatus"),
        ),
    );
    Call::Policy {
        entry: "compositionPolicy",
        operation: "checkpointWeakerBoundary",
    }
    .emit(
        module,
        "weakerBoundary",
        &[],
        Signature::new(
            vec![
                Parameter::required("left", named("ObservationBoundary")),
                Parameter::required("right", named("ObservationBoundary")),
            ],
            named("ObservationBoundary"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_exporter_definition(module: &mut Module) {
    link(module, false, &[Val("defineExporter")], "./preflight.ts");
    link(
        module,
        false,
        &[
            Ty("ObservationExporterPlugin"),
            Ty("ObservationExporterPluginDefinition"),
        ],
        "./types.ts",
    );
    module.module_docs(&["Create a frozen execution view of an exporter definition."]);
    Call::Forward("defineExporter").emit(
        module,
        "defineObservationExporter",
        &[],
        Signature::new(
            vec![Parameter::required(
                "definition",
                named("ObservationExporterPluginDefinition"),
            )],
            named("ObservationExporterPlugin"),
        ),
    );
}
