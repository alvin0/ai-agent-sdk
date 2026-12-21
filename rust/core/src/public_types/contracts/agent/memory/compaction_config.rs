//! Core contract schema for `agent/memory/compaction-config.ts`.

surface_use!(crate::public_types::*);

record! {
    exported named data AgentCompactionOptions {
        #[doc = "Run pressure checks before model steps. Defaults to true."]
        readonly auto: bool => "auto", "Option::is_none";
        #[doc = "Absolute request threshold. When omitted, thresholdRatio uses model metadata."]
        readonly max_input_tokens: f64 => "maxInputTokens", "Option::is_none";
        #[doc = "Fraction of the model context window that triggers compaction. Defaults to 0.8."]
        readonly threshold_ratio: f64 => "thresholdRatio", "Option::is_none";
        #[doc = "Recent context retained verbatim as a fraction of the context window. Defaults to 0.2."]
        readonly retain_ratio: f64 => "retainRatio", "Option::is_none";
        #[doc = "Absolute recent-context budget; mutually exclusive with retainRatio."]
        readonly retain_tokens: f64 => "retainTokens", "Option::is_none";
        readonly summarization_provider: String => "summarizationProvider", "Option::is_none";
        readonly summarization_model: String => "summarizationModel", "Option::is_none";
        readonly summarization_effort: String => "summarizationEffort", "Option::is_none";
        #[doc = "Provider output cap for the checkpoint call. Defaults to 4096."]
        readonly max_summary_tokens: f64 => "maxSummaryTokens", "Option::is_none";
        #[doc = "Additional pressure compactions attempted at one step. Defaults to 1."]
        readonly compaction_retries: f64 => "compactionRetries", "Option::is_none";
        #[doc = "Retries after a canonical context-window error. Defaults to 1."]
        readonly max_overflow_retries: f64 => "maxOverflowRetries", "Option::is_none";
        #[doc = "Per-block character cap in the summarizer replay. Defaults to 12,000."]
        readonly max_summary_input_chars: f64 => "maxSummaryInputChars", "Option::is_none";
        #[doc = "Cumulative replay payload characters sent to the summarizer. Defaults to 256,000."]
        readonly max_summary_request_chars: f64 => "maxSummaryRequestChars", "Option::is_none";
        #[doc = "Maximum serialized summarizer request bytes, including schemas/system text. Defaults to 32 MiB."]
        readonly max_summary_request_bytes: f64 => "maxSummaryRequestBytes", "Option::is_none";
        #[doc = "Maximum serialized response bytes accepted from the summarizer. Defaults to 8 MiB."]
        readonly max_summary_response_bytes: f64 => "maxSummaryResponseBytes", "Option::is_none";
        #[doc = "Maximum chunks accepted from the summarizer. Defaults to 50,000."]
        readonly max_summary_stream_events: f64 => "maxSummaryStreamEvents", "Option::is_none";
        #[doc = "Opt-in total summarizer/model-metadata deadline; none by default (provider stream idle timeouts \
            still apply)."]
        readonly summary_timeout_ms: f64 => "summaryTimeoutMs", "Option::is_none";
        #[doc = "Maximum wait for a non-cooperative summarizer teardown. Defaults to 30 seconds."]
        readonly teardown_timeout_ms: f64 => "teardownTimeoutMs", "Option::is_none";
        #[doc = "Text retained in each model-visible tool result before summary selection. Defaults to 24,000."]
        readonly max_tool_result_chars: f64 => "maxToolResultChars", "Option::is_none";
    }
}

record! {
    exported named data AgentCompactionConfig {
        readonly auto: bool => "auto";
        readonly max_input_tokens: f64 as Either<f64, Undefined> => "maxInputTokens", "Option::is_none", required;
        readonly threshold_ratio: f64 => "thresholdRatio";
        readonly retain_ratio: f64 as Either<f64, Undefined> => "retainRatio", "Option::is_none", required;
        readonly retain_tokens: f64 as Either<f64, Undefined> => "retainTokens", "Option::is_none", required;
        readonly summarization_provider: String as Either<String, Undefined> => "summarizationProvider",
            "Option::is_none", required;
        readonly summarization_model: String as Either<String, Undefined> => "summarizationModel",
            "Option::is_none", required;
        readonly summarization_effort: String as Either<String, Undefined> => "summarizationEffort",
            "Option::is_none", required;
        readonly max_summary_tokens: f64 => "maxSummaryTokens";
        readonly compaction_retries: f64 => "compactionRetries";
        readonly max_overflow_retries: f64 => "maxOverflowRetries";
        readonly max_summary_input_chars: f64 => "maxSummaryInputChars";
        readonly max_summary_request_chars: f64 => "maxSummaryRequestChars";
        readonly max_summary_request_bytes: f64 => "maxSummaryRequestBytes";
        readonly max_summary_response_bytes: f64 => "maxSummaryResponseBytes";
        readonly max_summary_stream_events: f64 => "maxSummaryStreamEvents";
        readonly summary_timeout_ms: f64 => "summaryTimeoutMs", "Option::is_none";
        readonly teardown_timeout_ms: f64 => "teardownTimeoutMs";
        readonly max_tool_result_chars: f64 => "maxToolResultChars";
    }
}

publish_schema! {
    emit {
        item(AgentCompactionOptions);
        item(AgentCompactionConfig);
    }
}
