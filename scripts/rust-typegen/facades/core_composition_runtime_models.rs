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
    link(module, false, &[Val("deepFreeze")], "../primitives/freeze.ts");
    attempt_packets::emit(module);
    module.line("export { attemptStart, attemptEnd, attemptReport, retryEvent }");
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
    link(module, false, &[Val("bindModelCall")], "../internal/rust-host/run-model-io.ts");
    module.item::<crate::contracts::runtime::model_call_handle::CreateModelCallHandleOptions>();
    Call::Forward("bindModelCall").emit(
        module,
        "createModelCallHandle",
        &[],
        Signature::new(
            vec![Parameter::required("input", named("CreateModelCallHandleOptions"))],
            named("ModelCallHandle"),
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
    link(module, false, &[Val("bindAdapterStream")], "../internal/rust-host/run-engine-registry.ts");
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
    Call::Forward("bindAdapterStream").emit(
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

pub(in crate::facades) fn emit_runtime_model_call_support(module: &mut Module) {
    link(module, true, &[Val("scopeFor")], "../internal/rust-host/run-engine-model.ts");
}

pub(in crate::facades) fn emit_runtime_model_call_runtime(module: &mut Module) {
    link(module, true, &[Val("snapshotUnsettledModelCall")], "../internal/rust-host/run-model-io.ts");
}
