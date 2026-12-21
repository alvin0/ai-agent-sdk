//! Core contract schema for `embedding/usage.ts`.

use crate::public_types::*;

record! {
    #[doc = "Tokens a provider actually reported for embedding work. Never contains `outputTokens`."]
    exported named data EmbeddingTokenUsage {
        readonly input_tokens: f64 => "inputTokens";
        readonly total_tokens: f64 => "totalTokens", "Option::is_none";
    }
}

literals! {
    #[doc = "Coverage of a `Logical_Call`'s usage."]
    #[doc = ""]
    #[doc = "`complete` only when every batch sent to the provider returned readable usage."]
    exported named EmbeddingUsageStatus {
        Complete => "complete",
        Partial => "partial",
        Missing => "missing",
    }
}

record! {
    #[doc = "What the runtime publishes about the usage of one `Logical_Call`."]
    exported named data EmbeddingUsageReport {
        readonly status: EmbeddingUsageStatus => "status";
        #[doc = "Present only when `status === 'complete'`. Never a `TokenUsage`."]
        readonly tokens: EmbeddingTokenUsage => "tokens", "Option::is_none";
        readonly batches: f64 => "batches";
        readonly batches_with_usage: f64 => "batchesWithUsage";
        readonly provider_attempts: f64 => "providerAttempts";
        readonly inputs_from_cache: f64 => "inputsFromCache";
        readonly inputs_from_provider: f64 => "inputsFromProvider";
    }
}

literals! {
    internal inline EmbeddingCounterKeyKeyValue {
        InputTokens => "inputTokens",
        TotalTokens => "totalTokens",
    }
}

query!(TypeOfCOUNTERKEYS = EmbeddingCounterKeyKeyValue => "COUNTER_KEYS");

alias! {
    exported EmbeddingCounterKey = TypeOfCOUNTERKEYS as Index<TypeOfCOUNTERKEYS, f64>;
}

record! {
    #[doc = "Counterpart of `UsageValidationResult` for embedding."]
    exported named data EmbeddingUsageValidation {
        #[doc = "Absent when the provider reported no readable `inputTokens`. No branch"]
        #[doc = "substitutes a `0`: an unreported counter is unknown, not zero."]
        readonly reported: EmbeddingTokenUsage => "reported", "Option::is_none";
        readonly invalid_fields: ReadonlyArray<EmbeddingCounterKey> => "invalidFields";
        readonly complete: bool => "complete";
        readonly overflow: bool => "overflow";
    }
}

publish_schema! {
    emit {
        item(EmbeddingTokenUsage);
        item(EmbeddingUsageStatus);
        item(EmbeddingUsageReport);
    }
}

publish_schema! {
    emit_validation {
        item(EmbeddingCounterKey);
        item(EmbeddingUsageValidation);
    }
}
