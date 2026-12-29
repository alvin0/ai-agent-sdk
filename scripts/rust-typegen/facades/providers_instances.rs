//! Generated classes whose constructors and members forward to Rust glue: the hook session
//! lifecycle, tool registry views, program runs, scheduled tool slots and delivery staging, plus
//! the composed-team helper.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Slot, Surface, declared_class, glue_class, hooks as eager_hooks, surfaces};
use super::codex_surface::{comment, hook_factory, verbatim};

/// `coreJsGlue('instanceGlue', [action, this, [params...], extra])` as a class member.
fn instance(
    name: &'static str,
    params: Params,
    result: &'static str,
    action: &'static str,
    extra: &'static str,
) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireRustRuntime", "coreJsGlue")
        .operation("instanceGlue")
        .layout(&[Slot::Action, Slot::Raw("this"), Slot::Packed, Slot::Raw(extra)], None)
        .method()
}

/// `agentGlue(family, [action, this, ...params], host)` as a class member.
fn agent(
    family: &'static str,
    name: &'static str,
    params: Params,
    result: &'static str,
    action: &'static str,
) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("", "agentGlue")
        .operation(family)
        .layout(&[Slot::Action, Slot::Raw("this"), Slot::Params], Some("host"))
        .method()
}

pub(super) fn hook_session(module: &mut Module) {
    link(module, false, &[Type("UserMessage")], "../../message/index.ts");
    link(module, false, &[Type("CallConfig")], "../../contract/call-config.ts");
    link(
        module,
        false,
        &[Type("RunAccountingPort")],
        "../accounting/contracts.ts",
    );
    link(module, false, &[Type("AgentSession")], "../define/session.ts");
    link(
        module,
        false,
        &[Type("CollaborationTask")],
        "../../contract/collaboration-types.ts",
    );
    link(
        module,
        false,
        &[
            Type("HookMessageEvent"),
            Type("LifecycleRegistry"),
            Type("LifecycleScope"),
        ],
        "../../internal/rust-host/agent-hook-registry.ts",
    );
    let lifecycle = "../../internal/rust-host/agent-hook-lifecycle.ts";
    link(module, false, &[Value("createHookSessionTracker")], lifecycle);
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    let reexports = [
        Value("sessionLifecycle"),
        Value("managedLifecycleOptions"),
        Value("beginStandaloneLifecycle"),
        Value("endStandaloneLifecycle"),
    ];
    link(module, true, &reexports, lifecycle);
    hook_factory(module, &["createHookSessionTracker"]);
    link(
        module,
        false,
        &[Value("initializeSessionLifecycle"), Type("LifecycleHost")],
        "../../internal/rust-host/session-lifecycle.ts",
    );
    verbatim(module, "type ModelBinding = Pick<CallConfig, 'provider' | 'model'>");
    let tracked = |name, params, result| {
        Surface::new(name, params, result, name)
            .bridge("requireRustRuntime", "coreJsGlue")
            .operation("instanceGlue")
            .layout(
                &[Slot::Action, Slot::Raw("this.tracker"), Slot::Packed, Slot::Raw("''")],
                None,
            )
            .method()
    };
    glue_class(
        module,
        "SessionLifecycleTracker",
        vec![
            instance(
                "tracker",
                &[],
                "ReturnType<typeof createHookSessionTracker>",
                "sessionTracker",
                "hooks()",
            )
            .field("private readonly tracker"),
            tracked("size", &[], "number").getter(),
            tracked(
                "add",
                &[("session", "AgentSession"), ("ref", "WeakRef<AgentSession>")],
                "void",
            ),
            tracked("delete", &[("ref", "WeakRef<AgentSession>")], "void"),
            tracked("close", &[], "Promise<PromiseSettledResult<void>[]>"),
        ],
    );
    let invoke = |name, params, result, action| {
        Surface::new(name, params, result, action)
            .bridge("", "this.host.invoke")
            .operation("")
            .layout(&[Slot::Action, Slot::Packed], None)
            .flat()
            .method()
    };
    let host = |name, params, result| invoke(name, params, result, name);
    let fields = [
        "readonly registry: LifecycleRegistry | undefined",
        "scope: LifecycleScope | undefined",
        "private readonly host: LifecycleHost",
        "source: 'startup' | 'resume'",
    ];
    let scope = &[
        ("signal", "AbortSignal"),
        ("emit?", "(event: HookMessageEvent) => void"),
        ("accounting?", "RunAccountingPort"),
    ];
    let begin = &[
        ("binding", "ModelBinding"),
        ("task?", "string"),
        ("initialModel?", "ModelBinding"),
    ];
    let task = &[
        ("action", "string"),
        ("task", "CollaborationTask"),
        ("signal", "AbortSignal"),
    ];
    let finish = &[("threw", "boolean"), ("failed", "boolean"), ("oneShot", "boolean")];
    let end = &[("reason", "'close' | 'reset' | 'error'"), ("scope?", "LifecycleScope")];
    declared_class(
        module,
        "SessionLifecycle",
        &fields,
        vec![
            Surface::new("constructor", &[("session", "AgentSession")], "void", "")
                .bridge("", "initializeSessionLifecycle")
                .operation("")
                .layout(&[Slot::Raw("this"), Slot::Params], None)
                .flat()
                .constructor(),
            host("trackIn", &[("lifecycles", "SessionLifecycleTracker")], "void"),
            host("assertOpen", &[], "void"),
            host("createScope", scope, "LifecycleScope | undefined"),
            host("begin", begin, "Promise<void>"),
            host("prompt", &[("message", "UserMessage")], "Promise<UserMessage>"),
            host("inspectStoredPrompts", &[], "Promise<void>"),
            host("skills", &[], "Promise<void>"),
            host("task", task, "Promise<void>"),
            invoke("close", &[], "Promise<void>", "end").extra(&["'close'"]),
            host("finishRun", finish, "Promise<void>"),
            host("end", end, "Promise<void>"),
        ],
    );
}

pub(super) fn tool_registry(module: &mut Module) {
    link(
        module,
        false,
        &[Value("catalogIdentities"), Value("openToolTable")],
        "../../internal/rust-host/tool-identities.ts",
    );
    link(
        module,
        false,
        &[Value("getRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Type("ToolSchema")], "../../contract/index.ts");
    link(module, false, &[Value("AgentSdkError")], "../../errors/index.ts");
    link(module, false, &[Value("deepFreeze")], "../../primitives/index.ts");
    link(
        module,
        false,
        &[Type("ToolDefinition"), Type("ToolExecutionMode")],
        "./definition.ts",
    );
    link(module, false, &[Value("TOOL_REGISTRY_ERROR_CODES")], "./config.ts");
    link(module, false, &[Value("captured")], "./callback-binding.ts");
    link(module, false, &[Value("isValidatedControl")], "./generated-control.ts");
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    verbatim(module, include_str!("providers_instances_registry.ts.txt"));
    let registry = |name, params, result, action| agent("toolRegistry", name, params, result, action);
    let name = &[("name", "string")];
    let mode = &[("name", "string"), ("args", "unknown")];
    let filter = &[
        ("source", "ToolCatalog"),
        ("allow", "ReadonlySet<string> | undefined"),
        ("deny", "Pick<ReadonlySet<string>, 'has'>"),
    ];
    comment(module, &["A live filtered view of a tool catalog."], 0);
    declared_class(
        module,
        "FilteredCatalog implements ToolCatalog",
        &["private readonly source: ToolCatalog"],
        vec![
            registry("constructor", filter, "void", "filter").constructor(),
            registry("get", name, "ToolDefinition | undefined", "filterGet"),
            registry("has", name, "boolean", "filterHas"),
            registry("names", &[], "readonly string[]", "filterNames"),
            registry("schemas", &[], "readonly ToolSchema[]", "filterSchemas"),
            registry("executionMode", mode, "ToolExecutionMode", "filterMode"),
        ],
    );
    glue_class(
        module,
        "ToolRegistry implements ToolCatalog",
        vec![
            registry("tools", &[], "Map<string, ToolDefinition>", "init")
                .field("private readonly tools")
                .bridge("", "openToolTable")
                .operation("")
                .layout(&[Slot::Raw("this")], None)
                .flat(),
            registry(
                "register",
                &[("definition", "ToolDefinition<Args>")],
                "() => void",
                "register",
            )
            .type_param("Args")
            .bridge("", "registerToolReference")
            .operation("")
            .layout(&[Slot::Raw("this"), Slot::Params], None)
            .flat(),
            registry(
                "registerAll",
                &[("definitions", "readonly ToolDefinition<never>[]")],
                "() => void",
                "registerAll",
            ),
            // Closure identity lives in the host map. Forward raw lookups without re-entering Rust.
            registry("get", name, "ToolDefinition | undefined", "get")
                .bridge("", "this.tools.get")
                .operation("")
                .layout(&[Slot::Params], None)
                .flat(),
            registry("has", name, "boolean", "has")
                .bridge("", "this.tools.has")
                .operation("")
                .layout(&[Slot::Params], None)
                .flat(),
            registry("names", &[], "readonly string[]", "names")
                .bridge("", "Array.from")
                .operation("")
                .layout(&[Slot::Raw("this.tools.keys()")], None)
                .flat(),
            registry("schemas", &[], "readonly ToolSchema[]", "schemas")
                .bridge("", "materializeSchemas")
                .operation("")
                .layout(&[Slot::Raw("this.tools.values()")], None)
                .flat(),
            registry("executionMode", mode, "ToolExecutionMode", "mode"),
            registry("view", &[("filter", "ToolFilter")], "ToolCatalog", "view"),
        ],
    );
    verbatim(
        module,
        "const host = { AgentSdkError, deepFreeze, isValidatedControl, FilteredCatalog, state: catalogIdentities }",
    );
    verbatim(module, include_str!("providers_instances_batch.ts.txt"));
}

pub(super) fn program_host(module: &mut Module) {
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    link(
        module,
        false,
        &[Value("attachChildWaits"), Value("ProgramWaits")],
        "../tool/program-waits.ts",
    );
    link(
        module,
        false,
        &[Value("agentPolicy")],
        "../../internal/rust-host/agent-policy.ts",
    );
    link(
        module,
        false,
        &[Value("agentTask")],
        "../../internal/rust-host/agent-task.ts",
    );
    link(module, false, &[Value("ToolCallId")], "../../primitives/index.ts");
    link(
        module,
        false,
        &[Value("snapshotJsonValue")],
        "../../primitives/json-snapshot.ts",
    );
    link(module, false, &[Type("ToolDefinition")], "../tool/definition.ts");
    link(module, false, &[Value("ToolError")], "../tool/errors.ts");
    link(module, false, &[Type("NestedToolPort")], "../tool/nested.ts");
    link(
        module,
        false,
        &[Value("checkOutputSchema")],
        "../tool/output-schema-tree.ts",
    );
    let pipeline = [
        Value("dispatchAuthorizedToolCall"),
        Value("prepareToolCall"),
        Value("toolFailure"),
        Type("ToolCallRequest"),
    ];
    link(module, false, &pipeline, "../tool/pipeline-contract.ts");
    link(
        module,
        false,
        &[Value("createSpanId"), Type("TraceRef")],
        "../trace/trace.ts",
    );
    link(module, false, &[Type("StepRuntime")], "./program.ts");
    link(
        module,
        false,
        &[Value("describe"), Value("refuse")],
        "./program-support.ts",
    );
    link(module, false, &[Value("ToolStages")], "./tool-stages.ts");
    link(
        module,
        false,
        &[
            Value("errorCode"),
            Value("immutableResult"),
            Value("messageOf"),
            Type("ToolCallHost"),
        ],
        "./tool-call-support.ts",
    );
    verbatim(
        module,
        "type Captured = ReadonlyMap<string, ToolDefinition | undefined>
type Outer = { call: ToolCallRequest; trace: TraceRef; signal: AbortSignal; waits: ProgramWaits | undefined }
const host = { agentTask, agentPolicy, ProgramWaits, describe, ToolError, ToolCallId, snapshotJsonValue, createSpanId,
  ToolStages, attachChildWaits, prepareToolCall, dispatchAuthorizedToolCall, checkOutputSchema,
  errorCode, messageOf, toolFailure, refuse, immutableResult }

export const MAX_NESTED_ARGUMENT_BYTES = 64 * 1024",
    );
    let run = |name, params, result, action| agent("programRun", name, params, result, action);
    let open = &[
        ("options", "ToolCallHost"),
        ("step", "StepRuntime"),
        ("grant", "{ maxCalls: number; tools: Captured }"),
        ("outer", "Outer"),
    ];
    let fields = [
        "readonly port: NestedToolPort",
        "private readonly state: { readonly port: NestedToolPort; fatal: unknown }",
    ];
    declared_class(
        module,
        "ProgramRun",
        &fields,
        vec![
            run("constructor", open, "void", "init").constructor(),
            run("fatal", &[], "unknown", "fatal").getter(),
            run("fatal", &[("value", "unknown")], "void", "setFatal").setter(),
            run("concludedBy", &[], "string | undefined", "conclusion").getter(),
            run("close", &[("timeout", "number")], "Promise<boolean>", "close"),
            run("abort", &[("reason", "unknown")], "void", "abort"),
            run("bindExecutionSignal", &[("signal", "AbortSignal")], "void", "signal"),
        ],
    );
}

pub(super) fn slot_host(module: &mut Module) {
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    link(
        module,
        false,
        &[Value("resolveGrant"), Value("grantSizeError")],
        "../tool/program-grant.ts",
    );
    link(
        module,
        false,
        &[Value("createToolResultMessage"), Value("createUserMessage")],
        "../../message/index.ts",
    );
    link(
        module,
        false,
        &[Value("agentPolicy")],
        "../../internal/rust-host/agent-policy.ts",
    );
    link(
        module,
        false,
        &[Value("agentTask")],
        "../../internal/rust-host/agent-task.ts",
    );
    link(module, false, &[Type("ToolExecutionResult")], "../tool/definition.ts");
    link(
        module,
        false,
        &[
            Value("publicToolException"),
            Value("renderToolError"),
            Value("toolErrorDisposition"),
        ],
        "../tool/errors.ts",
    );
    let pipeline = [
        Value("dispatchAuthorizedToolCall"),
        Value("toolFailure"),
        Type("prepareToolCall"),
        Type("ToolCallRequest"),
    ];
    link(module, false, &pipeline, "../tool/pipeline-contract.ts");
    link(module, false, &[Value("createSpanId")], "../trace/trace.ts");
    link(module, false, &[Value("attachNestedToolPort")], "../tool/nested.ts");
    link(module, false, &[Value("ProgramWaits")], "../tool/program-waits.ts");
    link(
        module,
        false,
        &[Type("InternalScheduleOptions"), Type("RunToolCallsOptions")],
        "./schedule-host.ts",
    );
    link(
        module,
        false,
        &[Value("ProgramRun"), Type("StepRuntime")],
        "./program.ts",
    );
    link(module, false, &[Value("boundOutput")], "./schedule-output.ts");
    link(module, false, &[Value("ToolStages")], "./tool-stages.ts");
    let support = [
        Value("emitEvent"),
        Value("errorCode"),
        Value("immutableResult"),
        Value("messageOf"),
        Value("now"),
        Value("teardownFailure"),
    ];
    link(module, false, &support, "./tool-call-support.ts");
    verbatim(module, include_str!("providers_instances_slot.ts.txt"));
    let slot = |name, params, result, action| agent("scheduledSlot", name, params, result, action);
    let open = &[
        ("options", "RunToolCallsOptions"),
        ("prepared", "Prepared"),
        ("step", "StepRuntime"),
        ("internal", "InternalScheduleOptions"),
        ("exclusive", "boolean"),
    ];
    let fields = [
        "readonly call: ToolCallRequest",
        "private readonly state: { readonly call: ToolCallRequest }",
    ];
    declared_class(
        module,
        "ScheduledToolHost",
        &fields,
        vec![
            slot("constructor", open, "void", "init").constructor(),
            slot("drive", &[("phase", "Phase")], "Promise<Publication>", "drive"),
            slot("close", &[], "void", "close"),
        ],
    );
}

pub(super) fn delivery_staging(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ObservationExportItem")],
        "../exporter/delivery-types.ts",
    );
    link(
        module,
        false,
        &[Type("RuntimeObservationExporterRegistration")],
        "../exporter/types.ts",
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
        &[Value("observeStaging")],
        "../../internal/rust-host/composition-delivery.ts",
    );
    link(module, false, &[Value("capturedOptionalMethod")], "../common/data.ts");
    link(module, false, &[Value("DELIVERY_ERROR_CODES")], "./config.ts");
    link(module, false, &[Value("isPreparedEvent")], "./event.ts");
    link(module, false, &[Value("isPreparedTerminal")], "./terminal.ts");
    link(module, false, &[Value("DeliveryDataError")], "./data.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    let names = [
        "compositionPolicy",
        "requireCompositionRuntime",
        "observeStaging",
        "capturedOptionalMethod",
        "isPreparedEvent",
        "isPreparedTerminal",
        "DeliveryDataError",
    ];
    hook_factory(module, &names);
    verbatim(
        module,
        "export interface StagingFailure {
  readonly exporterIndex: number
  readonly required: boolean
  readonly code: typeof DELIVERY_ERROR_CODES.STAGE_FAILED
  readonly stage: 'stage'
  readonly message: string
}",
    );
    let fields = [
        "private readonly onFailure: (failure: StagingFailure) => void",
        "private readonly state: { isOpen(): boolean; seal(): void }",
        "private readonly hooks: readonly { readonly invoke: ((item: ObservationExportItem) => void | Promise<void>) | undefined; readonly required: boolean }[]",
    ];
    let open = &[
        ("registrations", "readonly RuntimeObservationExporterRegistration[]"),
        ("onFailure", "(failure: StagingFailure) => void"),
    ];
    declared_class(
        module,
        "DeliveryStaging",
        &fields,
        vec![
            instance("constructor", open, "void", "stagingInit", "hooks()").constructor(),
            instance(
                "stage",
                &[("item", "ObservationExportItem")],
                "void",
                "stagingStage",
                "hooks()",
            ),
            instance("seal", &[], "void", "seal", "'state'"),
        ],
    );
}

pub(super) fn tool_stages(module: &mut Module) {
    let pipeline = [
        Value("authorizeToolCall"),
        Value("finalizeToolCall"),
        Type("AuthorizedToolCall"),
        Type("PreparedToolCall"),
        Type("ToolCallRequest"),
    ];
    link(module, false, &pipeline, "../tool/pipeline-contract.ts");
    link(module, false, &[Type("ToolExecutionResult")], "../tool/definition.ts");
    link(
        module,
        false,
        &[Value("agentPolicy")],
        "../../internal/rust-host/agent-policy.ts",
    );
    link(module, false, &[Type("TraceRef")], "../trace/trace.ts");
    link(module, false, &[Type("ProgramWaits")], "../tool/program-waits.ts");
    link(
        module,
        false,
        &[Type("RustErrorCallback")],
        "../../internal/rust-host/executor.ts",
    );
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    link(module, false, &[Value("checkpointFailure")], "./program-support.ts");
    link(
        module,
        false,
        &[
            Value("emitEvent"),
            Value("now"),
            Value("teardownFailure"),
            Value("withApprovalEvents"),
            Type("ToolCallHost"),
        ],
        "./tool-call-support.ts",
    );
    eager_hooks(
        module,
        &[
            "authorizeToolCall",
            "finalizeToolCall",
            "agentPolicy",
            "checkpointFailure",
            "emitEvent",
            "now",
            "teardownFailure",
            "withApprovalEvents",
        ],
    );
    let stage = |name, params, result| {
        Surface::new(name, params, result, name)
            .bridge("", "agentGlue")
            .operation("toolStages")
            .layout(&[Slot::Action, Slot::Raw("this"), Slot::Params], Some("hooks"))
            .method()
    };
    let fields = [
        "authorized: AuthorizedToolCall | undefined",
        "result: ToolExecutionResult",
        "readonly host: ToolCallHost",
        "readonly call: ToolCallRequest",
        "readonly trace: TraceRef",
        "readonly signal: AbortSignal",
        "readonly timeout: number",
        "readonly awaitStage: () => Promise<unknown>",
        "readonly settleStage: () => Promise<void>",
        "readonly aborted: () => boolean",
    ];
    let open = &[
        ("host", "ToolCallHost"),
        ("call", "ToolCallRequest"),
        ("trace", "TraceRef"),
        ("signal", "AbortSignal"),
        ("timeout", "number"),
    ];
    let parent = ("parentCallId?", "ToolCallRequest['callId']");
    declared_class(
        module,
        "ToolStages",
        &fields,
        vec![
            stage("constructor", open, "void")
                .constructor()
                .layout(&[Slot::Raw("'init'"), Slot::Raw("this"), Slot::Params], Some("hooks")),
            stage(
                "track",
                &[("pending", "Promise<T>"), ("accept?", "(value: T) => unknown")],
                "void",
            )
            .generic(),
            stage(
                "authorize",
                &[("prepared", "PreparedToolCall"), ("waits?", "ProgramWaits")],
                "void",
            ),
            stage("checkpoint", &[parent], "void"),
            stage("execute", &[("pending", "Promise<ToolExecutionResult>")], "void"),
            stage("finalize", &[], "void"),
            stage("startSpan", &[("recovered?", "boolean"), parent], "Promise<void>"),
            stage(
                "endSpan",
                &[("status?", "'aborted' | 'error' | 'success'")],
                "Promise<void>",
            ),
            stage("errors", &[], "Map<string, RustErrorCallback>"),
        ],
    );
}

pub(super) fn pipeline_support(module: &mut Module) {
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    link(module, false, &[Value("utf16Units")], "../../primitives/utf16.ts");
    link(
        module,
        false,
        &[Value("requireToolRuntime"), Value("toolPolicy")],
        "./rust-tool.ts",
    );
    link(
        module,
        false,
        &[Value("materializeToolArgument")],
        "./argument-input.ts",
    );
    link(module, false, &[Type("ContentBlock")], "../../message/index.ts");
    link(module, false, &[Type("JsonObject")], "../../primitives/index.ts");
    link(module, false, &[Type("ToolFailure")], "./definition.ts");
    eager_hooks(
        module,
        &[
            "requireToolRuntime",
            "utf16Units",
            "materializeToolArgument",
            "toolPolicy",
        ],
    );
    let support = |name, params, result, action| {
        Surface::new(name, params, result, action)
            .bridge("", "agentGlue")
            .operation("toolPipelineSupport")
            .layout(&[Slot::Action, Slot::Params], Some("hooks"))
    };
    let failure = &[
        ("message", "string"),
        ("code", "string"),
        (
            "extra = {}",
            "{ meta?: JsonObject; additionalContext?: readonly ContentBlock[] }",
        ),
    ];
    let parsed = "{ ok: true; value: unknown } | { ok: false; message: string }";
    surfaces(
        module,
        vec![
            support("toolFailure", failure, "ToolFailure", "failure"),
            support("parseRawArguments", &[("raw", "string")], parsed, "parse"),
            support("messageOf", &[("value", "unknown")], "string", "message"),
            support(
                "positiveSafeInteger",
                &[("value", "number"), ("field", "string")],
                "number",
                "integer",
            ),
            support(
                "raceWithSignal",
                &[("pending", "Promise<T>"), ("signal", "AbortSignal")],
                "Promise<T>",
                "raceAsync",
            )
            .generic(),
        ],
    );
}

pub(super) fn managed_lead(module: &mut Module) {
    link(module, false, &[Type("TurnHooks")], "../loop/event-types.ts");
    link(
        module,
        false,
        &[Type("TeamSynthesisGuard")],
        "../../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    link(module, false, &[Value("requireTeamRuntime")], "./team-runtime.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    hook_factory(module, &["requireTeamRuntime"]);
    verbatim(
        module,
        "interface ManagedLeadHost {
  flushReports(): Promise<boolean>
  deferReports(): void
  onLeadEnd?(canContinue: boolean): Promise<void> | undefined
  yielded(reason: 'host' | 'workers' | 'capacity'): void
  shouldYield(): boolean
}",
    );
    let guard = |name, result, action, extra| instance(name, &[], result, action, "'guard'").extra(extra);
    comment(
        module,
        &["Bound empty synthesis retries; actual worker progress restores the budget."],
        0,
    );
    declared_class(
        module,
        "ManagedSynthesisGuard",
        &["private readonly guard: TeamSynthesisGuard", "readonly limit: number"],
        vec![
            instance(
                "constructor",
                &[("revision", "number"), ("limit?", "number")],
                "void",
                "synthesisGuard",
                "hooks()",
            )
            .constructor(),
            guard("used", "number", "property", &["'used'"]).getter(),
            guard("exhausted", "boolean", "property", &["'exhausted'"]).getter(),
            instance(
                "observe",
                &[("revision", "number"), ("outstanding", "number")],
                "void",
                "observe",
                "'guard'",
            ),
            instance("wake", &[], "void", "wake", "'guard'"),
            guard("dispose", "void", "disposeGuard", &[]),
        ],
    );
    let lead = Surface::new(
        "hooks",
        &[("host", "TurnHooks | undefined")],
        "TurnHooks",
        "managedLead",
    )
    .bridge("", "agentGlue")
    .operation("managedLead")
    .layout(&[Slot::Raw("this.host"), Slot::Params], Some("{}"))
    .method();
    declared_class(
        module,
        "ManagedLeadCoordination",
        &["private readonly host: ManagedLeadHost"],
        vec![
            instance(
                "constructor",
                &[("host", "ManagedLeadHost")],
                "void",
                "assign",
                "'host'",
            )
            .constructor(),
            lead,
        ],
    );
}

pub(super) fn hook_registry(module: &mut Module) {
    link(module, false, &[Value("requireAgentRuntime")], "./agent-policy.ts");
    link(module, false, &[Type("UserMessage")], "../../message/index.ts");
    link(module, false, &[Type("SdkLogger")], "../../logging/types.ts");
    let types = [
        Type("HookBaseInput"),
        Type("HookEventInputMap"),
        Type("HookEventName"),
        Type("HookOutput"),
        Type("HookRegistration"),
        Type("HooksConfig"),
    ];
    link(module, false, &types, "../../agent/hooks/types.ts");
    link(
        module,
        false,
        &[Type("RunAccountingPort")],
        "../../agent/accounting/contracts.ts",
    );
    link(
        module,
        false,
        &[Value("captureHookSources"), Value("hookMatches"), Value("runHookScope")],
        "./agent-hooks.ts",
    );
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    link(module, false, &[Value("LifecycleHookStop")], "./agent-hook-stop.ts");
    link(
        module,
        true,
        &[Value("LifecycleHookStop"), Value("hookStopped")],
        "./agent-hook-stop.ts",
    );
    verbatim(
        module,
        "export { discardHookInbox as discardLifecycleInbox, hookContextMessage as hookContext,
  hookErrorInfo as hookError, newHookInbox as lifecycleInbox,
} from './agent-hooks.ts'

export type LifecycleHooksConfig = HooksConfig | readonly HooksConfig[]
type Identity = Omit<HookBaseInput, 'hookEventName' | 'signal'>
export interface HookMessageEvent extends Identity {
  readonly type: 'hook-system-message'
  readonly hookEventName: HookEventName
  readonly message: string
}

type Output = {
  [E in HookEventName]: HookOutput<E>
}[HookEventName] & {
  decision?: 'allow' | 'ask' | 'deny' | 'abort' | 'block'
  reason?: string
  additionalContext?: string
  updatedArgs?: unknown
  updatedResult?: HookOutput<'PostToolUse'>['updatedResult']
  updatedPrompt?: string
  customInstructions?: string
}",
    );
    let lifecycle = |name, params, result, action, slots: &'static [Slot]| {
        Surface::new(name, params, result, action)
            .bridge("requireAgentRuntime", "coreJsGlue")
            .operation("lifecycleRegistry")
            .layout(slots, None)
            .method()
    };
    let event = &[("event", "'PreToolUse' | 'PermissionRequest'"), ("toolName", "string")];
    declared_class(
        module,
        "LifecycleRegistry",
        &["private readonly sources: readonly HooksConfig[]"],
        vec![
            instance(
                "constructor",
                &[("config", "LifecycleHooksConfig")],
                "void",
                "lifecycleRegistry",
                "{ captureHookSources }",
            )
            .constructor(),
            lifecycle(
                "matchesTool",
                event,
                "boolean",
                "matches",
                &[Slot::Action, Slot::Raw("this"), Slot::Params, Slot::Raw("hookMatches")],
            ),
            lifecycle(
                "registrations",
                &[("event", "E")],
                "readonly HookRegistration<E>[]",
                "registrations",
                &[Slot::Action, Slot::Raw("this.sources"), Slot::Params],
            )
            .type_param("E")
            .generic_bound("HookEventName"),
        ],
    );
    verbatim(module, "type PendingOutput = { event: HookEventName; name: string; position: Identity; result?: InvocationResult | null }
export interface LifecycleInbox {
  pending: PendingOutput[]
  context: string[]
  controller: AbortController
}

type ScopeOptions = {
  emit: (event: HookMessageEvent) => void | Promise<void>
  accounting?: RunAccountingPort
  logger?: SdkLogger
  inbox?: LifecycleInbox
}

type InvocationResult = {
  output: Output
  operation: string | undefined
  failure?: { status: 'error' | 'aborted'; error: Error }
}");
    let fields = [
        "private readonly driver: ReturnType<typeof runHookScope>",
        "readonly registry: LifecycleRegistry",
        "readonly identity: Identity",
        "readonly signal: AbortSignal",
    ];
    let open = &[
        ("registry", "LifecycleRegistry"),
        ("identity", "Identity"),
        ("signal", "AbortSignal"),
        ("options", "ScopeOptions"),
    ];
    let fire = &[
        ("event", "E"),
        ("payload", "HookEventInputMap[E]"),
        ("signal?", "AbortSignal"),
        ("position?", "Identity"),
    ];
    let driver = |name, params, result, action| instance(name, params, result, action, "'driver'");
    declared_class(
        module,
        "LifecycleScope",
        &fields,
        vec![
            instance("constructor", open, "void", "lifecycleScope", "{ runHookScope }").constructor(),
            driver("discardBackground", &[], "void", "discard"),
            driver("setPosition", &[("position", "Identity")], "void", "setPosition"),
            lifecycle(
                "assertRunning",
                &[],
                "void",
                "assertRunning",
                &[
                    Slot::Action,
                    Slot::Raw("this.driver"),
                    Slot::Raw("this.signal"),
                    Slot::Raw("LifecycleHookStop"),
                ],
            ),
            driver("workerStarted", &[], "boolean", "property")
                .extra(&["'workerStarted'"])
                .getter(),
            driver("flush", &[], "Promise<readonly UserMessage[]>", "flush"),
            driver(
                "notify",
                &[("event", "HookEventName"), ("message", "string")],
                "Promise<void>",
                "notify",
            ),
            driver("fire", fire, "Promise<HookOutput<E>>", "fire")
                .type_param("E")
                .generic_bound("HookEventName"),
        ],
    );
}
