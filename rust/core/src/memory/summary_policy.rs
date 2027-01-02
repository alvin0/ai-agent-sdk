//! Shared routing, replay and terminal checks for a checkpoint.
pub(crate) const TOOL_CHOICE: &str = "none";
pub(crate) const PRODUCER: &str = "agent-compaction";

pub(crate) fn handoff<T>(base: T, custom: Option<T>, text: impl Fn(&str) -> T) -> Vec<T> {
    match custom {
        Some(extra) => vec![base, text("\n\n"), extra],
        None => vec![base],
    }
}

pub(crate) fn target<T>(summary: Option<T>, main: impl FnOnce() -> T) -> T {
    summary.unwrap_or_else(main)
}

pub(crate) enum Ending {
    Failed,
    Rejected(&'static str),
    Answer,
}

pub(crate) fn ending(kind: &str) -> Ending {
    match kind {
        "aborted" | "error" => Ending::Failed,
        "max-tokens" => Ending::Rejected("compaction summary was truncated at maxSummaryTokens"),
        "tool-calls" => Ending::Rejected("compaction summarizer attempted a tool call"),
        _ => Ending::Answer,
    }
}

pub(crate) fn contributes(kind: &str) -> bool {
    kind == "text"
}

pub(crate) fn summary<'a>(parts: impl Iterator<Item = &'a str>) -> Result<String, &'static str> {
    let text = parts.collect::<Vec<_>>().join("\n");
    let summary =
        text.trim_matches(|ch: char| u16::try_from(u32::from(ch)).is_ok_and(crate::js_text::is_js_whitespace));
    if summary.is_empty() {
        return Err("compaction summarizer produced no text");
    }
    Ok(summary.to_owned())
}

pub(crate) fn maximum<T>(requested: T, output: Option<T>, context: Option<T>) -> T
where
    T: Copy + PartialOrd + From<u8> + std::ops::Sub<Output = T>,
{
    let one = T::from(1);
    let available = context.map(|n| if n > one { n - one } else { one });
    [output, available]
        .into_iter()
        .flatten()
        .fold(requested, |n, cap| if n > cap { cap } else { n })
}
