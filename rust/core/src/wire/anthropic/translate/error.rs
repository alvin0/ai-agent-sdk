use crate::model::{ModelErrorCode, WireError};
use crate::wire::codec::{js_string, string};
use regex::{RegexSet, RegexSetBuilder};
use serde_json::Value;
use std::sync::LazyLock;

static QUOTA: LazyLock<Result<RegexSet, regex::Error>> = LazyLock::new(|| {
    patterns(&[
        r"\binsufficient[\s_-]+(?:quota|balance|credits?)\b",
        r"\b(?:quota|usage[\s_-]+limit)[\s_-]+(?:exceeded|exhausted|reached)\b",
        r"\bexceed(?:ed|s)?[\s_-]+(?:(?:your|the)[\s_-]+)?(?:current[\s_-]+)?quota\b",
        r"\b(?:balance|credits?)[\s_-]+(?:exhausted|depleted)\b",
        r"\bout[\s_-]+of[\s_-]+(?:credits?|budget)\b",
    ])
});

static CONTEXT: LazyLock<Result<RegexSet, regex::Error>> = LazyLock::new(|| {
    patterns(&[
        concat!(
            r"(?:^|[^a-z0-9])context[\s_-](?:length|window)[\s_-]",
            r"(?:exceed(?:ed|s)?|overflow(?:ed)?|limit[\s_-]exceeded)(?:$|[^a-z0-9])",
        ),
        r"\b(?:maximum|max)(?:\s+(?:allowed|supported))?\s+context\s+(?:length|window)\b",
        concat!(
            r"\b(?:request|prompt|input|messages?)\s+(?:is\s+|are\s+)?",
            r"too\s+(?:large|long)\s+for\s+(?:(?:this|the)\s+)?(?:model(?:'s)?\s+)?context(?:\s+window)?\b",
        ),
        r"\b(?:input|prompt|request)\s+(?:is\s+)?too\s+(?:long|large)\s+for\s+(?:this|the)\s+model\b",
        concat!(
            r"\b(?:input|prompt|request|messages?)\b.{0,40}",
            r"\b(?:exceed(?:s|ed)?|overflows?|is\s+larger\s+than)\b.{0,40}",
            r"\b(?:the\s+)?(?:model(?:'s)?\s+)?context(?:\s+(?:length|window))?\b",
        ),
    ])
});

fn patterns(patterns: &[&str]) -> Result<RegexSet, regex::Error> {
    // Match JavaScript's ASCII word boundaries and its Unicode whitespace.
    RegexSetBuilder::new(patterns.iter().map(|pattern| {
        pattern
            .replace(r"\b", r"(?-u:\b)")
            .replace(
                r"\s",
                r"[\x09-\x0d\x20\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000\ufeff]",
            )
            .replace(".{0,40}", r"[^\r\n\u2028\u2029]{0,40}")
    }))
    .build()
}

pub(super) fn stream_error(event: &Value, display_name: &str) -> WireError {
    let error = event.get("error").unwrap_or(&Value::Null);
    let kind = string(error, "type");
    let detail = ["type", "message"]
        .into_iter()
        .filter_map(|key| error.get(key))
        .map(|value| {
            if value.is_null() {
                String::new()
            } else {
                js_string(value)
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let message = error
        .get("message")
        .filter(|value| !value.is_null())
        .map_or_else(|| format!("{display_name} reported a stream error"), js_string);
    WireError::new(classify(kind, &detail.to_ascii_lowercase()), message)
}

fn classify(kind: Option<&str>, detail: &str) -> ModelErrorCode {
    match kind {
        Some("overloaded_error") => ModelErrorCode::Server,
        Some("authentication_error" | "permission_error") => ModelErrorCode::Auth,
        _ if QUOTA.as_ref().is_ok_and(|patterns| patterns.is_match(detail)) => ModelErrorCode::Quota,
        Some("rate_limit_error") => ModelErrorCode::RateLimit,
        Some("api_error") => ModelErrorCode::Server,
        _ if CONTEXT.as_ref().is_ok_and(|patterns| patterns.is_match(detail)) => ModelErrorCode::ContextWindowExceeded,
        _ => ModelErrorCode::InvalidRequest,
    }
}
