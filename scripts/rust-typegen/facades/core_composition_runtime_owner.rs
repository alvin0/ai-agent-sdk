use super::*;

pub(in crate::facades) fn emit_composition_common_config(module: &mut Module) {
    link(module, true, &[], "../../capability/common/config.ts");
}

pub(in crate::facades) fn emit_composition_common_counter(module: &mut Module) {
    link(
        module,
        false,
        &[Val("compositionPolicy")],
        "../../internal/rust-host/composition.ts",
    );
    Call::Policy {
        entry: "compositionPolicy",
        operation: "observationCounter",
    }
    .emit(
        module,
        "saturatingCounterAdd",
        &["Add monotonic health/accounting counters without wrapping past safe integer precision."],
        Signature::new(
            vec![
                Parameter::required("left", named("number")),
                Parameter::required("right", named("number")),
            ],
            named("number"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_common_data(module: &mut Module) {
    link(module, true, &[], "../../capability/common/data.ts");
}

pub(in crate::facades) fn emit_composition_credential_config(module: &mut Module) {
    core_composition_shapes::version(
        module,
        "CREDENTIAL_CAPABILITY_API_VERSION",
        core_composition_constants::CREDENTIAL_CAPABILITY_API_VERSION,
    );
    core_composition_shapes::frozen_strings(
        module,
        "CREDENTIAL_CAPABILITY_ERROR_CODES",
        &core_composition_constants::CREDENTIAL_ERROR_CODES,
        true,
    );
}

pub(in crate::facades) fn emit_composition_credential_definition(module: &mut Module) {
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Val("capturedMethod"), Val("objectValue"), Val("ownData")],
        "../common/data.ts",
    );
    link(
        module,
        false,
        &[Val("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(
        module,
        false,
        &[Val("runCoreCapabilityAsync"), Val("runCoreCapabilityMaybeAsync")],
        "../logging/capability.ts",
    );
    link(
        module,
        false,
        &[
            Ty("CredentialSource"),
            Ty("CredentialSourceDefinition"),
            Ty("CredentialStore"),
            Ty("CredentialStoreDefinition"),
        ],
        "./types.ts",
    );
    hooks(
        module,
        "hooks",
        &[
            "AgentSdkError",
            "objectValue",
            "ownData",
            "capturedMethod",
            "runCoreCapabilityAsync",
            "runCoreCapabilityMaybeAsync",
        ],
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionCredentialDefinition",
        operation: Some("credentialSourceDefinition"),
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "defineCredentialSource",
        &["Side-effect-free author helper; executable references retain the caller receiver."],
        Signature::new(
            vec![Parameter::required("definition", named("CredentialSourceDefinition"))],
            named("CredentialSource"),
        ),
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionCredentialDefinition",
        operation: Some("credentialStoreDefinition"),
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "defineCredentialStore",
        &["Side-effect-free author helper; it neither reads credentials nor mutates the caller store."],
        Signature {
            generic: vec![Generic {
                name: "Value",
                constraint: None,
                default: None,
            }],
            params: vec![Parameter::required(
                "definition",
                applied("CredentialStoreDefinition", vec![named("Value")]),
            )],
            result: applied("CredentialStore", vec![named("Value")]),
        },
    );
}

pub(in crate::facades) fn emit_composition_credential_index(module: &mut Module) {
    link(module, true, &[Val("CREDENTIAL_CAPABILITY_API_VERSION")], "./config.ts");
    link(
        module,
        true,
        &[Val("defineCredentialSource"), Val("defineCredentialStore")],
        "./definition.ts",
    );
    link(
        module,
        true,
        &[
            Ty("CredentialCommitInput"),
            Ty("CredentialCommitResult"),
            Ty("CredentialInput"),
            Ty("CredentialOperationOptions"),
            Ty("CredentialRecord"),
            Ty("CredentialSource"),
            Ty("CredentialSourceDefinition"),
            Ty("CredentialStore"),
            Ty("CredentialStoreDefinition"),
        ],
        "./types.ts",
    );
}

pub(in crate::facades) fn emit_composition_identity_error(module: &mut Module) {
    link(module, true, &[], "../../errors/capability-identity.ts");
}

pub(in crate::facades) fn emit_composition_lifecycle_operations(module: &mut Module) {
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Val("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(module, false, &[Val("timeoutValue")], "../../platform/config.ts");
    link(module, false, &[Ty("RuntimeResources")], "../../platform/resources.ts");
    link(
        module,
        false,
        &[
            Val("RUNTIME_OPERATION_KINDS"),
            Ty("OperationLease"),
            Ty("OperationOptions"),
            Ty("QuiescenceReport"),
            Ty("RuntimeOperationKind"),
        ],
        "./types.ts",
    );
    declare_interface(
        module,
        true,
        "RuntimeOperations",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "status",
                Type::Union(vec![
                    crate::render::literal("active"),
                    crate::render::literal("closing"),
                    crate::render::literal("closed"),
                ]),
                true,
                false,
                &[],
            ),
            field("activeCount", named("number"), true, false, &[]),
            crate::render::Member {
                name: "assertActive",
                ty: Type::Callback(vec![], Box::new(named("void"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "acquire",
                ty: Type::Callback(
                    vec![
                        crate::render::Argument {
                            name: "kind",
                            ty: named("RuntimeOperationKind"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "options",
                            ty: named("OperationOptions"),
                            rest: false,
                            optional: true,
                        },
                    ],
                    Box::new(named("OperationLease")),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "execute",
                ty: Type::Syntax(crate::render::Syntax::GenericCallback(
                    vec![Generic {
                        name: "T",
                        constraint: None,
                        default: None,
                    }],
                    vec![
                        crate::render::Argument {
                            name: "kind",
                            ty: named("RuntimeOperationKind"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "options",
                            ty: named("OperationOptions"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "work",
                            ty: Type::Callback(
                                vec![crate::render::Argument {
                                    name: "lease",
                                    ty: named("OperationLease"),
                                    rest: false,
                                    optional: false,
                                }],
                                Box::new(applied("Promise", vec![named("T")])),
                            ),
                            rest: false,
                            optional: false,
                        },
                    ],
                    Box::new(applied("Promise", vec![named("T")])),
                )),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "beginClose",
                ty: Type::Callback(
                    vec![crate::render::Argument {
                        name: "options",
                        ty: Type::Object(vec![
                            field("timeoutMs", named("number"), true, false, &[]),
                            field("signal", named("AbortSignal"), true, true, &[]),
                        ]),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(applied("Promise", vec![named("QuiescenceReport")])),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "remainingCloseMs",
                ty: Type::Callback(vec![], Box::new(named("number"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "closeDeadlineAt",
                ty: Type::Callback(vec![], Box::new(named("number"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "finishClose",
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
            name: "RuntimeOperations",
            exported: true,
            parent: None,
            contract: None,
            comments: &[],
            fields: vec![],
            signature: Signature::new(
                vec![Parameter::required("resources", named("RuntimeResources"))],
                named("void"),
            ),
            parameter_properties: &[],
            load: None,
            initializer: Initializer::Receiver(Call::Glue {
                loader: "requireCompositionRuntime",
                loaded: false,
                family: "compositionOperations",
                operation: None,
                nested: false,
                hooks: Some(core_composition_shapes::Hooks::Inline(&[
                    core_composition_shapes::HostHook::Link(Hook::Value("AgentSdkError")),
                    core_composition_shapes::HostHook::Link(Hook::Value("timeoutValue")),
                    core_composition_shapes::HostHook::Link(Hook::Value("RUNTIME_OPERATION_KINDS")),
                ])),
            }),
            methods: vec![],
        }
        .emit(module);
    }
}

pub(in crate::facades) fn emit_composition_lifecycle_types(module: &mut Module) {
    module.module_docs(&["Append-only. The first entry supplies the active, aborted and unsettled run counts."]);
    constants_shape::emit(
        module,
        true,
        "RUNTIME_OPERATION_KINDS",
        None,
        constants_shape::Value::Array(
            core_composition_constants::RUNTIME_OPERATION_KINDS
                .into_iter()
                .map(constants_shape::Value::Text)
                .collect(),
        )
        .narrow()
        .freeze(),
    );
    module.item::<crate::contracts::composition::lifecycle::types::RuntimeOperationKind>();
    module.item::<crate::contracts::composition::lifecycle::types::RuntimeOperationCloseSummary>();
    module.item::<crate::contracts::composition::lifecycle::types::QuiescenceReport>();
    module.item::<crate::contracts::composition::lifecycle::types::OperationLease>();
    module.item::<crate::contracts::composition::lifecycle::types::OperationOptions>();
}

pub(in crate::facades) fn emit_composition_logging_capability(module: &mut Module) {
    link(module, true, &[], "../../platform/capability-operation.ts");
}

pub(in crate::facades) fn emit_composition_logging_completeness(module: &mut Module) {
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
        &[Ty("RuntimeObservationHealthSnapshot")],
        "../observation/health.ts",
    );
    link(module, false, &[Val("eventHasIntegrationEvidence")], "./integration.ts");
    declare_interface(
        module,
        true,
        "ExpectedIntegrationOperation",
        &[],
        vec![],
        vec![],
        vec![
            field("family", named("string"), true, false, &[]),
            field("operation", named("string"), true, false, &[]),
            field("logicalOperations", named("number"), true, false, &[]),
            field("attempts", named("number"), true, false, &[]),
        ],
    );
    declare_interface(
        module,
        true,
        "IntegrationCompletenessInput",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "expected",
                Type::Array(Box::new(named("ExpectedIntegrationOperation")), true),
                true,
                true,
                &[],
            ),
            field(
                "events",
                Type::Array(Box::new(named("ObservationEvent")), true),
                true,
                false,
                &[],
            ),
            field(
                "acceptedEventIds",
                Type::Array(Box::new(named("string")), true),
                true,
                true,
                &[],
            ),
            field(
                "health",
                applied(
                    "Pick",
                    vec![
                        named("RuntimeObservationHealthSnapshot"),
                        crate::render::literal("integrationEvidence"),
                    ],
                ),
                true,
                false,
                &[],
            ),
            field(
                "source",
                Type::Union(vec![
                    crate::render::literal("authoritative-export"),
                    crate::render::literal("diagnostic-ring"),
                ]),
                true,
                false,
                &[],
            ),
            field("diagnosticEvictions", named("number"), true, true, &[]),
            field(
                "cleanup",
                Type::Union(vec![
                    crate::render::literal("complete"),
                    crate::render::literal("failed"),
                    crate::render::literal("unavailable"),
                ]),
                true,
                false,
                &[],
            ),
        ],
    );
    declare_interface(
        module,
        true,
        "IntegrationCompletenessResult",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "status",
                Type::Union(vec![
                    crate::render::literal("complete"),
                    crate::render::literal("incomplete"),
                    crate::render::literal("unknown"),
                ]),
                true,
                false,
                &[],
            ),
            field(
                "reason",
                Type::Union(vec![
                    crate::render::literal("complete"),
                    crate::render::literal("expected-instrumentation-unavailable"),
                    crate::render::literal("evidence-counter-overflow"),
                    crate::render::literal("evidence-loss"),
                    crate::render::literal("diagnostic-ring-incomplete"),
                    crate::render::literal("delivery-acknowledgment-unavailable"),
                    crate::render::literal("delivery-acknowledgment-incomplete"),
                    crate::render::literal("operation-cardinality-mismatch"),
                    crate::render::literal("operation-pairing-invalid"),
                    crate::render::literal("cleanup-failed"),
                    crate::render::literal("cleanup-unavailable"),
                ]),
                true,
                false,
                &[],
            ),
        ],
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionIntegrationCompleteness",
        operation: None,
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("eventHasIntegrationEvidence")),
    }
    .emit(
        module,
        "assessIntegrationCompleteness",
        &[],
        Signature::new(
            vec![Parameter::required("input", named("IntegrationCompletenessInput"))],
            named("IntegrationCompletenessResult"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_logging_config(module: &mut Module) {
    link(module, false, &[Ty("LogLevel")], "../../logging/types.ts");
    constants_shape::emit(
        module,
        true,
        "LOG_LEVEL_RANK",
        Some(applied(
            "Readonly",
            vec![applied("Record", vec![named("LogLevel"), named("number")])],
        )),
        constants_shape::Value::Record(
            core_composition_constants::LOG_LEVEL_RANK
                .into_iter()
                .map(|(key, value)| (key, constants_shape::Value::reference(value.to_string())))
                .collect(),
        )
        .freeze(),
    );
    core_composition_shapes::frozen_number_defaults(
        module,
        "RUNTIME_LOG_LIMITS",
        core_composition_constants::RUNTIME_LOG_LIMITS
            .into_iter()
            .map(|(key, value)| (key, value, false)),
    );
}

pub(in crate::facades) fn emit_composition_logging_logger(module: &mut Module) {
    link(
        module,
        false,
        &[Val("deepFreeze"), Ty("JsonObject")],
        "../../primitives/index.ts",
    );
    link(
        module,
        false,
        &[
            Ty("CorrelationContext"),
            Ty("ObservationEvent"),
            Ty("ObservationResource"),
        ],
        "../../observation/index.ts",
    );
    link(
        module,
        false,
        &[Ty("LogLevel"), Ty("SdkLogger")],
        "../../logging/types.ts",
    );
    link(
        module,
        false,
        &[Ty("ContentRedactor")],
        "../../observation/telemetry-types.ts",
    );
    link(
        module,
        false,
        &[Val("redactInlineSecrets"), Val("sanitizeObservationData")],
        "../../observation/privacy.ts",
    );
    link(module, false, &[Ty("RuntimePlatform")], "../../platform/adapter.ts");
    core_composition_shapes::namespace_import(module, "loggerPlatform", "../../platform/logger-platform.ts");
    link(module, false, &[Val("cloneJsonObject")], "../common/json-data.ts");
    link(
        module,
        false,
        &[Val("boundedText"), Val("objectValue"), Val("ownData")],
        "../common/data.ts",
    );
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Val("validateIntegrationEvidence")], "./integration.ts");
    declare_interface(
        module,
        true,
        "RuntimeLoggerContext",
        &[],
        vec![],
        vec![],
        vec![
            field("scope", named("string"), true, true, &[]),
            field(
                "fields",
                applied("Readonly", vec![named("JsonObject")]),
                true,
                true,
                &[],
            ),
        ],
    );
    declare_interface(
        module,
        true,
        "RuntimeLoggerTarget",
        &[],
        vec![],
        vec![],
        vec![
            field("resource", named("ObservationResource"), true, false, &[]),
            field("platform", named("RuntimePlatform"), true, false, &[]),
            field(
                "content",
                Type::Union(vec![crate::render::literal("none"), crate::render::literal("metadata")]),
                true,
                false,
                &[],
            ),
            field("minimumLevel", named("LogLevel"), true, false, &[]),
            field(
                "redactors",
                Type::Array(Box::new(named("ContentRedactor")), true),
                true,
                false,
                &[],
            ),
            field("includeErrorStacks", named("boolean"), true, false, &[]),
            crate::render::Member {
                name: "isClosed",
                ty: Type::Callback(vec![], Box::new(named("boolean"))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "capture",
                ty: Type::Callback(
                    vec![crate::render::Argument {
                        name: "event",
                        ty: named("ObservationEvent"),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(Type::Object(vec![field(
                        "status",
                        Type::Union(vec![
                            crate::render::literal("accepted"),
                            crate::render::literal("rejected"),
                            crate::render::literal("disabled"),
                        ]),
                        true,
                        false,
                        &[],
                    )])),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "integration",
                ty: Type::Callback(
                    vec![crate::render::Argument {
                        name: "outcome",
                        ty: Type::Union(vec![
                            crate::render::literal("accepted"),
                            crate::render::literal("filtered"),
                            crate::render::literal("rejected"),
                        ]),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(named("void")),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
        ],
    );
    link(module, true, &[Val("CLOSED_RUNTIME_LOGGER")], "../../logging/types.ts");
    core_composition_shapes::host_hooks(
        module,
        "hooks",
        &[
            core_composition_shapes::HostHook::Property(
                "bindRuntimeLoggerPlatform",
                "loggerPlatform",
                "bindRuntimeLoggerPlatform",
            ),
            core_composition_shapes::HostHook::Link(Hook::Value("deepFreeze")),
            core_composition_shapes::HostHook::Link(Hook::Value("redactInlineSecrets")),
            core_composition_shapes::HostHook::Link(Hook::Value("sanitizeObservationData")),
            core_composition_shapes::HostHook::Link(Hook::Value("cloneJsonObject")),
            core_composition_shapes::HostHook::Link(Hook::Value("boundedText")),
            core_composition_shapes::HostHook::Link(Hook::Value("objectValue")),
            core_composition_shapes::HostHook::Link(Hook::Value("ownData")),
            core_composition_shapes::HostHook::Link(Hook::Value("validateIntegrationEvidence")),
        ],
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionLogger",
        operation: None,
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "createRuntimeLogger",
        &[],
        Signature::new(
            vec![
                Parameter::required("target", named("RuntimeLoggerTarget")),
                Parameter::defaulted("context", named("RuntimeLoggerContext"), DefaultValue::EmptyObject),
            ],
            named("SdkLogger"),
        ),
    );
    Call::Member("loggerPlatform", "runtimePlatformForLogger").emit(
        module,
        "runtimePlatformForLogger",
        &[],
        Signature::new(
            vec![Parameter::required("logger", named("SdkLogger"))],
            Type::Union(vec![named("RuntimePlatform"), named("undefined")]),
        ),
    );
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionLogger",
        slots: &[
            core_composition_shapes::Slot::Value("target"),
            core_composition_shapes::Slot::Value("context"),
            core_composition_shapes::Slot::Value("hooks"),
            core_composition_shapes::Slot::Value("correlation"),
        ],
    }
    .emit(
        module,
        "createCorrelatedRuntimeLogger",
        &[],
        Signature::new(
            vec![
                Parameter::required("target", named("RuntimeLoggerTarget")),
                Parameter::required("correlation", named("CorrelationContext")),
                Parameter::defaulted("context", named("RuntimeLoggerContext"), DefaultValue::EmptyObject),
            ],
            named("SdkLogger"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_memory_config(module: &mut Module) {
    core_composition_shapes::version(
        module,
        "MEMORY_STORE_API_VERSION",
        core_composition_constants::MEMORY_STORE_API_VERSION,
    );
    core_composition_shapes::frozen_number_defaults(
        module,
        "MEMORY_LIMITS",
        core_composition_constants::MEMORY_LIMITS
            .into_iter()
            .map(|(key, value)| (key, value, false)),
    );
    core_composition_shapes::frozen_strings(
        module,
        "MEMORY_ERROR_CODES",
        &core_composition_constants::MEMORY_ERROR_CODES,
        true,
    );
    core_composition_shapes::frozen_strings(
        module,
        "MEMORY_OPERATION_ERROR_CODES",
        &core_composition_constants::MEMORY_OPERATION_ERROR_CODES,
        true,
    );
}

pub(in crate::facades) fn emit_composition_memory_run(module: &mut Module) {
    link(
        module,
        false,
        &[Val("callRustHost")],
        "../../internal/rust-host/callback.ts",
    );
    link(
        module,
        false,
        &[Val("compositionTask"), Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Val("AgentMemory")], "../../agent/memory/memory.ts");
    link(
        module,
        false,
        &[Val("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(
        module,
        false,
        &[Val("objectValue"), Val("ownData")],
        "../common/data.ts",
    );
    link(module, false, &[Val("memoryStoreKey")], "./key.ts");
    link(
        module,
        false,
        &[Val("beginCoreCapabilityOperation")],
        "../logging/capability.ts",
    );
    link(
        module,
        false,
        &[Ty("CapturedMemoryBinding"), Ty("RuntimeMemoryPersistence")],
        "./types.ts",
    );
    hooks(
        module,
        "hooks",
        &[
            "callRustHost",
            "compositionTask",
            "AgentMemory",
            "AgentSdkError",
            "objectValue",
            "ownData",
            "memoryStoreKey",
            "beginCoreCapabilityOperation",
        ],
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionMemoryRun",
        operation: None,
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "createRuntimeMemoryPersistence",
        &[],
        Signature::new(
            vec![
                Parameter::required("binding", named("CapturedMemoryBinding")),
                Parameter::required("agentId", named("string")),
                Parameter::optional("timeoutMs", named("number")),
            ],
            named("RuntimeMemoryPersistence"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_memory_types(module: &mut Module) {
    link(module, true, &[], "../../agent/memory/persistence-types.ts");
}

pub(in crate::facades) fn emit_composition_model_catalog_config(module: &mut Module) {
    core_composition_shapes::frozen_number_defaults(
        module,
        "MODEL_CATALOG_DEFAULTS",
        core_composition_constants::MODEL_CATALOG_DEFAULTS
            .into_iter()
            .map(|(key, value, _)| (key, value))
            .into_iter()
            .map(|(key, value)| (key, value, key == "freshTtlMs")),
    );
    core_composition_shapes::frozen_strings(
        module,
        "MODEL_CATALOG_ERROR_CODES",
        &core_composition_constants::MODEL_CATALOG_ERROR_CODES,
        false,
    );
}

pub(in crate::facades) fn emit_composition_model_catalog_manager(module: &mut Module) {
    link(
        module,
        false,
        &[Val("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Val("deepFreeze")], "../../primitives/freeze.ts");
    link(module, false, &[Ty("ModelRegistry")], "../../runtime/registry.ts");
    link(module, false, &[Ty("RuntimeResources")], "../../platform/resources.ts");
    link(
        module,
        false,
        &[Val("NOT_APPLICABLE_USAGE_COVERAGE")],
        "../../support-safe/error.ts",
    );
    link(module, false, &[Ty("RuntimeOperations")], "../lifecycle/operations.ts");
    link(module, false, &[Ty("RuntimeProviderInfo")], "../provider/types.ts");
    link(
        module,
        false,
        &[
            Val("captureCatalogOptions"),
            Val("captureCatalogRoute"),
            Val("resolveCatalogPolicy"),
        ],
        "./options.ts",
    );
    link(
        module,
        false,
        &[Ty("ModelCatalogPolicy"), Ty("RuntimeModelCatalogSnapshot")],
        "./types.ts",
    );
    declare_interface(
        module,
        false,
        "CatalogDependencies",
        &[],
        vec![],
        vec![],
        vec![
            field("registry", named("ModelRegistry"), true, false, &[]),
            field("operations", named("RuntimeOperations"), true, false, &[]),
            field("resources", named("RuntimeResources"), true, false, &[]),
        ],
    );
    declare_interface(
        module,
        false,
        "CatalogHost",
        &[],
        vec![],
        vec![],
        vec![
            crate::render::Member {
                name: "get",
                ty: Type::Callback(
                    vec![
                        crate::render::Argument {
                            name: "route",
                            ty: named("unknown"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "options",
                            ty: named("unknown"),
                            rest: false,
                            optional: true,
                        },
                    ],
                    Box::new(applied("Promise", vec![named("RuntimeModelCatalogSnapshot")])),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            crate::render::Member {
                name: "dispose",
                ty: Type::Callback(vec![], Box::new(named("void"))),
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
            "AgentSdkError",
            "deepFreeze",
            "NOT_APPLICABLE_USAGE_COVERAGE",
            "captureCatalogOptions",
            "captureCatalogRoute",
            "resolveCatalogPolicy",
        ],
    );
    {
        use core_composition_shapes::{Class, Initializer, Method, MethodCall};
        Class {
            name: "RuntimeModelCatalog",
            exported: true,
            parent: None,
            contract: None,
            comments: &["Runtime-owned dynamic catalog cache with per-waiter cancellation."],
            fields: vec![],
            signature: Signature::new(
                vec![
                    Parameter::required("dependencies", named("CatalogDependencies")),
                    Parameter::required("topology", Type::Array(Box::new(named("RuntimeProviderInfo")), true)),
                    Parameter::optional("policy", named("ModelCatalogPolicy")),
                ],
                named("void"),
            ),
            parameter_properties: &[],
            load: None,
            initializer: Initializer::Bind {
                field: "host",
                ty: named("CatalogHost"),
                call: Call::Glue {
                    loader: "requireCompositionRuntime",
                    loaded: false,
                    family: "compositionModelCatalog",
                    operation: None,
                    nested: false,
                    hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
                },
            },
            methods: vec![
                Method {
                    name: "get",
                    signature: Signature::new(
                        vec![
                            Parameter::required("routeValue", named("unknown")),
                            Parameter::optional("optionsValue", named("unknown")),
                        ],
                        applied("Promise", vec![named("RuntimeModelCatalogSnapshot")]),
                    ),
                    call: MethodCall::Forward {
                        field: "host",
                        method: "get",
                    },
                    comments: &[],
                    getter: false,
                    returns: true,
                },
                Method {
                    name: "dispose",
                    signature: Signature::new(vec![], named("void")),
                    call: MethodCall::Forward {
                        field: "host",
                        method: "dispose",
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

pub(in crate::facades) fn emit_composition_provider_definition(module: &mut Module) {
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Val("COMPOSITION_LIMITS")], "../common/config.ts");
    link(
        module,
        false,
        &[
            Val("arrayData"),
            Val("boundedText"),
            Val("capturedMethod"),
            Val("objectValue"),
            Val("ownData"),
        ],
        "../common/data.ts",
    );
    link(module, false, &[Val("captureModelTarget")], "./model-selection.ts");
    link(
        module,
        false,
        &[
            Val("PROVIDER_PLUGIN_API_VERSION"),
            Ty("ComposableModelProviderPlugin"),
            Ty("ModelProviderPluginDefinition"),
        ],
        "./types.ts",
    );
    hooks(
        module,
        "hooks",
        &[
            "COMPOSITION_LIMITS",
            "arrayData",
            "boundedText",
            "capturedMethod",
            "objectValue",
            "ownData",
            "captureModelTarget",
            "PROVIDER_PLUGIN_API_VERSION",
        ],
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionProviderDefinition",
        operation: None,
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "defineModelProviderPlugin",
        &["Create an inert plugin wrapper; setup and cleanup remain deferred to runtime activation."],
        Signature::new(
            vec![Parameter::required(
                "definition",
                named("ModelProviderPluginDefinition"),
            )],
            named("ComposableModelProviderPlugin"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_provider_failover(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("ModelProviderPlugin")],
        "../../plugin/provider-plugin.ts",
    );
    link(
        module,
        false,
        &[Val("withFailover"), Ty("WithFailoverOptions")],
        "../../runtime/with-failover.ts",
    );
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Val("defineModelProviderPlugin")], "./definition.ts");
    link(
        module,
        false,
        &[Ty("ComposableModelProviderPlugin"), Ty("ModelTarget")],
        "./types.ts",
    );
    declare_interface(
        module,
        true,
        "FailoverProviderMember",
        &["One member of a {@link failoverProviderPlugin}: a provider plugin set up only for this route."],
        vec![],
        vec![],
        vec![
            field(
                "plugin",
                named("ModelProviderPlugin"),
                true,
                false,
                &[
                    "The member's provider plugin, e.g. a Codex or Copilot plugin bound to one",
                    "account's credential store, or an API-key provider. Give each instance its",
                    "own `id`; it is set up privately and its routes are not exposed. Its `setup`",
                    "must be synchronous. Middleware it installs with `use` applies to the whole",
                    "runtime, as it would if the plugin were installed directly.",
                ],
            ),
            field(
                "route",
                named("string"),
                true,
                true,
                &["Which of the plugin's routes serves this member; defaults to its first."],
            ),
            field(
                "model",
                named("string"),
                true,
                true,
                &["Model id to request from this member; defaults to the id the agent asked for."],
            ),
            field(
                "id",
                named("string"),
                true,
                true,
                &[
                    "Name in failover events, and the key its replay state is kept under; defaults",
                    "to `route`, then the plugin id. Must be distinct across members.",
                ],
            ),
        ],
    );
    declare_interface(
        module,
        true,
        "FailoverProviderOptions",
        &["Options for {@link failoverProviderPlugin}."],
        vec![],
        vec![applied(
            "Omit",
            vec![
                named("WithFailoverOptions"),
                Type::Union(vec![
                    crate::render::literal("displayName"),
                    crate::render::literal("now"),
                ]),
            ],
        )],
        vec![
            field(
                "id",
                named("string"),
                true,
                false,
                &["Plugin id; also the route agents select unless `routes` is given."],
            ),
            field("displayName", named("string"), true, true, &[]),
            field("routes", Type::Array(Box::new(named("string")), true), true, true, &[]),
            field(
                "defaultModel",
                Type::Union(vec![named("string"), named("ModelTarget")]),
                true,
                true,
                &["Model used when an agent names only the route."],
            ),
            field(
                "members",
                Type::Array(Box::new(named("FailoverProviderMember")), true),
                true,
                false,
                &["In priority order: the first available member serves each call."],
            ),
        ],
    );
    hooks(module, "hooks", &["defineModelProviderPlugin", "withFailover"]);
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionFailoverProvider",
        operation: None,
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "failoverProviderPlugin",
        &[
            "One route served by several provider plugins in priority order, so an expired",
            "or rejected credential, an exhausted quota, a rate limit or an outage moves",
            "calls to the next member instead of failing them (see {@link withFailover}).",
            "Members can be accounts of one provider (several Codex or Copilot logins) or",
            "different providers; they should serve equivalent models.",
            "@param options - route, members and failover policy.",
            "@returns a composable provider plugin; install it like any other provider.",
        ],
        Signature::new(
            vec![Parameter::required("options", named("FailoverProviderOptions"))],
            named("ComposableModelProviderPlugin"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_provider_preflight(module: &mut Module) {
    use core_composition_shapes::Slot::{Bool, Text, Value};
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
    link(module, false, &[Val("captureModelTarget")], "./model-selection.ts");
    link(
        module,
        false,
        &[Ty("CapturedProvider"), Ty("ProviderMetadata"), Ty("ProviderSelection")],
        "./types.ts",
    );
    declare_interface(
        module,
        true,
        "ProviderIdentityPlan",
        &["Internal phase token: identity validation is separate from executable method capture."],
        vec![],
        vec![named("ProviderSelection")],
        vec![],
    );
    hooks(
        module,
        "hooks",
        &[
            "arrayData",
            "capturedMethod",
            "objectValue",
            "ownData",
            "AgentRuntimeConstructionError",
            "checkPreflightAbort",
            "invalidPreflight",
            "captureModelTarget",
        ],
    );
    let glue = |slots| Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionProviderPreflight",
        slots,
    };
    let arg = Parameter::required;
    let opt = Parameter::optional;
    let signal = || opt("signal", named("AbortSignal"));
    let array = |name, readonly| Type::Array(Box::new(named(name)), readonly);
    let plan = || named("ProviderIdentityPlan");
    glue(&[Text("metadata"), Value("source"), Value("hooks"), Value("undefined")]).emit(
        module,
        "readProviderMetadata",
        &[],
        Signature::new(vec![arg("source", named("object"))], named("ProviderMetadata")),
    );
    glue(&[
        Text("plan"),
        Value("providers"),
        Value("hooks"),
        Value("undefined"),
        Value("sources"),
        Value("defaultProvider"),
    ])
    .emit(
        module,
        "createProviderIdentityPlan",
        &[],
        Signature::new(
            vec![
                arg("providers", array("ProviderMetadata", true)),
                arg("sources", array("object", true)),
                opt("defaultProvider", named("string")),
            ],
            plan(),
        ),
    );
    glue(&[
        Text("scan"),
        Value("input"),
        Value("hooks"),
        Value("signal"),
        Value("selected"),
        Value("whole"),
    ])
    .emit(
        module,
        "scanProviders",
        &[],
        Signature::new(
            vec![
                arg("input", named("unknown")),
                arg("selected", named("unknown")),
                arg("whole", named("boolean")),
                signal(),
            ],
            Type::Object(vec![
                field("generation", plan(), false, false, &[]),
                field(
                    "embedding",
                    Type::Syntax(crate::render::Syntax::Tuple(
                        vec![array("ProviderMetadata", false), array("object", false)],
                        true,
                    )),
                    false,
                    false,
                    &[],
                ),
            ]),
        ),
    );
    Call::Project {
        entry: "scanProviders",
        slots: &[Value("input"), Value("defaultProvider"), Bool(false), Value("signal")],
        property: "generation",
    }
    .emit(
        module,
        "preflightProviderIdentities",
        &[],
        Signature::new(
            vec![
                arg("input", named("unknown")),
                opt("defaultProvider", named("unknown")),
                signal(),
            ],
            plan(),
        ),
    );
    glue(&[Text("methods"), Value("plan"), Value("hooks"), Value("signal")]).emit(
        module,
        "captureProviderMethods",
        &[],
        Signature::new(vec![arg("plan", plan()), signal()], array("CapturedProvider", true)),
    );
}

pub(in crate::facades) fn emit_composition_provider_types(module: &mut Module) {
    link(module, false, &[Ty("ModelAdapter")], "../../contract/adapter.ts");
    link(module, false, &[Ty("SdkLogger")], "../../logging/types.ts");
    link(
        module,
        false,
        &[
            Ty("AdapterRegistrationHandle"),
            Ty("ModelProviderPlugin"),
            Ty("ModelProviderRegistrar"),
            Ty("StreamMiddleware"),
        ],
        "../../plugin/provider-plugin.ts",
    );
    core_composition_shapes::version(
        module,
        "PROVIDER_PLUGIN_API_VERSION",
        core_composition_constants::PROVIDER_PLUGIN_API_VERSION,
    );
    module.item::<crate::contracts::composition::provider::types::ModelTarget>();
    module.item::<crate::contracts::composition::provider::types::RuntimeProviderInfo>();
    module.item::<crate::contracts::composition::provider::types::ComposableModelProviderPlugin>();
    module.item::<crate::contracts::composition::provider::types::ComposableModelProviderRegistrar>();
    module.item::<crate::contracts::composition::provider::types::ProviderPluginCleanupDefinition>();
    module.item::<crate::contracts::composition::provider::types::ModelProviderPluginDefinition>();
    module.item::<crate::contracts::composition::provider::types::ProviderMetadata>();
    module.item::<crate::contracts::composition::provider::types::CapturedProvider>();
    module.item::<crate::contracts::composition::provider::types::ProviderSelection>();
}

pub(in crate::facades) fn emit_composition_runtime_config(module: &mut Module) {
    link(
        module,
        false,
        &[Val("captureCodeProvider")],
        "../../agent/tool/code-mode.ts",
    );
    link(module, false, &[Ty("DeliveryMode")], "../../observation/index.ts");
    link(
        module,
        false,
        &[Val("compositionOptions")],
        "../../internal/rust-host/composition-values.ts",
    );
    link(module, false, &[Val("optionalAbortSignal")], "../common/data.ts");
    link(
        module,
        false,
        &[Ty("RuntimeOwnerObservabilityOptions"), Ty("RuntimeOwnerOptions")],
        "./types.ts",
    );
    link(
        module,
        false,
        &[
            Val("captureOpenSpan"),
            Val("captureProcessors"),
            Val("captureRedactors"),
        ],
        "../observation/extensions.ts",
    );
    core_composition_shapes::frozen_number_defaults(
        module,
        "RUNTIME_OWNER_DEFAULTS",
        [
            (
                "startupTimeoutMs",
                core_composition_constants::STARTUP_TIMEOUT_MS,
                false,
            ),
            ("closeTimeoutMs", core_composition_constants::CLOSE_TIMEOUT_MS, false),
        ]
        .into_iter(),
    );
    declare_interface(
        module,
        true,
        "CapturedRuntimeOwnerOptions",
        &[],
        vec![],
        vec![named("RuntimeOwnerOptions")],
        vec![
            field("closeTimeoutMs", named("number"), true, false, &[]),
            field("startupTimeoutMs", named("number"), true, false, &[]),
            field(
                "observability",
                Type::Intersection(vec![
                    named("RuntimeOwnerObservabilityOptions"),
                    Type::Object(vec![
                        field("mode", named("DeliveryMode"), true, false, &[]),
                        field(
                            "exporters",
                            Type::Array(
                                Box::new(Type::Import(
                                    "../exporter/types.ts",
                                    "RuntimeObservationExporterRegistration",
                                    vec![],
                                )),
                                true,
                            ),
                            true,
                            false,
                            &[],
                        ),
                    ]),
                ]),
                true,
                false,
                &[],
            ),
        ],
    );
    {
        use core_composition_shapes::{Hooks, HostHook};
        Call::Capture {
            entry: "compositionOptions",
            operation: "runtimeOptions",
            hooks: Hooks::Inline(&[
                HostHook::Link(Hook::Alias("experimentalCodeMode", "captureCodeProvider")),
                HostHook::Link(Hook::Alias("signal", "optionalAbortSignal")),
                HostHook::Link(Hook::Alias("processors", "captureProcessors")),
                HostHook::Link(Hook::Alias("redactors", "captureRedactors")),
                HostHook::Forward(
                    "openSpan",
                    "captureOpenSpan",
                    &["value", "receiver"],
                    &["receiver", "value"],
                ),
            ]),
        }
        .emit(
            module,
            "captureRuntimeOwnerOptions",
            &[],
            Signature::new(
                vec![Parameter::required("input", named("unknown"))],
                named("CapturedRuntimeOwnerOptions"),
            ),
        );
    }
    Call::Capture {
        entry: "compositionOptions",
        operation: "closeSignal",
        hooks: core_composition_shapes::Hooks::Inline(&[core_composition_shapes::HostHook::Link(Hook::Alias(
            "signal",
            "optionalAbortSignal",
        ))]),
    }
    .emit(
        module,
        "captureCloseSignal",
        &[],
        Signature::new(
            vec![Parameter::required("input", named("unknown"))],
            Type::Union(vec![named("AbortSignal"), named("undefined")]),
        ),
    );
}

pub(in crate::facades) fn emit_composition_runtime_public(module: &mut Module) {
    link(module, false, &[Val("createRuntimeCompositionOwner")], "./owner.ts");
    link(
        module,
        false,
        &[Ty("AgentRuntime"), Ty("AgentRuntimeOptions")],
        "./types.ts",
    );
    core_composition_shapes::frozen_view(
        module,
        "createAgentRuntime",
        &["Construct the immutable public composition facade; mutable internals stay closure-owned."],
        Signature::new(
            vec![Parameter::required("options", named("AgentRuntimeOptions"))],
            applied("Promise", vec![named("AgentRuntime")]),
        ),
        "createRuntimeCompositionOwner",
        "AgentRuntime",
        &[
            ("providers", &[]),
            ("modelCatalog", &["route", "catalogOptions"]),
            ("embeddingModel", &["embeddingOptions"]),
            ("agent", &["definition"]),
            ("team", &["teamOptions"]),
            ("logger", &["context"]),
            ("diagnostics", &[]),
            ("close", &["closeOptions"]),
        ],
    );
}

pub(in crate::facades) fn emit_composition_skill_provider_config(module: &mut Module) {
    link(module, true, &[], "../../agent/skill/provider/config.ts");
}

pub(in crate::facades) fn emit_composition_skill_provider_context(module: &mut Module) {
    link(module, true, &[], "../../agent/skill/provider/context.ts");
}

pub(in crate::facades) fn emit_composition_skill_provider_definition(module: &mut Module) {
    link(module, true, &[], "../../agent/skill/provider/definition.ts");
}

pub(in crate::facades) fn emit_composition_skill_provider_snapshot(module: &mut Module) {
    link(module, true, &[], "../../agent/skill/provider/snapshot.ts");
}

pub(in crate::facades) fn emit_composition_skill_provider_types(module: &mut Module) {
    link(module, true, &[], "../../agent/skill/provider/types.ts");
}

pub(in crate::facades) fn emit_composition_team_config(module: &mut Module) {
    core_composition_shapes::frozen_number_defaults(
        module,
        "RUNTIME_TEAM_LIMITS",
        core_composition_constants::RUNTIME_TEAM_LIMITS
            .into_iter()
            .map(|(key, value)| (key, value, key == "metadataBytes")),
    );
    core_composition_shapes::frozen_strings(
        module,
        "RUNTIME_TEAM_ERROR_CODES",
        &core_composition_constants::RUNTIME_TEAM_ERROR_CODES,
        false,
    );
}

pub(in crate::facades) fn emit_composition_tool_source_config(module: &mut Module) {
    core_composition_shapes::version(
        module,
        "TOOL_SOURCE_API_VERSION",
        core_composition_constants::TOOL_SOURCE_API_VERSION,
    );
    core_composition_shapes::frozen_number_defaults(
        module,
        "TOOL_SOURCE_LIMITS",
        core_composition_constants::TOOL_SOURCE_LIMITS
            .into_iter()
            .map(|(key, value)| (key, value, key == "catalogBytes")),
    );
    core_composition_shapes::frozen_strings(
        module,
        "TOOL_SOURCE_ERROR_CODES",
        &core_composition_constants::TOOL_SOURCE_ERROR_CODES,
        true,
    );
}

pub(in crate::facades) fn emit_composition_tool_source_types(module: &mut Module) {
    link(module, true, &[], "../../agent/tool/source-types.ts");
}

pub(in crate::facades) fn emit_composition_runtime_owner(module: &mut Module) {
    use core_composition_shapes::{ArgumentDefault, Class, Hooks, HostHook, Initializer};
    for (name, path) in [
        ("requireAgentRuntime", "../../internal/rust-host/agent-policy.ts"),
        ("compositionSteps", "../../internal/rust-host/composition.ts"),
        ("ModelRegistry", "../../runtime/registry.ts"),
        ("EmbeddingRegistry", "../embedding/registry.ts"),
        ("RuntimeEmbedding", "../embedding/manager.ts"),
        ("RuntimeResources", "../../platform/resources.ts"),
        ("RuntimeObservationPort", "../observation/port.ts"),
        ("preflightRuntimeCapabilities", "../preflight.ts"),
        ("providerTopology", "../provider/model-selection.ts"),
        ("activateRuntimeCapabilities", "../startup.ts"),
        ("RuntimeOperations", "../lifecycle/operations.ts"),
        ("atDeadline", "../lifecycle/bounded.ts"),
        ("SessionLifecycleTracker", "../../agent/hooks/session.ts"),
        ("bindRuntimeAgentDefinition", "../agent/definition.ts"),
        ("createRuntimeAgent", "../agent/session.ts"),
        ("RuntimeModelCatalog", "../model-catalog/manager.ts"),
        ("createRuntimeAgentTeam", "../team/runtime.ts"),
    ] {
        link(module, false, &[Val(name)], path);
    }
    link(
        module,
        false,
        &[Val("createRuntimePlatform"), Ty("RuntimePlatform")],
        "../../platform/adapter.ts",
    );
    link(
        module,
        false,
        &[Val("createRuntimeResource"), Ty("RuntimeObservationResource")],
        "../delivery/resource.ts",
    );
    link(
        module,
        false,
        &[Ty("ProviderSelection"), Ty("RuntimeProviderInfo")],
        "../provider/types.ts",
    );
    link(
        module,
        false,
        &[Val("captureCloseSignal"), Val("captureRuntimeOwnerOptions")],
        "./config.ts",
    );
    link(
        module,
        false,
        &[Ty("RuntimeCompositionView"), Ty("RuntimeOwnerOptions")],
        "./types.ts",
    );
    let indexed = |ty, key| Type::Indexed(Box::new(ty), Box::new(crate::render::literal(key)));
    let fields = [
        ("registry", "ModelRegistry"),
        ("operations", "RuntimeOperations"),
        ("resources", "RuntimeResources"),
        ("observation", "RuntimeObservationPort"),
        ("resource", "RuntimeObservationResource"),
        ("selection", "ProviderSelection"),
    ];
    let mut input = vec![field(
        "codeMode",
        indexed(named("RuntimeOwnerOptions"), "experimentalCodeMode"),
        false,
        true,
        &[],
    )];
    input.extend(
        fields
            .into_iter()
            .map(|(key, ty)| field(key, named(ty), false, false, &[])),
    );
    input.extend([
        field("platform", named("RuntimePlatform"), false, false, &[]),
        field(
            "topology",
            Type::Array(Box::new(named("RuntimeProviderInfo")), true),
            false,
            false,
            &[],
        ),
        field(
            "providersOwned",
            Type::Array(
                Box::new(Type::Import(
                    "../provider/activation.ts",
                    "ProviderRegistration",
                    vec![],
                )),
                true,
            ),
            false,
            false,
            &[],
        ),
        field(
            "exporters",
            indexed(
                applied(
                    "Awaited",
                    vec![applied("ReturnType", vec![Type::Query("activateRuntimeCapabilities")])],
                ),
                "exporters",
            ),
            false,
            false,
            &[],
        ),
        field("closeTimeoutMs", named("number"), false, false, &[]),
        field("embeddingRegistry", named("EmbeddingRegistry"), false, true, &[]),
    ]);
    declare_interface(
        module,
        false,
        "RuntimeCompositionOwnerInput",
        &[],
        vec![],
        vec![],
        input,
    );
    declare_interface(
        module,
        true,
        "RuntimeCompositionOwner",
        &[],
        vec![],
        vec![named("RuntimeCompositionView")],
        vec![],
    );
    let fields = [
        ("registry", "ModelRegistry"),
        ("operations", "RuntimeOperations"),
        ("sessionLifecycles", "SessionLifecycleTracker"),
        ("resources", "RuntimeResources"),
        ("observation", "RuntimeObservationPort"),
        ("resource", "RuntimeObservationResource"),
        ("selection", "ProviderSelection"),
        ("embeddingRegistry", "EmbeddingRegistry"),
    ];
    Class {
        name: "RuntimeCompositionOwner",
        exported: true,
        parent: None,
        contract: None,
        comments: &[],
        fields: fields
            .into_iter()
            .map(|(key, ty)| field(key, named(ty), true, false, &[]))
            .collect(),
        signature: Signature::new(
            vec![Parameter::required("input", named("RuntimeCompositionOwnerInput"))],
            named("void"),
        ),
        parameter_properties: &[],
        load: None,
        initializer: Initializer::Receiver(Call::Glue {
            loader: "requireAgentRuntime",
            loaded: false,
            family: "compositionOwner",
            operation: None,
            nested: false,
            hooks: Some(Hooks::Inline(&[
                HostHook::Link(Hook::Value("SessionLifecycleTracker")),
                HostHook::Link(Hook::Value("EmbeddingRegistry")),
                HostHook::Link(Hook::Value("RuntimeModelCatalog")),
                HostHook::Link(Hook::Value("RuntimeEmbedding")),
                HostHook::Link(Hook::Value("bindRuntimeAgentDefinition")),
                HostHook::Link(Hook::Value("createRuntimeAgent")),
                HostHook::Link(Hook::Value("createRuntimeAgentTeam")),
                HostHook::Link(Hook::Value("captureCloseSignal")),
                HostHook::Link(Hook::Value("compositionSteps")),
                HostHook::Link(Hook::Value("atDeadline")),
            ])),
        }),
        methods: vec![],
    }
    .emit(module);
    Call::Glue {
        loader: "requireAgentRuntime",
        loaded: false,
        family: "createCompositionOwner",
        operation: None,
        nested: false,
        hooks: Some(Hooks::Inline(&[
            HostHook::Link(Hook::Value("RuntimeCompositionOwner")),
            HostHook::Link(Hook::Value("createRuntimePlatform")),
            HostHook::Link(Hook::Value("captureRuntimeOwnerOptions")),
            HostHook::Link(Hook::Value("preflightRuntimeCapabilities")),
            HostHook::Link(Hook::Value("RuntimeResources")),
            HostHook::Link(Hook::Value("createRuntimeResource")),
            HostHook::Link(Hook::Value("RuntimeObservationPort")),
            HostHook::Link(Hook::Value("ModelRegistry")),
            HostHook::Link(Hook::Value("activateRuntimeCapabilities")),
            HostHook::Link(Hook::Value("RuntimeOperations")),
            HostHook::Link(Hook::Value("providerTopology")),
        ])),
    }
    .emit_defaults(
        module,
        "createRuntimeCompositionOwner",
        &[],
        Signature::new(
            vec![
                Parameter::required("input", named("RuntimeOwnerOptions")),
                Parameter::required("host", Type::Query("globalThis")),
            ],
            applied("Promise", vec![named("RuntimeCompositionOwner")]),
        ),
        true,
        &[("host", ArgumentDefault::Binding("globalThis"))],
    );
}

pub(in crate::facades) fn emit_composition_tool_source_snapshot(module: &mut Module) {
    use core_composition_shapes::{ArgumentDefault, Hooks};
    for (name, path) in [
        ("AgentSdkError", "../../errors/agent-sdk-error.ts"),
        ("sourceOfTool", "../../agent/tool/program-grant.ts"),
        ("captureToolDefinitions", "../../agent/tool/capture.ts"),
        ("requireCompositionRuntime", "../../internal/rust-host/composition.ts"),
        ("isCapabilityIdentityError", "../identity/error.ts"),
        ("toolSourceError", "./definition.ts"),
        ("TOOL_SOURCE_ERROR_CODES", "./config.ts"),
        ("beginCoreCapabilityOperation", "../logging/capability.ts"),
    ] {
        link(module, false, &[Val(name)], path);
    }
    link(module, false, &[Ty("SdkLogger")], "../../logging/types.ts");
    link(
        module,
        false,
        &[Val("objectValue"), Val("ownData")],
        "../common/data.ts",
    );
    link(
        module,
        false,
        &[Ty("CapturedToolSource"), Ty("ToolSourceRunSnapshot")],
        "./types.ts",
    );
    hooks(
        module,
        "hooks",
        &[
            "AgentSdkError",
            "sourceOfTool",
            "captureToolDefinitions",
            "objectValue",
            "ownData",
            "isCapabilityIdentityError",
            "toolSourceError",
            "TOOL_SOURCE_ERROR_CODES",
            "beginCoreCapabilityOperation",
        ],
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionToolSourceSnapshot",
        operation: None,
        nested: false,
        hooks: Some(Hooks::Reference("hooks")),
    }
    .emit_defaults(
        module,
        "snapshotToolSources",
        &["Acquire one synchronous immutable generation from every source."],
        Signature::new(
            vec![
                Parameter::required("sources", Type::Array(Box::new(named("CapturedToolSource")), true)),
                Parameter::required("signal", named("AbortSignal")),
                Parameter::required("logger", named("SdkLogger")),
                Parameter::required("occupiedNames", Type::Array(Box::new(named("string")), true)),
            ],
            named("ToolSourceRunSnapshot"),
        ),
        false,
        &[("occupiedNames", ArgumentDefault::EmptyArray)],
    );
}

pub(in crate::facades) fn emit_composition_memory_key(module: &mut Module) {
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Ty("CapturedMemoryBinding")], "./types.ts");
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionMemoryKey",
        operation: None,
        nested: false,
        hooks: None,
    }
    .emit(
        module,
        "memoryStoreKey",
        &["JSON tuple encoding is versioned and unambiguous even when parts contain delimiters."],
        Signature::new(
            vec![
                Parameter::required("binding", named("CapturedMemoryBinding")),
                Parameter::required("agentId", named("string")),
                Parameter::required("conversationId", named("string")),
            ],
            named("string"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_memory_resume(module: &mut Module) {
    use core_composition_shapes::Slot::Value;
    link(
        module,
        false,
        &[Val("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Ty("CapturedMemoryBinding")], "./types.ts");
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionMemoryResume",
        slots: &[Value("snapshot"), Value("binding"), Value("AgentSdkError")],
    }
    .emit(
        module,
        "validateMemoryResumeBinding",
        &[],
        Signature::new(
            vec![
                Parameter::required(
                    "snapshot",
                    Type::Object(vec![field("memoryBindingId", named("unknown"), true, true, &[])]),
                ),
                Parameter::required(
                    "binding",
                    Type::Union(vec![named("CapturedMemoryBinding"), named("undefined")]),
                ),
            ],
            named("void"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_model_catalog_options(module: &mut Module) {
    use core_composition_shapes::{Hooks, HostHook};
    link(
        module,
        false,
        &[
            Val("compositionPolicy"),
            Val("requireCompositionRuntime"),
            Val("scalar"),
        ],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Val("compositionOptions")],
        "../../internal/rust-host/composition-values.ts",
    );
    link(module, false, &[Val("optionalAbortSignal")], "../common/data.ts");
    link(module, false, &[Val("MODEL_CATALOG_ERROR_CODES")], "./config.ts");
    link(
        module,
        false,
        &[Ty("CapturedModelCatalogOptions"), Ty("ModelCatalogPolicy")],
        "./types.ts",
    );
    let value_signature = |result| Signature::new(vec![Parameter::required("value", named("unknown"))], result);
    core_composition_shapes::scalar_policy(
        module,
        "captureCatalogRoute",
        value_signature(named("string")),
        "compositionPolicy",
        "catalogRoute",
        "scalar",
    );
    core_composition_shapes::guarded_capture(
        module,
        "captureCatalogOptions",
        value_signature(named("CapturedModelCatalogOptions")),
        Call::Capture {
            entry: "compositionOptions",
            operation: "catalogOptions",
            hooks: Hooks::Inline(&[HostHook::Link(Hook::Alias("signal", "optionalAbortSignal"))]),
        },
        "requireCompositionRuntime",
        ("TypeError", "MODEL_CATALOG_ERROR_CODES", "invalidOptions"),
    );
    core_composition_shapes::frozen_property_policy(
        module,
        "resolveCatalogPolicy",
        Signature::new(
            vec![Parameter::defaulted(
                "input",
                named("ModelCatalogPolicy"),
                DefaultValue::EmptyObject,
            )],
            applied("Required", vec![named("ModelCatalogPolicy")]),
        ),
        "ModelCatalogPolicy",
        "compositionPolicy",
        "catalogPolicy",
        "scalar",
    );
}

pub(in crate::facades) fn emit_composition_common_json_data(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("JsonObject"), Ty("JsonValue")],
        "../../primitives/index.ts",
    );
    link(
        module,
        false,
        &[Val("snapshotJsonObject"), Val("snapshotJsonValue")],
        "../../primitives/json-snapshot.ts",
    );
    constants_shape::emit(
        module,
        false,
        "limits",
        None,
        constants_shape::Value::Record(
            core_composition_constants::JSON_LIMITS
                .into_iter()
                .map(|(name, value)| (name, constants_shape::Value::reference(value.to_string())))
                .collect(),
        )
        .freeze(),
    );
    let signature = |result| Signature::new(vec![Parameter::required("value", named("unknown"))], result);
    Call::Configure("snapshotJsonObject", "limits").emit(
        module,
        "cloneJsonObject",
        &["Strict lossless-JSON clone. Accessors, sparse arrays, classes, cycles and non-finite numbers are rejected."],
        signature(applied("Readonly", vec![named("JsonObject")])),
    );
    Call::Configure("snapshotJsonValue", "limits").emit(
        module,
        "cloneJsonValue",
        &["Strict bounded clone for a JSON value crossing a public composition boundary."],
        signature(named("JsonValue")),
    );
}

pub(in crate::facades) fn emit_composition_team_runtime(module: &mut Module) {
    use core_composition_shapes::{HostHook, Slot};
    for (name, path) in [
        ("AgentTeam", "../../agent/team/team.ts"),
        ("AgentSdkError", "../../errors/agent-sdk-error.ts"),
        ("requireAgentRuntime", "../../internal/rust-host/agent-policy.ts"),
        ("bindCompositionMethods", "../../internal/rust-host/composition.ts"),
        ("NOT_APPLICABLE_USAGE_COVERAGE", "../../support-safe/error.ts"),
        ("captureInvocationOptions", "../agent/options.ts"),
        ("COMPOSITION_LIMITS", "../common/config.ts"),
        ("captureCloseSignal", "../runtime/config.ts"),
        ("captureRuntimeTeamOptions", "./options.ts"),
        ("RUNTIME_TEAM_LIMITS", "./config.ts"),
    ] {
        link(module, false, &[Val(name)], path);
    }
    link(
        module,
        false,
        &[Val("memberName"), Val("TEAM_TOOL_NAMES")],
        "../../agent/team/common.ts",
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
        &[Val("preflightRuntimeTeamMember"), Ty("RuntimeAgentHost")],
        "../agent/session.ts",
    );
    link(
        module,
        false,
        &[
            Val("boundedText"),
            Val("capturedMethod"),
            Val("objectValue"),
            Val("optionalAbortSignal"),
            Val("ownData"),
        ],
        "../common/data.ts",
    );
    link(module, false, &[Ty("RuntimeTeamRegistration")], "./types.ts");
    core_composition_shapes::lazy_hooks(
        module,
        "hooks",
        "teamHooks",
        &[
            HostHook::Link(Hook::Value("AgentTeam")),
            HostHook::Link(Hook::Value("memberName")),
            HostHook::Link(Hook::Value("TEAM_TOOL_NAMES")),
            HostHook::Link(Hook::Value("AgentSdkError")),
            HostHook::Link(Hook::Value("NOT_APPLICABLE_USAGE_COVERAGE")),
            HostHook::Link(Hook::Value("atDeadline")),
            HostHook::Link(Hook::Value("BoundaryFailure")),
            HostHook::Link(Hook::Value("preflightRuntimeTeamMember")),
            HostHook::Link(Hook::Value("captureInvocationOptions")),
            HostHook::Link(Hook::Value("boundedText")),
            HostHook::Link(Hook::Value("capturedMethod")),
            HostHook::Link(Hook::Value("objectValue")),
            HostHook::Link(Hook::Value("optionalAbortSignal")),
            HostHook::Link(Hook::Value("ownData")),
            HostHook::Link(Hook::Value("captureCloseSignal")),
            HostHook::Link(Hook::Value("captureRuntimeTeamOptions")),
            HostHook::Property("identityBytes", "COMPOSITION_LIMITS", "identityBytes"),
            HostHook::Property("members", "RUNTIME_TEAM_LIMITS", "members"),
            HostHook::Property("closeTimeoutMs", "RUNTIME_TEAM_LIMITS", "closeTimeoutMs"),
            HostHook::Link(Hook::Value("bindCompositionMethods")),
            HostHook::FrozenValues("teamToolNames", "TEAM_TOOL_NAMES"),
        ],
    );
    Call::Packet {
        loader: "requireAgentRuntime",
        bind_runtime: false,
        family: "compositionTeam",
        slots: &[
            Slot::Value("host"),
            Slot::Value("raw"),
            Slot::Value("onClosed"),
            Slot::Resource("teamHooks"),
        ],
    }
    .emit(
        module,
        "createRuntimeAgentTeam",
        &[],
        Signature::new(
            vec![
                Parameter::required("host", named("RuntimeAgentHost")),
                Parameter::required("raw", named("unknown")),
                Parameter::optional(
                    "onClosed",
                    Type::Callback(
                        vec![crate::render::Argument {
                            name: "registration",
                            ty: named("RuntimeTeamRegistration"),
                            rest: false,
                            optional: false,
                        }],
                        Box::new(named("void")),
                    ),
                ),
            ],
            named("RuntimeTeamRegistration"),
        ),
    );
}
