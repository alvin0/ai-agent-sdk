//! The agent session host binding: Rust's `agentSessionFactory` builds session hosts from the
//! session building blocks below.

use super::super::{
    Binding::{Type, Value},
    Module, link,
};
use super::a2a::{Slot, Surface, hooks, surfaces};
use super::codex_surface::verbatim;

pub(super) fn agent_session(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Value("agentDefinitionTask")],
        "./agent-definition-task.ts",
    );
    link(module, false, &[Type("AgentSession")], "../../agent/define/session.ts");
    link(
        module,
        false,
        &[
            Type("AgentInput"),
            Type("AgentInvocationOptions"),
            Type("AgentSessionOptions"),
            Type("AgentResumeSessionOptions"),
            Type("AgentRunHandle"),
        ],
        "../../agent/define/session-contract.ts",
    );
    link(
        module,
        false,
        &[Value("SessionLifecycle")],
        "../../agent/hooks/session.ts",
    );
    link(
        module,
        false,
        &[Value("modelToolCatalog"), Value("validateNativeGrants")],
        "../../agent/tool/program-exposure.ts",
    );
    link(module, false, &[Value("agentPolicy")], "./agent-policy.ts");
    link(
        module,
        false,
        &[Value("ContextCompactor")],
        "../../agent/memory/compaction.ts",
    );
    link(
        module,
        false,
        &[Value("resolveCompactionConfig")],
        "../../agent/memory/compaction-config.ts",
    );
    link(
        module,
        false,
        &[Value("sessionSystemInstructions")],
        "./agent-session-system-instructions.ts",
    );
    link(
        module,
        false,
        &[Value("SessionIdleState")],
        "./agent-session-idle-state.ts",
    );
    link(
        module,
        false,
        &[Value("SessionInputState")],
        "./agent-session-input-state.ts",
    );
    link(module, false, &[Value("History")], "../../agent/history/history.ts");
    link(
        module,
        false,
        &[Value("bindModelRequestBoundary"), Value("bindQueuedInput")],
        "../../agent/loop/turn/model-request-boundary.ts",
    );
    link(
        module,
        false,
        &[Value("bindCompactionAccounting")],
        "../../agent/memory/accounting-binding.ts",
    );
    link(module, false, &[Value("AgentMemory")], "../../agent/memory/memory.ts");
    link(
        module,
        false,
        &[Value("compactionModeCatalog")],
        "../../agent/mode/mode-catalog.ts",
    );
    link(
        module,
        false,
        &[Value("runSessionDefinition as runDefinition")],
        "../../agent/define/session-run-definition.ts",
    );
    link(
        module,
        false,
        &[
            Value("combinedSessionHooks"),
            Value("sessionSkillLookup"),
            Value("sessionActivationSnapshot"),
        ],
        "./agent-session-hooks.ts",
    );
    link(
        module,
        false,
        &[
            Value("sessionContextSections"),
            Value("sessionSkillSources"),
            Value("createSessionSkillCatalog"),
            Value("createSessionToolCatalog"),
            Value("sessionCodeMode"),
            Value("teamAttachmentOptions"),
        ],
        "../../agent/define/session-init.ts",
    );
    link(
        module,
        false,
        &[Value("validateSessionSnapshot")],
        "../../agent/define/session/validation.ts",
    );
    link(
        module,
        false,
        &[Value("normalizeSessionOptions")],
        "../../agent/define/session/config.ts",
    );
    link(
        module,
        false,
        &[Value("conversationId"), Value("newConversationId")],
        "./agent-session-common.ts",
    );
    link(
        module,
        false,
        &[Value("captureResumedSkillActivations"), Value("prepareSkills")],
        "../../agent/define/session/skills.ts",
    );
    link(
        module,
        false,
        &[Value("captureResumedObjective"), Value("renderRuntimeMemory")],
        "../../agent/define/session/runtime-memory.ts",
    );
    link(
        module,
        false,
        &[Value("attachRuntimeSession"), Value("runtimeSessionConfiguration")],
        "./agent-session-runtime-binding.ts",
    );
    link(
        module,
        false,
        &[Value("createSkillTools")],
        "../../agent/skill/index.ts",
    );
    link(
        module,
        false,
        &[Value("bindSkillProviderLogger")],
        "../../agent/skill/provider/context.ts",
    );
    link(
        module,
        false,
        &[Value("createSessionLedger")],
        "./agent-session-accounting.ts",
    );
    link(
        module,
        false,
        &[Value("runRuntimeCompaction")],
        "./agent-session-runtime-compaction.ts",
    );
    link(
        module,
        false,
        &[Value("sessionCallConfig")],
        "../../agent/define/session/model-config.ts",
    );
    verbatim(module, "export type AgentSessionHost = Pick<AgentSession, 'memory' | 'skills' | 'isRunning' | 'snapshot' | 'reset' | 'close' | 'compact' | 'inject' | 'observeRoundBoundary' | 'hasUnansweredInput' | 'lastOutcome' | 'whenIdle' | 'stream' | 'streamPending' | 'runDefinition' | 'effectiveCatalog' | 'combinedHooks' | 'systemInstructions'> & {
  compactor: ContextCompactor | undefined
  initialize(definition: AgentSession['definition'], options: AgentSessionOptions): void; restore(options: AgentResumeSessionOptions): void
}
type Factory = { prototype: AgentSessionHost; resume(args: [(options: AgentSessionOptions) => AgentSession, AgentSession['definition'], AgentResumeSessionOptions, (session: AgentSession) => void]): AgentSession }");
    link(
        module,
        false,
        &[Value("createSessionReceiver")],
        "./session-receiver.ts",
    );
    link(
        module,
        false,
        &[Value("installHandleMethods")],
        "./bind-handle-methods.ts",
    );
    session_projections(module);
    hooks(
        module,
        &[
            "sessionPrototype",
            "installHandleMethods",
            "agentDefinitionTask",
            "SessionLifecycle",
            "modelToolCatalog",
            "validateNativeGrants",
            "agentPolicy",
            "ContextCompactor",
            "resolveCompactionConfig",
            "renderRuntimeMemory",
            "sessionSystemInstructions",
            "SessionIdleState",
            "SessionInputState",
            "History",
            "bindModelRequestBoundary",
            "bindQueuedInput",
            "bindCompactionAccounting",
            "AgentMemory",
            "compactionModeCatalog",
            "runDefinition",
            "combinedSessionHooks",
            "sessionSkillLookup",
            "sessionActivationSnapshot",
            "sessionContextSections",
            "sessionSkillSources",
            "createSessionSkillCatalog",
            "createSessionToolCatalog",
            "createSkillTools",
            "sessionCodeMode",
            "teamAttachmentOptions",
            "validateSessionSnapshot",
            "normalizeSessionOptions",
            "conversationId",
            "newConversationId",
            "captureResumedSkillActivations",
            "prepareSkills",
            "captureResumedObjective",
            "attachRuntimeSession",
            "runtimeSessionConfiguration",
            "bindSkillProviderLogger",
            "createSessionLedger",
            "runRuntimeCompaction",
            "sessionCallConfig",
        ],
    );
    verbatim(module, "let factory: Factory | undefined
const sessionFactory = () => factory ??= requireRustRuntime().coreJsGlue('agentSessionFactory', [hooks]) as Factory
type Open = (input: AgentInput | undefined, invocation: AgentInvocationOptions, instructions?: string) => AgentRunHandle
export const AgentSessionHost = function (owner: AgentSession, open: Open) { return createSessionReceiver(sessionFactory().prototype, owner, open) } as unknown as new (owner: AgentSession, open: Open) => AgentSessionHost
export const resumeAgentSession = (...args: Parameters<Factory['resume']>[0]) => sessionFactory().resume(args)");
}

// A live projection, never a cached copy of an owner field. Reads through
// the receiver must observe later replacements, including a reset.
fn session_projections(module: &mut Module) {
    let owner = [
        ("lifecycle", "lifecycle"),
        ("definition", "definition"),
        ("options", "options"),
        ("runtimeLimits", "runtimeLimits"),
        ("currentHistory", "currentHistory"),
        ("currentConversationId", "currentConversationId"),
        ("activeAdditionalInstructions", "activeAdditionalInstructions"),
        ("history", "currentHistory"),
    ];
    let local = [
        ("memory", "currentMemory"),
        ("skills", "skillCatalog"),
        ("isRunning", "active"),
    ];
    module.line("const sessionPrototype = Object.defineProperties({}, {");
    for (source, ty, fields) in [
        ("this.owner", "{ owner: AgentSession }", owner.as_slice()),
        ("this", "Record<string, unknown>", local.as_slice()),
    ] {
        for (name, field) in fields {
            module.line(&format!(
                "  {name}: {{ configurable: true, get(this: {ty}) {{ return {source}.{field} }} }},"
            ));
        }
    }
    module.line("})");
}

pub(super) fn schedule_driver(module: &mut Module) {
    link(
        module,
        false,
        &[Value("createRustHost"), Value("runRustTask")],
        "../../internal/rust-host/index.ts",
    );
    link(module, false, &[Value("detachedFrozen")], "../../primitives/index.ts");
    link(module, false, &[Value("agentGlue")], "../mode/glue.ts");
    link(
        module,
        false,
        &[Value("prepareToolCall"), Type("ToolCallRequest")],
        "../tool/pipeline-contract.ts",
    );
    link(module, false, &[Value("requireToolRuntime")], "../tool/rust-tool.ts");
    link(module, false, &[Value("createToolAdmission")], "./admission.ts");
    link(module, false, &[Value("validPrograms")], "./program.ts");
    link(module, false, &[Value("scheduleMode")], "./schedule-action.ts");
    link(module, false, &[Value("ScheduledToolHost")], "./slot-host.ts");
    let schedule = [
        Type("RunToolCallsOptions"),
        Type("ToolCallsOutcome"),
        Type("InternalScheduleOptions"),
    ];
    link(module, false, &schedule, "./schedule-host.ts");
    hooks(
        module,
        &[
            "createToolAdmission",
            "validPrograms",
            "detachedFrozen",
            "prepareToolCall",
            "scheduleMode",
            "ScheduledToolHost",
            "requireToolRuntime",
            "createRustHost",
            "runRustTask",
        ],
    );
    let schedule = |name, params, result, slots: &[Slot]| {
        Surface::new(name, params, result, "")
            .bridge("", "agentGlue")
            .operation("loopSchedule")
            .layout(slots, Some("hooks"))
    };
    let drive = &[
        ("options", "RunToolCallsOptions"),
        ("internal", "InternalScheduleOptions"),
    ];
    surfaces(
        module,
        vec![
            schedule("driveToolSchedule", drive, "Promise<ToolCallsOutcome>", &[Slot::Params]),
            schedule(
                "immutableCall",
                &[("call", "ToolCallRequest")],
                "ToolCallRequest",
                &[Slot::Params, Slot::Raw("undefined"), Slot::Raw("true")],
            ),
        ],
    );
}
