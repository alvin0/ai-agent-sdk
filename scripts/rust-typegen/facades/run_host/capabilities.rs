//! The live table never crosses the binding. Descriptors below define the
//! callable slots, ordered option reads and provider-facing view together.
use super::Module;

type Fields = &'static [(&'static str, &'static str)];
const IDENTITY: Fields = &[
    ("runId", "string"),
    ("traceId", "TraceId"),
    ("parentSpanId", "SpanId"),
    ("agentId", "string"),
    ("conversationId", "string"),
];
const MODEL: Fields = &[
    ("observation", "ObservationPort"),
    ("sealing", "AbortSignal"),
    ("usagePolicy", "UsagePolicy"),
    ("exactStreamLimit", "boolean"),
    ("publishEvents", "boolean"),
];
const OPTIONAL: Fields = &[
    ("takeDetachedAround", "(id: number) => DetachedAroundHandle"),
    ("trailingSchemas", "number"),
    ("managedControl", "(name: string) => ToolDefinition | undefined"),
    ("lifecycle", "AdmissionCallbacks"),
    ("lifecycleIdentity", "{ conversationId: string | undefined }"),
    ("policies", "readonly ToolInterceptor[]"),
    ("approvals", "ApprovalBroker"),
    ("logger", "(correlation: CorrelationContext) => SdkLogger"),
    ("memoryStore", "Pick<MemoryStore, 'load' | 'commit'>"),
    ("inlineStream", "boolean"),
    ("programHost", "ProgramsHost"),
    (
        "captureRequestCatalog",
        "(signal: AbortSignal) => CatalogSnapshot",
    ),
    ("discoverSkills", "() => Promise<SkillDiscovery>"),
    (
        "prepareToolSources",
        "(logger: SdkLogger | undefined) => ToolSourceRunSnapshot & RequestWidth",
    ),
    ("contextSections", "readonly ContextSection[]"),
    ("contextScope", "ContextSectionScope"),
    ("hasNativeTools", "boolean"),
    ("requiresReport", "boolean"),
    ("forcedSystem", "string"),
    ("validateOutput", "(value: unknown) => void"),
    ("hooks", "TurnHooks"),
    ("spillStore", "SpillStore"),
    ("renderToolError", "(error: ToolErrorModelInput) => string"),
    ("workTime", "boolean"),
    ("userInput", "UserInputBroker"),
    (
        "maintain",
        "(trigger: Exclude<CompactionTrigger, 'manual'>, effects: CompactionEffects) => Promise<unknown>",
    ),
    ("notifyProgramStream", "() => void"),
    ("toolTeardownMs", "number"),
    ("modelTeardownMs", "number"),
];
const IMPORTS: &[(&str, &[&str])] = &[
    ("../../agent/tool/source-types.ts", &["ToolSourceRunSnapshot"]),
    ("./run-model-input.ts", &["modelRequestLimit", "programRequestWidths"]),
    ("../../agent/memory/persistence-types.ts", &["MemoryStore"]),
    ("../../logging/types.ts", &["SdkLogger"]),
    (
        "../../agent/context/types.ts",
        &["ContextSection", "ContextSectionScope"],
    ),
    ("../../agent/tool/approval.ts", &["ApprovalBroker"]),
    (
        "../../agent/loop/event-types.ts",
        &["CompactionTrigger", "TurnHooks"],
    ),
    ("../../agent/tool/pipeline-contract.ts", &["ToolInterceptor"]),
    ("../../agent/mode/user-input.ts", &["UserInputBroker"]),
    ("../../agent/tool/output-budget/types.ts", &["SpillStore"]),
    ("../../agent/tool/definition.ts", &["ToolDefinition"]),
    ("../../agent/tool/errors.ts", &["ToolErrorModelInput"]),
    ("./run-tool-around.ts", &["DetachedAroundHandle"]),
    ("./run-lifecycle-admission.ts", &["AdmissionCallbacks"]),
    ("../../contract/index.ts", &["GenerateOptions"]),
    ("../../agent/accounting/report.ts", &["UsagePolicy"]),
    ("../../observation/index.ts", &["ObservationPort"]),
    ("../../observation/report.ts", &["ModelInvocationContext"]),
    (
        "./run-observation-effects.ts",
        &["ProviderScope", "SequenceReceipt", "runObservationEffects"],
    ),
    (
        "../../observation/context.ts",
        &["CorrelationContext", "SpanId", "TraceId"],
    ),
    ("./run-program-host.ts", &["ProgramsHost"]),
    ("../../agent/define/session.ts", &["AgentSession"]),
];

// A field can be captured before the next host effect only if the source
// surface exposes it there. Worker, turn and session orders differ.
enum Read {
    Copy,
    Callable,
    Number,
    Either(&'static str),
}
use Read::*;
type Capture = (&'static str, &'static str, Read);
const STREAM: Capture = (
    "exactStreamLimit",
    "maxModelStreamEvents",
    Either("maxModelResponseBytes"),
);
const REPORT: Capture = ("requiresReport", "maxTotalTokens", Number);
const MODEL_TIMEOUT: Capture = ("modelTeardownMs", "teardownTimeoutMs", Copy);
const TOOL_TIMEOUT: Capture = ("toolTeardownMs", "toolTeardownTimeoutMs", Copy);
const TABLES: &[(&str, &str, &str, &[Capture])] = &[
    (
        "sessionTimers",
        "owner: AgentSession",
        "owner.runtimeLimits",
        &[TOOL_TIMEOUT, MODEL_TIMEOUT, STREAM],
    ),
    (
        "workerTiming",
        "owner: AgentSession",
        "owner.runtimeLimits",
        &[("workTime", "maxTurnDurationMs", Number), REPORT],
    ),
    (
        "workerTools",
        "owner: AgentSession",
        "owner.options",
        &[
            ("approvals", "approvals", Copy),
            ("spillStore", "spillStore", Copy),
            ("usagePolicy", "usagePolicy", Copy),
            ("renderToolError", "toolErrorRendering", Callable),
        ],
    ),
    (
        "sessionHooksAndTools",
        "owner: AgentSession",
        "owner.options",
        &[
            ("policies", "interceptors", Copy),
            ("approvals", "approvals", Copy),
            ("hooks", "hooks", Copy),
        ],
    ),
];

pub(super) fn emit(m: &mut Module) {
    for (path, names) in IMPORTS {
        m.import("import type", names, path);
    }
    m.line("type RequestWidth = { requestLimit?: ReturnType<typeof modelRequestLimit> }");
    m.line("type CatalogSnapshot = RequestWidth & { tools: readonly ToolDefinition[]; schemas: NonNullable<GenerateOptions['tools']>; mode: (tool: ToolDefinition, args: unknown) => 'parallel' | 'exclusive' | boolean; programRequestWidth?: ReturnType<typeof programRequestWidths>['programRequestWidth']; allSchemas: NonNullable<GenerateOptions['tools']> }");
    m.line("export type SkillDiscovery = { requestLimit: ReturnType<typeof modelRequestLimit>; forcedSystem?: string | undefined }");
    m.line("interface CompactionEffects {");
    m.line("  context(): ModelInvocationContext | undefined");
    m.line("  observer: ReturnType<typeof runObservationEffects> | undefined");
    m.line("  openScope(scope: ProviderScope): void");
    m.line("  finishScope(): SequenceReceipt | undefined");
    m.line("}");
    m.line("export interface ModelCapabilities {");
    for (key, ty) in IDENTITY {
        m.line(&format!("  {key}: {ty}"));
    }
    for (fields, header) in [
        (MODEL, None),
        (
            OPTIONAL,
            Some("export interface RunCapabilities extends ModelCapabilities {"),
        ),
    ] {
        if let Some(line) = header {
            m.line(line);
        }
        for (key, ty) in fields {
            m.line(&format!("  {key}?: ({ty}) | undefined"));
        }
        m.line("}");
    }
    for (name, args, source, fields) in TABLES {
        m.line(&format!("export function {name}({args}, slots: RunCapabilities) {{"));
        for (key, property, read) in *fields {
            assert!(MODEL.iter().chain(OPTIONAL).any(|(field, _)| field == key));
            let v = format!("{source}.{property}");
            let value = match read {
                Copy => v,
                Callable => format!("typeof {v} === 'function' ? {v} : undefined"),
                Number => format!("typeof {v} === 'number'"),
                Either(other) => format!("{v} !== undefined || {source}.{other} !== undefined"),
            };
            m.line(&format!("  slots.{key} = {value}"));
        }
        m.line("}");
    }
}
