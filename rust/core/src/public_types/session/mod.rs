use super::*;

mod limits;
pub use limits::*;
mod lifecycle;
pub use lifecycle::*;

publish! {
    emit_session
    imports [
        type_only [[ExperimentalCodeModeScope]]
            from "../tool/code-mode.ts";
        type_only [[ExperimentalProgramGrant]]
            from "../tool/nested.ts";
        type_only [[ApprovalBroker]]
            from "../tool/approval.ts";
        type_only [[ToolDefinition]]
            from "../tool/definition.ts";
        type_only [[ToolInterceptor]]
            from "../tool/pipeline-contract.ts";
        type_only [[SpillStore], [ToolOutputOverflowPolicy]]
            from "../tool/output-budget.ts";
        type_only [[ContextSection]]
            from "../context/types.ts";
        mixed [[type ToolCatalog]]
            from "../tool/registry.ts";
        mixed [[History], [type HistoryLimits], [type HistorySnapshot]]
            from "../history/history.ts";
        type_only [[TurnHooks]]
            from "../loop/types.ts";
        mixed [[type AgentCompactionOptions]]
            from "../memory/compaction-config.ts";
        mixed [[AgentMemory], [type AgentMemorySnapshot]]
            from "../memory/memory.ts";
        mixed [[type AgentRunEvent], [type AgentRunOutcome]]
            from "../mode/run-agent.ts";
        type_only [[UserInputBroker]]
            from "../mode/user-input.ts";
        type_only [[Message], [UserMessage]]
            from "../../message/index.ts";
        type_only [[ModelRegistry]]
            from "../../runtime/index.ts";
        type_only [[ObservationPort], [ObservationResource]]
            from "../../observation/index.ts";
        type_only [[SpanId], [TraceId]]
            from "../trace/trace.ts";
        type_only [[RunLedgerLimits], [UsagePolicy]]
            from "../accounting/report.ts";
        type_only [[RunReport]]
            from "../accounting/delivery-types.ts";
        type_only [[ImageRetentionOptions]]
            from "../history/image-retention.ts";
        type_only [[ToolErrorRendering]]
            from "../tool/errors.ts";
        type_only [[SkillDiagnosticObserver]]
            from "../skill/catalog-diagnostics.ts";
        mixed [[type SkillResourceBase], [type SkillSource]]
            from "../skill/index.ts";
        type_only [[AgentSession]]
            from "./session.ts";
        type_only [[JsonValue]]
            from "../../primitives/index.ts";
    ]
    items [
        AgentInput,
        AgentRuntimeLimits,
        AgentRunEventBufferLimits,
        AgentSessionOptions,
        AgentSessionTeamPort,
        AgentSessionTeamAttachmentOptions,
        AgentTeamMemberOptions,
        AgentSessionSnapshot,
        AgentSessionActivatedSkillSnapshot,
        AgentResumeSessionOptions,
        AgentInvocationOptions,
        AgentResponse,
        AgentRunHandle,
    ]
}
