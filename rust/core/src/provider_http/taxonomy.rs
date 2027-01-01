use regex::Regex;
use std::sync::LazyLock;

// JavaScript's word boundaries are ASCII, while whitespace follows ECMAScript.
const WHITESPACE: &str =
    r"\x09-\x0d\x20\u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";
static QUOTA: LazyLock<Option<Regex>> = LazyLock::new(|| {
    compile(&[
        r"\binsufficient[\s_-]+(?:quota|balance|credits?)\b",
        r"\b(?:quota|usage[\s_-]+limit)[\s_-]+(?:exceeded|exhausted|reached)\b",
        r"\bexceed(?:ed|s)?[\s_-]+(?:(?:your|the)[\s_-]+)?(?:current[\s_-]+)?quota\b",
        r"\b(?:balance|credits?)[\s_-]+(?:exhausted|depleted)\b",
        r"\bout[\s_-]+of[\s_-]+(?:credits?|budget)\b",
    ])
});
static CONTEXT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    compile(&[
        concat!(
            r"(?:^|[^a-z0-9])context[\s_-](?:length|window)",
            r"[\s_-](?:exceed(?:ed|s)?|overflow(?:ed)?|limit[\s_-]exceeded)",
            r"(?:$|[^a-z0-9])",
        ),
        r"\b(?:maximum|max)(?:\s+(?:allowed|supported))?\s+context\s+(?:length|window)\b",
        concat!(
            r"\b(?:request|prompt|input|messages?)",
            r"\s+(?:is\s+|are\s+)?too\s+(?:large|long)",
            r"\s+for\s+(?:(?:this|the)",
            r"\s+)?(?:model(?:'s)?\s+)?context(?:\s+window)?\b",
        ),
        r"\b(?:input|prompt|request)\s+(?:is\s+)?too\s+(?:long|large)\s+for\s+(?:this|the)\s+model\b",
        concat!(
            r"\b(?:input|prompt|request|messages?)\b[^\r\n\u{2028}\u{2029}]{0,40}",
            r"\b(?:exceed(?:s|ed)?|overflows?|is\s+larger\s+than)\b[^\r\n\u{2028}\u{2029}]{0,40}",
            r"\b(?:the\s+)?(?:model(?:'s)?\s+)?context(?:\s+(?:length|window))?\b",
        ),
    ])
});

fn compile(patterns: &[&str]) -> Option<Regex> {
    // Lowercasing ASCII separately avoids Unicode case folds such as Kelvin sign.
    let pattern = patterns
        .join("|")
        .replace(r"\b", r"(?-u:\b)")
        .replace(r"[\s_-]", &format!("[{WHITESPACE}_-]"))
        .replace(r"\s", &format!("[{WHITESPACE}]"));
    Regex::new(&pattern).ok()
}

fn matches(pattern: &Option<Regex>, text: &str) -> bool {
    pattern
        .as_ref()
        .is_some_and(|pattern| pattern.is_match(&text.to_ascii_lowercase()))
}

pub(crate) fn quota(detail: &str) -> bool {
    matches(&QUOTA, detail)
}

pub(crate) fn context(detail: &str) -> bool {
    // ECMAScript's two bounded gaps count UTF-16 units. A supplementary scalar
    // represents two non-word, non-whitespace units and cannot match a keyword.
    if detail.is_ascii() {
        return matches(&CONTEXT, detail);
    }
    let units: String = detail
        .encode_utf16()
        .map(|unit| char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    matches(&CONTEXT, &units)
}
