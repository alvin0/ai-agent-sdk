//! Types of the live slots of one run. Rust fills them.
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
    (
        "listen",
        "((late?: number) => Promise<void>) & { handoff?: HandoffReceipt }",
    ),
    ("usagePolicy", "UsagePolicy"),
    ("exactStreamLimit", "boolean"),
    ("publishEvents", "boolean"),
];
const OPTIONAL: Fields = &[
    ("trailingSchemas", "number"),
    ("managedControl", "(name: string) => ToolDefinition | undefined"),
    ("lifecycle", "AdmissionCallbacks"),
    ("lifecycleIdentity", "{ conversationId: string | undefined }"),
    ("policies", "readonly ToolInterceptor[]"),
    ("approvals", "ApprovalBroker"),
    (
        "approvalLedger",
        "import('../../agent/accounting/contracts.ts').RunAccountingPort",
    ),
    ("logger", "(correlation: CorrelationContext) => SdkLogger"),
    ("memoryStore", "Pick<MemoryStore, 'load' | 'commit'>"),
    ("inlineStream", "boolean"),
    ("programHost", "ProgramsHost"),
    ("captureRequestCatalog", "(signal: AbortSignal) => CatalogSnapshot"),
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
    ("finalize", "import('../../agent/loop/turn/types.ts').TurnFinalize"),
    ("hooks", "TurnHooks"),
    ("spillStore", "SpillStore"),
    ("renderToolError", "(error: ToolErrorModelInput) => string"),
    ("workTime", "boolean"),
    ("userInput", "UserInputBroker"),
    (
        "maintain",
        concat!(
            "(trigger: Exclude<CompactionTrigger, 'manual'>, effects: CompactionEffects, ",
            "tools?: readonly unknown[]) => Promise<unknown>"
        ),
    ),
    ("notifyProgramStream", r#"(notification?: "hold") => void"#),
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
    ("../../agent/loop/event-types.ts", &["CompactionTrigger", "TurnHooks"]),
    ("../../agent/tool/pipeline-contract.ts", &["ToolInterceptor"]),
    ("../../agent/mode/user-input.ts", &["UserInputBroker"]),
    ("../../agent/tool/output-budget/types.ts", &["SpillStore"]),
    ("../../agent/tool/definition.ts", &["ToolDefinition"]),
    ("../../agent/tool/errors.ts", &["ToolErrorModelInput"]),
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
    ("./run-engine-stream.ts", &["HandoffReceipt"]),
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
}
