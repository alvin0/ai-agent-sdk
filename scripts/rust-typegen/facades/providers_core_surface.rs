//! Core facades forwarding to `coreJsGlue('coreSurface', [action, inputs, hooks])`: delivery
//! batches, runtime agent policy capture and the experimental program host.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Surface, hooks, surfaces};
use super::codex_surface::verbatim;

fn core(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireAgentRuntime", "coreJsGlue")
        .operation("coreSurface")
        .inline_hooks()
}

/// A core surface reached through the composition runtime check.
fn composed(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    core(name, params, result, action).bridge("requireCompositionRuntime", "coreJsGlue")
}

pub(super) fn delivery_batch(module: &mut Module) {
    link(module, false, &[Type("ObservationEvent")], "../../observation/index.ts");
    link(module, false, &[Type("RuntimePlatform")], "../../platform/adapter.ts");
    link(module, false, &[Value("arrayData")], "../common/data.ts");
    link(
        module,
        false,
        &[Type("ObservationDeliveryBatch"), Type("RunTerminalRecord")],
        "../exporter/delivery-types.ts",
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
        &[Value("DeliveryDataError"), Value("bytes")],
        "./data.ts",
    );
    link(
        module,
        false,
        &[Value("isRuntimeResource"), Type("RuntimeObservationResource")],
        "./resource.ts",
    );
    link(module, false, &[Value("preparedTerminalBytes")], "./terminal.ts");
    link(
        module,
        false,
        &[Value("prepareDeliveryEvent"), Value("preparedEventBytes")],
        "./event.ts",
    );
    verbatim(
        module,
        "const prepared = new WeakSet<ObservationDeliveryBatch>()
/** Runtime resources are frozen, so their envelope size never changes. */
const envelopeSizes = new WeakMap<RuntimeObservationResource, number>()

export interface DeliveryBatchOptions {
  readonly content?: 'none' | 'metadata'
  readonly maxItems?: number
  readonly maxBytes?: number
}",
    );
    let names = [
        "prepared",
        "envelopeSizes",
        "arrayData",
        "compositionPolicy",
        "requireCompositionRuntime",
        "scalar",
        "DeliveryDataError",
        "bytes",
        "isRuntimeResource",
        "preparedTerminalBytes",
        "prepareDeliveryEvent",
        "preparedEventBytes",
    ];
    hooks(module, &names);
    let input = "{ events: readonly ObservationEvent[]; records: readonly RunTerminalRecord[] }";
    let create = &[
        ("resource", "RuntimeObservationResource"),
        ("input", input),
        ("platform", "RuntimePlatform"),
        ("options?", "DeliveryBatchOptions"),
    ];
    surfaces(
        module,
        vec![
            composed(
                "isPreparedBatch",
                &[("batch", "ObservationDeliveryBatch")],
                "boolean",
                "isPreparedBatch",
            ),
            composed(
                "deliveryBatchEnvelopeBytes",
                &[("resource", "RuntimeObservationResource")],
                "number",
                "envelopeBytes",
            )
            .docs(&[
                "Wire size of a batch with no items; generated batch IDs have a fixed width. A",
                "batch serializes as `{...,\"events\":[e1,e2],\"runRecords\":[r1]}`, so any batch's",
                "exact size is this envelope plus each item's own serialized size plus one comma",
                "between siblings.",
            ]),
            composed(
                "createDeliveryBatch",
                create,
                "ObservationDeliveryBatch",
                "deliveryBatch",
            ),
        ],
    );
}

pub(super) fn agent_policy(module: &mut Module) {
    link(
        module,
        false,
        &[Type("UsagePolicy")],
        "../../agent/accounting/report.ts",
    );
    link(module, false, &[Type("TurnHooks")], "../../agent/loop/event-types.ts");
    link(
        module,
        false,
        &[Type("LifecycleHooksConfig")],
        "../../internal/rust-host/agent-hook-registry.ts",
    );
    link(
        module,
        false,
        &[Value("HOOK_EVENT_NAMES")],
        "../../agent/hooks/types.ts",
    );
    link(
        module,
        false,
        &[Type("UserInputBroker")],
        "../../agent/mode/user-input.ts",
    );
    link(module, false, &[Type("ApprovalBroker")], "../../agent/tool/approval.ts");
    link(
        module,
        false,
        &[Type("ToolInterceptor")],
        "../../agent/tool/pipeline-contract.ts",
    );
    link(
        module,
        false,
        &[Type("SpillStore")],
        "../../agent/tool/output-budget.ts",
    );
    link(module, false, &[Type("ContextSection")], "../../agent/context/types.ts");
    link(
        module,
        false,
        &[Value("captureContextSections")],
        "../../agent/context/section.ts",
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
        &[Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Value("objectValue"), Value("ownData")],
        "../common/data.ts",
    );
    hooks(
        module,
        &[
            "HOOK_EVENT_NAMES",
            "objectValue",
            "ownData",
            "compositionOptions",
            "captureContextSections",
        ],
    );
    let value = &[("value", "unknown")];
    surfaces(
        module,
        vec![
            composed(
                "captureLifecycleHookOptions",
                value,
                "{ readonly lifecycleHooks?: LifecycleHooksConfig }",
                "lifecycleHookOptions",
            )
            .docs(&["Capture the registration lists before the definition or session is used."]),
            composed(
                "captureRuntimeContextSections",
                value,
                "readonly ContextSection[] | undefined",
                "contextSections",
            ),
            composed(
                "captureApprovalBroker",
                value,
                "ApprovalBroker | undefined",
                "agentCallbacks",
            )
            .extra(&["'broker'"]),
            composed(
                "captureUserInputBroker",
                value,
                "UserInputBroker | undefined",
                "agentCallbacks",
            )
            .extra(&["'broker'"]),
            composed("captureSpillStore", value, "SpillStore | undefined", "agentCallbacks").extra(&["'spill'"]),
            composed(
                "captureInterceptors",
                value,
                "readonly ToolInterceptor[] | undefined",
                "agentCallbacks",
            )
            .extra(&["'interceptors'"]),
            composed("captureTurnHooks", value, "TurnHooks | undefined", "agentCallbacks").extra(&["'hooks'"]),
            composed("captureUsagePolicy", value, "UsagePolicy | undefined", "agentCallbacks").extra(&["'usage'"]),
        ],
    );
}

pub(super) fn program_host(module: &mut Module) {
    link(module, false, &[Value("History")], "../../agent/history/history.ts");
    link(
        module,
        false,
        &[Value("describe")],
        "../../agent/loop/program-support.ts",
    );
    link(
        module,
        false,
        &[Value("scheduleToolCalls"), Type("RunToolCallsOptions")],
        "../../agent/loop/schedule-host.ts",
    );
    link(
        module,
        false,
        &[Value("fixedApprovalBroker")],
        "../../agent/tool/approval.ts",
    );
    link(
        module,
        false,
        &[Value("captureToolDefinitions")],
        "../../agent/tool/capture.ts",
    );
    let definition = [
        Type("ToolDefinition"),
        Type("ToolExecutionResult"),
        Type("ToolRunContext"),
    ];
    link(module, false, &definition, "../../agent/tool/definition.ts");
    link(module, false, &[Value("ToolError")], "../../agent/tool/errors.ts");
    let nested = [
        Value("captureProgramGrants"),
        Type("ExperimentalProgramGrant"),
        Type("NestedToolDescriptor"),
    ];
    link(module, false, &nested, "../../agent/tool/nested.ts");
    link(
        module,
        false,
        &[Value("grantSizeError"), Value("resolveGrant")],
        "../../agent/tool/program-grant.ts",
    );
    link(
        module,
        false,
        &[Value("ProgramResultStore")],
        "../../agent/tool/program-results.ts",
    );
    link(module, false, &[Value("ToolRegistry")], "../../agent/tool/registry.ts");
    link(
        module,
        false,
        &[Value("createSpanId"), Value("createTraceId")],
        "../../agent/trace/trace.ts",
    );
    link(
        module,
        false,
        &[Value("requireAgentRuntime")],
        "../../internal/rust-host/agent-policy.ts",
    );
    link(
        module,
        false,
        &[Value("CLOSED_RUNTIME_LOGGER")],
        "../../logging/types.ts",
    );
    link(module, false, &[Value("captureToolSources")], "./definition.ts");
    link(module, false, &[Value("snapshotToolSources")], "./snapshot.ts");
    link(module, false, &[Type("ToolSource")], "./types.ts");
    verbatim(
        module,
        "export interface ExperimentalProgramHostOptions extends Pick<RunToolCallsOptions,
  'logger' | 'approvals' | 'interceptors' | 'checkpoint'> {
  readonly tools?: readonly ToolDefinition[]
  readonly toolSources?: readonly ToolSource[]
  readonly allow: ExperimentalProgramGrant['allow']
  readonly maxCalls: number
}",
    );
    let names = [
        "History",
        "describe",
        "scheduleToolCalls",
        "fixedApprovalBroker",
        "captureToolDefinitions",
        "ToolError",
        "captureProgramGrants",
        "grantSizeError",
        "resolveGrant",
        "ProgramResultStore",
        "ToolRegistry",
        "createSpanId",
        "createTraceId",
        "CLOSED_RUNTIME_LOGGER",
        "captureToolSources",
        "snapshotToolSources",
    ];
    hooks(module, &names);
    let params = &[
        ("program", "ToolDefinition"),
        ("options", "ExperimentalProgramHostOptions"),
    ];
    let host = "{ descriptors(): NestedToolDescriptor[]; run: (args: unknown, context: ToolRunContext) => Promise<ToolExecutionResult>; \
                snapshot(signal: AbortSignal): { descriptors: () => NestedToolDescriptor[]; \
                run: (args: unknown, context: ToolRunContext) => Promise<ToolExecutionResult> } }";
    core("experimentalCreateProgramHost", params, host, "programHost")
        .docs(&["Run a host-issued program call with the same grant and scheduler used for an agent round."])
        .emit(module);
}

pub(super) fn embedding_usage(module: &mut Module) {
    link(
        module,
        false,
        &[Type("EmbeddingTruncation")],
        "../../embedding/request.ts",
    );
    link(module, false, &[Type("EmbeddingWarning")], "../../embedding/result.ts");
    link(
        module,
        false,
        &[Type("EmbeddingUsageReport")],
        "../../embedding/usage.ts",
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
        &[
            Type("EmbeddingUsageAggregation"),
            Type("EmbeddingUsageAggregationInput"),
        ],
        "./usage.ts",
    );
    hooks(module, &["compositionPolicy"]);
    let indexes = ("indexes", "readonly number[]");
    surfaces(
        module,
        vec![
            composed(
                "readUsage",
                &[("usage", "unknown")],
                "{ input: number | string | null; total: number | string | null } | null",
                "readUsage",
            ),
            composed(
                "freezeUsage",
                &[("report", "EmbeddingUsageReport")],
                "EmbeddingUsageReport",
                "freezeUsage",
            ),
            composed(
                "usageWarning",
                &[("code", "number"), indexes],
                "EmbeddingWarning",
                "usageWarning",
            ),
            composed(
                "truncationWarnings",
                &[("truncation", "EmbeddingTruncation"), indexes],
                "readonly EmbeddingWarning[]",
                "truncationWarnings",
            ),
            composed(
                "aggregateEmbeddingUsage",
                &[("input", "EmbeddingUsageAggregationInput")],
                "EmbeddingUsageAggregation",
                "aggregateUsage",
            ),
        ],
    );
}

pub(super) fn team_board(module: &mut Module) {
    link(module, false, &[Value("AgentSdkError")], "../../errors/index.ts");
    link(module, false, &[Value("deepFreeze")], "../../primitives/index.ts");
    link(
        module,
        false,
        &[Value("createRustHost"), Value("runRustTask"), Type("RustCallback")],
        "./index.ts",
    );
    link(module, false, &[Type("RustTask")], "../rust-runtime/index.ts");
    let collaboration = [
        Type("CollaborationBoardSnapshot"),
        Type("ManagedTeamCollaborationOptions"),
    ];
    link(module, false, &collaboration, "../../agent/team/collaboration-types.ts");
    link(
        module,
        false,
        &[Type("CollaborationTaskBoard")],
        "../../agent/team/collaboration-board.ts",
    );
    link(module, false, &[Value("requireAgentRuntime")], "./agent-policy.ts");
    link(module, false, &[Value("numberFact")], "./leaf.ts");
    verbatim(
        module,
        "type BoardHost = ConstructorParameters<typeof CollaborationTaskBoard>[1]

export interface TeamBoardBinding {
  apply(operation: string, input: string): string
  change(input: string): RustTask
  notices(operation: string, input: string, effect: (kind: string, payload: string) => string): string
}",
    );
    hooks(
        module,
        &[
            "AgentSdkError",
            "deepFreeze",
            "createRustHost",
            "runRustTask",
            "numberFact",
        ],
    );
    let state = ("state", "TeamBoardBinding");
    let callbacks = &[
        ("host", "BoardHost"),
        ("actor", "string"),
        ("signal", "AbortSignal"),
        ("previous", "Promise<unknown>"),
        (
            "replace",
            "(after: CollaborationBoardSnapshot) => CollaborationBoardSnapshot",
        ),
    ];
    let change = &[
        state,
        ("input", "unknown"),
        ("callbacks", "Map<string, RustCallback>"),
        ("signal", "AbortSignal"),
    ];
    surfaces(
        module,
        vec![
            core(
                "configureBoard",
                &[state, ("options", "ManagedTeamCollaborationOptions")],
                "void",
                "configureBoard",
            ),
            core(
                "boardCallbacks",
                callbacks,
                "Map<string, RustCallback>",
                "boardCallbacks",
            ),
            core(
                "rehydrateTeamFault",
                &[("error", "unknown")],
                "unknown",
                "rehydrateTeamFault",
            ),
            core(
                "boardCommand",
                &[state, ("operation", "string"), ("input", "unknown")],
                "T",
                "boardCommand",
            )
            .generic(),
            core("boardChange", change, "Promise<T>", "boardChange").generic(),
        ],
    );
}
