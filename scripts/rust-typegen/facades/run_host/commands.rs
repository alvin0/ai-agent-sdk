//! Generate the public-to-engine command channels used by both team and standalone runs.
use super::{Fields, Module, quote};
const RECORDS: &[(&str, Fields)] = &[
    (
        "Publication",
        &[
            ("modelToolSlots?", "number[]"),
            ("retireToolTimers?", "number[]"),
            ("hookFailures?", "readonly object[]"),
            (
                "admissionFailure?",
                "{ report: AgentResponse['report']; code: string; message: string; aborted?: true }",
            ),
            (
                "step",
                "{ effects: Effect[]; plan?: 'commit' | 'cleanup' | 'late' | 'adapter' | 'transport' | 'adapterOrTransport' }",
            ),
            ("toolSourceSnapshots?", "AgentResponse['report']['toolSourceSnapshots']"),
            ("observationOpening?", "true"),
            ("observationTraceId?", "TraceId"),
            ("rootCorrelation?", "CorrelationContext"),
            ("observations?", "ObservationAction[]"),
            ("forgetSpans?", "number[]"),
            ("estimateUsage?", "UsageEstimation"),
            ("providerScope?", "ProviderScope"),
            ("failure?", "RunFailure"),
            ("response?", "AgentResponse"),
            (
                "turnExit?",
                "{ kind: 'close' | 'aborted' | 'error' } | { kind: 'reject' | 'typeError' | 'rangeError' | 'stopped'; message: string } | { kind: 'rethrow'; error: number }",
            ),
            ("turnPull?", "boolean"),
            ("eventsReady?", "boolean"),
            ("events?", "AgentRunEvent[]"),
        ],
    ),
    (
        "SessionStart",
        &[
            ("input", "AgentInput | undefined"),
            ("modelHost?", "RunEffects['modelHost']"),
            (
                "lifecycle?",
                "{ worker?: { agentId: string; agentType: string; task?: string | undefined } | undefined; background?: import('./run-lifecycle-wave.ts').Receipt[] | undefined; conversationId: string; instructions?: string | undefined; overlay?: boolean | undefined } | undefined",
            ),
            ("runId", "string"),
            ("traceId", "TraceId"),
            ("reportTraceId", "TraceId"),
            (
                "memoryBinding?",
                "{ config: MemoryStoreDescriptor; agentId: string; conversationId: string } | undefined",
            ),
            (
                "sessionSources?",
                "{ skills: boolean; runtime: boolean; contexts: boolean } | undefined",
            ),
            (
                "projectedTools?",
                "ReturnType<typeof import('./run-registrations.ts').toolRegistrations> | undefined",
            ),
            ("prepareToolSources?", "true | undefined"),
            ("ownedSignal?", "true | undefined"),
            ("captureRequestCatalog?", "true | undefined"),
            ("resolveProgramContexts?", "true | undefined"),
            (
                "programs?",
                "ReturnType<typeof import('./run-program-capabilities.ts').admitEntry>[\"plan\"][\"programs\"]",
            ),
            ("strictInput?", "{ image?: boolean; document?: boolean } | undefined"),
            ("structuredOutput?", "true | undefined"),
            ("nativeTools?", "true | undefined"),
            ("toolsDisabled?", "true | undefined"),
            ("validateOutput?", "true | undefined"),
            ("route?", "{ provider: string; model: string } | undefined"),
            ("encodedHistory?", "boolean | undefined"),
            (
                "usageStop?",
                "{ usageRequired: boolean; usageUnavailable: boolean; modelCallId: string } | undefined",
            ),
            (
                "requestLimit?",
                "ReturnType<typeof import('./run-model-input.ts').modelRequestLimit>",
            ),
            ("observation?", "ObservationStart | undefined"),
            ("spanId?", "SpanId | undefined"),
            (
                "traceDetails?",
                "{ agentId: string; conversationId?: string | undefined; agentName?: string | undefined; parentSpanId?: SpanId | undefined; surface?: 'agent-inline' | undefined; system?: string | undefined; forcedSystem?: string | undefined; reasoningEffort?: string | undefined; toolChoice?: ToolChoice | undefined; tools: string[] } | undefined",
            ),
        ],
    ),
    (
        "SessionResume",
        &[
            ("background?", "import('./run-lifecycle-wave.ts').Receipt[] | undefined"),
            ("replies", "Completion[]"),
            ("estimatedUsage?", "UsageReceipt"),
            ("observation?", "ReturnType<typeof observationReceipts>"),
            ("accountingStop?", "ReturnType<typeof runEffects>['accountingStop']"),
        ],
    ),
    (
        "SessionAbort",
        &[
            ("message?", "string"),
            ("code?", "string"),
            ("teardownExpired?", "true"),
            ("performed?", "true"),
            ("threw?", "true"),
            ("beforeModelDispatch?", "true"),
            ("reaction?", "RunEffects['reaction']"),
            ("sealed?", "true"),
            ("hostFailure?", "Omit<ToolFault, 'kind'>"),
            ("deafSlot?", "number | undefined"),
            ("callerAborted?", "boolean"),
            ("tail?", "{ unread: unknown[]; late?: unknown; ended?: true }"),
        ],
    ),
];
fn imports(m: &mut Module) {
    m.import(
        "import type",
        &["MemoryStoreDescriptor"],
        "./run-memory-store-effect.ts",
    );
    m.import("import type", &["AgentRunEvent"], "../../agent/mode/run-agent.ts");
    m.import(
        "import type",
        &["AgentInput", "AgentResponse"],
        "../../agent/define/session-contract.ts",
    );
    m.import("import type", &["ToolChoice"], "../../contract/index.ts");
    m.import(
        "import type",
        &["UsageEstimation", "UsageReceipt"],
        "./run-usage-estimator.ts",
    );
    m.import(
        "import type",
        &[
            "observationReceipts",
            "ObservationAction",
            "ObservationStart",
            "ProviderScope",
            "SequenceReceipt",
        ],
        "./run-observation-effects.ts",
    );
    m.import(
        "import type",
        &["CorrelationContext", "SpanId", "TraceId"],
        "../../observation/context.ts",
    );
    m.import(
        "import type",
        &["Completion", "Effect", "HookContext", "runEffects"],
        "./run-engine-effects.ts",
    );
    m.import("import type", &["RunFailure"], "./run-session-response.ts");
    m.import("import type", &["ToolFault"], "./run-protocol.ts");
}

pub(super) fn emit(m: &mut Module) {
    imports(m);
    m.line("export type RunEffects = ReturnType<typeof runEffects>");
    m.line("export type TerminalPublication = Publication & { response: AgentResponse }");
    let mut commands = Vec::new();
    let mut methods = Vec::new();
    for (name, fields) in RECORDS {
        let action = name.strip_prefix("Session").map(str::to_ascii_lowercase);
        let base = if action.is_none() { " extends HookContext" } else { "" };
        m.line(&format!("export interface {name}{base} {{"));
        for (key, ty) in *fields {
            m.line(&format!("  {key}: {ty}"));
        }
        if let Some(action) = action {
            m.line("  stamp: ReturnType<RunEffects['stamp']>");
            if action != "start" {
                m.line("  providerSequence?: SequenceReceipt | undefined");
                for slot in ["modelTiming", "modelReport"] {
                    m.line(&format!("  {slot}?: RunEffects[{}]", quote(slot)));
                }
            }
            commands.push(format!("{{ kind: {}; input: {name} }}", quote(&action)));
            methods.push(format!("  {action}(input: {name}): Publication | Promise<Publication>"));
        }
        m.line("}");
    }
    m.line("export interface SessionRunPort {");
    m.line("  body?: import('./http-effects.ts').ConsumeBody");
    for method in methods {
        m.line(&method);
    }
    m.line("}");
    m.line(&format!("export type SessionCommand = {}", commands.join("\n  | ")));
    m.line("export type SessionReceipt = Exclude<SessionCommand, { kind: 'start' }>");
}

/// The same session command set has three transport formats. Emit concrete
/// methods so dispatch never indexes a runtime method by a string.
enum Channel {
    Session,
    Turn,
    Team,
}
impl Channel {
    fn signature(&self) -> &'static str {
        match self {
            Self::Session => "sessionChannel(engine: EngineSession, events?: RunEventsHandle)",
            Self::Turn => {
                "turnChannel(engine: TurnEngine, start: SessionRunPort['start'], receive: (apply: () => string) => Publication)"
            }
            Self::Team => {
                "teamChannel(engine: TeamEngine, member: number, send: (command: SessionCommand & { member: number }) => Promise<Publication>, events?: RunEventsHandle)"
            }
        }
    }

    fn method(&self, m: &mut Module, command: &str) {
        let invocation = match self {
            Self::Team => {
                let publish = format!("send({{ kind: {}, member, input }})", quote(command));
                if command == "start" {
                    m.line("    start(input) {");
                    m.line("      if (events !== undefined) engine.bindStream(member, events)");
                    m.line(&format!("      return {publish}"));
                    m.line("    },");
                    return;
                }
                publish
            }
            Self::Turn if command == "start" => {
                m.line("    start,");
                return;
            }
            Self::Session if command == "start" => {
                m.line("    start(input) {");
                m.line("      const encoded = encodeSessionStart(input)");
                m.line("      const queue = events?.attached");
                for (test, call) in [
                    ("queue", "startAttached(encoded, queue.maxEvents, queue.maxBytes)"),
                    ("events", "startStream(encoded, events)"),
                ] {
                    m.line(&format!("      if ({test}) return decodeRunPublication(engine.{call})"));
                }
                m.line("      return decodeRunPublication(engine.start(encoded))");
                m.line("    },");
                return;
            }
            Self::Session | Self::Turn => {
                let receive = match self {
                    Self::Session => "decodeRunPublication(",
                    _ => "receive(() => ",
                };
                if command != "resume" {
                    m.line(&format!(
                        "    abort: ({{ stamp, ...meta }}) => {receive}engine.resumeTurn("
                    ));
                    m.line("      1, 0, JSON.stringify([stamp.at, stamp.monotonicMs, stamp.work, meta]))),");
                } else if matches!(self, Self::Session) {
                    m.line("    ...sessionReads(engine, events, decodeRunPublication,");
                    m.line("      ({ stamp, replies: [{ id, ...first } = { id: 0 }, ...rest], ...meta }) =>");
                    m.line("        decodeRunPublication(engine.resumeTurn(0, id, encodeTurn(encodeReplies, first, [");
                    m.line("          rest, stamp.at, stamp.monotonicMs, stamp.work, meta,");
                    m.line("          events !== undefined && awaitingBatch(events),");
                    m.line("        ])))),");
                } else {
                    m.line("    resume: ({ stamp, replies: [{ id, ...first } = { id: 0 }, ...rest], ...meta }) =>");
                    m.line("      receive(() => engine.resumeTurn(0, id, encodeTurn(encodeReplies, first, [");
                    m.line("        rest, stamp.at, stamp.monotonicMs, stamp.work, meta, false,");
                    m.line("      ]))),");
                }
                return;
            }
        };
        m.line(&format!("    {command}: input => {invocation},"));
    }
}

pub(super) fn channels(m: &mut Module) {
    m.import(
        "import type",
        &["SessionRunPort", "SessionCommand", "Publication"],
        "./run-commands.ts",
    );
    m.import(
        "import type",
        &["EngineSession", "TurnEngine", "TeamEngine", "RunEventsHandle"],
        "./run-ports.ts",
    );
    m.import(
        "import",
        &["sessionDecoder", "encodeSessionStart"],
        "./run-observation-effects.ts",
    );
    m.import("import", &["awaitingBatch"], "./run-engine-stream.ts");
    m.import("import", &["encodeTurn", "sessionReads"], "./run-session-receipts.ts");
    m.import("import", &["requireRustRuntime"], "../rust-runtime/index.ts");
    m.line("/** Takes a command of a batch that cannot be encoded because user code threw. */");
    m.line("export type Refuse = (member: number, error: unknown) => void");
    m.line("/** Encode replies with values from user code. Rust drops the parts that JSON refuses. */");
    m.line("export function encodeReplies(replies: unknown, refuse?: Refuse): string {");
    m.line("  try { return JSON.stringify(replies) } catch { return requireRustRuntime().coreJsGlue('replyPacket', [replies, refuse]) as string }");
    m.line("}");
    m.line("/** Encode each command on its own. User code in one command cannot change another one. */");
    m.line("export function encodeCommands(commands: readonly unknown[], refuse: Refuse): string {");
    m.line("  return `[${commands.map(command => encodeReplies(command, refuse)).filter(Boolean).join()}]`");
    m.line("}");
    for channel in [Channel::Session, Channel::Turn, Channel::Team] {
        m.line(&format!("export function {}: SessionRunPort {{", channel.signature()));
        if matches!(channel, Channel::Session) {
            m.line("  const decodeRunPublication = sessionDecoder(engine)");
        }
        m.line("  return {");
        for (name, _) in RECORDS {
            if let Some(command) = name.strip_prefix("Session") {
                channel.method(m, &command.to_ascii_lowercase());
            }
        }
        m.line("  }");
        m.line("}");
    }
}
