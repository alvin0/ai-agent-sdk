literals! {
    internal inline AgentMaintenanceEventCompactionStartTypeValue {
        CompactionStart => "compaction-start",
    }
}

record! {
    internal inline data AgentMaintenanceEventCompactionStartShape {
        readonly r#type: AgentMaintenanceEventCompactionStartTypeValue => "type";
        readonly compaction_id: String => "compactionId";
        readonly trigger: CompactionTrigger => "trigger";
        readonly estimated_input_tokens: f64 => "estimatedInputTokens";
    }
}

literals! {
    internal inline AgentMaintenanceEventCompactionEndTypeValue {
        CompactionEnd => "compaction-end",
    }
}

literals! {
    internal inline AgentMaintenanceEventCompactionEndStatusValue {
        Completed => "completed",
        Failed => "failed",
    }
}

record! {
    internal inline data AgentMaintenanceEventCompactionEndShape {
        readonly r#type: AgentMaintenanceEventCompactionEndTypeValue => "type";
        readonly compaction_id: String => "compactionId";
        readonly trigger: CompactionTrigger => "trigger";
        readonly status: AgentMaintenanceEventCompactionEndStatusValue => "status";
        readonly shadowed_seqs: ReadonlyArray<f64> => "shadowedSeqs";
        readonly estimated_tokens_before: f64 => "estimatedTokensBefore";
        readonly estimated_tokens_after: f64 => "estimatedTokensAfter";
        readonly threshold_tokens: f64 => "thresholdTokens", "Option::is_none";
        readonly estimated_non_compactable_tokens: f64 => "estimatedNonCompactableTokens", "Option::is_none";
        readonly backoff_reason: CompactionBackoffReason => "backoffReason", "Option::is_none";
        readonly cooldown_steps: f64 => "cooldownSteps", "Option::is_none";
        readonly summary: String => "summary", "Option::is_none";
        readonly error: String => "error", "Option::is_none";
        readonly usage: TokenUsage => "usage", "Option::is_none";
    }
}

union! {
    exported named data AgentMaintenanceEvent {
        CompactionStart(Box<AgentMaintenanceEventCompactionStartShape>),
        CompactionEnd(Box<AgentMaintenanceEventCompactionEndShape>),
    }
}
