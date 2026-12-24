use super::*;

mod options;
pub use options::*;
mod events;
pub use events::*;
mod session;
pub use session::*;

publish! {
    emit_composition
    imports [
        type_only [[ExperimentalCodeModeConfig], [ExperimentalCodeModeScope]]
            from "../../agent/tool/code-mode.ts";
        type_only [[ExperimentalProgramGrant]]
            from "../../agent/tool/nested.ts";
        type_only [[AgentInput]]
            from "../../agent/define/session-contract.ts";
        type_only [[Message]]
            from "../../message/index.ts";
        type_only [[AgentRunEvent]]
            from "../../agent/mode/run-agent.ts";
        type_only [[CompactionResult]]
            from "../../agent/memory/compaction.ts";
        type_only [[AgentCompactionOptions]]
            from "../../agent/memory/compaction-config.ts";
        type_only [[AgentSessionSnapshot]]
            from "../../agent/define/session-contract.ts";
        type_only [[ImageRetentionSnapshot]]
            from "../../agent/history/image-retention.ts";
        type_only [[ApprovalBroker], [ApprovalRequest]]
            from "../../agent/tool/approval.ts";
        type_only [[ToolDefinition]]
            from "../../agent/tool/definition.ts";
        type_only [[ToolInterceptor]]
            from "../../agent/tool/pipeline-contract.ts";
        type_only [[ContextSection]]
            from "../../agent/context/types.ts";
        type_only [[TurnHooks]]
            from "../../agent/loop/types.ts";
        type_only [[LifecycleHooksConfig]]
            from "../../internal/rust-host/agent-hook-registry.ts";
        type_only [[UserInputBroker], [UserInputDecision], [UserInputRequest]]
            from "../../agent/mode/user-input.ts";
        type_only [[UsagePolicy]]
            from "../../agent/accounting/report.ts";
        type_only [[ModelModality], [ModelOutputFormat], [NativeToolSchema], [ToolChoice]]
            from "../../contract/index.ts";
        type_only [[JsonValue]]
            from "../../primitives/index.ts";
        type_only [[ModelTarget]]
            from "../provider/types.ts";
        type_only [[RuntimeRunReport]]
            from "../observation/final-report.ts";
        type_only [[ToolSource]]
            from "../tool-source/types.ts";
        type_only [[SpillStore]]
            from "../../agent/tool/output-budget.ts";
        type_only [[MemoryBinding]]
            from "../memory/types.ts";
        type_only [[RuntimeSkillSource]]
            from "../skill-provider/types.ts";
        type_only [[AgentRuntimeLimits], [AgentRunEventBufferLimits]]
            from "../../agent/define/session-contract.ts";
        type_only [[HistoryLimits]]
            from "../../agent/history/types.ts";
        type_only [[RunLedgerLimits]]
            from "../../agent/accounting/report.ts";
        type_only [[ImageRetentionOptions]]
            from "../../agent/history/image-retention.ts";
        type_only [[SkillDiagnosticObserver]]
            from "../../agent/skill/index.ts";
        type_only [[ToolErrorRendering]]
            from "../../agent/tool/errors.ts";
    ]
    items [
        RuntimeAgentDefinitionInput,
        RuntimeAgentDefinition,
        RuntimeAgentBindingInput,
        RuntimeAgentLimits,
        RuntimeAgentSessionOptions,
        RuntimeAgentInvocationOptions,
        RuntimeAgentRunEventContext,
        PublicContentEvent,
        PublicTraceEvent,
        RuntimeAgentRunEvent,
        RuntimeAgentResponse,
        RuntimeAgentRunHandle,
        RuntimeAgentSessionSnapshot,
        RuntimeAgentSession,
        RuntimeAgent,
        LegacyAgentEvent,
    ]
}
