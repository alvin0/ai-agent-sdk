//! Native compaction settings use the same constraints as captured agent definitions.
use super::{Error, ModelRequest, Moment, RequestTemplate, Session, Summarizing};

impl Session {
    /// Select a compactable prefix for an exclusive manual operation.
    pub fn begin_compaction(
        &mut self,
        template: &RequestTemplate,
        id: String,
        now: Moment,
    ) -> Result<Option<(ModelRequest, Summarizing<'_>)>, Error> {
        self.check_open()?;
        self.state.manual_summary(template, id, now)
    }
}

use crate::compaction_config::{self, Fact};
use std::time::Duration;

/// Policy for manual summaries and automatic context maintenance.
///
/// By default pressure is checked at 80% of the available window. With neither a
/// window nor an input budget, only a context overflow can trigger automatic work.
#[derive(Clone, Debug)]
pub struct Compaction {
    /// Enable automatic maintenance. Defaults to true.
    pub auto: bool,
    /// Optional input token ceiling. Defaults to the model's available window.
    pub max_input_tokens: Option<u64>,
    /// Fraction of the input budget that triggers a summary. Defaults to 0.8.
    pub threshold_ratio: f64,
    /// Fraction to keep. Defaults to 0.2 when retain_tokens is absent.
    pub retain_ratio: Option<f64>,
    /// Absolute retention target instead of a ratio. Unset by default.
    pub retain_tokens: Option<u64>,
    /// Optional provider override. Requires summarization_model.
    pub summarization_provider: Option<String>,
    /// Optional model override. Requires summarization_provider.
    pub summarization_model: Option<String>,
    /// Optional provider-specific reasoning effort. Defaults to provider policy.
    pub summarization_effort: Option<String>,
    /// Summary generation ceiling. Defaults to 4,096 tokens.
    pub max_summary_tokens: u32,
    /// Additional pressure attempts. Defaults to one.
    pub compaction_retries: u64,
    /// Retries after context overflow. Defaults to one.
    pub max_overflow_retries: u64,
    /// Per-message input character limit. Defaults to 12,000.
    pub max_summary_input_chars: u64,
    /// Character limit for the summary prompt. Defaults to 256,000.
    pub max_summary_request_chars: u64,
    /// Summary request limit. Defaults to 32 MiB.
    pub max_summary_request_bytes: u64,
    /// Summary response limit. Defaults to 8 MiB.
    pub max_summary_response_bytes: u64,
    /// Summary event limit. Defaults to 50,000.
    pub max_summary_stream_events: u64,
    /// Additional deadline on a summary call. Unset by default.
    pub summary_timeout: Option<Duration>,
    /// Maximum wait for asynchronous teardown. Defaults to 30 seconds. Native streams drop synchronously.
    pub teardown_timeout: Duration,
    /// Characters retained per tool result before selection. Defaults to 24,000.
    pub max_tool_result_chars: u64,
}

impl Default for Compaction {
    fn default() -> Self {
        Self {
            auto: true,
            max_input_tokens: None,
            threshold_ratio: compaction_config::THRESHOLD_RATIO,
            retain_ratio: None,
            retain_tokens: None,
            summarization_provider: None,
            summarization_model: None,
            summarization_effort: None,
            max_summary_tokens: compaction_config::SUMMARY_TOKENS,
            compaction_retries: compaction_config::RETRIES.into(),
            max_overflow_retries: compaction_config::RETRIES.into(),
            max_summary_input_chars: compaction_config::SUMMARY_INPUT_CHARS.into(),
            max_summary_request_chars: compaction_config::SUMMARY_REQUEST_CHARS.into(),
            max_summary_request_bytes: compaction_config::SUMMARY_REQUEST_BYTES.into(),
            max_summary_response_bytes: compaction_config::SUMMARY_RESPONSE_BYTES.into(),
            max_summary_stream_events: compaction_config::SUMMARY_EVENTS.into(),
            summary_timeout: None,
            teardown_timeout: Duration::from_millis(u64::from(compaction_config::TEARDOWN_MS)),
            max_tool_result_chars: compaction_config::TOOL_RESULT_CHARS.into(),
        }
    }
}

/// Resolve a policy without opening a session. Pass Compaction::default() for all defaults.
/// The retention ratio defaults to 0.2 only when no absolute token budget was supplied.
/// Returns the same configuration error as opening a session with invalid settings.
pub fn resolve_compaction_config(mut options: Compaction) -> Result<Compaction, Error> {
    options.validate()?;
    if options.retain_tokens.is_none() {
        options.retain_ratio.get_or_insert(compaction_config::RETAIN_RATIO);
    }
    Ok(options)
}

impl Compaction {
    pub(super) fn validate(&self) -> Result<(), Error> {
        if let Some(error) =
            compaction_config::validate_compaction_config(|fact, fallback| Ok::<_, Error>(self.fact(fact, fallback)))?
        {
            return Err(Error::config(compaction_config::error_details(error).1));
        }
        Ok(())
    }

    fn fact(&self, fact: Fact, fallback: f64) -> f64 {
        // Infinity is the internal marker for a host-validated value, never a native input.
        let ratio = |value: f64| if value.is_finite() { value } else { f64::NAN };
        let invalid = |value: &Option<String>| f64::from(value.as_ref().is_some_and(|s| s.trim().is_empty()));
        match fact {
            Fact::HasRetainRatio => f64::from(self.retain_ratio.is_some()),
            Fact::HasRetainTokens => f64::from(self.retain_tokens.is_some()),
            Fact::HasProvider => f64::from(self.summarization_provider.is_some()),
            Fact::HasModel => f64::from(self.summarization_model.is_some()),
            Fact::HasSummaryTimeout => f64::from(self.summary_timeout.is_some()),
            Fact::Auto => f64::from(self.auto),
            Fact::MaxInputTokens => self
                .max_input_tokens
                .map_or(f64::NEG_INFINITY, crate::run_engine::option_number),
            Fact::ThresholdRatio => ratio(self.threshold_ratio),
            Fact::RetainRatio => ratio(self.retain_ratio.unwrap_or(fallback)),
            Fact::RetainTokens => self
                .retain_tokens
                .map_or(f64::NEG_INFINITY, crate::run_engine::option_number),
            Fact::Provider => invalid(&self.summarization_provider),
            Fact::Model => invalid(&self.summarization_model),
            Fact::Effort => invalid(&self.summarization_effort),
            Fact::MaxSummaryTokens => self.max_summary_tokens.into(),
            Fact::CompactionRetries => crate::run_engine::option_number(self.compaction_retries),
            Fact::MaxOverflowRetries => crate::run_engine::option_number(self.max_overflow_retries),
            Fact::MaxSummaryInputChars => crate::run_engine::option_number(self.max_summary_input_chars),
            Fact::MaxSummaryRequestChars => crate::run_engine::option_number(self.max_summary_request_chars),
            Fact::MaxSummaryRequestBytes => crate::run_engine::option_number(self.max_summary_request_bytes),
            Fact::MaxSummaryResponseBytes => crate::run_engine::option_number(self.max_summary_response_bytes),
            Fact::MaxSummaryStreamEvents => crate::run_engine::option_number(self.max_summary_stream_events),
            Fact::SummaryTimeout => self.summary_timeout.map_or(fallback, milliseconds),
            Fact::TeardownTimeout => milliseconds(self.teardown_timeout),
            Fact::MaxToolResultChars => crate::run_engine::option_number(self.max_tool_result_chars),
            Fact::CompareRatios => f64::from(self.retain_ratio.is_none_or(|r| r >= self.threshold_ratio)),
        }
    }
}

fn milliseconds(value: Duration) -> f64 {
    if !value.subsec_nanos().is_multiple_of(1_000_000) {
        return f64::NAN;
    }
    u32::try_from(value.as_millis()).map_or(f64::NAN, f64::from)
}
