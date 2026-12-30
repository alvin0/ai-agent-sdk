//! Journal diagnostics shared by typed records and the live object adapter.
pub(crate) mod ordered;
use super::index_codes;

pub(crate) const COUNTERS: [&str; 6] = [
    "inputTokens",
    "outputTokens",
    "totalTokens",
    "cacheReadTokens",
    "cacheWriteTokens",
    "reasoningTokens",
];

pub(crate) enum Violation {
    Duplicate(&'static str),
    Field(&'static str),
}

pub(crate) fn guard(code: u32) -> Option<Violation> {
    use Violation::{Duplicate, Field};
    Some(match code {
        index_codes::MISSING => Field(" has no matching compaction-start"),
        index_codes::DUPLICATE_START => Duplicate("duplicate compaction id '"),
        index_codes::DUPLICATE_SUMMARY => Duplicate("duplicate compaction summary for '"),
        index_codes::AFTER_END => Field(" appears after compaction-end"),
        index_codes::DUPLICATE_END => Duplicate("duplicate compaction end for '"),
        _ => return None,
    })
}

pub(crate) fn outcome(code: u32) -> Option<&'static str> {
    Some(match code {
        index_codes::NO_SUMMARY => " completed without a compaction-summary",
        index_codes::UNEXPECTED_ERROR => ".error is only valid for failed compaction",
        index_codes::FAILED_WITH_METRICS => " failed compaction cannot carry completed metrics",
        _ => return None,
    })
}

pub(crate) fn completed(has_error: bool) -> u32 {
    index_codes::COMPLETED | if has_error { index_codes::HAS_ERROR } else { 0 }
}

pub(crate) fn failed(has_metrics: bool) -> u32 {
    if has_metrics { index_codes::HAS_METRICS } else { 0 }
}

pub(crate) const SHADOWED: &str = ".shadowedSeqs must contain unique earlier sequence numbers";
pub(crate) const INVISIBLE: &str = ".shadowedSeqs references non-visible message ";

pub(crate) enum Fields {
    Assistant,
    Call,
    Result,
    Prune,
    Summary,
    End,
}

impl Fields {
    pub(crate) fn diagnostic(&self, code: u32) -> Option<String> {
        let message = match (self, code) {
            (Self::Assistant, 1) => ".interrupted must be true when present",
            (Self::Assistant, 9) => ".omittedImages must be a positive integer when present",
            (Self::Assistant, code) => return usage(code.saturating_sub(1)),
            (Self::Call, 2) => ".name must be a non-empty string",
            (Self::Call, 3) => ".rawArguments must be a string",
            (Self::Result, 1) => ".source.callId must match its tool-result event",
            (Self::Result, 2) => " must carry exactly one matching tool-result block",
            (Self::Prune, 1) => ".originalSeq must be a positive integer",
            (Self::Prune, 2) => ".originalSeq must reference an earlier entry",
            (Self::Prune, 3) => ".charsBefore must be a non-negative integer",
            (Self::Prune, 4) => ".charsAfter must be a non-negative integer",
            (Self::Prune, 5) => ".charsAfter cannot exceed charsBefore",
            (Self::Summary, 1) => ".estimatedTokensBefore must be a non-negative integer",
            (Self::Summary, 2) => ".estimatedTokensAfter must be a non-negative integer",
            (Self::Summary, 3) => ".estimatedTokensAfter cannot exceed estimatedTokensBefore",
            (Self::Summary, 4) => ".provider must be a non-empty string",
            (Self::Summary, 5) => ".model must be a non-empty string",
            (Self::Summary, code) => return usage(code.saturating_sub(5)),
            (Self::End, 1) => ".thresholdTokens must be a positive integer",
            (Self::End, 2) => ".estimatedNonCompactableTokens must be a non-negative integer",
            (Self::End, 3) => ".backoffReason is invalid",
            (Self::End, 4) => ".cooldownSteps must be a positive integer",
            (Self::End, 5) => ".backoffReason and cooldownSteps must be set together",
            (Self::End, 6) => ".backoffReason requires thresholdTokens",
            _ => return None,
        };
        Some(message.to_owned())
    }
}

fn usage(code: u32) -> Option<String> {
    if code == 1 {
        return Some(".usage must be an object".to_owned());
    }
    let field = COUNTERS.get(usize::try_from(code.checked_sub(2)?).ok()?)?;
    Some(format!(".usage.{field} must be a non-negative integer"))
}

pub(crate) fn call(duplicate: bool, name: f64, raw_text: bool) -> u32 {
    super::event_validation::validate_tool_call(flag(duplicate), name, flag(raw_text))
}

pub(crate) struct Reply {
    pub(crate) source_matches: bool,
    pub(crate) user_role: bool,
    pub(crate) count: f64,
    pub(crate) result_block: bool,
    pub(crate) call_matches: bool,
}

impl Reply {
    pub(crate) fn code(self) -> u32 {
        super::event_validation::validate_tool_result([
            flag(self.source_matches),
            flag(self.user_role),
            self.count,
            flag(self.result_block),
            flag(self.call_matches),
        ])
    }
}

fn flag(value: bool) -> f64 {
    f64::from(u8::from(value))
}

pub(crate) fn duplicate(kind: &str, occupied: bool) -> Option<String> {
    occupied.then(|| format!("duplicate {kind} id '"))
}
