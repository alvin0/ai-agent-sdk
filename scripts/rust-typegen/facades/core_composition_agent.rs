use super::*;

pub(in crate::facades) fn emit_composition_agent_author(module: &mut Module) {
    alias(
        module,
        "import",
        &[
            ("cloneAgent", "cloneAdvancedAgent", false),
            ("defineAgent", "defineAdvancedAgent", false),
            ("AgentDefinition", "AgentDefinition", true),
            ("AgentDefinitionInput", "AgentDefinitionInput", true),
            ("CloneAgentOverrides", "CloneAgentOverrides", true),
            ("DefinedAgent", "DefinedAgent", true),
        ],
        Some("../../agent/define/definition.ts"),
    );
    link(
        module,
        false,
        &[Val("objectValue"), Val("ownData")],
        "../common/data.ts",
    );
    link(
        module,
        false,
        &[Val("cloneRuntimeAgentDefinition"), Val("defineRuntimeAgentDefinition")],
        "./definition.ts",
    );
    link(
        module,
        false,
        &[Ty("RuntimeAgentDefinition"), Ty("RuntimeAgentDefinitionInput")],
        "./types.ts",
    );
    link(
        module,
        false,
        &[Val("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    hooks(
        module,
        "hooks",
        &[
            "objectValue",
            "ownData",
            "defineRuntimeAgentDefinition",
            "cloneRuntimeAgentDefinition",
            "defineAdvancedAgent",
            "cloneAdvancedAgent",
        ],
    );
    Function {
        name: "defineAgent",
        comments: &[],
        overloads: vec![
            Signature::new(
                vec![Parameter::required("input", named("RuntimeAgentDefinitionInput"))],
                named("RuntimeAgentDefinition"),
            ),
            Signature::new(
                vec![Parameter::required("input", named("AgentDefinitionInput"))],
                named("DefinedAgent"),
            ),
        ],
        signature: Signature::new(
            vec![Parameter::required(
                "input",
                Type::Union(vec![
                    named("AgentDefinitionInput"),
                    named("RuntimeAgentDefinitionInput"),
                ]),
            )],
            Type::Union(vec![named("DefinedAgent"), named("RuntimeAgentDefinition")]),
        ),
        body: Body::CoreGlue {
            family: "compositionAgentAuthor",
            operation: "define",
            extra: &["hooks"],
            wrap: None,
        },
    }
    .emit(module);
    Function {
        name: "cloneAgent",
        comments: &[],
        overloads: vec![
            Signature::new(
                vec![
                    Parameter::required("source", named("AgentDefinition")),
                    Parameter::required("overrides", named("CloneAgentOverrides")),
                ],
                named("DefinedAgent"),
            ),
            Signature::new(
                vec![
                    Parameter::required("source", named("RuntimeAgentDefinition")),
                    Parameter::required(
                        "overrides",
                        Type::Intersection(vec![
                            applied(
                                "Partial",
                                vec![applied(
                                    "Omit",
                                    vec![named("RuntimeAgentDefinitionInput"), crate::render::literal("id")],
                                )],
                            ),
                            Type::Object(vec![field("id", named("string"), true, false, &[])]),
                        ]),
                    ),
                ],
                named("RuntimeAgentDefinition"),
            ),
        ],
        signature: Signature::new(
            vec![
                Parameter::required(
                    "source",
                    Type::Union(vec![named("AgentDefinition"), named("RuntimeAgentDefinition")]),
                ),
                Parameter::required(
                    "overrides",
                    Type::Union(vec![
                        named("CloneAgentOverrides"),
                        Type::Intersection(vec![
                            applied(
                                "Partial",
                                vec![applied(
                                    "Omit",
                                    vec![named("RuntimeAgentDefinitionInput"), crate::render::literal("id")],
                                )],
                            ),
                            Type::Object(vec![field("id", named("string"), true, false, &[])]),
                        ]),
                    ]),
                ),
            ],
            Type::Union(vec![named("DefinedAgent"), named("RuntimeAgentDefinition")]),
        ),
        body: Body::CoreGlue {
            family: "compositionAgentAuthor",
            operation: "clone",
            extra: &["hooks"],
            wrap: None,
        },
    }
    .emit(module);
}

pub(in crate::facades) fn emit_composition_agent_instructions(module: &mut Module) {
    link(module, true, &[], "../../agent/define/instructions.ts");
}

pub(in crate::facades) fn emit_composition_agent_native_tools(module: &mut Module) {
    link(
        module,
        false,
        &[Ty("NativeToolSchema"), Ty("ToolChoice")],
        "../../contract/tool.ts",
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
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Val("deepFreeze")], "../../primitives/freeze.ts");
    link(
        module,
        false,
        &[Val("arrayData"), Val("objectValue"), Val("ownData")],
        "../common/data.ts",
    );
    link(module, false, &[Val("cloneJsonObject")], "../common/json-data.ts");
    hooks(
        module,
        "hooks",
        &[
            "AgentSdkError",
            "deepFreeze",
            "arrayData",
            "objectValue",
            "ownData",
            "cloneJsonObject",
        ],
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionNativeTools",
        operation: None,
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "captureNativeTools",
        &["Validate and detach provider-native configuration before model resolution/dispatch."],
        Signature::new(
            vec![Parameter::required("value", named("unknown"))],
            Type::Array(Box::new(named("NativeToolSchema")), true),
        ),
    );
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionNativeTools",
        slots: &[
            core_composition_shapes::Slot::Value("value"),
            core_composition_shapes::Slot::Value("hooks"),
            core_composition_shapes::Slot::Bool(true),
        ],
    }
    .emit(
        module,
        "captureToolChoice",
        &[],
        Signature::new(
            vec![Parameter::required("value", named("unknown"))],
            Type::Union(vec![named("ToolChoice"), named("undefined")]),
        ),
    );
}

pub(in crate::facades) fn emit_composition_agent_session_config(module: &mut Module) {
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Val("codeModeSourceIds")],
        "../../agent/tool/program-grant.ts",
    );
    link(
        module,
        false,
        &[Val("managedLifecycleOptions")],
        "../../agent/hooks/session.ts",
    );
    link(
        module,
        false,
        &[Val("configureRuntimeSessionModel"), Ty("AgentSession")],
        "../../agent/define/session.ts",
    );
    link(
        module,
        false,
        &[Ty("AgentTeamMemberOptions")],
        "../../agent/define/session-contract.ts",
    );
    link(
        module,
        false,
        &[Val("snapshotToolSources")],
        "../tool-source/snapshot.ts",
    );
    link(
        module,
        false,
        &[Val("assertCapabilityIdentityNamespace")],
        "../identity/error.ts",
    );
    link(
        module,
        false,
        &[Val("assertAgentIdentitySnapshot")],
        "../identity/agent.ts",
    );
    link(
        module,
        false,
        &[Val("createRuntimeMemoryPersistence")],
        "../memory/run.ts",
    );
    link(
        module,
        false,
        &[Val("validateMemoryResumeBinding")],
        "../memory/resume.ts",
    );
    link(module, false, &[Ty("BoundRuntimeAgentDefinition")], "./definition.ts");
    link(module, false, &[Val("captureRuntimeSessionOptions")], "./options.ts");
    link(
        module,
        false,
        &[Ty("RuntimeAgentSessionOptions"), Ty("RuntimeAgentSessionSnapshot")],
        "./types.ts",
    );
    link(module, false, &[Ty("RuntimeAgentHost")], "./session-host.ts");
    declare_interface(
        module,
        true,
        "RuntimeSessionContext",
        &[],
        vec![],
        vec![],
        vec![
            field("oneShot", named("boolean"), true, true, &[]),
            field("snapshot", named("RuntimeAgentSessionSnapshot"), true, true, &[]),
            field("team", named("AgentTeamMemberOptions"), true, true, &[]),
            field("ownerSignal", named("AbortSignal"), true, true, &[]),
            field(
                "preparedTeamOptions",
                named("RuntimeAgentSessionOptions"),
                true,
                true,
                &[],
            ),
        ],
    );
    hooks(
        module,
        "hooks",
        &[
            "codeModeSourceIds",
            "managedLifecycleOptions",
            "configureRuntimeSessionModel",
            "snapshotToolSources",
            "assertCapabilityIdentityNamespace",
            "assertAgentIdentitySnapshot",
            "createRuntimeMemoryPersistence",
            "validateMemoryResumeBinding",
            "captureRuntimeSessionOptions",
        ],
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionConfiguredSession",
        operation: None,
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "createConfiguredSession",
        &[],
        Signature::new(
            vec![
                Parameter::required("host", named("RuntimeAgentHost")),
                Parameter::required("definition", named("BoundRuntimeAgentDefinition")),
                Parameter::required("rawOptions", named("RuntimeAgentSessionOptions")),
                Parameter::required("context", named("RuntimeSessionContext")),
            ],
            Type::Object(vec![
                field("session", named("AgentSession"), false, false, &[]),
                field(
                    "observerTimeoutMs",
                    Type::Union(vec![named("number"), named("undefined")]),
                    false,
                    false,
                    &[],
                ),
            ]),
        ),
    );
}

pub(in crate::facades) fn emit_composition_agent_session_events(module: &mut Module) {
    link(module, false, &[Val("runtimeEvents")], "../../internal/rust-host/run-event-iterator.ts");
    alias(
        module,
        "import",
        &[("AgentRunHandle", "LegacyRunHandle", true)],
        Some("../../agent/define/session-contract.ts"),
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
        &[Ty("RuntimeRunReport")],
        "../observation/final-report.ts",
    );
    link(module, false, &[Val("projectNativeToolEvent")], "./native-event.ts");
    link(module, false, &[Val("freezeMessage")], "../../message/index.ts");
    link(
        module,
        false,
        &[Ty("RuntimeAgentResponse"), Ty("RuntimeAgentRunHandle")],
        "./types.ts",
    );
    core_composition_shapes::host_hooks(
        module,
        "hooks",
        &[
            core_composition_shapes::HostHook::Link(Hook::Value("freezeMessage")),
            core_composition_shapes::HostHook::Link(Hook::Value("projectNativeToolEvent")),
            core_composition_shapes::HostHook::Link(Hook::Value("runtimeEvents")),
        ],
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionSessionEvents",
        operation: None,
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "runtimeHandle",
        &[],
        Signature::new(
            vec![
                Parameter::required(
                    "source",
                    Type::Intersection(vec![
                        named("LegacyRunHandle"),
                        Type::Object(vec![
                            field("traceId", named("string"), true, false, &[]),
                            crate::render::Member {
                                name: "abort",
                                ty: Type::Callback(
                                    vec![crate::render::Argument {
                                        name: "reason",
                                        ty: named("unknown"),
                                        rest: false,
                                        optional: true,
                                    }],
                                    Box::new(named("void")),
                                ),
                                format: crate::render::MemberFormat::Method,
                                optional: false,
                                docs: &[],
                            },
                        ]),
                    ]),
                ),
                Parameter::required("report", applied("Promise", vec![named("RuntimeRunReport")])),
                Parameter::required("result", applied("Promise", vec![named("RuntimeAgentResponse")])),
                Parameter::required(
                    "options",
                    Type::Object(vec![
                        field("nativeProvider", named("string"), true, false, &[]),
                        field("includeTraceEvents", named("boolean"), true, false, &[]),
                    ]),
                ),
            ],
            named("RuntimeAgentRunHandle"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_agent_session_results(module: &mut Module) {
    link(module, false, &[Val("freezeMessage")], "../../message/index.ts");
    link(
        module,
        false,
        &[Val("AgentRunError")],
        "../../agent/accounting/error.ts",
    );
    link(
        module,
        false,
        &[Val("LifecycleHookStop")],
        "../../internal/rust-host/agent-hook-registry.ts",
    );
    alias(
        module,
        "import",
        &[("AgentRunHandle", "LegacyRunHandle", true)],
        Some("../../agent/define/session-contract.ts"),
    );
    link(
        module,
        false,
        &[Val("diagnosticErrorCode"), Val("ownErrorField")],
        "../../errors/diagnostic-code.ts",
    );
    link(module, false, &[Ty("JsonValue")], "../../primitives/index.ts");
    link(module, false, &[Ty("RunReport")], "../exporter/delivery-types.ts");
    link(
        module,
        false,
        &[Ty("ToolSourceRunReference")],
        "../tool-source/types.ts",
    );
    link(
        module,
        false,
        &[Val("inheritCapabilityIdentityConflict")],
        "../identity/error.ts",
    );
    link(
        module,
        false,
        &[Val("createRunTerminalRecord")],
        "../delivery/terminal.ts",
    );
    link(
        module,
        false,
        &[Val("finalizeRuntimeRunReport"), Ty("RuntimeRunReport")],
        "../observation/final-report.ts",
    );
    link(module, false, &[Ty("RuntimeAgentHost")], "./session-host.ts");
    link(module, false, &[Ty("RuntimeAgentResponse")], "./types.ts");
    link(
        module,
        false,
        &[Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    hooks(
        module,
        "hooks",
        &[
            "freezeMessage",
            "AgentRunError",
            "LifecycleHookStop",
            "diagnosticErrorCode",
            "ownErrorField",
            "inheritCapabilityIdentityConflict",
            "createRunTerminalRecord",
            "finalizeRuntimeRunReport",
        ],
    );
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionSessionResults",
        slots: &[
            core_composition_shapes::Slot::Text("report"),
            core_composition_shapes::Slot::Value("hooks"),
            core_composition_shapes::Slot::Array(&[
                core_composition_shapes::Slot::Value("host"),
                core_composition_shapes::Slot::Value("legacy"),
                core_composition_shapes::Slot::Value("sourceSnapshots"),
                core_composition_shapes::Slot::Value("signal"),
            ]),
        ],
    }
    .emit(
        module,
        "runtimeReport",
        &[],
        Signature::new(
            vec![
                Parameter::required("host", named("RuntimeAgentHost")),
                Parameter::required("legacy", applied("Promise", vec![named("RunReport")])),
                Parameter::required(
                    "sourceSnapshots",
                    applied(
                        "Promise",
                        vec![Type::Array(Box::new(named("ToolSourceRunReference")), true)],
                    ),
                ),
                Parameter::required("signal", named("AbortSignal")),
            ],
            applied("Promise", vec![named("RuntimeRunReport")]),
        ),
    );
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionSessionResults",
        slots: &[
            core_composition_shapes::Slot::Text("result"),
            core_composition_shapes::Slot::Value("hooks"),
            core_composition_shapes::Slot::Array(&[
                core_composition_shapes::Slot::Value("legacy"),
                core_composition_shapes::Slot::Value("report"),
                core_composition_shapes::Slot::Value("output"),
            ]),
        ],
    }
    .emit(
        module,
        "runtimeResult",
        &[],
        Signature::new(
            vec![
                Parameter::required(
                    "legacy",
                    applied(
                        "Promise",
                        vec![applied(
                            "Awaited",
                            vec![Type::Indexed(
                                Box::new(named("LegacyRunHandle")),
                                Box::new(crate::render::literal("result")),
                            )],
                        )],
                    ),
                ),
                Parameter::required("report", applied("Promise", vec![named("RuntimeRunReport")])),
                Parameter::required(
                    "output",
                    Type::Callback(
                        vec![],
                        Box::new(Type::Union(vec![named("JsonValue"), named("undefined")])),
                    ),
                ),
            ],
            applied("Promise", vec![named("RuntimeAgentResponse")]),
        ),
    );
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionSessionResults",
        slots: &[
            core_composition_shapes::Slot::Text("code"),
            core_composition_shapes::Slot::Value("hooks"),
            core_composition_shapes::Slot::Array(&[core_composition_shapes::Slot::Value("value")]),
        ],
    }
    .emit(
        module,
        "codeOf",
        &[],
        Signature::new(vec![Parameter::required("value", named("unknown"))], named("string")),
    );
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionSessionResults",
        slots: &[
            core_composition_shapes::Slot::Text("cause"),
            core_composition_shapes::Slot::Value("hooks"),
            core_composition_shapes::Slot::Array(&[core_composition_shapes::Slot::Value("value")]),
        ],
    }
    .emit(
        module,
        "diagnosticCause",
        &[],
        Signature::new(
            vec![Parameter::required("value", named("unknown"))],
            Type::Union(vec![named("Error"), named("undefined")]),
        ),
    );
    Call::Packet {
        loader: "requireCompositionRuntime",
        bind_runtime: false,
        family: "compositionSessionResults",
        slots: &[
            core_composition_shapes::Slot::Text("failure"),
            core_composition_shapes::Slot::Value("hooks"),
            core_composition_shapes::Slot::Array(&[
                core_composition_shapes::Slot::Value("value"),
                core_composition_shapes::Slot::Value("report"),
                core_composition_shapes::Slot::Value("code"),
            ]),
        ],
    }
    .emit(
        module,
        "runtimeFailure",
        &[],
        Signature::new(
            vec![
                Parameter::required("value", named("unknown")),
                Parameter::required("report", named("RuntimeRunReport")),
                Parameter::required("code", named("string")),
            ],
            named("AgentRunError"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_agent_session_value(module: &mut Module) {
    module.module_docs(&["The live session owns its active operation, run lifecycle, and team port."]);
    link(module, false, &[Ty("RuntimeAgentHost")], "./session-host.ts");
    link(
        module,
        false,
        &[Val("isJsonValue"), Val("detachedFrozen")],
        "../../primitives/index.ts",
    );
    link(module, false, &[Val("freezeMessage")], "../../message/index.ts");
    link(
        module,
        false,
        &[Val("streamRuntimeSession")],
        "../../agent/define/session.ts",
    );
    link(
        module,
        false,
        &[
            Val("compactRuntimeSession"),
            Val("releaseRuntimeSessionBinding"),
            Val("streamPendingRuntimeSession"),
        ],
        "../../internal/rust-host/agent-session-runtime-binding.ts",
    );
    link(
        module,
        false,
        &[Val("bindCompositionMethods"), Val("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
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
        &[Val("atDeadline"), Val("BoundaryFailure")],
        "../lifecycle/bounded.ts",
    );
    link(
        module,
        false,
        &[Val("createRunTerminalRecord")],
        "../delivery/terminal.ts",
    );
    link(
        module,
        false,
        &[Val("finalizeRuntimeRunReport")],
        "../observation/final-report.ts",
    );
    link(module, false, &[Ty("BoundRuntimeAgentDefinition")], "./definition.ts");
    link(module, false, &[Val("captureInvocationOptions")], "./options.ts");
    link(
        module,
        false,
        &[Val("createConfiguredSession"), Ty("RuntimeSessionContext")],
        "./session-config.ts",
    );
    link(
        module,
        false,
        &[
            Val("codeOf"),
            Val("diagnosticCause"),
            Val("runtimeFailure"),
            Val("runtimeReport"),
            Val("runtimeResult"),
        ],
        "./session-results.ts",
    );
    link(module, false, &[Val("runtimeHandle")], "./session-events.ts");
    link(
        module,
        false,
        &[Ty("RuntimeAgentSession"), Ty("RuntimeAgentSessionOptions")],
        "./types.ts",
    );
    link(module, false, &[Ty("TeamSessionPort")], "../../agent/team/contracts.ts");
    declare_interface(
        module,
        false,
        "RuntimeAgentSessionValue",
        &[],
        vec![],
        vec![named("RuntimeAgentSession")],
        vec![
            field("teamPort", named("TeamSessionPort"), true, false, &[]),
            crate::render::Member {
                name: "closeForTeam",
                ty: Type::Callback(vec![], Box::new(applied("Promise", vec![named("void")]))),
                format: crate::render::MemberFormat::Method,
                optional: false,
                docs: &[],
            },
        ],
    );
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("createConfiguredSession"),
            Hook::Value("captureInvocationOptions"),
            Hook::Value("freezeMessage"),
            Hook::Value("streamRuntimeSession"),
            Hook::Value("streamPendingRuntimeSession"),
            Hook::Value("isJsonValue"),
            Hook::Value("detachedFrozen"),
            Hook::Value("diagnosticCause"),
            Hook::Value("runtimeReport"),
            Hook::Value("runtimeResult"),
            Hook::Value("runtimeHandle"),
            Hook::Value("codeOf"),
            Hook::Value("runtimeFailure"),
            Hook::Value("compactRuntimeSession"),
            Hook::Value("releaseRuntimeSessionBinding"),
            Hook::Value("createRunTerminalRecord"),
            Hook::Value("finalizeRuntimeRunReport"),
            Hook::Value("atDeadline"),
            Hook::Value("BoundaryFailure"),
            Hook::Value("AgentSdkError"),
            Hook::Alias("bindSessionMethods", "bindCompositionMethods"),
        ],
    );
    Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionSession",
        operation: None,
        nested: false,
        hooks: Some(core_composition_shapes::Hooks::Reference("hooks")),
    }
    .emit(
        module,
        "createRuntimeSession",
        &[],
        Signature::new(
            vec![
                Parameter::required("host", named("RuntimeAgentHost")),
                Parameter::required("definition", named("BoundRuntimeAgentDefinition")),
                Parameter::optional("options", named("RuntimeAgentSessionOptions")),
                Parameter::optional("context", named("RuntimeSessionContext")),
            ],
            named("RuntimeAgentSessionValue"),
        ),
    );
}

pub(in crate::facades) fn emit_composition_agent_session(module: &mut Module) {
    link(module, true, &[Ty("RuntimeAgentHost")], "./session-host.ts");
    link(
        module,
        true,
        &[
            Val("createRuntimeAgent"),
            Val("preflightRuntimeTeamMember"),
            Val("runtimeOwnsAgent"),
        ],
        "./session-binding.ts",
    );
}

pub(in crate::facades) fn emit_composition_agent_options(module: &mut Module) {
    use core_composition_shapes::Hooks;
    for (name, path) in [
        ("captureSessionCodeMode", "../../agent/tool/code-mode.ts"),
        ("captureGrantList", "../../agent/tool/nested.ts"),
        ("captureOutputFormat", "../../agent/define/output-format.ts"),
        ("requireCompositionRuntime", "../../internal/rust-host/composition.ts"),
        ("captureAdditionalInstructions", "./instructions.ts"),
        ("captureToolDefinitions", "../../agent/tool/capture.ts"),
        ("resolveAgentModel", "../provider/model-selection.ts"),
        ("captureToolSources", "../tool-source/definition.ts"),
        ("captureMemoryBinding", "../memory/definition.ts"),
        ("captureRuntimeSkillSources", "../skill-provider/definition.ts"),
        ("resolveImageRetention", "../../agent/history/image-retention.ts"),
        ("resolveToolErrorRendering", "../../agent/tool/errors.ts"),
    ] {
        link(module, false, &[Val(name)], path);
    }
    link(module, false, &[Val("readDataFields")], "../../internal/rust-host/plain.ts");
    link(
        module,
        false,
        &[
            Val("arrayData"),
            Val("objectValue"),
            Val("optionalAbortSignal"),
            Val("ownData"),
        ],
        "../common/data.ts",
    );
    link(
        module,
        false,
        &[
            Val("captureApprovalBroker"),
            Val("captureInterceptors"),
            Val("captureLifecycleHookOptions"),
            Val("captureRuntimeContextSections"),
            Val("captureSpillStore"),
            Val("captureTurnHooks"),
            Val("captureUsagePolicy"),
            Val("captureUserInputBroker"),
        ],
        "./policy.ts",
    );
    link(
        module,
        false,
        &[Ty("RuntimeAgentInvocationOptions"), Ty("RuntimeAgentSessionOptions")],
        "./types.ts",
    );
    link(
        module,
        false,
        &[Ty("ModelTarget"), Ty("ProviderSelection")],
        "../provider/types.ts",
    );
    let captured_type = |key| {
        applied(
            "NonNullable",
            vec![Type::Indexed(
                Box::new(named("RuntimeAgentInvocationOptions")),
                Box::new(crate::render::literal(key)),
            )],
        )
    };
    let policy = || {
        Type::Union(vec![
            crate::render::literal("strict"),
            crate::render::literal("project"),
        ])
    };
    declare_interface(
        module,
        true,
        "CapturedInvocationOptions",
        &[],
        vec![],
        vec![],
        vec![
            field(
                "model",
                named("ModelTarget"),
                true,
                true,
                &["Already resolved against the configured routes; a full target, never route-only."],
            ),
            field("maxTokens", named("number"), true, true, &[]),
            field("structuredOutput", captured_type("structuredOutput"), true, true, &[]),
            field("imagePolicy", policy(), true, true, &[]),
            field("documentPolicy", policy(), true, true, &[]),
            field("signal", named("AbortSignal"), true, true, &[]),
            field("additionalInstructions", named("string"), true, true, &[]),
            field("includeTraceEvents", named("boolean"), true, true, &[]),
            field("onEvent", captured_type("onEvent"), true, true, &[]),
        ],
    );
    hooks(
        module,
        "hooks",
        &[
            "arrayData",
            "objectValue",
            "ownData",
            "readDataFields",
            "optionalAbortSignal",
            "captureSessionCodeMode",
            "captureGrantList",
            "captureOutputFormat",
            "captureAdditionalInstructions",
            "captureToolDefinitions",
            "resolveAgentModel",
            "captureToolSources",
            "captureMemoryBinding",
            "captureRuntimeSkillSources",
            "resolveImageRetention",
            "resolveToolErrorRendering",
            "captureApprovalBroker",
            "captureInterceptors",
            "captureLifecycleHookOptions",
            "captureRuntimeContextSections",
            "captureSpillStore",
            "captureTurnHooks",
            "captureUsagePolicy",
            "captureUserInputBroker",
        ],
    );
    let input = || Parameter::required("input", named("unknown"));
    let glue = |operation| Call::Glue {
        loader: "requireCompositionRuntime",
        loaded: false,
        family: "compositionAgentOptions",
        operation: Some(operation),
        nested: false,
        hooks: Some(Hooks::Reference("hooks")),
    };
    glue("session").emit(
        module,
        "captureRuntimeSessionOptions",
        &[],
        Signature::new(vec![input()], named("RuntimeAgentSessionOptions")),
    );
    glue("invocation").emit(
        module,
        "captureInvocationOptions",
        &[],
        Signature::new(
            vec![input(), Parameter::optional("selection", named("ProviderSelection"))],
            named("CapturedInvocationOptions"),
        ),
    );
}
