//! Core contract schema for `agent/history/types.ts`.

use crate::public_types::contracts::agent::tool::definition::ToolExecutionResult;
use crate::public_types::contracts::message::value::Message;
use crate::public_types::contracts::stream::chunk::TokenUsage;
use crate::public_types::*;
schema_ref!(brand ToolCallId [ToolCallId] => "ToolCallId");

literals! {
    internal inline SurfaceOpAppendValue {
        Append => "append",
    }
}

literals! {
    internal inline SurfaceOpReplaceOpValue {
        Replace => "replace",
    }
}

record! {
    internal inline data SurfaceOpReplaceShape {
        readonly op: SurfaceOpReplaceOpValue => "op";
        #[doc = "Backward-compatible inclusive log range for simple replacements."]
        readonly from: f64 => "from";
        readonly to: f64 => "to";
        #[doc = "Exact current-surface nodes, required when prior replacements made seqs non-contiguous."]
        readonly targets: ReadonlyArray<f64> => "targets", "Option::is_none";
    }
}

union! {
    exported named data SurfaceOp {
        Append(SurfaceOpAppendValue),
        Replace(Box<SurfaceOpReplaceShape>),
    }
}

literals! {
    #[doc = "Shared persisted/runtime compaction backoff vocabulary."]
    exported named CompactionBackoffReason {
        LowSavings => "low-savings",
        UnreachableThreshold => "unreachable-threshold",
    }
}

literals! {
    internal inline HistoryEventUserKindValue {
        User => "user",
    }
}

record! {
    internal inline data HistoryEventUserShape {
        readonly kind: HistoryEventUserKindValue => "kind";
        readonly message: Message => "message";
    }
}

literals! {
    internal inline HistoryEventAssistantKindValue {
        Assistant => "assistant",
    }
}

record! {
    internal inline data HistoryEventAssistantShape {
        readonly kind: HistoryEventAssistantKindValue => "kind";
        readonly message: Message => "message";
        readonly interrupted: Bool<true> => "interrupted", "Option::is_none";
        readonly usage: TokenUsage => "usage", "Option::is_none";
        #[doc = "Generated images left out of `message` because the reply did not fit a"]
        #[doc = "history entry with them. The host received them on `assistant-message`."]
        readonly omitted_images: f64 => "omittedImages", "Option::is_none";
    }
}

literals! {
    internal inline HistoryEventToolCallKindValue {
        ToolCall => "tool-call",
    }
}

record! {
    internal inline data HistoryEventToolCallShape {
        readonly kind: HistoryEventToolCallKindValue => "kind";
        readonly call_id: ToolCallId => "callId";
        readonly name: String => "name";
        readonly raw_arguments: String => "rawArguments";
    }
}

literals! {
    internal inline HistoryEventToolResultKindValue {
        ToolResult => "tool-result",
    }
}

record! {
    internal inline data HistoryEventToolResultShape {
        readonly kind: HistoryEventToolResultKindValue => "kind";
        readonly call_id: ToolCallId => "callId";
        readonly message: Message => "message";
        readonly result: ToolExecutionResult => "result";
    }
}

literals! {
    internal inline HistoryEventCompactionStartKindValue {
        CompactionStart => "compaction-start",
    }
}

literals! {
    internal inline HistoryEventCompactionStartTriggerValue {
        Pressure => "pressure",
        ContextOverflow => "context-overflow",
        Manual => "manual",
    }
}

record! {
    internal inline data HistoryEventCompactionStartShape {
        readonly kind: HistoryEventCompactionStartKindValue => "kind";
        readonly compaction_id: String => "compactionId";
        readonly trigger: HistoryEventCompactionStartTriggerValue => "trigger";
        readonly at: String => "at";
    }
}

literals! {
    internal inline HistoryEventCompactionPruneKindValue {
        CompactionPrune => "compaction-prune",
    }
}

record! {
    internal inline data HistoryEventCompactionPruneShape {
        readonly kind: HistoryEventCompactionPruneKindValue => "kind";
        readonly call_id: ToolCallId => "callId";
        readonly original_seq: f64 => "originalSeq";
        readonly chars_before: f64 => "charsBefore";
        readonly chars_after: f64 => "charsAfter";
    }
}

literals! {
    internal inline HistoryEventCompactionSummaryKindValue {
        CompactionSummary => "compaction-summary",
    }
}

record! {
    internal inline data HistoryEventCompactionSummaryShape {
        readonly kind: HistoryEventCompactionSummaryKindValue => "kind";
        readonly compaction_id: String => "compactionId";
        readonly summary: String => "summary";
        readonly shadowed_seqs: ReadonlyArray<f64> => "shadowedSeqs";
        readonly estimated_tokens_before: f64 => "estimatedTokensBefore";
        readonly estimated_tokens_after: f64 => "estimatedTokensAfter";
        readonly provider: String => "provider";
        readonly model: String => "model";
        readonly usage: TokenUsage => "usage", "Option::is_none";
    }
}

literals! {
    internal inline HistoryEventCompactionEndKindValue {
        CompactionEnd => "compaction-end",
    }
}

literals! {
    internal inline HistoryEventCompactionEndStatusValue {
        Completed => "completed",
        Failed => "failed",
    }
}

record! {
    internal inline data HistoryEventCompactionEndShape {
        readonly kind: HistoryEventCompactionEndKindValue => "kind";
        readonly compaction_id: String => "compactionId";
        readonly status: HistoryEventCompactionEndStatusValue => "status";
        readonly at: String => "at";
        readonly threshold_tokens: f64 => "thresholdTokens", "Option::is_none";
        readonly estimated_non_compactable_tokens: f64 => "estimatedNonCompactableTokens", "Option::is_none";
        readonly backoff_reason: CompactionBackoffReason => "backoffReason", "Option::is_none";
        readonly cooldown_steps: f64 => "cooldownSteps", "Option::is_none";
        readonly error: String => "error", "Option::is_none";
    }
}

union! {
    exported named data HistoryEvent {
        User(Box<HistoryEventUserShape>),
        Assistant(Box<HistoryEventAssistantShape>),
        ToolCall(Box<HistoryEventToolCallShape>),
        ToolResult(Box<HistoryEventToolResultShape>),
        CompactionStart(Box<HistoryEventCompactionStartShape>),
        CompactionPrune(Box<HistoryEventCompactionPruneShape>),
        CompactionSummary(Box<HistoryEventCompactionSummaryShape>),
        CompactionEnd(Box<HistoryEventCompactionEndShape>),
    }
}

record! {
    exported named data HistoryEntry {
        readonly seq: f64 => "seq";
        readonly event: HistoryEvent => "event";
        readonly surface_op: SurfaceOp => "surfaceOp";
    }
}

record! {
    exported named data HistorySnapshot {
        readonly version: Int<1> => "version";
        readonly entries: ReadonlyArray<HistoryEntry> => "entries";
    }
}

record! {
    exported named data HistoryLimits {
        #[doc = "Maximum append-only entries retained by one in-memory history. Defaults to 100,000."]
        readonly max_entries: f64 => "maxEntries", "Option::is_none";
        #[doc = "Maximum serialized bytes for one entry. Defaults to 16 MiB."]
        readonly max_entry_bytes: f64 => "maxEntryBytes", "Option::is_none";
        #[doc = "Maximum cumulative serialized entry bytes. Defaults to 128 MiB."]
        readonly max_bytes: f64 => "maxBytes", "Option::is_none";
    }
}

record! {
    exported named data ResolvedHistoryLimits {
        readonly max_entries: f64 => "maxEntries";
        readonly max_entry_bytes: f64 => "maxEntryBytes";
        readonly max_bytes: f64 => "maxBytes";
    }
}

publish_schema! {
    emit {
        link(type_only [[Message]] from "../../message/index.ts");
        link(type_only [[TokenUsage]] from "../../stream/index.ts");
        link(type_only [[ToolCallId]] from "../../primitives/index.ts");
        link(type_only [[ToolExecutionResult]] from "../tool/definition.ts");
        item(SurfaceOp);
        item(CompactionBackoffReason);
        item(HistoryEvent);
        item(HistoryEntry);
        item(HistorySnapshot);
        item(HistoryLimits);
        item(ResolvedHistoryLimits);
    }
}
