use super::*;
#[path = "attempt_packets.rs"]
mod attempt_packets;

pub(in crate::facades) fn emit_runtime_index(module: &mut Module) {
    module.module_docs(&["What routes calls to adapters, and what wraps them."]);
    link(
        module,
        true,
        &[
            Val("ModelRegistry"),
            Ty("AdapterRegistrationHandle"),
            Ty("ModelRegistryOptions"),
            Ty("PreparedCall"),
            Ty("StreamMiddleware"),
        ],
        "./registry.ts",
    );
    link(
        module,
        true,
        &[Val("withRetry"), Ty("RetryAttempt"), Ty("WithRetryOptions")],
        "./with-retry.ts",
    );
    link(
        module,
        true,
        &[
            Val("FAILOVER_POLICY"),
            Val("defaultFailoverCooldownMs"),
            Val("defaultShouldFailover"),
            Val("withFailover"),
            Ty("FailoverEvent"),
            Ty("FailoverMember"),
            Ty("WithFailoverOptions"),
        ],
        "./with-failover.ts",
    );
}

pub(in crate::facades) fn emit_runtime_model_call_attempts(module: &mut Module) {
    link(
        module,
        false,
        &[Val("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Val("observationAsyncEffect")],
        "../internal/rust-host/observation.ts",
    );
    link(module, false, &[Val("AgentSdkError")], "../errors/agent-sdk-error.ts");

    link(module, false, &[Val("safeErrorRecord")], "../observation/event.ts");
    link(module, false, &[Val("createCoreSpan")], "../observation/port.ts");
    link(module, false, &[Val("deepFreeze")], "../primitives/freeze.ts");
    link(module, false, &[Val("entropySource")], "../internal/rust-host/platform-effects.ts");
    attempt_packets::emit(module);
    hooks(
        module,
        "hooks",
        &[
            "AgentSdkError",
            "attemptStart",
            "attemptEnd",
            "attemptReport",
            "retryEvent",
            "entropySource",
            "createCoreSpan",
            "deepFreeze",
            "observationAsyncEffect",
            "safeErrorRecord",
        ],
    );
    {
        use core_composition_shapes::{Class, Initializer};
        Class {
            name: "ModelCallAttempts",
            exported: true,
            parent: None,
            contract: None,
            comments: &[],
            fields: vec![],
            signature: Signature::new(vec![Parameter::required("host", named("unknown"))], named("void")),
            parameter_properties: &[],
            load: None,
            initializer: Initializer::Return(Call::Glue {
                loader: "requireRustRuntime",
                loaded: false,
                family: "newModelCallAttempts",
                operation: None,
                nested: false,
                hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
            }),
            methods: vec![],
        }
        .emit(module);
    }
}

pub(in crate::facades) fn emit_runtime_model_call_handle(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("GenerateOptions")],
        "../contract/generate-options.ts",
    );
    link(module, false, &[Ty("StreamChunk")], "../stream/chunk.ts");
    link(module, false, &[Ty("ObservationResource")], "../observation/event.ts");
    link(module, false, &[Ty("ObservationPort")], "../observation/port.ts");
    link(
        module,
        false,
        &[Ty("ModelCallHandle"), Ty("ModelInvocationContext")],
        "../observation/report.ts",
    );
    link(module, false, &[Val("captureModelCall")], "./model-call-config.ts");
    link(module, false, &[Val("ModelCallRuntime")], "./model-call-runtime.ts");
    module.item::<crate::contracts::runtime::model_call_handle::CreateModelCallHandleOptions>();
    core_composition_shapes::construct_and_call(
        module,
        "createModelCallHandle",
        Signature::new(
            vec![Parameter::required("input", named("CreateModelCallHandleOptions"))],
            named("ModelCallHandle"),
        ),
        "ModelCallRuntime",
        "captureModelCall",
        "handle",
    );
}

pub(in crate::facades) fn emit_runtime_model_call_usage(module: &mut Module) {
    link(
        module,
        false,
        &[Val("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Ty("StreamChunk")], "../stream/chunk.ts");
    link(
        module,
        false,
        &[Ty("OperationStatus"), Ty("SafeErrorRecord")],
        "../observation/event.ts",
    );
    link(
        module,
        false,
        &[Ty("EndProviderAttemptInput")],
        "../observation/report.ts",
    );
    link(
        module,
        false,
        &[
            Val("classifyUsageCoverage"),
            Val("possiblyBilledAttemptsWithoutUsage"),
            Ty("UsageValidationResult"),
            Ty("AttemptUsageReport"),
            Ty("UsageCounters"),
            Ty("UsageCoverage"),
        ],
        "../observation/usage.ts",
    );
    link(
        module,
        false,
        &[Val("decodeUsageValidation")],
        "../observation/usage-counter-runtime.ts",
    );
    hooks(
        module,
        "hooks",
        &[
            "classifyUsageCoverage",
            "possiblyBilledAttemptsWithoutUsage",
            "decodeUsageValidation",
        ],
    );
    Call::Packet {
        loader: "requireRustRuntime",
        bind_runtime: false,
        family: "modelCallUsage",
        slots: &[
            core_composition_shapes::Slot::Text("mergeUsageLowerBounds"),
            core_composition_shapes::Slot::Array(&[
                core_composition_shapes::Slot::Value("attempts"),
                core_composition_shapes::Slot::Value("call"),
            ]),
            core_composition_shapes::Slot::Value("hooks"),
        ],
    }
    .emit(
        module,
        "mergeUsageLowerBounds",
        &[],
        Signature::new(
            vec![
                Parameter::required("attempts", named("UsageCounters")),
                Parameter::required("call", named("UsageCounters")),
            ],
            Type::Intersection(vec![
                named("UsageValidationResult"),
                Type::Object(vec![field("supplemented", named("boolean"), true, false, &[])]),
            ]),
        ),
    );
    Call::Packet {
        loader: "requireRustRuntime",
        bind_runtime: false,
        family: "modelCallUsage",
        slots: &[
            core_composition_shapes::Slot::Text("attemptCoverage"),
            core_composition_shapes::Slot::Array(&[
                core_composition_shapes::Slot::Value("input"),
                core_composition_shapes::Slot::Value("validated"),
            ]),
            core_composition_shapes::Slot::Value("hooks"),
        ],
    }
    .emit(
        module,
        "attemptCoverage",
        &[],
        Signature::new(
            vec![
                Parameter::required("input", named("EndProviderAttemptInput")),
                Parameter::required("validated", named("UsageValidationResult")),
            ],
            named("UsageCoverage"),
        ),
    );
    Call::Packet {
        loader: "requireRustRuntime",
        bind_runtime: false,
        family: "modelCallUsage",
        slots: &[
            core_composition_shapes::Slot::Text("supplementedCoverage"),
            core_composition_shapes::Slot::Array(&[
                core_composition_shapes::Slot::Value("previous"),
                core_composition_shapes::Slot::Value("invalid"),
                core_composition_shapes::Slot::Value("reported"),
            ]),
            core_composition_shapes::Slot::Value("hooks"),
        ],
    }
    .emit(
        module,
        "supplementedCoverage",
        &[],
        Signature::new(
            vec![
                Parameter::required("previous", named("UsageCoverage")),
                Parameter::required("invalid", named("boolean")),
                Parameter::required("reported", named("UsageCounters")),
            ],
            named("UsageCoverage"),
        ),
    );
    Call::Packet {
        loader: "requireRustRuntime",
        bind_runtime: false,
        family: "modelCallUsage",
        slots: &[
            core_composition_shapes::Slot::Text("invalidAttemptUsage"),
            core_composition_shapes::Slot::Array(&[core_composition_shapes::Slot::Value("validated")]),
            core_composition_shapes::Slot::Value("hooks"),
        ],
    }
    .emit(
        module,
        "invalidAttemptUsage",
        &[],
        Signature::new(
            vec![Parameter::required("validated", named("UsageValidationResult"))],
            Type::Union(vec![named("SafeErrorRecord"), named("undefined")]),
        ),
    );
    Call::Packet {
        loader: "requireRustRuntime",
        bind_runtime: false,
        family: "modelCallUsage",
        slots: &[
            core_composition_shapes::Slot::Text("usageValidationError"),
            core_composition_shapes::Slot::Array(&[
                core_composition_shapes::Slot::Value("validated"),
                core_composition_shapes::Slot::Value("owner"),
            ]),
            core_composition_shapes::Slot::Value("hooks"),
        ],
    }
    .emit(
        module,
        "usageValidationError",
        &[],
        Signature::new(
            vec![
                Parameter::required("validated", named("UsageValidationResult")),
                Parameter::required(
                    "owner",
                    Type::Union(vec![crate::render::literal("call"), crate::render::literal("attempt")]),
                ),
            ],
            named("SafeErrorRecord"),
        ),
    );
    Call::Packet {
        loader: "requireRustRuntime",
        bind_runtime: false,
        family: "modelCallUsage",
        slots: &[
            core_composition_shapes::Slot::Text("modelCallCoverage"),
            core_composition_shapes::Slot::Array(&[
                core_composition_shapes::Slot::Value("attempts"),
                core_composition_shapes::Slot::Value("declared"),
                core_composition_shapes::Slot::Value("validated"),
                core_composition_shapes::Slot::Value("preDispatch"),
            ]),
            core_composition_shapes::Slot::Value("hooks"),
        ],
    }
    .emit(
        module,
        "modelCallCoverage",
        &[],
        Signature::new(
            vec![
                Parameter::required("attempts", Type::Array(Box::new(named("AttemptUsageReport")), true)),
                Parameter::required("declared", named("boolean")),
                Parameter::required(
                    "validated",
                    Type::Union(vec![named("UsageValidationResult"), named("undefined")]),
                ),
                Parameter::required("preDispatch", named("boolean")),
            ],
            named("UsageCoverage"),
        ),
    );
    Call::Packet {
        loader: "requireRustRuntime",
        bind_runtime: false,
        family: "modelCallUsage",
        slots: &[
            core_composition_shapes::Slot::Text("billedAttemptsWithoutUsage"),
            core_composition_shapes::Slot::Array(&[
                core_composition_shapes::Slot::Value("attempts"),
                core_composition_shapes::Slot::Value("coverage"),
            ]),
            core_composition_shapes::Slot::Value("hooks"),
        ],
    }
    .emit(
        module,
        "billedAttemptsWithoutUsage",
        &[],
        Signature::new(
            vec![
                Parameter::required("attempts", Type::Array(Box::new(named("AttemptUsageReport")), true)),
                Parameter::required("coverage", named("UsageCoverage")),
            ],
            named("number"),
        ),
    );
    Call::Packet {
        loader: "requireRustRuntime",
        bind_runtime: false,
        family: "modelCallUsage",
        slots: &[
            core_composition_shapes::Slot::Text("finishStatus"),
            core_composition_shapes::Slot::Array(&[core_composition_shapes::Slot::Value("chunk")]),
            core_composition_shapes::Slot::Value("hooks"),
        ],
    }
    .emit(
        module,
        "finishStatus",
        &[],
        Signature::new(
            vec![Parameter::required(
                "chunk",
                applied(
                    "Extract",
                    vec![
                        named("StreamChunk"),
                        Type::Object(vec![field("type", crate::render::literal("finish"), false, false, &[])]),
                    ],
                ),
            )],
            named("OperationStatus"),
        ),
    );
}

pub(in crate::facades) fn emit_runtime_model_metadata_policy(module: &mut Module) {
    link(module, false, &[Ty("ResolvedModelInfo")], "../contract/model-info.ts");
    link(
        module,
        false,
        &[Val("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    Call::Glue {
        loader: "requireRustRuntime",
        loaded: false,
        family: "modelMetadata",
        operation: Some("issue"),
        nested: true,
        hooks: None,
    }
    .emit(
        module,
        "rustModelMetadataIssue",
        &[],
        Signature::new(
            vec![
                Parameter::required("provider", named("string")),
                Parameter::required("model", named("string")),
                Parameter::required("info", named("ResolvedModelInfo")),
            ],
            Type::Union(vec![named("string"), named("null")]),
        ),
    );
}

pub(in crate::facades) fn emit_runtime_model_stream(module: &mut Module) {
    link(module, false, &[Ty("ModelAdapter")], "../contract/adapter.ts");
    link(
        module,
        false,
        &[Val("callConfigEquals"), Ty("CallConfig")],
        "../contract/call-config.ts",
    );
    link(
        module,
        false,
        &[Ty("GenerateOptions")],
        "../contract/generate-options.ts",
    );
    link(module, false, &[Val("isNativeToolSchema")], "../contract/tool.ts");
    link(
        module,
        false,
        &[Ty("ProviderInfo"), Ty("ResolvedModelInfo"), Ty("RuntimeDefaults")],
        "../contract/model-info.ts",
    );
    link(
        module,
        false,
        &[Ty("ResolvedRetryPolicy")],
        "../contract/retry-policy.ts",
    );
    link(module, false, &[Val("normalizeModelFailure")], "../errors/failure.ts");
    link(module, false, &[Val("ModelError")], "../errors/model-error.ts");
    link(
        module,
        false,
        &[Ty("ModelInvocationContext")],
        "../observation/report.ts",
    );
    link(module, false, &[Ty("StreamChunk")], "../stream/chunk.ts");
    link(
        module,
        false,
        &[Val("createRustHost"), Val("runRustTask")],
        "../internal/rust-host/index.ts",
    );
    link(module, false, &[Val("requireModelRuntime")], "./require-runtime.ts");
    link(module, false, &[Val("projectCallInput")], "./model-input-policy.ts");
    link(module, false, &[Val("awaitProviderEffect")], "../internal/rust-host/http-effects.ts");
    link(module, false, &[Val("readAdapterItem")], "./model-stream-host.ts");
    link(module,false,&[Val("summaryReplayFor")],"../internal/rust-host/encoded-run-history.ts");
    link(
        module,
        false,
        &[
            Val("normalizeResolvedModelInfo"),
            Val("projectReplayForAdapter"),
            Val("resolveCallWithModelInfo"),
        ],
        "./model-metadata.ts",
    );
    declare_interface(
        module,
        true,
        "RuntimeAdapterRegistration",
        &[],
        vec![],
        vec![],
        vec![
            field("adapter", named("ModelAdapter"), true, false, &[]),
            field("provider", named("ProviderInfo"), true, false, &[]),
            field("retryPolicy", named("ResolvedRetryPolicy"), true, false, &[]),
            field("pluginId", named("string"), true, true, &[]),
            field("family", named("string"), true, true, &[]),
        ],
    );
    declare_interface(
        module,
        true,
        "PreparedDispatch",
        &[],
        vec![],
        vec![],
        vec![
            field("registration", named("RuntimeAdapterRegistration"), true, false, &[]),
            field("config", named("CallConfig"), true, false, &[]),
            field("modelInfo", named("ResolvedModelInfo"), true, false, &[]),
            field(
                "dispatch",
                Type::Callback(
                    vec![
                        crate::render::Argument {
                            name: "options",
                            ty: named("GenerateOptions"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "context",
                            ty: named("ModelInvocationContext"),
                            rest: false,
                            optional: false,
                        },
                    ],
                    Box::new(applied("AsyncIterable", vec![named("StreamChunk")])),
                ),
                true,
                false,
                &[],
            ),
        ],
    );
    declare_interface(
        module,
        true,
        "AdapterStreamInput",
        &[],
        vec![],
        vec![],
        vec![
            field("options", named("GenerateOptions"), true, false, &[]),
            field("context", named("ModelInvocationContext"), true, false, &[]),
            field(
                "onDispatch",
                Type::Callback(vec![], Box::new(named("void"))),
                true,
                false,
                &[],
            ),
            field("prepared", named("PreparedDispatch"), true, true, &[]),
            field("maxCatalogBytes", named("number"), true, false, &[]),
            field("defaults", named("RuntimeDefaults"), true, false, &[]),
            field(
                "registration",
                Type::Callback(
                    vec![crate::render::Argument {
                        name: "provider",
                        ty: named("string"),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(named("RuntimeAdapterRegistration")),
                ),
                true,
                false,
                &[],
            ),
            field(
                "registeredAdapter",
                Type::Callback(
                    vec![crate::render::Argument {
                        name: "provider",
                        ty: named("string"),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(Type::Union(vec![named("ModelAdapter"), named("undefined")])),
                ),
                true,
                false,
                &[],
            ),
        ],
    );
    core_composition_shapes::host_hooks(
        module,
        "hooks",
        &[
            core_composition_shapes::HostHook::Link(Hook::Value("callConfigEquals")),
            core_composition_shapes::HostHook::Link(Hook::Value("isNativeToolSchema")),
            core_composition_shapes::HostHook::Link(Hook::Value("normalizeModelFailure")),
            core_composition_shapes::HostHook::Link(Hook::Value("ModelError")),
            core_composition_shapes::HostHook::Link(Hook::Value("createRustHost")),
            core_composition_shapes::HostHook::Link(Hook::Value("runRustTask")),
            core_composition_shapes::HostHook::Link(Hook::Value("projectCallInput")),
            core_composition_shapes::HostHook::Link(Hook::Value("readAdapterItem")),
            core_composition_shapes::HostHook::Link(Hook::Value("awaitProviderEffect")),
            core_composition_shapes::HostHook::Link(Hook::Value("normalizeResolvedModelInfo")),
            core_composition_shapes::HostHook::Link(Hook::Value("summaryReplayFor")),
            core_composition_shapes::HostHook::Link(Hook::Value("projectReplayForAdapter")),
            core_composition_shapes::HostHook::Link(Hook::Value("resolveCallWithModelInfo")),
            core_composition_shapes::HostHook::AsyncGeneratorPrototype("asyncGeneratorPrototype"),
        ],
    );
    module.line("export { hooks as adapterHooks }");
    Call::Packet {
        loader: "requireModelRuntime",
        bind_runtime: true,
        family: "modelAdapterStream",
        slots: &[
            core_composition_shapes::Slot::Value("input"),
            core_composition_shapes::Slot::Capabilities(&[
                core_composition_shapes::HostHook::Spread("hooks"),
                core_composition_shapes::HostHook::Property("modelStreamTask", "runtime", "modelStreamTask"),
            ]),
        ],
    }
    .emit(
        module,
        "streamAdapter",
        &["Run one adapter generation through the registry's single failure and cancellation path."],
        Signature::new(
            vec![Parameter::required("input", named("AdapterStreamInput"))],
            applied("AsyncGenerator", vec![named("StreamChunk")]),
        ),
    );
}

pub(in crate::facades) fn emit_runtime_require_runtime(module: &mut Module) {
    link(
        module,
        false,
        &[Val("runRustPolicy"), Ty("PolicyFault")],
        "../internal/rust-host/policy.ts",
    );
    link(
        module,
        false,
        &[Val("getRustRuntime"), Ty("RustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    let required = [
        "modelStreamTask",
        "failoverCooldown",
        "modelRuntimeDecision",
        "modelInputPlan",
        "modelMetadataPlan",
    ];
    declare_alias(
        module,
        false,
        "RequiredBinding",
        &[],
        vec![],
        Type::Union(required.into_iter().map(crate::render::literal).collect()),
    );
    declare_alias(
        module,
        false,
        "ModelRuntime",
        &[],
        vec![],
        Type::Intersection(vec![
            named("RustRuntime"),
            applied(
                "Required",
                vec![applied("Pick", vec![named("RustRuntime"), named("RequiredBinding")])],
            ),
        ]),
    );
    core_composition_shapes::require_members(
        module,
        "requireModelRuntime",
        "getRustRuntime",
        "ModelRuntime",
        &required,
        "The @alvin0/ai-agent-sdk-core package requires the Rust runtime",
    );
    let argument = |name, ty| crate::render::Argument {
        name,
        ty,
        rest: false,
        optional: false,
    };
    core_composition_shapes::require_policy(
        module,
        "modelRuntimePolicy",
        Signature {
            generic: vec![Generic {
                name: "T",
                constraint: None,
                default: None,
            }],
            params: vec![
                Parameter::required("operation", named("string")),
                Parameter::required("input", named("unknown")),
                Parameter::optional(
                    "effect",
                    Type::Callback(
                        vec![argument("kind", named("string")), argument("payload", named("unknown"))],
                        Box::new(named("unknown")),
                    ),
                ),
                Parameter::optional(
                    "rehydrate",
                    Type::Callback(
                        vec![argument("fault", named("PolicyFault"))],
                        Box::new(named("unknown")),
                    ),
                ),
            ],
            result: named("T"),
        },
        "getRustRuntime",
        "modelRuntimePolicy",
        "runRustPolicy",
        "The @alvin0/ai-agent-sdk-core package requires the Rust runtime for model policy",
    );
}

pub(in crate::facades) fn emit_runtime_runtime_decisions(module: &mut Module) {
    link(module, false, &[Val("requireModelRuntime")], "./require-runtime.ts");
    core_composition_shapes::local_opcodes(
        module,
        "decisions",
        &core_composition_decision_codes::MODEL_RUNTIME_DECISIONS,
    );
    core_composition_shapes::numeric_lookup(
        module,
        "modelRuntimeDecision",
        Signature::new(
            vec![
                Parameter::required("operation", Type::KeyOf(Box::new(Type::Query("decisions")))),
                Parameter::rest(
                    "facts",
                    Type::Array(
                        Box::new(Type::Callback(
                            vec![],
                            Box::new(Type::Union(vec![named("boolean"), named("number")])),
                        )),
                        true,
                    ),
                ),
            ],
            named("number"),
        ),
        "requireModelRuntime",
        "modelRuntimeDecision",
        "decisions",
    );
}

pub(in crate::facades) fn emit_runtime_runtime_stream_host(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("GenerateOptions")],
        "../contract/generate-options.ts",
    );
    link(module, false, &[Val("awaitProviderEffect")], "../internal/rust-host/http-effects.ts");
    link(module, false, &[Val("snapshotPlain")], "../internal/rust-host/plain.ts");
    link(module, false, &[Val("waitForTimer")], "../internal/rust-host/host.ts");
    link(module, false, &[Val("AgentSdkError")], "../errors/agent-sdk-error.ts");
    link(module, false, &[Val("ModelError")], "../errors/model-error.ts");
    link(
        module,
        false,
        &[Ty("RustCallback")],
        "../internal/rust-host/index.ts",
    );
    link(module, false, &[Val("requireModelRuntime")], "./require-runtime.ts");
    link(module, false, &[Ty("StreamChunk")], "../stream/chunk.ts");
    declare_alias(
        module,
        false,
        "Plan",
        &[],
        vec![],
        Type::Union(vec![
            Type::Object(vec![
                field("kind", crate::render::literal("retry"), true, false, &[]),
                field("always", named("boolean"), true, false, &[]),
                field("hasSignal", named("boolean"), true, false, &[]),
                field("cap", named("number"), true, false, &[]),
                field("maxRetries", named("number"), true, false, &[]),
                field(
                    "retryableCodes",
                    Type::Array(Box::new(named("string")), true),
                    true,
                    false,
                    &[],
                ),
                field("initialDelayMs", named("number"), true, false, &[]),
                field("maxDelayMs", named("number"), true, false, &[]),
                field("jitterRatio", named("number"), true, false, &[]),
            ]),
            Type::Object(vec![
                field("kind", crate::render::literal("failover"), true, false, &[]),
                field("order", Type::Array(Box::new(named("number")), true), true, false, &[]),
            ]),
        ]),
    );
    declare_alias(
        module,
        false,
        "Member",
        &[],
        vec![],
        Type::Union(vec![named("number"), named("undefined")]),
    );
    declare_interface(
        module,
        false,
        "StreamHost",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "teardownTimeoutMs",
                Type::Union(vec![named("number"), named("undefined")]),
                true,
                true,
                &[],
            ),
            crate::render::Member {
                name: "open",
                ty: Type::Callback(
                    vec![crate::render::Argument {
                        name: "member",
                        ty: named("Member"),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(applied("AsyncIterable", vec![named("StreamChunk")])),
                ),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
            field(
                "effects",
                applied(
                    "Readonly",
                    vec![applied("Record", vec![named("string"), named("RustCallback")])],
                ),
                true,
                false,
                &[],
            ),
            crate::render::Member {
                name: "transform",
                ty: Type::Callback(
                    vec![
                        crate::render::Argument {
                            name: "chunk",
                            ty: named("StreamChunk"),
                            rest: false,
                            optional: false,
                        },
                        crate::render::Argument {
                            name: "member",
                            ty: named("Member"),
                            rest: false,
                            optional: false,
                        },
                    ],
                    Box::new(named("StreamChunk")),
                ),
                format: crate::render::MemberFormat::Method,
                optional: true,
                docs: &[],
            },
        ],
    );
    core_composition_shapes::host_hooks(
        module,
        "hooks",
        &[
            core_composition_shapes::HostHook::Link(Hook::Value("waitForTimer")),
            core_composition_shapes::HostHook::Link(Hook::Value("snapshotPlain")),
            core_composition_shapes::HostHook::Link(Hook::Value("awaitProviderEffect")),
            core_composition_shapes::HostHook::Link(Hook::Value("AgentSdkError")),
            core_composition_shapes::HostHook::Link(Hook::Value("ModelError")),
            core_composition_shapes::HostHook::AsyncGeneratorPrototype("asyncGeneratorPrototype"),
        ],
    );
    Call::Packet {
        loader: "requireModelRuntime",
        bind_runtime: false,
        family: "modelAttemptStream",
        slots: &[
            core_composition_shapes::Slot::Value("options"),
            core_composition_shapes::Slot::Value("plan"),
            core_composition_shapes::Slot::Value("host"),
            core_composition_shapes::Slot::Value("hooks"),
        ],
    }
    .emit(
        module,
        "modelAttemptStream",
        &[],
        Signature::new(
            vec![
                Parameter::required("options", named("GenerateOptions")),
                Parameter::required("plan", named("Plan")),
                Parameter::required("host", named("StreamHost")),
            ],
            applied("AsyncGenerator", vec![named("StreamChunk")]),
        ),
    );
}

pub(in crate::facades) fn emit_runtime_with_failover(module: &mut Module) {
    use crate::contracts::runtime::with_failover::{FailoverEvent, FailoverMember, WithFailoverOptions};
    use core_composition_shapes::{HostHook, Slot};
    link(module, false, &[Val("ModelAdapter")], "../contract/adapter.ts");
    link(
        module,
        false,
        &[Val("normalizeModelFailure"), Ty("ModelFailure")],
        "../errors/failure.ts",
    );
    link(
        module,
        false,
        &[Val("createRustHost"), Val("runRustTask")],
        "../internal/rust-host/index.ts",
    );
    link(
        module,
        false,
        &[Val("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Val("freezeMessage")], "../message/message.ts");
    link(module, false, &[Val("systemMonotonicNow")], "../platform/adapter.ts");
    link(module, false, &[Val("modelAttemptStream")], "./runtime-stream-host.ts");
    module.item::<FailoverMember>();
    module.item::<FailoverEvent>();
    module.item::<WithFailoverOptions>();
    module.module_docs(&["Default member cooldowns. Provider retry-after applies to quota and rate limits."]);
    core_composition_shapes::frozen_number_defaults(
        module,
        "FAILOVER_POLICY",
        core_composition_failover::FAILOVER_POLICY
            .into_iter()
            .map(|(key, value)| {
                (
                    key,
                    value,
                    matches!(key, "authCooldownMs" | "quotaCooldownMs" | "maxCooldownMs"),
                )
            }),
    );
    core_composition_shapes::abstract_subclass(module, false, "FailoverAdapter", "ModelAdapter");
    core_composition_shapes::host_hooks(
        module,
        "hooks",
        &[
            HostHook::Link(Hook::Value("FailoverAdapter")),
            HostHook::Link(Hook::Value("normalizeModelFailure")),
            HostHook::Link(Hook::Value("createRustHost")),
            HostHook::Link(Hook::Value("runRustTask")),
            HostHook::Link(Hook::Value("freezeMessage")),
            HostHook::Link(Hook::Value("systemMonotonicNow")),
            HostHook::Link(Hook::Value("modelAttemptStream")),
            HostHook::AsyncGeneratorPrototype("asyncGeneratorPrototype"),
        ],
    );
    for (name, operation, result, comments) in [
        (
            "defaultShouldFailover",
            "shouldFailover",
            "boolean",
            &["The default {@link WithFailoverOptions.shouldFailover}."][..],
        ),
        (
            "defaultFailoverCooldownMs",
            "cooldown",
            "number",
            &["The default {@link WithFailoverOptions.cooldownMs}."][..],
        ),
    ] {
        Call::Glue {
            loader: "requireRustRuntime",
            loaded: false,
            family: "failover",
            operation: Some(operation),
            nested: false,
            hooks: None,
        }
        .emit(
            module,
            name,
            comments,
            Signature::new(
                vec![Parameter::required("failure", named("ModelFailure"))],
                named(result),
            ),
        );
    }
    Call::Packet {
        loader: "requireRustRuntime",
        bind_runtime: true,
        family: "failover",
        slots: &[
            Slot::Text("new"),
            Slot::Value("members"),
            Slot::Value("options"),
            Slot::Capabilities(&[
                HostHook::Spread("hooks"),
                HostHook::Property("modelStreamTask", "runtime", "modelStreamTask"),
            ]),
        ],
    }
    .emit(
        module,
        "withFailover",
        &[
            "Serve one route from an ordered list of adapters, moving a call to the next",
            "member when one fails before streaming content (expired or rejected",
            "credentials, exhausted quota, rate limit, outage). Members should serve",
            "equivalent models: a call keeps the request it was built for.",
            "@param members - in priority order; the first available one serves each call.",
            "@param options - failover and cooldown policy, and an observer.",
            "@returns an adapter to register under the failover route.",
        ],
        Signature::new(
            vec![
                Parameter::required("members", Type::Array(Box::new(named("FailoverMember")), true)),
                Parameter::defaulted("options", named("WithFailoverOptions"), DefaultValue::EmptyObject),
            ],
            named("ModelAdapter"),
        ),
    );
}

pub(in crate::facades) fn emit_runtime_with_retry(module: &mut Module) {
    module.module_docs(&["Retry as an adapter DECORATOR.", "", "In deepseek-harness this was a plugin on the agent loop's failed-step hook,", "which let it restart a whole step and recover its attempt count from a durable", "session log. A standalone SDK has neither, so retry moves down to the adapter", "and holds its attempt count in the call's own closure.", "", "That relocation brings one hard constraint, and it is the thing to understand", "about this module: a retry may only happen before response content is yielded.", "Provisional usage snapshots are the only exception. Once a text delta has reached the consumer, re-running the", "request would replay those tokens and the consumer would render them twice.", "So a failure that arrives mid-stream is forwarded, not retried  Erecovering", "from it requires re-running the whole turn, which only the caller can decide.", "", "@module ai-agent-sdk/core/runtime/with-retry"]);
    link(module, false, &[Val("ModelAdapter")], "../contract/adapter.ts");
    link(
        module,
        false,
        &[Val("resolveRetryPolicy"), Ty("RetryPolicyConfig")],
        "../contract/retry-policy.ts",
    );
    link(module, false, &[Ty("ModelFailure")], "../errors/failure.ts");
    link(
        module,
        false,
        &[Val("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Val("awaitProviderEffect")], "../internal/rust-host/http-effects.ts");
    link(module, false, &[Val("modelAttemptStream")], "./runtime-stream-host.ts");
    declare_interface(
        module,
        true,
        "RetryAttempt",
        &["One retry that is about to be waited out."],
        vec![],
        vec![],
        vec![
            field(
                "provider",
                named("string"),
                true,
                false,
                &["The route whose call failed."],
            ),
            field("attempt", named("number"), true, false, &["1-based retry number."]),
            field(
                "maxRetries",
                Type::Union(vec![named("number"), named("undefined")]),
                true,
                false,
                &["Retry ceiling, or `undefined` under an `always` policy."],
            ),
            field(
                "failure",
                named("ModelFailure"),
                true,
                false,
                &["The failure being recovered from."],
            ),
            field(
                "delayMs",
                named("number"),
                true,
                false,
                &["How long the decorator will wait before re-dispatching."],
            ),
        ],
    );
    declare_interface(
        module,
        true,
        "WithRetryOptions",
        &["Options for {@link withRetry}."],
        vec![],
        vec![],
        vec![
            field(
                "policy",
                named("RetryPolicyConfig"),
                false,
                true,
                &[
                    "Policy to apply. Omission uses the wrapped adapter's own per-route policy,",
                    "falling back to the shared defaults.",
                ],
            ),
            field(
                "random",
                Type::Callback(vec![], Box::new(named("number"))),
                false,
                true,
                &["Sample in `[0, 1)` for jitter; injectable so tests can be deterministic."],
            ),
            field(
                "onRetry",
                Type::Callback(
                    vec![crate::render::Argument {
                        name: "attempt",
                        ty: named("RetryAttempt"),
                        rest: false,
                        optional: false,
                    }],
                    Box::new(named("void")),
                ),
                false,
                true,
                &["Observe each scheduled retry  Ethe hook for logging and metrics."],
            ),
            field(
                "teardownTimeoutMs",
                named("number"),
                false,
                true,
                &["Maximum wait while closing an unsuccessful attempt. Defaults to 30s."],
            ),
            field(
                "bufferReasoningPrefix",
                Type::Union(vec![
                    named("boolean"),
                    Type::Object(vec![field("maxChunks", named("number"), true, false, &[])]),
                ]),
                false,
                true,
                &[
                    "Keep an attempt retryable while it has only streamed reasoning.",
                    "",
                    "Reasoning models open a reasoning block before any answer, so by default",
                    "the retry window closes there and a provider failure while the model is",
                    "still thinking cannot be retried. With this on, reasoning chunks are held",
                    "back until the first answer or tool chunk (or the end), then released in",
                    "order; a failure before that discards them and retries cleanly, so the",
                    "consumer never sees a failed attempt's reasoning twice. The cost is that",
                    "reasoning is not shown live. `true` holds up to 4096 chunks; past the cap",
                    "the attempt is forwarded as usual and retry stops applying.",
                ],
            ),
        ],
    );
    core_composition_shapes::abstract_subclass(module, false, "RetryingAdapter", "ModelAdapter");
    core_composition_shapes::host_hooks(
        module,
        "hooks",
        &[
            core_composition_shapes::HostHook::Link(Hook::Value("RetryingAdapter")),
            core_composition_shapes::HostHook::Link(Hook::Value("resolveRetryPolicy")),
            core_composition_shapes::HostHook::Link(Hook::Value("modelAttemptStream")),
            core_composition_shapes::HostHook::Link(Hook::Value("awaitProviderEffect")),
            core_composition_shapes::HostHook::AsyncGeneratorPrototype("asyncGeneratorPrototype"),
        ],
    );
    Call::Glue {
        loader: "requireRustRuntime",
        loaded: false,
        family: "retryAdapter",
        operation: None,
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "withRetry",
        &[
            "Wrap an adapter so eligible transient failures are retried with bounded",
            "exponential backoff and jitter.",
            "",
            "Only failures that occur BEFORE the first chunk reaches the consumer are",
            "retried; see the module note for why.",
            "@param adapter - the adapter to wrap; its metadata methods are delegated unchanged.",
            "@param options - policy, jitter source, and retry observer.",
            "@returns a new adapter with retry behaviour; the original is unmodified.",
        ],
        Signature::new(
            vec![
                Parameter::required("adapter", named("ModelAdapter")),
                Parameter::defaulted("options", named("WithRetryOptions"), DefaultValue::EmptyObject),
            ],
            named("ModelAdapter"),
        ),
    );
}

pub(in crate::facades) fn emit_runtime_model_stream_host(module: &mut Module) {
    link(module, false, &[Ty("StreamChunk")], "../stream/chunk.ts");
    module.module_docs(&["Await the host iterator and its yielded value in a single effect."]);
    let flag = |value: bool| Type::Literal(value.to_string());
    let row = |done, failed: Option<bool>, value| {
        let mut fields = vec![field("done", flag(done), false, false, &[])];
        if let Some(failed) = failed {
            fields.push(field("failed", flag(failed), false, false, &[]));
        }
        fields.push(field("value", named(value), false, false, &[]));
        Type::Object(fields)
    };
    core_composition_shapes::pull_async_iterator(
        module,
        "readAdapterItem",
        Signature::new(
            vec![Parameter::required(
                "iterator",
                applied("AsyncIterator", vec![named("StreamChunk")]),
            )],
            applied(
                "Promise",
                vec![Type::Union(vec![
                    row(true, None, "undefined"),
                    row(false, Some(false), "StreamChunk"),
                    row(false, Some(true), "unknown"),
                ])],
            ),
        ),
        named("StreamChunk"),
    );
}

pub(in crate::facades) fn emit_runtime_model_call_config(module: &mut Module) {
    use crate::contracts::runtime::model_call_config::ModelCallHost;
    use core_composition_shapes::Hooks;
    for (name, path) in [
        ("requireRustRuntime", "../internal/rust-runtime/index.ts"),
        ("ModelCallAttempts", "./model-call-attempts.ts"),
        ("deepFreeze", "../primitives/freeze.ts"),
    ] {
        link(module, false, &[Val(name)], path);
    }
    link(
        module,
        false,
        &[Ty("ModelInvocationContext")],
        "../observation/report.ts",
    );
    link(module, false, &[Ty("JsonObject")], "../primitives/json.ts");
    link(
        module,
        false,
        &[Ty("ObservationRunScope")],
        "../observation/context.ts",
    );
    link(
        module,
        false,
        &[Val("safeErrorRecord"), Ty("ObservationEvent")],
        "../observation/event.ts",
    );
    link(
        module,
        false,
        &[
            Val("NOOP_OBSERVATION_PORT"),
            Val("createCoreSpan"),
            Ty("DeliveryMode"),
            Ty("ObservationPort"),
            Ty("ObservationSpan"),
        ],
        "../observation/port.ts",
    );
    link(
        module,
        false,
        &[
            Val("scopeFor"),
            Val("validParent"),
            Ty("DeliveryTracker"),
        ],
        "./model-call-support.ts",
    );
    link(
        module,
        false,
        &[Ty("CreateModelCallHandleOptions")],
        "./model-call-handle.ts",
    );
    module.item::<ModelCallHost>();
    core_composition_shapes::member_effect(
        module,
        "captureObservation",
        Signature::new(
            vec![
                Parameter::required("port", named("ObservationPort")),
                Parameter::required("event", named("ObservationEvent")),
            ],
            named("void"),
        ),
        "",
        "capture",
        "capture",
    );
    link(module, false, &[Val("entropySource")], "../internal/rust-host/platform-effects.ts");
    hooks(
        module,
        "hooks",
        &[
            "captureObservation",
            "ModelCallAttempts",
            "deepFreeze",
            "entropySource",
            "safeErrorRecord",
            "NOOP_OBSERVATION_PORT",
            "createCoreSpan",
            "scopeFor",
            "validParent",
        ],
    );
    Call::Glue {
        loader: "requireRustRuntime",
        loaded: false,
        family: "captureModelCall",
        operation: None,
        nested: false,
        hooks: Some(Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "captureModelCall",
        &[],
        Signature::new(
            vec![Parameter::required("input", named("CreateModelCallHandleOptions"))],
            named("ModelCallHost"),
        ),
    );
}

pub(in crate::facades) fn emit_runtime_model_call_support(module: &mut Module) {
    use core_composition_shapes::{Hooks, Slot};
    link(
        module,
        false,
        &[Val("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Val("observationEffect")],
        "../internal/rust-host/observation.ts",
    );
    link(module, false, &[Val("deepFreeze")], "../primitives/freeze.ts");
    link(module, false, &[Ty("StreamChunk")], "../stream/chunk.ts");
    link(
        module,
        false,
        &[
            Val("createObservationRunScope"),
            Val("isSpanId"),
            Val("isTraceId"),
            Ty("CorrelationContext"),
            Ty("ObservationRunScope"),
        ],
        "../observation/context.ts",
    );
    link(
        module,
        false,
        &[Val("safeErrorRecord"), Ty("SafeErrorRecord")],
        "../observation/event.ts",
    );
    link(
        module,
        false,
        &[
            Val("createCoreSpan"),
            Val("disabledDeliverySummary"),
            Val("NOOP_OBSERVATION_PORT"),
            Val("snapshotObservationSpan"),
            Ty("CaptureReceipt"),
            Ty("DeliveryMode"),
            Ty("ObservationBoundary"),
            Ty("ObservationDeliverySummary"),
            Ty("ObservationPort"),
            Ty("ObservationSpan"),
        ],
        "../observation/port.ts",
    );
    declare_interface(
        module,
        true,
        "DeliveryTracker",
        &[],
        vec![],
        vec![],
        vec![
            field("accepted", named("number"), false, false, &[]),
            field("rejected", named("number"), false, false, &[]),
            field("pending", named("number"), false, false, &[]),
            field("reached", named("ObservationBoundary"), false, false, &[]),
            field("lastFailure", named("SafeErrorRecord"), false, true, &[]),
        ],
    );
    hooks(
        module,
        "hooks",
        &[
            "observationEffect",
            "deepFreeze",
            "createObservationRunScope",
            "isSpanId",
            "isTraceId",
            "safeErrorRecord",
            "createCoreSpan",
            "disabledDeliverySummary",
            "NOOP_OBSERVATION_PORT",
            "snapshotObservationSpan",
        ],
    );
    core_composition_shapes::lazy_resource(module, "scopes", "scopeCache", "requireRustRuntime", "newWeakMap");
    let arg = Parameter::required;
    let opt = Parameter::optional;
    let maybe = |ty| Type::Union(vec![ty, named("undefined")]);
    let tracker = || arg("tracker", named("DeliveryTracker"));
    let port = || arg("port", named("ObservationPort"));
    let glue = |operation| Call::Glue {
        loader: "requireRustRuntime",
        loaded: false,
        family: "modelCallSupport",
        operation: Some(operation),
        nested: true,
        hooks: Some(Hooks::Reference("hooks")),
    };
    for (operation, signature) in [
        (
            "elapsedWithin",
            Signature::new(
                vec![
                    arg("start", named("number")),
                    arg("at", named("number")),
                    arg("durationMs", named("number")),
                ],
                named("number"),
            ),
        ),
        ("nowMonotonic", Signature::new(vec![], named("number"))),
        (
            "safeFailureFromFinish",
            Signature::new(
                vec![
                    arg(
                        "chunk",
                        applied(
                            "Extract",
                            vec![
                                named("StreamChunk"),
                                Type::Object(vec![field("type", crate::render::literal("finish"), false, false, &[])]),
                            ],
                        ),
                    ),
                    opt(
                        "isRetryable",
                        Type::Callback(
                            vec![crate::render::Argument {
                                name: "code",
                                ty: named("string"),
                                rest: false,
                                optional: false,
                            }],
                            Box::new(named("boolean")),
                        ),
                    ),
                ],
                maybe(named("SafeErrorRecord")),
            ),
        ),
        (
            "applyReceipt",
            Signature::new(
                vec![
                    tracker(),
                    arg("receipt", named("CaptureReceipt")),
                    arg("critical", named("boolean")),
                ],
                named("void"),
            ),
        ),
        (
            "deliverySummary",
            Signature::new(
                vec![port(), arg("mode", named("DeliveryMode")), tracker()],
                named("ObservationDeliverySummary"),
            ),
        ),
        (
            "validParent",
            Signature::new(
                vec![arg(
                    "value",
                    maybe(applied("Partial", vec![named("CorrelationContext")])),
                )],
                maybe(named("CorrelationContext")),
            ),
        ),
        (
            "openContainedSpan",
            Signature::new(
                vec![
                    port(),
                    arg(
                        "input",
                        Type::Indexed(
                            Box::new(applied(
                                "Parameters",
                                vec![Type::Indexed(
                                    Box::new(named("ObservationPort")),
                                    Box::new(crate::render::literal("openSpan")),
                                )],
                            )),
                            Box::new(Type::Literal("0".to_owned())),
                        ),
                    ),
                    tracker(),
                ],
                named("ObservationSpan"),
            ),
        ),
    ] {
        glue(operation).emit(module, operation, &[], signature);
    }
    Call::Packet {
        loader: "requireRustRuntime",
        bind_runtime: false,
        family: "modelCallSupport",
        slots: &[
            Slot::Text("scopeFor"),
            Slot::Array(&[
                Slot::Resource("scopeCache"),
                Slot::Value("key"),
                Slot::Value("runId"),
                Slot::Value("supplied"),
            ]),
            Slot::Value("hooks"),
        ],
    }
    .emit(
        module,
        "scopeFor",
        &[],
        Signature::new(
            vec![
                arg("key", named("object")),
                arg("runId", maybe(named("string"))),
                opt("supplied", named("ObservationRunScope")),
            ],
            named("ObservationRunScope"),
        ),
    );
}

pub(in crate::facades) fn emit_runtime_model_call_runtime(module: &mut Module) {
    use core_composition_shapes::{Class, HostHook, Initializer, Method, MethodCall, Slot};
    for (name, path) in [
        ("registerModelRead", "../internal/rust-host/run-model-cursor.ts"),
        ("observationAsyncEffect", "../internal/rust-host/observation.ts"),
        ("requireRustRuntime", "../internal/rust-runtime/index.ts"),
        ("requireModelRuntime", "./require-runtime.ts"),
        ("trackUsageReportRow", "../observation/usage-report-rows.ts"),
        ("deepFreeze", "../primitives/freeze.ts"),
        ("safeErrorRecord", "../observation/event.ts"),
    ] {
        link(module, false, &[Val(name)], path);
    }
    link(module, false, &[Ty("StreamChunk")], "../stream/chunk.ts");
    link(
        module,
        false,
        &[
            Val("ModelCallObservationError"),
            Ty("ModelCallHandle"),
            Ty("ModelCallReport"),
        ],
        "../observation/report.ts",
    );
    link(module, false, &[Val("NOOP_OBSERVATION_PORT"), Val("disabledDeliverySummary")], "../observation/port.ts");
    link(module, false, &[Ty("captureModelCall")], "./model-call-config.ts");
    core_composition_shapes::multiline_hooks(
        module,
        "hooks",
        &[
            HostHook::Link(Hook::Value("registerModelRead")),
            HostHook::Link(Hook::Value("observationAsyncEffect")),
            HostHook::Link(Hook::Value("trackUsageReportRow")),
            HostHook::Link(Hook::Value("deepFreeze")),
            HostHook::Link(Hook::Value("safeErrorRecord")),
            HostHook::Link(Hook::Value("NOOP_OBSERVATION_PORT")),
            HostHook::Link(Hook::Value("disabledDeliverySummary")),
            HostHook::Link(Hook::Value("ModelCallObservationError")),
            HostHook::AsyncGeneratorPrototype("asyncGeneratorPrototype"),
        ],
    );
    core_composition_shapes::lazy_resource(module, "activeIterators", "active", "requireRustRuntime", "newWeakMap");
    Call::Packet {
        loader: "requireRustRuntime",
        bind_runtime: false,
        family: "unsettledModelCall",
        slots: &[Slot::Resource("active"), Slot::Value("iterator")],
    }
    .emit(
        module,
        "snapshotUnsettledModelCall",
        &[],
        Signature::new(
            vec![Parameter::required(
                "iterator",
                applied("AsyncIterator", vec![named("StreamChunk")]),
            )],
            Type::Union(vec![named("ModelCallReport"), named("undefined")]),
        ),
    );
    let model_call_host = || applied("ReturnType", vec![Type::Query("captureModelCall")]);
    Class {
        name: "ModelCallRuntime",
        exported: true,
        parent: None,
        contract: None,
        comments: &[],
        fields: vec![],
        signature: Signature::new(vec![Parameter::required("host", model_call_host())], named("void")),
        parameter_properties: &[],
        load: None,
        initializer: Initializer::Stored {
            field: "host",
            ty: model_call_host(),
        },
        methods: vec![Method {
            name: "handle",
            signature: Signature::new(vec![], named("ModelCallHandle")),
            comments: &[],
            call: MethodCall::Operation(Call::Packet {
                loader: "requireRustRuntime",
                bind_runtime: false,
                family: "newModelCall",
                slots: &[
                    Slot::Receiver("host"),
                    Slot::Capabilities(&[
                        HostHook::Spread("hooks"),
                        HostHook::Resource("activeIterators", "active"),
                        HostHook::RuntimeBinding("modelStreamTask", "requireModelRuntime", "modelStreamTask"),
                    ]),
                ],
            }),
            getter: false,
            returns: true,
        }],
    }
    .emit(module);
}
