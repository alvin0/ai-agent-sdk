//! Capabilities are typed views over live host resources. Their lifetimes are
//! declared by the portable executor, separately from their JS representation.
use super::{Fields, Module};
use std::collections::BTreeSet;
use steps::LEASE_ENDS;
#[path = "../../../../rust/core/src/run_engine/host_steps.rs"]
#[allow(dead_code)] // The other step plans run in the installed runtime.
mod steps;

const SESSION: Fields = &[
    (
        "tracking?",
        "{ tracker: SessionLifecycleTracker; reference: WeakRef<AgentSession> }",
    ),
    (
        "lifecycleRun?",
        "{ runId: string; oneShot: boolean; publish: (event: HookMessageEvent) => void }",
    ),
    ("readonly lifecycle?", "AdmissionCallbacks | undefined"),
    ("team?", "true"),
    ("managedConfiguration?", "AgentSessionOptions"),
    ("system", "string"),
    ("forcedSystem?", "string"),
    ("externalTeamInstructions?", "true"),
    ("hasSkills", "boolean"),
    ("pendingSkills?", "ReturnType<typeof captureResumedSkillActivations>"),
    ("tools", "readonly ToolDefinition[]"),
    ("active?", "{ controller: AbortController; done: Promise<unknown> }"),
    ("closing?", "Promise<void>"),
    ("outcome?", "AgentResponse['outcome']"),
    ("history?", "History"),
    ("retainedImages?", "ReturnType<History['imageRetentionSnapshot']>"),
    ("sealed?", "true"),
    ("detachedUnanswered?", "boolean"),
    ("memory?", "AgentMemory"),
    ("sharedMemory?", "true"),
    ("closedMemory?", "AgentMemory"),
    ("checkpoint?", "AgentSessionSnapshot | string"),
    ("memoryBindingId?", "string"),
    ("bound?", "true"),
];
const TURN: Fields = &[
    ("session", "SessionRunPort"),
    ("start", "SessionStart"),
    ("effects", "RunEffects"),
    (
        "end?",
        "((reason: 'close' | 'error', publish: (event: AgentRunEvent) => void) => void | Promise<void>) | undefined",
    ),
    ("projectAgentEvent?", "(event: AgentRunEvent) => AgentRunEvent"),
    (
        "stop",
        "(finished: boolean, end?: () => Promise<void>) => void | Promise<void>",
    ),
];
const TOOL: Fields = &[
    ("timers", "Map<number, ReturnType<typeof runPipelineTimer>>"),
    ("signal", "AbortSignal"),
    ("failed", "(id: number, cause: unknown) => Completion"),
    ("forget", "(slot: number) => void"),
    ("retireTimer", "(slot: number) => void"),
];
const BATCH: Fields = &[
    ("started", "Map<number, StartedReceipt | Promise<StartedReceipt>>"),
    (
        "scope",
        "() => { controller: AbortController; signal: AbortSignal; dispose(): void } | undefined",
    ),
    (
        "programs",
        "{ closes: Map<number, (reason: unknown) => void>; deadlines: Map<number, (waiting: boolean) => void> } | undefined",
    ),
    ("inFlightTools", "Set<Promise<StartedReceipt>>"),
    ("teardown", "number"),
    ("errors", "unknown[]"),
    (
        "metadata",
        "(slot: number, value: NonNullable<ToolReply['meta']>) => void",
    ),
];
const EFFECT: Fields = &[
    ("registry", "ModelRegistry"),
    ("request", "Omit<GenerateOptions, 'messages'>"),
    ("direct", "RunCapabilities | undefined"),
    ("model", "ModelPort"),
    ("work", "ReturnType<typeof runWorkClock> | undefined"),
    ("observer", "ReturnType<typeof runObservationEffects> | undefined"),
    (
        "remember",
        "(args: number, snapshot: NonNullable<HookContext['snapshot']>) => void",
    ),
    ("entered", "() => void"),
    ("loggerContext", "() => { logger?: SdkLogger }"),
    (
        "resultWave",
        "(wave: Wave, payload: Payload, signal: AbortSignal) => ReturnType<typeof performLifecycleWave>",
    ),
];
const DELIVERY: Fields = &[
    ("session", "SessionRunPort"),
    ("effects", "RunEffects"),
    ("pending", "Publication | Promise<Publication>"),
];

pub(super) fn record(m: &mut Module, name: &str, fields: Fields) {
    m.line(&format!("export interface {name} {{"));
    for (key, ty) in fields {
        m.line(&format!("  {key}: {ty}"));
    }
    m.line("}");
}

pub(super) fn emit(m: &mut Module) {
    for (path, names) in IMPORTS {
        m.import("import type", names, path);
    }
    let mut ports = vec![
        ("engine", "SessionData".to_string()),
        ("instructions?", "string".into()),
        ("toolSlots?", "readonly number[] | undefined".into()),
    ];
    for (name, events, result) in [
        ("drive", "events?", "Promise<TerminalPublication>"),
        (
            "openObserved?",
            "events",
            "{ traceId: TraceId; run(): Promise<TerminalPublication> }",
        ),
    ] {
        ports.push((name,format!("(input: SessionStart, effects: RunEffects, publish: (value: Publication) => void, {events}: RunEventsHandle) => {result}")));
    }
    m.line("export interface SessionTransport {");
    for (name, ty) in &ports {
        m.line(&format!("  {name}: {ty}"));
    }
    m.line("}");
    record(m, "SessionState extends SessionTransport", SESSION);
    let mut released = BTreeSet::new();
    for &(edge, slots) in LEASE_ENDS {
        m.line(&format!("export function expire{edge:?}(state: SessionState) {{"));
        for k in slots {
            let key = format!("{k}?");
            assert!(released.insert(k));
            assert!(ports.iter().any(|(n, _)| *n == key) || SESSION.iter().any(|(n, _)| *n == key));
            m.line(&format!("  delete state.{k}"));
        }
        m.line("}");
    }
    record(m, "TurnEffectPort", TURN);
    record(m, "ToolLease", TOOL);
    record(m, "BatchLease extends ToolLease", BATCH);
    record(m, "EffectLease extends ToolLease", EFFECT);
    record(m, "PublicationLease", DELIVERY);
    record(
        m,
        "Delivery extends PublicationLease",
        &[
            ("kind", "'delivery'"),
            ("pull?", "boolean"),
            ("deliver?", "(packet: Publication) => void | Promise<void>"),
        ],
    );
    record(
        m,
        "SessionDelivery extends PublicationLease",
        &[("kind", "'session'"), ("publish", "(packet: Publication) => void")],
    );
}

const IMPORTS: &[(&str, &[&str])] = &[
    ("./run-ports.ts", &["SessionData", "RunEventsHandle"]),
    (
        "./run-commands.ts",
        &[
            "SessionStart",
            "SessionRunPort",
            "RunEffects",
            "Publication",
            "TerminalPublication",
        ],
    ),
    ("./run-lifecycle-admission.ts", &["AdmissionCallbacks"]),
    ("../../agent/define/session.ts", &["AgentSession"]),
    (
        "../../agent/define/session-contract.ts",
        &["AgentResponse", "AgentSessionOptions", "AgentSessionSnapshot"],
    ),
    ("../../agent/hooks/session.ts", &["SessionLifecycleTracker"]),
    ("../../agent/memory/memory.ts", &["AgentMemory"]),
    ("../../agent/history/history.ts", &["History"]),
    ("./agent-hook-registry.ts", &["HookMessageEvent"]),
    ("./agent-session-skills.ts", &["captureResumedSkillActivations"]),
    ("../../agent/tool/definition.ts", &["ToolDefinition"]),
    ("../../agent/mode/run-agent.ts", &["AgentRunEvent"]),
    ("../../observation/context.ts", &["TraceId"]),
    ("./run-protocol.ts", &["Completion", "StartedReceipt"]),
    ("./run-engine-tools.ts", &["ToolReply"]),
    ("./run-pipeline-timer.ts", &["runPipelineTimer"]),
    ("../../contract/index.ts", &["GenerateOptions"]),
    ("../../runtime/registry.ts", &["ModelRegistry"]),
    ("./run-capabilities.ts", &["RunCapabilities"]),
    ("./run-engine-model.ts", &["ModelPort"]),
    ("./run-engine-effects.ts", &["HookContext"]),
    ("./run-work-clock.ts", &["runWorkClock"]),
    ("./run-observation-effects.ts", &["runObservationEffects"]),
    ("./run-lifecycle-wave.ts", &["Wave", "Payload", "performLifecycleWave"]),
    ("../../logging/types.ts", &["SdkLogger"]),
];
