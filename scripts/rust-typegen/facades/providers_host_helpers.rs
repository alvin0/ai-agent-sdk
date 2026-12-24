//! Host helper facades: error and observation-error inspection for Rust policies, and provider
//! registry support. Each forwards to the Rust `hostHelpers` glue with lazily read host hooks.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Slot, Surface, surfaces};
use super::codex_surface::{hook_factory, verbatim};

/// `requireRustRuntime().coreJsGlue('hostHelpers', [action, [params...], hooks()])`.
fn host(name: &'static str, params: Params, result: &'static str, action: &'static str) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireRustRuntime", "coreJsGlue")
        .operation("hostHelpers")
        .layout(&[Slot::Action, Slot::Packed, Slot::Raw("hooks()")], None)
}

pub(super) fn host_errors(module: &mut Module) {
    link(module, false, &[Value("leafPolicy")], "./leaf.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    link(module, false, &[Value("snapshotPlain")], "./plain.ts");
    hook_factory(module, &["leafPolicy", "snapshotPlain"]);
    let params = &[
        ("operation", "string"),
        ("value", "unknown"),
        ("sdkError?", "abstract new (...args: never[]) => Error"),
    ];
    surfaces(
        module,
        vec![
            host("errorPolicy", params, "T", "errorPolicy").generic(),
            host("scalar", &[("value", "unknown")], "string | number | null", "scalar"),
        ],
    );
}

pub(super) fn host_observation_error(module: &mut Module) {
    link(module, false, &[Type("SafeErrorRecord")], "../../observation/event.ts");
    link(
        module,
        false,
        &[Value("diagnosticErrorCode")],
        "../../errors/diagnostic-code.ts",
    );
    link(module, false, &[Value("observationPolicy")], "./observation.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    hook_factory(module, &["observationPolicy", "diagnosticErrorCode"]);
    let params = &[("value", "unknown"), ("includeStack", "boolean")];
    host("safeErrorFromHost", params, "SafeErrorRecord", "safeError").emit(module);
}

pub(super) fn registry_support(module: &mut Module) {
    link(
        module,
        false,
        &[Type("ProviderInfo"), Type("RuntimeDefaults")],
        "../contract/model-info.ts",
    );
    link(
        module,
        false,
        &[Value("ModelError"), Value("REGISTRY_ERROR_CODES")],
        "../errors/model-error.ts",
    );
    link(
        module,
        false,
        &[Value("captureRuntimeDefaults")],
        "../internal/rust-host/registry-defaults.ts",
    );
    link(
        module,
        false,
        &[Type("RuntimeAdapterRegistration")],
        "./model-stream.ts",
    );
    link(
        module,
        false,
        &[Type("AdapterRegistrationHandle")],
        "../plugin/provider-plugin.ts",
    );
    link(module, false, &[Value("modelRuntimePolicy")], "./require-runtime.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    verbatim(
        module,
        "type RegistrationEvidence = {
  providerFamily?: NonNullable<RuntimeAdapterRegistration['family']>
  providerPluginId?: NonNullable<RuntimeAdapterRegistration['pluginId']>
  isRetryable?: (code: string) => boolean
}",
    );
    hook_factory(
        module,
        &[
            "ModelError",
            "REGISTRY_ERROR_CODES",
            "captureRuntimeDefaults",
            "modelRuntimePolicy",
            "requireRustRuntime",
        ],
    );
    let callbacks = &[
        ("release", "() => void"),
        ("replace", "(providers: readonly string[]) => void"),
    ];
    surfaces(
        module,
        vec![
            host(
                "adapterRegistrationHandle",
                callbacks,
                "AdapterRegistrationHandle",
                "registrationHandle",
            ),
            host(
                "validateAdapterInfo",
                &[("provider", "string"), ("info", "ProviderInfo")],
                "void",
                "validateAdapter",
            ),
            host(
                "registrationEvidence",
                &[("registration", "RuntimeAdapterRegistration | undefined")],
                "RegistrationEvidence",
                "registrationEvidence",
            ),
            host(
                "positiveSafeInteger",
                &[("value", "number"), ("label", "string")],
                "number",
                "positive",
            ),
            host(
                "validateRuntimeDefaults",
                &[("defaults", "RuntimeDefaults")],
                "RuntimeDefaults",
                "runtimeDefaults",
            ),
        ],
    );
}

pub(super) fn json_snapshot(module: &mut Module) {
    link(module, false, &[Type("JsonObject"), Type("JsonValue")], "./json.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    verbatim(
        module,
        "export interface JsonSnapshotLimits {
  readonly maxObjectFields: number
  readonly maxArrayItems: number
  readonly maxDepth: number
  readonly maxNodes: number
  readonly maxKeyBytes: number
  readonly maxBytes: number
}

/**
 * Decides one bound in place of the plain `observed <= maximum` comparison.
 * `kind` is 1 for array lengths and 0 for every other bound.
 */
type CheckBound = (kind: 0 | 1, observed: number, maximum: number) => boolean",
    );
    let params = &[
        ("value", "unknown"),
        ("limits", "JsonSnapshotLimits"),
        ("bound?", "CheckBound"),
    ];
    let plain = |name, result, action| {
        Surface::new(name, params, result, action)
            .bridge("requireRustRuntime", "coreJsGlue")
            .operation("hostHelpers")
            .layout(&[Slot::Action, Slot::Packed, Slot::Raw("{}")], None)
    };
    surfaces(
        module,
        vec![
            plain("snapshotJsonObject", "Readonly<JsonObject>", "jsonObject")
                .docs(&["Clone bounded lossless JSON without invoking accessors or serialization hooks."]),
            plain("snapshotJsonValue", "JsonValue", "jsonValue")
                .docs(&["Clone any bounded lossless JSON value, including primitive and array locators."]),
        ],
    );
}

pub(super) fn error_facts(module: &mut Module) {
    link(module, false, &[Value("leafPolicy")], "./leaf.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    hook_factory(module, &["leafPolicy"]);
    verbatim(
        module,
        "type FactKind = 'indexes' | 'limit' | 'text'
type Facts = Readonly<Record<string, FactKind>>",
    );
    let options = ("options", "object | undefined");
    let fields = ("fields", "Facts");
    let validate = &[
        ("operation", "string"),
        ("message", "unknown"),
        ("code", "unknown"),
        options,
        fields,
    ];
    surfaces(
        module,
        vec![
            host("validateErrorFacts", validate, "void", "validateErrorFacts"),
            host(
                "assignErrorFacts",
                &[("target", "object"), options, fields],
                "void",
                "assignErrorFacts",
            ),
        ],
    );
}

pub(super) fn usage_rollup(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireAgentRuntime")],
        "../../internal/rust-host/agent-policy.ts",
    );
    link(module, false, &[Type("ModelCallReport")], "../../observation/report.ts");
    link(module, false, &[Type("OperationStatus")], "../../observation/event.ts");
    link(module, false, &[Value("OPERATION_KINDS")], "./config.ts");
    link(
        module,
        false,
        &[Type("RunOperationCounts"), Type("TrackedOperationKind")],
        "./report.ts",
    );
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    hook_factory(module, &["requireAgentRuntime", "OPERATION_KINDS"]);
    verbatim(
        module,
        "interface Operation {
  readonly kind: TrackedOperationKind
  readonly status?: OperationStatus | undefined
}",
    );
    let params = &[
        ("operations", "Iterable<Operation>"),
        ("modelCalls", "Iterable<ModelCallReport>"),
    ];
    host(
        "rustOperationCounts",
        params,
        "Record<TrackedOperationKind, RunOperationCounts>",
        "operationCounts",
    )
    .emit(module);
}

pub(super) fn team_composition(module: &mut Module) {
    link(module, false, &[Value("AgentTeam")], "../../agent/team/team.ts");
    link(
        module,
        false,
        &[Type("DefinedAgentTeamOptions")],
        "../../agent/team/composed.ts",
    );
    link(module, false, &[Type("AgentSession")], "../../agent/define/session.ts");
    link(module, false, &[Value("agentPolicy")], "./agent-policy.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    hook_factory(module, &["AgentTeam", "agentPolicy"]);
    let result = "{ team: AgentTeam; sessions: Map<string, AgentSession>; session: (name: string) => AgentSession }";
    host(
        "composeTeam",
        &[("options", "DefinedAgentTeamOptions")],
        result,
        "composeTeam",
    )
    .emit(module);
}

pub(super) fn model_input_policy(module: &mut Module) {
    link(
        module,
        false,
        &[Type("GenerateOptions")],
        "../contract/generate-options.ts",
    );
    link(module, false, &[Type("ResolvedModelInfo")], "../contract/model-info.ts");
    link(module, false, &[Value("ModelError")], "../errors/model-error.ts");
    link(module, false, &[Value("modelRuntimePolicy")], "./require-runtime.ts");
    let projection = [
        Value("projectDocumentsForTextModel"),
        Value("projectImagesForTextModel"),
    ];
    link(module, false, &projection, "../message/projection.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    hook_factory(
        module,
        &[
            "ModelError",
            "modelRuntimePolicy",
            "projectDocumentsForTextModel",
            "projectImagesForTextModel",
        ],
    );
    let params = &[("withConfig", "GenerateOptions"), ("model", "ResolvedModelInfo")];
    host("projectCallInput", params, "GenerateOptions", "projectCallInput").emit(module);
}

pub(super) fn team_arguments(module: &mut Module) {
    link(module, false, &[Value("deepFreeze")], "../../primitives/index.ts");
    link(module, false, &[Value("agentPolicy")], "./agent-policy.ts");
    link(
        module,
        false,
        &[Value("validateTeamObject")],
        "../../agent/team/validation-bridge.ts",
    );
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    hook_factory(module, &["validateTeamObject", "agentPolicy", "deepFreeze"]);
    host(
        "parseMessageTool",
        &[("raw", "unknown")],
        "{ target: string; message: string }",
        "messageTool",
    )
    .emit(module);
    host(
        "parseWaitTool",
        &[("raw", "unknown")],
        "{ targets: readonly string[]; timeoutMs?: number }",
        "waitTool",
    )
    .emit(module);
}

pub(super) fn mode_interceptors(module: &mut Module) {
    link(
        module,
        false,
        &[Value("isModeControl")],
        "../../agent/mode/control-tools.ts",
    );
    link(
        module,
        false,
        &[Type("ToolInterceptor")],
        "../../agent/tool/pipeline-contract.ts",
    );
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    hook_factory(module, &["isModeControl"]);
    host(
        "shieldControlTools",
        &[("interceptors", "readonly ToolInterceptor[]")],
        "readonly ToolInterceptor[]",
        "shieldControlTools",
    )
    .docs(&["Control tools are host protocol, not application capabilities subject to tool policy."])
    .emit(module);
}

pub(super) fn managed_roles(module: &mut Module) {
    link(module, false, &[Type("ManagedAgentRole")], "./managed-types.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    host(
        "managedAgentRolePresets",
        &[("options = {}", "{ readonly readOnlyTools?: readonly string[] }")],
        "readonly ManagedAgentRole[]",
        "managedRolePresets",
    )
    .layout(&[Slot::Action, Slot::Packed], None)
    .docs(&[
        "Opt-in roles. Hosts identify tools whose entire behavior is read-only; names alone cannot prove that.",
        "No readOnlyTools means explorer/reviewer have no application tools. Worker retains the host's toolset.",
        "Role allowlists intersect available host tools, and never supply implementations or widen authority.",
    ])
    .emit(module);
}

pub(super) fn mode_validation(module: &mut Module) {
    link(
        module,
        false,
        &[Value("agentPolicy")],
        "../../../internal/rust-host/agent-policy.ts",
    );
    link(module, false, &[Type("AgentMode")], "../run-agent.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../../internal/rust-runtime/index.ts",
    );
    hook_factory(module, &["agentPolicy"]);
    host(
        "record",
        &[("value", "unknown"), ("label", "string")],
        "Record<string, unknown>",
        "modeRecord",
    )
    .emit(module);
    host(
        "requiredString",
        &[("value", "unknown"), ("label", "string")],
        "string",
        "requiredString",
    )
    .emit(module);
    host(
        "positiveFinite",
        &[("value", "number"), ("name", "string")],
        "number",
        "positiveFinite",
    )
    .emit(module);
    host(
        "validateAgentModeValue",
        &[("mode", "AgentMode")],
        "void",
        "agentModeValue",
    )
    .emit(module);
    host(
        "validateAgentMaxTurns",
        &[("maxTurns", "number | 'auto'")],
        "void",
        "agentMaxTurns",
    )
    .emit(module);
}

pub(super) fn agent_task(module: &mut Module) {
    link(module, false, &[Value("requireAgentRuntime")], "./agent-policy.ts");
    link(
        module,
        false,
        &[Value("runRustTask"), Type("RunRustTaskOptions")],
        "./executor.ts",
    );
    link(
        module,
        false,
        &[Value("createRustHost"), Type("RustCallback")],
        "./host.ts",
    );
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    hook_factory(module, &["requireAgentRuntime", "createRustHost", "runRustTask"]);
    let params = &[
        ("operation", "string"),
        ("input", "unknown"),
        ("callbacks", "Record<string, RustCallback>"),
        ("signal?", "AbortSignal"),
        ("settleAfterAbort = false", "boolean"),
        (
            "bridge = {}",
            "Pick<RunRustTaskOptions, 'errorCallbacks' | 'opaqueErrors'> & { unrefTimers?: boolean }",
        ),
    ];
    host("agentTask", params, "Promise<T>", "agentTask")
        .generic()
        .emit(module);
}

pub(super) fn program_sections(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("CONTEXT_SECTION_PRODUCER_PREFIX"),
            Value("captureContextSections"),
        ],
        "../../context/section.ts",
    );
    link(module, false, &[Type("ContextSection")], "../../context/types.ts");
    link(
        module,
        false,
        &[Value("programSectionId"), Type("ProgramGrant")],
        "../../tool/nested.ts",
    );
    link(
        module,
        false,
        &[Value("grantSizeError"), Value("resolveGrant")],
        "../../tool/program-grant.ts",
    );
    link(module, false, &[Value("describe")], "../program-support.ts");
    link(module, false, &[Type("RunTurnOptions")], "./types.ts");
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../../internal/rust-runtime/index.ts",
    );
    hook_factory(
        module,
        &[
            "CONTEXT_SECTION_PRODUCER_PREFIX",
            "captureContextSections",
            "programSectionId",
            "grantSizeError",
            "resolveGrant",
            "describe",
        ],
    );
    let params = &[
        ("options", "RunTurnOptions"),
        ("grants?", "ReadonlyMap<string, ProgramGrant>"),
    ];
    host(
        "turnProgramSections",
        params,
        "readonly ContextSection[] | undefined",
        "programSections",
    )
    .emit(module);
}

pub(super) fn work_clock(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../../internal/rust-runtime/index.ts",
    );
    let clock = "{\n  toolActivity: (awaitsPerson: boolean, active: boolean) => void\n  timeSpent: () => number\n}";
    host("createTurnClock", &[], clock, "turnClock")
        .layout(&[Slot::Action, Slot::Packed], None)
        .docs(&["Charge work time while excluding intervals spent solely waiting for a person."])
        .emit(module);
}
