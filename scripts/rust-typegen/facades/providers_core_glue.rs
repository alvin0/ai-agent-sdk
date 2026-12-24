//! Core facades whose functions and class members each forward one glue call: code mode,
//! skill catalog entries, history validation, usage and ledger support, managed scheduling
//! and team results.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Params, Slot, Surface, glue_class, hooks, surfaces};
use super::codex_surface::{text_constant, verbatim};

#[path = "../../../rust/core/src/team/guidance_text.rs"]
#[allow(dead_code)]
mod guidance_text;

#[path = "../../../rust/core/src/memory/compaction_text.rs"]
mod compaction_text;

const ACTION_PARAMS: &[Slot] = &[Slot::Action, Slot::Params];
const ACTION_HOOKS_PARAMS: &[Slot] = &[Slot::Action, Slot::Hooks, Slot::Params];
const ACTION_THIS_PARAMS: &[Slot] = &[Slot::Action, Slot::Raw("this"), Slot::Params];

/// `agentGlue(family, [action, ...params], hooks)`.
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
        .layout(ACTION_PARAMS, Some("hooks"))
}

/// `requireRustRuntime().coreJsGlue(family, [action, hooks, ...params])`.
fn core(
    family: &'static str,
    name: &'static str,
    params: Params,
    result: &'static str,
    action: &'static str,
) -> Surface {
    Surface::new(name, params, result, action)
        .bridge("requireRustRuntime", "coreJsGlue")
        .operation(family)
        .layout(ACTION_HOOKS_PARAMS, None)
}

fn rust_runtime(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
}

pub(super) fn code_mode(module: &mut Module) {
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    link(module, false, &[Value("isModeControl")], "../mode/control-tools.ts");
    let grant = [
        Value("captureAllow"),
        Value("grantConstraints"),
        Value("inheritedAllow"),
        Value("inheritedHidden"),
        Value("mayNarrow"),
        Type("GrantAllow"),
    ];
    link(module, false, &grant, "./program-grant.ts");
    link(module, false, &[Type("ToolDefinition")], "./definition.ts");
    let nested = [Value("captureProgramGrants"), Type("ExperimentalProgramGrant")];
    link(module, false, &nested, "./nested.ts");
    verbatim(module, "type Limits = Readonly<Record<string, number>>
export interface ExperimentalCodeModeProvider {
  readonly id: string
  /** Effective defaults that a session may narrow. */
  readonly limits?: Limits
  createTool(input: { readonly name: string; readonly limits?: Limits; readonly prelude?: string }): ToolDefinition
}
export interface ExperimentalCodeModeScope {
  readonly allow?: GrantAllow; readonly maxCalls?: number
  readonly exposure?: 'both' | 'code-only'; readonly limits?: Limits
}
export interface ExperimentalCodeModeConfig extends ExperimentalCodeModeScope {
  readonly provider?: ExperimentalCodeModeProvider; readonly toolName?: string
}
interface CodeModeCatalog {
  readonly names: readonly string[]; readonly defaults: GrantAllow; readonly role?: readonly string[]
}
type BoundCodeMode = ExperimentalCodeModeScope & { readonly toolName?: string; readonly provider: ExperimentalCodeModeProvider }");
    let names = [
        "isModeControl",
        "captureAllow",
        "grantConstraints",
        "inheritedAllow",
        "inheritedHidden",
        "mayNarrow",
        "captureProgramGrants",
    ];
    hooks(module, &names);
    let raw = &[("raw", "unknown")];
    let provider = ("runtime", "ExperimentalCodeModeProvider | undefined");
    let agent_config = "true | ExperimentalCodeModeConfig | undefined";
    let session = "false | ExperimentalCodeModeScope | undefined";
    let resolve = &[
        provider,
        ("agent", agent_config),
        ("session", session),
        ("catalog", "CodeModeCatalog"),
    ];
    let mode = |name, params, result, action| agent("codeMode", name, params, result, action);
    surfaces(
        module,
        vec![
            mode(
                "captureCodeProvider",
                raw,
                "ExperimentalCodeModeProvider | undefined",
                "provider",
            ),
            mode("captureSessionCodeMode", raw, session, "session"),
            mode("captureAgentCodeMode", raw, agent_config, "agent"),
            mode(
                "codeModeField",
                &[("value", "T | undefined")],
                "{ experimentalCodeMode?: T }",
                "field",
            )
            .generic(),
            mode(
                "bindCodeMode",
                &[provider, ("config", agent_config)],
                "BoundCodeMode | undefined",
                "bind",
            ),
            mode(
                "resolveCodeMode",
                resolve,
                "{ tool: ToolDefinition; grant: ExperimentalProgramGrant } | undefined",
                "resolve",
            ),
        ],
    );
}

pub(super) fn catalog_entries(module: &mut Module) {
    rust_runtime(module);
    let definition = [
        Value("MAX_SKILL_RESOURCE_CHARS"),
        Value("defineSkill"),
        Value("skillSummary"),
        Value("validateSkillSource"),
        Type("SkillCandidate"),
        Type("SkillDefinition"),
        Type("SkillDefinitionInput"),
        Type("SkillProvider"),
        Type("SkillSummary"),
        Type("SkillLookupOptions"),
    ];
    link(module, false, &definition, "./definition.ts");
    link(
        module,
        false,
        &[Value("AgentSdkError")],
        "../../errors/agent-sdk-error.ts",
    );
    link(
        module,
        false,
        &[Value("captureSkillProviderPlugin")],
        "./provider/definition.ts",
    );
    link(
        module,
        false,
        &[Value("capabilityIdentityError")],
        "../../errors/capability-identity.ts",
    );
    link(
        module,
        false,
        &[Value("SKILL_PROVIDER_API_VERSION")],
        "./provider/config.ts",
    );
    let types = [
        Type("ActivatedSkillSnapshot"),
        Type("CapturedSkillProviderPlugin"),
        Type("RuntimeSkillCandidate"),
        Type("RuntimeSkillSource"),
        Type("SkillReference"),
    ];
    link(module, false, &types, "./provider/types.ts");
    verbatim(
        module,
        "export interface CatalogEntry {
  readonly summary: SkillSummary
  readonly direct?: SkillDefinition
  readonly provider?: SkillProvider
  readonly candidate?: SkillCandidate
  readonly runtimeProvider?: CapturedSkillProviderPlugin
  readonly reference?: SkillReference
}",
    );
    let names = [
        "defineSkill",
        "skillSummary",
        "validateSkillSource",
        "captureSkillProviderPlugin",
        "AgentSdkError",
        "capabilityIdentityError",
        "version: SKILL_PROVIDER_API_VERSION",
        "maxResourceChars: MAX_SKILL_RESOURCE_CHARS",
    ];
    hooks(module, &names);
    let entry = |name, params, result, action| core("skillCatalogEntries", name, params, result, action);
    let lookup = ("options", "SkillLookupOptions");
    let optional_entry = ("entry", "CatalogEntry | undefined");
    let reference = &[
        ("input", "SkillDefinitionInput"),
        ("reference", "ActivatedSkillSnapshot"),
    ];
    let add = &[
        ("entries", "Map<string, CatalogEntry>"),
        ("id", "string"),
        ("entry", "CatalogEntry"),
    ];
    surfaces(
        module,
        vec![
            entry(
                "summaryOfCandidate",
                &[("candidate", "SkillCandidate")],
                "SkillSummary",
                "summary",
            ),
            entry(
                "summaryOfRuntimeCandidate",
                &[("candidate", "RuntimeSkillCandidate")],
                "SkillSummary",
                "runtimeSummary",
            ),
            entry(
                "summaryFromReferenceInput",
                reference,
                "SkillSummary",
                "referenceSummary",
            ),
            entry(
                "captureCatalogSources",
                &[("sources", "readonly RuntimeSkillSource[]")],
                "readonly RuntimeSkillSource[]",
                "sources",
            ),
            entry(
                "isRuntimeProvider",
                &[("source", "RuntimeSkillSource")],
                "source is CapturedSkillProviderPlugin",
                "runtime",
            )
            .cast("boolean"),
            entry(
                "referenceOnly",
                &[("value", "ActivatedSkillSnapshot")],
                "SkillReference",
                "reference",
            ),
            entry(
                "validateResourceContent",
                &[("content", "string | undefined"), ("path", "string")],
                "string | undefined",
                "content",
            ),
            entry("referenceInvalid", &[], "AgentSdkError", "referenceInvalid"),
            entry("referenceUnavailable", &[], "AgentSdkError", "referenceUnavailable"),
            entry("addUnique", add, "void", "add"),
            entry(
                "freezeSummaries",
                &[("entries", "ReadonlyMap<string, CatalogEntry>")],
                "readonly SkillSummary[]",
                "summaries",
            ),
            entry(
                "throwIfAborted",
                &[("signal", "AbortSignal | undefined")],
                "void",
                "abort",
            ),
            entry("catalogEntryBytes", &[("value", "unknown")], "number", "bytes"),
            entry(
                "loadLegacyEntry",
                &[("id", "string"), optional_entry, lookup],
                "Promise<SkillDefinition | undefined>",
                "load",
            ),
            entry(
                "readLegacyResource",
                &[optional_entry, ("path", "string"), lookup],
                "Promise<string | undefined>",
                "read",
            ),
        ],
    );
}

pub(super) fn accounting_usage(module: &mut Module) {
    let observation = [
        Value("addUsageCounters"),
        Type("ModelCallReport"),
        Type("SafeErrorRecord"),
        Type("UsageCounters"),
    ];
    link(module, false, &observation, "../../observation/index.ts");
    link(module, false, &[Value("deepFreeze")], "../../primitives/index.ts");
    rust_runtime(module);
    link(
        module,
        false,
        &[Value("agentTask")],
        "../../internal/rust-host/agent-task.ts",
    );
    link(module, false, &[Type("RunUsageReport")], "./report.ts");
    link(module, false, &[Type("TokenUsage")], "../../stream/index.ts");
    link(module, false, &[Value("accountingError")], "./common.ts");
    verbatim(
        module,
        "export const COUNTER_KEYS = [
  'inputTokens', 'outputTokens', 'totalTokens', 'cacheReadTokens', 'cacheWriteTokens', 'reasoningTokens',
] as const satisfies readonly (keyof UsageCounters)[]

/** Stable consumer-facing token totals; absent provider counters stay undefined. */
export interface UsageTotals {
  readonly inputTokens: number | undefined
  readonly outputTokens: number | undefined
  readonly cachedInputTokens: number | undefined
  readonly reasoningTokens: number | undefined
}",
    );
    hooks(
        module,
        &["accountingError", "addUsageCounters", "agentTask", "deepFreeze"],
    );
    let usage = |name, params, result, action| core("ledgerUsage", name, params, result, action);
    let reports = ("reports", "readonly ModelCallReport[]");
    let errors = ("errors", "SafeErrorRecord[]");
    let budget = "Pick<RunUsageReport, 'reported' | 'estimated' | 'authoritative' | 'budgetTokens'>";
    surfaces(
        module,
        vec![
            usage(
                "ledgerUsage",
                &[("operation", "string"), ("...args", "unknown[]")],
                "T",
                "",
            )
            .layout(&[Slot::Raw("operation"), Slot::Hooks, Slot::Raw("...args")], None)
            .generic(),
            usage(
                "getUsageTotals",
                &[("report", "Pick<RunUsageReport, 'reported'>")],
                "UsageTotals",
                "totals",
            ),
            usage("aggregateUsage", &[reports, errors], "RunUsageReport", "aggregate"),
            usage("summarizeModelCallUsage", &[reports], "RunUsageReport", "aggregate").extra(&["[]"]),
            usage(
                "authoritativeTokenUsage",
                &[("report", "RunUsageReport")],
                "TokenUsage | undefined",
                "authoritative",
            ),
            usage(
                "budgetTokenTotal",
                &[("report", budget)],
                "number | undefined",
                "budget",
            ),
            usage(
                "aggregateCounterSets",
                &[("values", "readonly UsageCounters[]"), errors],
                "UsageCounters",
                "counterSets",
            ),
        ],
    );
}

pub(super) fn managed_scheduling(module: &mut Module) {
    link(module, false, &[Type("AgentTeam")], "./team.ts");
    let types = [
        Type("ManagedAgentTeamOptions"),
        Type("ResolvedManagedAgentSpawnRequest"),
        Type("WorkerRuntime"),
    ];
    link(module, false, &types, "./managed-types.ts");
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    link(module, false, &[Value("memberName")], "./managed-validation.ts");
    link(
        module,
        false,
        &[Value("prepareScopeConflicts")],
        "./managed-write-scopes.ts",
    );
    verbatim(
        module,
        "export interface ManagedSchedulingHost {
  readonly options: ManagedAgentTeamOptions
  readonly team: AgentTeam
  readonly signal: AbortSignal
  readonly workers: ReadonlyMap<string, WorkerRuntime>
  preparing(): Iterable<{ readonly request: ResolvedManagedAgentSpawnRequest }>
  hasInputs?(runtime: WorkerRuntime): boolean
  startWorker(runtime: WorkerRuntime): Promise<void>
}",
    );
    hooks(module, &["memberName", "prepareScopeConflicts"]);
    let member = |name, params, result| {
        agent("managedScheduling", name, params, result, name)
            .layout(ACTION_THIS_PARAMS, Some("hooks"))
            .method()
    };
    let runtime = ("runtime", "WorkerRuntime");
    let check = &[
        ("request", "ResolvedManagedAgentSpawnRequest"),
        ("dependencies", "readonly WorkerRuntime[]"),
    ];
    let has_work = &[runtime, ("roster?", "ReadonlySet<string | undefined>")];
    let settled = &[
        ("workers", "readonly WorkerRuntime[]"),
        ("writes = []", "readonly string[]"),
    ];
    glue_class(
        module,
        "ManagedWorkerScheduling",
        vec![
            agent(
                "managedScheduling",
                "constructor",
                &[("host", "ManagedSchedulingHost")],
                "void",
                "init",
            )
            .layout(ACTION_THIS_PARAMS, Some("hooks"))
            .constructor(),
            member("retainWrites", &[runtime], "void"),
            member("releaseWrites", &[runtime], "void"),
            member(
                "resolveDependencies",
                &[("names", "readonly string[]")],
                "readonly string[]",
            ),
            member("checkWriteScopes", check, "readonly string[]"),
            member("workerHasWork", has_work, "boolean"),
            member("dependenciesSettled", settled, "boolean"),
            member("releaseDependents", &[("finished", "WorkerRuntime")], "Promise<void>"),
        ],
    );
}

pub(super) fn team_results(module: &mut Module) {
    link(module, false, &[Value("teamSurfacePolicy")], "./rust-surface.ts");
    link(
        module,
        false,
        &[Type("AgentMemberOutcome"), Type("AgentTeamMember")],
        "./types.ts",
    );
    link(module, false, &[Value("createResultClaims")], "./team-result-claims.ts");
    link(module, false, &[Value("TeamSlots")], "./team-slots.ts");
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    verbatim(module, "type Row = { worker: string; status: NonNullable<AgentMemberOutcome['status']>; text: string; error?: string; structured?: AgentMemberOutcome['structured'];
  structuredTruncated?: boolean; structuredPreview?: string }
type Capture = { take(): Row[]; release(): void; close(): void }

export const MAX_ARCHIVED = 256");
    hooks(module, &["TeamSlots", "createResultClaims"]);
    let results = |name, params, result, action| agent("teamResults", name, params, result, action);
    results(
        "statusOnly",
        &[("member", "AgentTeamMember")],
        "Omit<AgentTeamMember, 'outcome'>",
        "statusOnly",
    )
    .layout(&[Slot::Action, Slot::Raw("undefined"), Slot::Params], Some("hooks"))
    .emit(module);
    let member = |name, params, result| {
        results(name, params, result, name)
            .layout(ACTION_THIS_PARAMS, Some("hooks"))
            .method()
    };
    let members = ("members", "readonly AgentTeamMember[]");
    let targets = ("targets", "readonly string[]");
    let recipient = ("recipient", "string");
    let capture = &[recipient, members, targets, ("retained?", "boolean")];
    glue_class(
        module,
        "TeamResults",
        vec![
            results("constructor", &[], "void", "init")
                .layout(ACTION_THIS_PARAMS, Some("hooks"))
                .constructor(),
            member("take", &[recipient, members, ("maxBytes?", "number")], "Row[]"),
            member("isDelivered", &[recipient, ("member", "AgentTeamMember")], "boolean"),
            member(
                "takeReleased",
                &[recipient, targets],
                "ReadonlyMap<string, AgentMemberOutcome>",
            ),
            member("capture", capture, "Capture"),
            member("publish", &[members], "void"),
            member("archive", &[("member", "AgentTeamMember")], "void"),
            member("forget", &[("name", "string")], "void"),
            member("retained", &[("name", "string")], "AgentTeamMember | undefined"),
            member("select", &[members, targets], "readonly AgentTeamMember[]"),
            member("clear", &[], "void"),
        ],
    );
    let rows = "(Omit<Row, 'worker' | 'text' | 'error'> & { target: string; result?: string; partial_result?: string; error?: string })[]";
    Surface::new("modelResults", &[("results", "Row[]")], rows, "")
        .bridge("", "teamSurfacePolicy")
        .operation("batch.modelResults")
        .layout(&[Slot::Params], None)
        .flat()
        .emit(module);
}

pub(super) fn ledger_support(module: &mut Module) {
    rust_runtime(module);
    link(module, false, &[Value("AgentSdkError")], "../../errors/index.ts");
    let observation = [
        Value("NOOP_OBSERVATION_PORT"),
        Value("createOperationId"),
        Value("createCoreSpan"),
        Value("disabledDeliverySummary"),
        Value("safeErrorRecord"),
        Value("snapshotObservationSpan"),
        Type("CaptureReceipt"),
        Type("CorrelationContext"),
        Type("DeliveryMode"),
        Type("ModelCallReport"),
        Type("ModelInvocationContext"),
        Type("ObservationBoundary"),
        Type("ObservationDeliverySummary"),
        Type("ObservationEvent"),
        Type("ObservationEventName"),
        Type("ObservationPort"),
        Type("ObservationResource"),
        Type("ObservationSpan"),
        Type("OperationStatus"),
        Type("SafeErrorRecord"),
    ];
    link(module, false, &observation, "../../observation/index.ts");
    link(
        module,
        false,
        &[Value("SDK_VERSION"), Value("deepFreeze"), Type("JsonObject")],
        "../../primitives/index.ts",
    );
    let report = [
        Type("RunLedgerLimits"),
        Type("RunOperationCounts"),
        Type("TrackedOperationKind"),
        Type("UsagePolicy"),
    ];
    link(module, false, &report, "./report.ts");
    link(module, false, &[Type("RunLedgerOptions")], "./ledger.ts");
    link(module, false, &[Value("rustOperationCounts")], "./usage-rollup.ts");
    verbatim(module, "export type ResolvedUsagePolicy = Required<Pick<UsagePolicy, 'onMissing' | 'estimateTimeoutMs'>> & Pick<UsagePolicy, 'estimator'>
export interface ResolvedLimits { readonly maxModelCalls: number; readonly maxAttemptsPerCall: number;
  readonly maxToolCalls: number; readonly maxSerializedBytes: number }
export interface DeliveryTracker { accepted: number; rejected: number; pending: number; reached: ObservationBoundary;
  lastFailure?: SafeErrorRecord }
export interface MutableOperation { readonly id: string; readonly kind: TrackedOperationKind; readonly name: ObservationEventName;
  readonly span: ObservationSpan; readonly startedAt: string; readonly startedMonotonic: number; readonly data: JsonObject;
  readonly slot: number; readonly status: OperationStatus | undefined; error?: SafeErrorRecord }");
    let names = [
        "AgentSdkError",
        "NOOP_OBSERVATION_PORT",
        "createOperationId",
        "createCoreSpan",
        "disabledDeliverySummary",
        "safeErrorRecord",
        "snapshotObservationSpan",
        "SDK_VERSION",
        "deepFreeze",
        "rustOperationCounts",
    ];
    hooks(module, &names);
    let ledger = |name, params, result, action| core("ledgerSupport", name, params, result, action);
    let port = ("port", "ObservationPort");
    let tracker = ("tracker", "DeliveryTracker");
    let options = ("options", "RunLedgerOptions");
    let span_input = "Parameters<ObservationPort['openSpan']>[0]";
    let counts = &[
        ("operations", "Iterable<MutableOperation>"),
        ("modelCalls", "Iterable<ModelCallReport>"),
    ];
    let clock = ("clock", "{ startedAt: string; monotonicMs: number }");
    let event_input = "{ name: ObservationEventName; phase: ObservationEvent['phase']; correlation: CorrelationContext; data: JsonObject }";
    let event = &[
        ("scope", "NonNullable<ModelInvocationContext['scope']>"),
        ("resource", "ObservationResource"),
        ("input", event_input),
    ];
    surfaces(
        module,
        vec![
            ledger(
                "resolveLimits",
                &[("input", "RunLedgerLimits | undefined")],
                "ResolvedLimits",
                "limits",
            ),
            ledger(
                "resolveUsagePolicy",
                &[("input", "UsagePolicy | undefined")],
                "ResolvedUsagePolicy",
                "usagePolicy",
            ),
            ledger("observationMode", &[port, tracker], "DeliveryMode", "mode"),
            ledger(
                "openSpan",
                &[port, ("input", span_input), tracker],
                "ObservationSpan",
                "openSpan",
            ),
            ledger(
                "applyReceipt",
                &[tracker, ("receipt", "CaptureReceipt")],
                "void",
                "receipt",
            ),
            ledger(
                "mergeDelivery",
                &[tracker, ("summary", "ObservationDeliverySummary")],
                "void",
                "merge",
            ),
            ledger(
                "deliverySummary",
                &[port, ("mode", "DeliveryMode"), tracker],
                "ObservationDeliverySummary",
                "summary",
            ),
            ledger(
                "operationCountsOf",
                counts,
                "Readonly<Record<TrackedOperationKind, RunOperationCounts>>",
                "operationCounts",
            ),
            ledger("errorData", &[("error", "SafeErrorRecord")], "JsonObject", "errorData"),
            ledger(
                "ledgerSpanInput",
                &[options, ("runId", "string"), clock],
                span_input,
                "spanInput",
            ),
            ledger("ledgerLimit", &[("message", "string")], "never", "limitError"),
            ledger("ledgerResource", &[options], "ObservationResource", "resource"),
            ledger(
                "ledgerSerializedBytes",
                &[("value", "unknown")],
                "number",
                "serializedBytes",
            ),
            ledger("ledgerEvent", event, "ObservationEvent", "event"),
        ],
    );
}

/// `const hooks = () => ({ ... })`: a factory, so circular imports resolve before the first call.
fn hook_factory(module: &mut Module, names: &[&str]) {
    module.line(&format!("const hooks = () => ({{ {} }})", names.join(", ")));
}

/// `agentGlue(family, [action, ...params], hooks())`.
fn lazy_agent(
    family: &'static str,
    name: &'static str,
    params: Params,
    result: &'static str,
    action: &'static str,
) -> Surface {
    agent(family, name, params, result, action).layout(ACTION_PARAMS, Some("hooks()"))
}

/// The rejection error the Rust skill glue constructs, carrying its machine-readable reason.
fn candidate_error(module: &mut Module) {
    let name = "SkillCandidateValidationError";
    module.line("/** A candidate validation failure with a stable, machine-readable reason. */");
    module.line(&format!("export class {name} extends TypeError {{"));
    module.line("  constructor(readonly reason: SkillCandidateRejectionReason, message: string) {");
    module.line("    super(message)");
    module.line(&format!("    this.name = '{name}'"));
    module.line("  }");
    module.line("}");
    module.line("");
}

#[path = "../../../rust/core/src/skill/definition_constants.rs"]
mod skill_constants;

pub(super) fn skill_definition(module: &mut Module) {
    use skill_constants as limits;
    link(module, false, &[Value("deepFreeze")], "../../primitives/index.ts");
    rust_runtime(module);
    module.line(&format!(
        "export const SKILL_ID_PATTERN = /{}/",
        limits::SKILL_ID_PATTERN
    ));
    let numbers = [
        ("MAX_SKILL_INSTRUCTIONS_CHARS", limits::MAX_SKILL_INSTRUCTIONS_CHARS),
        ("MAX_SKILL_RESOURCE_CHARS", limits::MAX_SKILL_RESOURCE_CHARS),
        ("MAX_SKILL_ID_CHARS", limits::MAX_SKILL_ID_CHARS),
        ("MAX_SKILL_NAME_CHARS", limits::MAX_SKILL_NAME_CHARS),
        ("MAX_SKILL_DESCRIPTION_CHARS", limits::MAX_SKILL_DESCRIPTION_CHARS),
        ("MAX_SKILL_WHEN_TO_USE_CHARS", limits::MAX_SKILL_WHEN_TO_USE_CHARS),
        ("MAX_SKILL_RESOURCE_PATH_CHARS", limits::MAX_SKILL_RESOURCE_PATH_CHARS),
        ("MAX_SKILL_CANDIDATES", limits::MAX_SKILL_CANDIDATES),
        ("MAX_SKILL_DIAGNOSTIC_ID_CHARS", limits::MAX_SKILL_DIAGNOSTIC_ID_CHARS),
    ];
    for (name, value) in numbers {
        module.line(&format!("export const {name} = {value}"));
    }
    module.line("export const SKILL_CANDIDATE_LIMITS = Object.freeze({");
    let limit_keys = [
        ("idChars", "MAX_SKILL_ID_CHARS"),
        ("nameChars", "MAX_SKILL_NAME_CHARS"),
        ("descriptionChars", "MAX_SKILL_DESCRIPTION_CHARS"),
        ("whenToUseChars", "MAX_SKILL_WHEN_TO_USE_CHARS"),
        ("instructionsChars", "MAX_SKILL_INSTRUCTIONS_CHARS"),
        ("sourceChars", "MAX_SKILL_NAME_CHARS"),
        ("providerChars", "MAX_SKILL_NAME_CHARS"),
        ("maxCandidates", "MAX_SKILL_CANDIDATES"),
    ];
    for (key, constant) in limit_keys {
        module.line(&format!("  {key}: {constant},"));
    }
    module.line("})");
    module.line(&format!(
        "export const SKILL_CANDIDATE_DIAGNOSTIC_CODE = '{}'",
        limits::SKILL_CANDIDATE_DIAGNOSTIC_CODE
    ));
    let types = include_str!("providers_core_glue_skill.ts.txt");
    let (reason, contracts) = types.split_once("\n\n").unwrap_or((types, ""));
    verbatim(module, reason);
    module.line("");
    candidate_error(module);
    verbatim(module, contracts);
    let skill = |name, params, result, action| {
        Surface::new(name, params, result, action)
            .bridge("requireRustRuntime", "coreJsGlue")
            .operation("skillDefinition")
            .layout(
                &[Slot::Action, Slot::Params, Slot::Raw("SkillCandidateValidationError")],
                None,
            )
    };
    surfaces(
        module,
        vec![
            skill(
                "defineSkill",
                &[("input", "SkillDefinitionInput")],
                "SkillDefinition",
                "define",
            )
            .extra(&["deepFreeze"])
            .docs(&["Define an immutable in-memory skill. This path is safe in browsers and edge runtimes."]),
            skill(
                "defineSkillProvider",
                &[("provider", "SkillProvider")],
                "SkillProvider",
                "provider",
            )
            .extra(&["undefined"])
            .docs(&["Typed pass-through for custom browser, remote, database, or filesystem providers."]),
            skill(
                "skillSummary",
                &[("skill", "SkillDefinition")],
                "SkillSummary",
                "summary",
            )
            .extra(&["undefined"]),
            skill("validateSkillSource", &[("source", "SkillSource")], "void", "source").extra(&["undefined"]),
            skill(
                "validateSkillId",
                &[("id", "string"), ("label = 'skill'", "string")],
                "void",
                "identity",
            )
            .docs(&["Validate one public skill identity without constructing a definition."]),
            skill(
                "validateCandidate",
                &[("candidate", "SkillCandidate"), ("providerId", "string")],
                "void",
                "candidate",
            ),
            skill(
                "validateSkillResourcePath",
                &[("path", "string"), ("skillId", "string")],
                "void",
                "path",
            ),
        ],
    );
}

pub(super) fn managed_lazy_tools(module: &mut Module) {
    link(module, false, &[Type("ToolCatalog")], "../tool/registry.ts");
    link(module, false, &[Value("executionModeOf")], "../tool/definition.ts");
    link(module, false, &[Type("ManagedAgentTeamOptions")], "./managed-types.ts");
    link(
        module,
        false,
        &[Value("atManagedDepthLimit")],
        "./managed-capabilities.ts",
    );
    link(
        module,
        false,
        &[Value("teamSurface"), Value("teamSurfacePolicy")],
        "./rust-surface.ts",
    );
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    link(module, false, &[Type("HistoryEntry")], "../history/index.ts");
    let docs = &["Appended once to the first model spawn result, never inserted into the reusable system prefix."];
    text_constant(
        module,
        docs,
        "DISCLOSED_TEAM_GUIDANCE",
        guidance_text::DISCLOSED_TEAM_GUIDANCE,
    );
    let names = [
        "policy: teamSurfacePolicy",
        "teamSurface",
        "atManagedDepthLimit",
        "executionModeOf",
        "DISCLOSED_TEAM_GUIDANCE",
    ];
    hook_factory(module, &names);
    let options = ("options", "ManagedAgentTeamOptions");
    let only_options = [options];
    let entries = [("entries", "readonly HistoryEntry[]")];
    let lazy = |name, params, result, action| lazy_agent("managedLazy", name, params, result, action);
    surfaces(
        module,
        vec![
            lazy("progressiveTeamTools", &only_options, "boolean", "progressive"),
            lazy("hasSuccessfulTeamSpawn", &entries, "boolean", "history"),
        ],
    );
    let member = |name, params, result, action| {
        lazy(name, params, result, action)
            .layout(ACTION_THIS_PARAMS, Some("hooks()"))
            .method()
    };
    let filter = &[("catalog", "ToolCatalog"), options, ("prior", "() => boolean")];
    glue_class(
        module,
        "ManagedLazyTools",
        vec![
            lazy("constructor", &[], "void", "init")
                .layout(ACTION_THIS_PARAMS, Some("hooks()"))
                .constructor(),
            member("disclose", &[], "void", "lazy.disclose"),
            member("guidanceBudget", &only_options, "string | undefined", "lazy.guidance"),
            member("takeGuidance", &only_options, "string | undefined", "lazy.take"),
            member("filter", filter, "ToolCatalog", "filter"),
        ],
    );
}

pub(super) fn managed_controls(module: &mut Module) {
    link(
        module,
        false,
        &[Value("defineTool"), Type("ToolDefinition")],
        "../tool/definition.ts",
    );
    link(
        module,
        false,
        &[Value("parseCloseTool"), Value("parseSpawnTool")],
        "./managed-tool-input.ts",
    );
    link(module, false, &[Value("teamSurfacePolicy")], "./rust-surface.ts");
    link(
        module,
        false,
        &[Value("atManagedDepthLimit"), Value("filterToolsByDepth")],
        "./managed-capabilities.ts",
    );
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    let types = [
        Type("ManagedAgentDelegationMode"),
        Type("ManagedAgentRole"),
        Type("ManagedAgentSpawnRequest"),
        Type("ManagedAgentTeamOptions"),
        Type("ManagedAgentWorker"),
        Type("ManagedAgentWorkerStatus"),
        Type("WorkerRuntime"),
    ];
    link(module, false, &types, "./managed-types.ts");
    let docs = &["Shared delegation strategy; host-selected mode and runtime details are appended below."];
    text_constant(module, docs, "DELEGATION_STRATEGY", guidance_text::DELEGATION_STRATEGY);
    let controls = |name, params, result, action| lazy_agent("managedControls", name, params, result, action);
    controls(
        "buildDelegationStrategy",
        &[("mode = 'proactive'", "ManagedAgentDelegationMode")],
        "string",
        "strategy",
    )
    .docs(&["Runtime-independent strategy for managed, lean, or host-composed tool surfaces."])
    .emit(module);
    let docs = &["Scheduling facts for this control plane; replace independently when changing result delivery."];
    text_constant(
        module,
        docs,
        "MANAGED_DELEGATION_RUNTIME",
        guidance_text::MANAGED_DELEGATION_RUNTIME,
    );
    module.line("");
    verbatim(module, include_str!("providers_core_glue_controls_runtime.ts.txt"));
    let names = [
        "policy: teamSurfacePolicy",
        "DELEGATION_STRATEGY",
        "MANAGED_DELEGATION_RUNTIME",
        "defineTool",
        "parseCloseTool",
        "parseSpawnTool",
        "atManagedDepthLimit",
        "filterToolsByDepth",
    ];
    hook_factory(module, &names);
    surfaces(
        module,
        vec![
            controls(
                "managedLeadInstructions",
                &[("options", "ManagedAgentTeamOptions")],
                "string",
                "lead",
            ),
            controls(
                "managedControlTools",
                &[("host", "ManagedControlsHost")],
                "readonly ToolDefinition<any>[]",
                "legacy",
            ),
            controls(
                "managedRoleSchema",
                &[("roles", "ReadonlyMap<string, ManagedAgentRole>")],
                "Record<string, unknown>",
                "roles",
            ),
        ],
    );
}

pub(super) fn compaction_content(module: &mut Module) {
    rust_runtime(module);
    link(
        module,
        false,
        &[Value("isDetachedMessage")],
        "../../message/detached.ts",
    );
    link(
        module,
        false,
        &[Value("createMessage"), Type("Message")],
        "../../message/index.ts",
    );
    link(module, false, &[Value("replayBudgets")], "./summary-replay-windows.ts");
    module.line("export interface CharacterBudget { remaining: number }");
    module.line("");
    text_constant(
        module,
        &[],
        "COMPACTION_INSTRUCTION",
        compaction_text::COMPACTION_INSTRUCTION,
    );
    module.line("");
    module.line("export const compactionContentHooks = { createMessage, isDetachedMessage, budgets: replayBudgets }");
    let params = &[
        ("message", "Message"),
        ("maxChars", "number"),
        ("budget", "CharacterBudget"),
    ];
    Surface::new("sanitizeForSummary", params, "Message", "sanitize")
        .bridge("requireRustRuntime", "coreJsGlue")
        .operation("compactionWindows")
        .layout(&[Slot::Action, Slot::Params, Slot::Raw("compactionContentHooks")], None)
        .emit(module);
}

pub(super) fn event_metadata(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime"), Type("RustRuntime")],
        "../../internal/rust-runtime/index.ts",
    );
    link(module, false, &[Type("Message")], "../../message/index.ts");
    link(module, false, &[Type("HistoryEvent")], "./types.ts");
    verbatim(
        module,
        "export type HistoryMetadataValidator = Pick<RustRuntime, 'validateHistoryMetadata'
  | 'validateHistoryToolFields' | 'validateHistoryPruneFields' | 'validateHistoryEndFields'>

type EventOf<Kind extends HistoryEvent['kind']> = Extract<HistoryEvent, { kind: Kind }>",
    );
    let check = |name, params, action| {
        Surface::new(name, params, "void", action)
            .bridge("requireRustRuntime", "coreJsGlue")
            .operation("validateHistoryEvent")
            .layout(ACTION_PARAMS, None)
    };
    let path = ("path", "string");
    // Declared for callers; Rust validates without it, so it is not forwarded.
    let validate = ("-_validate", "HistoryMetadataValidator");
    surfaces(
        module,
        vec![
            check(
                "validateCapturedAssistant",
                &[("event", "EventOf<'assistant'>"), path, validate],
                "assistant",
            ),
            check(
                "validateCapturedToolCall",
                &[
                    ("event", "EventOf<'tool-call'>"),
                    path,
                    ("duplicate", "boolean"),
                    validate,
                ],
                "toolCall",
            ),
            check(
                "validateCapturedToolCorrelation",
                &[("message", "Message"), path, ("callId", "string"), validate],
                "toolResult",
            ),
            check(
                "validateCapturedPrune",
                &[
                    ("event", "EventOf<'compaction-prune'>"),
                    path,
                    ("seq", "number"),
                    validate,
                ],
                "prune",
            ),
            check(
                "validateCapturedSummary",
                &[("event", "EventOf<'compaction-summary'>"), path, validate],
                "summary",
            ),
            check(
                "validateCapturedEndMetrics",
                &[("event", "EventOf<'compaction-end'>"), path, validate],
                "end",
            ),
        ],
    );
}

pub(super) fn team_delivery(module: &mut Module) {
    let runtime = [
        Type("AddressableMember"),
        Type("LocalMemberRuntime"),
        Type("RemoteMemberRuntime"),
    ];
    link(module, false, &runtime, "./team-runtime-types.ts");
    link(module, false, &[Type("TeamMailbox")], "./team-mailbox.ts");
    link(module, false, &[Type("dispatchRemote")], "./team-remote.ts");
    let types = [
        Type("AgentTeamEvent"),
        Type("LinkedAgentResult"),
        Type("SendAgentMessageRequest"),
        Type("SendAgentMessageResult"),
    ];
    link(module, false, &types, "./types.ts");
    link(module, false, &[Value("messageHooks")], "./team-message.ts");
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    link(module, false, &[Value("createUserMessage")], "../../message/index.ts");
    link(
        module,
        false,
        &[Value("managedTeamNoticeProducer")],
        "../history/input-work.ts",
    );
    link(module, false, &[Value("newMessageId")], "./common.ts");
    verbatim(
        module,
        "interface DeliveryHost {
  readonly teamId: string
  readonly maxMessageBytes: number
  readonly maxLinkedResultBytes: number
  readonly mailbox: TeamMailbox
  requireLocalMember(name: string): LocalMemberRuntime
  requireAddress(name: string): AddressableMember
  scheduleWake(member: LocalMemberRuntime, seq: number): void
  dispatchRemote(member: RemoteMemberRuntime, input: Parameters<typeof dispatchRemote>[1]): Promise<LinkedAgentResult>
  emit(event: AgentTeamEvent): void
}",
    );
    hook_factory(
        module,
        &[
            "...messageHooks()",
            "newMessageId",
            "managedTeamNoticeProducer",
            "createUserMessage",
        ],
    );
    let params = &[("request", "SendAgentMessageRequest"), ("host", "DeliveryHost")];
    lazy_agent(
        "teamDelivery",
        "sendTeamMessage",
        params,
        "Promise<SendAgentMessageResult>",
        "deliver",
    )
    .emit(module);
}
