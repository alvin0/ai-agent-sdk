//! Core contract schema for `agent/loop/event-types.ts`.

use crate::public_types::AssistantTextPhase;
use crate::public_types::ImageMediaType;
use crate::public_types::NativeToolCallBlock;
use crate::public_types::ReasoningKind;
use crate::public_types::contracts::agent::accounting::report::RunUsageReport;
use crate::public_types::contracts::agent::history::types::CompactionBackoffReason;
use crate::public_types::contracts::agent::tool::approval::ApprovalRequest;
use crate::public_types::contracts::agent::tool::definition::ToolExecutionResult;
use crate::public_types::contracts::agent::tool::pipeline_contract::ToolCallRequest;
use crate::public_types::contracts::agent::trace::types::TraceEvent;
use crate::public_types::contracts::agent::trace::types::TraceRef;
use crate::public_types::contracts::message::value::Message;
use crate::public_types::contracts::stream::chunk::TokenUsage;
use crate::public_types::*;
native_use!(crate::public_types::contracts::observation::usage::UsageCounters as UsageCountersContract);
use crate::public_types::contracts::agent::history::types::HistorySnapshot;
use crate::public_types::contracts::contract::generate_options::GenerateOptions;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::contracts::message::value::UserMessage;
schema_ref!(data ModelFailure [ModelFailure] => "ModelFailure");
schema_ref!(brand MessageId [MessageId] => "MessageId");
schema_ref!(brand ToolCallId [ToolCallId] => "ToolCallId");
projected_ref!(ImportedUsageCounters => "UsageCounters" from "../../observation/usage.ts" = UsageCountersContract);

include!("event_types/decisions.rs");
include!("event_types/maintenance.rs");
include!("event_types/stream_output.rs");
include!("event_types/turn_hooks.rs");

publish_schema! {
    emit {
        link(type_only [[GenerateOptions]] from "../../contract/index.ts");
        link(type_only [[ModelFailure]] from "../../errors/index.ts");
        link(type_only [[AssistantTextPhase], [ImageMediaType], [NativeToolCallBlock], [ReasoningKind],
            [Message], [UserMessage]] from "../../message/index.ts");
        link(type_only [[MessageId], [ToolCallId]] from "../../primitives/index.ts");
        link(type_only [[TokenUsage]] from "../../stream/index.ts");
        link(type_only [[CompactionBackoffReason], [HistorySnapshot]] from "../history/history.ts");
        link(type_export [[CompactionBackoffReason]] from "../history/history.ts");
        link(type_only [[ApprovalRequest]] from "../tool/approval.ts");
        link(type_only [[ToolExecutionResult]] from "../tool/definition.ts");
        link(type_only [[ToolCallRequest]] from "../tool/pipeline-contract.ts");
        link(type_only [[TraceEvent], [TraceRef]] from "../trace/trace.ts");
        link(type_only [[RunUsageReport]] from "../accounting/report.ts");
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        item(ExhaustedBudget);
        item(ToolDeclineReason);
        item(TurnEndReason);
        item(TurnOutcome);
        item(Traced);
        item(AssistantContentTiming);
        item(StreamedAssistantTextPhase);
        item(StreamedReasoningKind);
        item(CompactionTrigger);
        item(AgentMaintenanceEvent);
        item(AgentEvent);
        item(BeforeStepContext);
        item(StepDecision);
        item(RequestErrorContext);
        item(CheckpointContext);
        item(TurnEndContext);
        item(TurnEndDecision);
        item(TurnHooks);
    }
}
