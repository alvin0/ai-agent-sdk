//! Composition helper facades: the runtime capability preflight, embedding identity plans and
//! plugin capture, and memory store and tool source definitions. Each forwards to the Rust
//! `compositionHelpers` glue with lazily read host hooks.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Slot, Surface, surfaces};
use super::codex_surface::{hook_factory, verbatim};

/// `requireCompositionRuntime().coreJsGlue('compositionHelpers', [action, [params...], hooks()])`.
fn composed(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireCompositionRuntime", "coreJsGlue")
        .operation("compositionHelpers")
        .layout(&[Slot::Action, Slot::Packed, Slot::Raw("hooks()")], None)
}

pub(super) fn capability_preflight(module: &mut Module) {
    link(
        module,
        false,
        &[Value("compositionPolicy"), Value("requireCompositionRuntime")],
        "../internal/rust-host/composition.ts",
    );
    link(module, false, &[Value("checkPreflightAbort")], "./common/errors.ts");
    let embedding = [
        Value("captureEmbeddingMethods"),
        Value("preflightRuntimeProviders"),
        Type("CapturedEmbeddingProvider"),
    ];
    link(module, false, &embedding, "./embedding/preflight.ts");
    link(
        module,
        false,
        &[Value("captureExporterMethods"), Value("preflightExporterIdentities")],
        "./exporter/preflight.ts",
    );
    link(
        module,
        false,
        &[Type("RuntimeObservationExporterRegistration")],
        "./exporter/types.ts",
    );
    link(
        module,
        false,
        &[Value("captureProviderMethods")],
        "./provider/preflight.ts",
    );
    link(
        module,
        false,
        &[Type("CapturedProvider"), Type("ProviderSelection")],
        "./provider/types.ts",
    );
    verbatim(
        module,
        "export type { ProviderPreflightFailure, RuntimeProviderPlan } from './embedding/preflight.ts'

export interface RuntimeCapabilityPlan {
  readonly selection: ProviderSelection
  readonly providers: readonly CapturedProvider[]
  /** Embedding plugins, captured but not yet activated (Requirement 11.6). */
  readonly embeddingProviders: readonly CapturedEmbeddingProvider[]
  readonly exporters: readonly RuntimeObservationExporterRegistration[]
}",
    );
    let names = [
        "compositionPolicy",
        "checkPreflightAbort",
        "preflightRuntimeProviders",
        "preflightExporterIdentities",
        "captureProviderMethods",
        "captureEmbeddingMethods",
        "captureExporterMethods",
    ];
    hook_factory(module, &names);
    let params = &[
        ("providers", "unknown"),
        ("exporters", "unknown"),
        ("defaultProvider?", "unknown"),
        ("signal?", "AbortSignal"),
    ];
    composed(
        "preflightRuntimeCapabilities",
        params,
        "RuntimeCapabilityPlan",
        "capabilities",
    )
    .docs(&[
        "The whole runtime identity pass must finish before the first executable property is read.",
        "Providers are swept as one list across both plugin kinds, so every identity failure is reported together.",
    ])
    .emit(module);
}

pub(super) fn embedding_preflight_host(module: &mut Module) {
    link(
        module,
        false,
        &[Value("compositionPolicy"), Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Value("capturedMethod")], "../common/data.ts");
    link(
        module,
        false,
        &[Value("checkPreflightAbort"), Value("invalidPreflight")],
        "../common/errors.ts",
    );
    link(module, false, &[Value("scanProviders")], "../provider/preflight.ts");
    link(module, false, &[Type("ProviderMetadata")], "../provider/types.ts");
    let plans = [
        Type("CapturedEmbeddingProvider"),
        Type("EmbeddingIdentityPlan"),
        Type("RuntimeProviderPlan"),
    ];
    link(module, false, &plans, "./preflight.ts");
    verbatim(
        module,
        "const sourcesByPlan = new WeakMap<EmbeddingIdentityPlan, readonly object[]>()
const methodsByPlan = new WeakMap<EmbeddingIdentityPlan, readonly CapturedEmbeddingProvider[]>()",
    );
    let names = [
        "compositionPolicy",
        "capturedMethod",
        "checkPreflightAbort",
        "invalidPreflight",
        "scanProviders",
        "sourcesByPlan",
        "methodsByPlan",
    ];
    hook_factory(module, &names);
    let signal = ("signal?", "AbortSignal");
    surfaces(
        module,
        vec![
            composed(
                "preflightRuntimeProviders",
                &[("input", "unknown"), ("defaultProvider?", "unknown"), signal],
                "RuntimeProviderPlan",
                "providers",
            ),
            composed(
                "createEmbeddingIdentityPlan",
                &[
                    ("providers", "readonly ProviderMetadata[]"),
                    ("sources", "readonly object[]"),
                ],
                "EmbeddingIdentityPlan",
                "identityPlan",
            ),
            composed(
                "captureEmbeddingMethods",
                &[("plan", "EmbeddingIdentityPlan"), signal],
                "readonly CapturedEmbeddingProvider[]",
                "embeddingMethods",
            ),
        ],
    );
}

pub(super) fn embedding_plugin_host(module: &mut Module) {
    let composition = [
        Value("compositionPolicy"),
        Value("requireCompositionRuntime"),
        Value("scalar"),
    ];
    link(module, false, &composition, "../../internal/rust-host/composition.ts");
    link(
        module,
        false,
        &[
            Value("arrayData"),
            Value("capturedMethod"),
            Value("objectValue"),
            Value("ownData"),
        ],
        "../common/data.ts",
    );
    link(
        module,
        false,
        &[Value("captureModelTarget")],
        "../provider/model-selection.ts",
    );
    link(
        module,
        false,
        &[
            Type("ComposableEmbeddingProviderPlugin"),
            Type("EmbeddingProviderPluginDefinition"),
        ],
        "./plugin-types.ts",
    );
    hook_factory(
        module,
        &[
            "compositionPolicy",
            "scalar",
            "arrayData",
            "capturedMethod",
            "objectValue",
            "ownData",
            "captureModelTarget",
        ],
    );
    let params = &[("value", "EmbeddingProviderPluginDefinition")];
    composed(
        "captureEmbeddingPlugin",
        params,
        "ComposableEmbeddingProviderPlugin",
        "embeddingPlugin",
    )
    .emit(module);
}

pub(super) fn memory_definition(module: &mut Module) {
    link(
        module,
        false,
        &[Value("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(
        module,
        false,
        &[Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Value("compositionOptions")],
        "../../internal/rust-host/composition-values.ts",
    );
    link(module, false, &[Value("MEMORY_OPERATION_ERROR_CODES")], "./config.ts");
    link(
        module,
        false,
        &[
            Type("CapturedMemoryBinding"),
            Type("MemoryStore"),
            Type("MemoryStoreDefinition"),
        ],
        "./types.ts",
    );
    hook_factory(
        module,
        &["AgentSdkError", "compositionOptions", "MEMORY_OPERATION_ERROR_CODES"],
    );
    surfaces(
        module,
        vec![
            composed(
                "defineMemoryStore",
                &[("definition", "MemoryStoreDefinition")],
                "MemoryStore",
                "defineMemoryStore",
            )
            .docs(&["Side-effect-free author helper. It captures methods but never freezes the caller's store."]),
            composed(
                "captureMemoryBinding",
                &[("value", "unknown")],
                "CapturedMemoryBinding",
                "memoryBinding",
            ),
        ],
    );
}

pub(super) fn tool_source_definition(module: &mut Module) {
    link(
        module,
        false,
        &[Value("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    let composition = [
        Value("compositionPolicy"),
        Value("requireCompositionRuntime"),
        Value("scalar"),
    ];
    link(module, false, &composition, "../../internal/rust-host/composition.ts");
    link(
        module,
        false,
        &[Value("arrayData"), Value("objectValue"), Value("ownData")],
        "../common/data.ts",
    );
    link(
        module,
        false,
        &[Value("capabilityIdentityError")],
        "../identity/error.ts",
    );
    link(
        module,
        false,
        &[Value("TOOL_SOURCE_API_VERSION"), Value("TOOL_SOURCE_ERROR_CODES")],
        "./config.ts",
    );
    link(
        module,
        false,
        &[
            Type("CapturedToolSource"),
            Type("ToolSource"),
            Type("ToolSourceDefinition"),
        ],
        "./types.ts",
    );
    let names = [
        "AgentSdkError",
        "compositionPolicy",
        "scalar",
        "arrayData",
        "objectValue",
        "ownData",
        "capabilityIdentityError",
        "TOOL_SOURCE_API_VERSION",
        "TOOL_SOURCE_ERROR_CODES",
    ];
    hook_factory(module, &names);
    surfaces(
        module,
        vec![
            composed(
                "defineToolSource",
                &[("definition", "ToolSourceDefinition")],
                "ToolSource",
                "defineToolSource",
            ),
            composed(
                "captureToolSources",
                &[("value", "unknown")],
                "readonly CapturedToolSource[]",
                "toolSources",
            ),
        ],
    );
    verbatim(
        module,
        "interface SourceFault {
  readonly code?: string
  readonly message: string
  readonly conflict?: { namespace: 'tool-source-id' | 'tool-name'; firstIndex: number; secondIndex: number }
}",
    );
    composed(
        "toolSourceError",
        &[("fault", "SourceFault")],
        "AgentSdkError",
        "toolSourceError",
    )
    .emit(module);
}

pub(super) fn select_batch(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Type("DeliveryQueueEntry")], "./types.ts");
    verbatim(
        module,
        "interface BatchLimits {
  readonly maxBatchEvents: number
  readonly maxBatchBytes: number
}",
    );
    hook_factory(module, &["requireRustRuntime"]);
    let params = &[
        ("entries", "readonly DeliveryQueueEntry[]"),
        ("start", "number"),
        ("emptyBytes", "number"),
        ("limits", "BatchLimits"),
    ];
    composed("selectBatch", params, "DeliveryQueueEntry[]", "selectBatch")
        .docs(&["Take the longest prefix from `start` that fits one batch, summing each entry's measured size."])
        .emit(module);
}

pub(super) fn embedding_manager_options(module: &mut Module) {
    link(
        module,
        false,
        &[Value("EMBEDDING_ERROR_CODES"), Value("EmbeddingError")],
        "../../embedding/errors.ts",
    );
    link(
        module,
        false,
        &[Value("compositionPolicy"), Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Type("EmbeddingHandleOptions")], "./handle.ts");
    hook_factory(
        module,
        &["EMBEDDING_ERROR_CODES", "EmbeddingError", "compositionPolicy"],
    );
    surfaces(
        module,
        vec![
            composed(
                "embeddingConfigurationError",
                &[("message", "string")],
                "EmbeddingError",
                "configurationError",
            ),
            composed(
                "captureHandleOptions",
                &[("value", "unknown")],
                "EmbeddingHandleOptions",
                "handleOptions",
            ),
        ],
    );
}

pub(super) fn embedding_cache_host(module: &mut Module) {
    link(
        module,
        false,
        &[Type("EmbeddingCacheEntry"), Type("EmbeddingCacheOptions")],
        "../../embedding/handle.ts",
    );
    link(module, false, &[Type("EmbeddingSpaceId")], "../../embedding/profile.ts");
    link(
        module,
        false,
        &[Value("requireEmbeddingRuntime"), Value("sameEmbeddingSpace")],
        "../../embedding/rust.ts",
    );
    link(
        module,
        false,
        &[Value("compositionPolicy"), Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Type("EmbeddingCacheKeyInput")], "./cache.ts");
    hook_factory(
        module,
        &["requireEmbeddingRuntime", "sameEmbeddingSpace", "compositionPolicy"],
    );
    let cache = ("cache", "EmbeddingCacheOptions");
    let key = ("key", "string");
    surfaces(
        module,
        vec![
            composed(
                "cacheKey",
                &[("input", "EmbeddingCacheKeyInput")],
                "Promise<string>",
                "cacheKey",
            ),
            composed(
                "cacheRead",
                &[cache, key, ("space", "EmbeddingSpaceId"), ("dimensions?", "number")],
                "Promise<EmbeddingCacheEntry | undefined>",
                "cacheRead",
            ),
            composed(
                "cacheWrite",
                &[cache, key, ("entry", "EmbeddingCacheEntry")],
                "Promise<void>",
                "cacheWrite",
            ),
        ],
    );
}

pub(super) fn model_selection(module: &mut Module) {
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

pub(super) fn native_event(module: &mut Module) {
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

pub(super) fn agent_identity(module: &mut Module) {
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

pub(super) fn final_report(module: &mut Module) {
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

pub(super) fn embedding_limiter_host(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireEmbeddingRuntime")],
        "../../embedding/rust.ts",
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
        &[Value("createRustHost"), Value("runRustTask")],
        "../../internal/rust-host/index.ts",
    );
    link(module, false, &[Value("embeddingFault")], "./input-host.ts");
    let limiter = [
        Value("resolveEmbeddingConcurrency"),
        Type("BatchRunner"),
        Type("ConcurrencyLimitOptions"),
        Type("ConcurrencyLimitOutcome"),
    ];
    link(module, false, &limiter, "./limiter.ts");
    hook_factory(
        module,
        &[
            "resolveEmbeddingConcurrency",
            "compositionPolicy",
            "embeddingFault",
            "createRustHost",
            "requireEmbeddingRuntime",
            "runRustTask",
        ],
    );
    let params = &[
        ("source", "Iterable<B> | AsyncIterable<B>"),
        ("run", "BatchRunner<B>"),
        ("options?", "ConcurrencyLimitOptions"),
    ];
    composed("runBatchHost", params, "Promise<ConcurrencyLimitOutcome>", "runBatch")
        .type_param("B")
        .emit(module);
}

pub(super) fn team_options(module: &mut Module) {
    link(module, false, &[Value("memberName")], "../../agent/team/common.ts");
    link(
        module,
        false,
        &[Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Value("compositionOptions")],
        "../../internal/rust-host/composition-values.ts",
    );
    link(
        module,
        false,
        &[Value("captureRuntimeSessionOptions")],
        "../agent/options.ts",
    );
    link(
        module,
        false,
        &[Value("capabilityIdentityError")],
        "../identity/error.ts",
    );
    let types = [
        Type("AgentTeamMemberInput"),
        Type("RuntimeAgentTeamEvent"),
        Type("RuntimeAgentTeamOptions"),
    ];
    link(module, false, &types, "./types.ts");
    verbatim(
        module,
        "export interface CapturedTeamMember extends AgentTeamMemberInput {
  readonly role: 'lead' | 'peer'
  readonly session: NonNullable<AgentTeamMemberInput['session']>
}

export interface CapturedRuntimeTeamOptions extends RuntimeAgentTeamOptions {
  readonly members: readonly CapturedTeamMember[]
  readonly onEvent?: (event: RuntimeAgentTeamEvent) => void
  readonly onAgentEvent?: Exclude<RuntimeAgentTeamOptions['onAgentEvent'], undefined>
}",
    );
    hook_factory(
        module,
        &[
            "memberName",
            "captureRuntimeSessionOptions",
            "compositionOptions",
            "capabilityIdentityError",
        ],
    );
    composed(
        "captureRuntimeTeamOptions",
        &[("value", "unknown")],
        "CapturedRuntimeTeamOptions",
        "teamOptions",
    )
    .emit(module);
}
