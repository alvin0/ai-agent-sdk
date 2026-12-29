use super::*;

pub(in crate::facades::providers) fn model_selection(module: &mut Module) {
    model_selection_imports(module);
    hook_factory(
        module,
        &[
            "AgentSdkError",
            "compositionPolicy",
            "requireCompositionRuntime",
            "scalar",
            "MODEL_BINDING_ERROR_CODES",
            "objectValue",
            "ownData",
        ],
    );
    verbatim(
        module,
        "type RouteTarget = { readonly provider: string; readonly id?: string }

export function captureModelTarget(value: unknown, allowRouteOnly: false): ModelTarget
export function captureModelTarget(value: unknown, allowRouteOnly: true): RouteTarget",
    );
    surfaces(
        module,
        vec![
            composed(
                "captureModelTarget",
                &[("value", "unknown"), ("allowRouteOnly", "boolean")],
                "RouteTarget",
                "captureModelTarget",
            ),
            composed(
                "resolveAgentModel",
                &[("selection", "ProviderSelection"), ("input?", "unknown")],
                "ModelTarget",
                "resolveAgentModel",
            ),
            composed(
                "providerTopology",
                &[("selection", "ProviderSelection")],
                "readonly RuntimeProviderInfo[]",
                "providerTopology",
            ),
        ],
    );
}

fn model_selection_imports(module: &mut Module) {
    link(
        module,
        false,
        &[Value("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(
        module,
        false,
        &[
            Value("compositionPolicy"),
            Value("requireCompositionRuntime"),
            Value("scalar"),
        ],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Value("MODEL_BINDING_ERROR_CODES")],
        "../common/config.ts",
    );
    link(
        module,
        false,
        &[Value("objectValue"), Value("ownData")],
        "../common/data.ts",
    );
    link(
        module,
        false,
        &[
            Type("ModelTarget"),
            Type("ProviderSelection"),
            Type("RuntimeProviderInfo"),
        ],
        "./types.ts",
    );
}

pub(in crate::facades::providers) fn native_event(module: &mut Module) {
    link(
        module,
        false,
        &[Type("NativeToolCallBlock")],
        "../../message/content.ts",
    );
    link(module, false, &[Type("JsonValue")], "../../primitives/index.ts");
    link(module, false, &[Value("cloneJsonValue")], "../common/json-data.ts");
    link(
        module,
        false,
        &[Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    hook_factory(module, &["cloneJsonValue"]);
    verbatim(
        module,
        "export interface ProjectedNativeToolEvent {
  readonly type: 'assistant-native-tool'
  readonly callId: string
  readonly provider: string
  readonly name: string
  readonly status: 'started' | 'completed' | 'failed' | 'unknown'
  readonly input?: JsonValue
  readonly output?: JsonValue
}",
    );
    let params = &[("call", "NativeToolCallBlock"), ("provider", "string")];
    composed(
        "projectNativeToolEvent",
        params,
        "ProjectedNativeToolEvent",
        "nativeToolEvent",
    )
    .docs(&["Detach optional provider payloads into the same bounded JSON envelope used by composition metadata."])
    .emit(module);
}

pub(in crate::facades::providers) fn agent_identity(module: &mut Module) {
    link(module, false, &[Type("NativeToolSchema")], "../../contract/tool.ts");
    link(
        module,
        false,
        &[Type("ToolDefinition")],
        "../../agent/tool/definition.ts",
    );
    link(
        module,
        false,
        &[Type("RuntimeSkillSource")],
        "../skill-provider/types.ts",
    );
    link(
        module,
        false,
        &[Value("assertCapabilityIdentityNamespace")],
        "./error.ts",
    );
    link(
        module,
        false,
        &[Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    hook_factory(module, &["assertCapabilityIdentityNamespace"]);
    verbatim(
        module,
        "interface AgentIdentitySnapshot {
  readonly tools?: readonly ToolDefinition[]
  readonly nativeTools?: readonly NativeToolSchema[]
  readonly skills?: readonly RuntimeSkillSource[]
  readonly allowedSkillIds?: readonly string[]
  readonly additionalToolNames?: readonly string[]
}",
    );
    composed(
        "assertAgentIdentitySnapshot",
        &[("input", "AgentIdentitySnapshot")],
        "void",
        "agentIdentity",
    )
    .docs(&["Validate the executable identities visible in one immutable agent/session snapshot."])
    .emit(module);
}

pub(in crate::facades::providers) fn final_report(module: &mut Module) {
    link(
        module,
        false,
        &[
            Type("DeliveryMode"),
            Type("ObservationBoundary"),
            Type("ObservationDeliverySummary"),
        ],
        "../../observation/index.ts",
    );
    link(
        module,
        false,
        &[Value("compositionPolicy"), Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Type("RunReport"), Type("RunTerminalRecord")],
        "../exporter/delivery-types.ts",
    );
    link(
        module,
        false,
        &[Value("deliverySummary")],
        "../delivery/accounting-data.ts",
    );
    link(module, false, &[Value("DeliveryDataError")], "../delivery/data.ts");
    link(
        module,
        false,
        &[Value("withTerminalDelivery")],
        "../delivery/terminal.ts",
    );
    link(module, false, &[Type("TerminalCheckpointResult")], "./port.ts");
    hook_factory(
        module,
        &[
            "deliverySummary",
            "compositionPolicy",
            "withTerminalDelivery",
            "DeliveryDataError",
        ],
    );
    verbatim(module, "export type RuntimeRunReport = RunReport");
    let params = &[
        ("record", "RunTerminalRecord"),
        ("previous", "ObservationDeliverySummary"),
        ("terminal", "TerminalCheckpointResult"),
        (
            "policy",
            "{ mode: DeliveryMode; requiredBoundary: ObservationBoundary }",
        ),
    ];
    composed("finalizeRuntimeRunReport", params, "RuntimeRunReport", "finalReport")
        .docs(&["Keep the canonical JS record references while Rust reconciles the delivery evidence."])
        .emit(module);
}
