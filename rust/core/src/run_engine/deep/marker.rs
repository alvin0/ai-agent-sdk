//! Keep a single possible marker suffix across sequential text blocks.
use crate::{
    agent_mode::answer::marker, agent_mode::control_names::UNCHANGED_ANSWER_MARKER as MARKER, model::ContentBlock,
    provider_http::policy::js_trim,
};
use serde_json::Value;

#[derive(Default)]
pub(in crate::run_engine) struct StreamMarker {
    tail: String,
    emitted_text: bool,
    trim_leading: bool,
    /// Nobody reads the marker as a control, so the text keeps it.
    pub(in crate::run_engine) literal: bool,
}

impl StreamMarker {
    pub(in crate::run_engine) fn push(&mut self, mut text: String) -> String {
        if self.literal {
            return text;
        }
        if !self.tail.is_empty() {
            let mut prior = std::mem::take(&mut self.tail);
            prior.push_str(&text);
            text = prior;
        }
        if text.contains(MARKER) {
            self.trim_leading |= !self.emitted_text;
            text = text.replace(MARKER, "");
        }
        if self.trim_leading {
            let first = text.trim_start_matches(js_whitespace).len();
            let _ = text.drain(..text.len() - first);
        }
        let held = (1..MARKER.len())
            .rev()
            .find(|&size| MARKER.get(..size).is_some_and(|prefix| text.ends_with(prefix)));
        if let Some(held) = held {
            self.tail = text.split_off(text.len() - held);
        }
        if !text.is_empty() {
            self.trim_leading = false;
            self.emitted_text = true;
        }
        text
    }

    pub(in crate::run_engine) fn finish(&mut self) -> String {
        std::mem::take(&mut self.tail)
    }
}

pub(in crate::run_engine) fn exact(blocks: &[ContentBlock]) -> bool {
    match_marker(blocks, false)
}

pub(in crate::run_engine) fn prefix(blocks: &[ContentBlock]) -> bool {
    match_marker(blocks, true)
}

fn match_marker(blocks: &[ContentBlock], cut: bool) -> bool {
    let visible = blocks.iter().filter(|block| block.kind != marker::HIDDEN);
    let all = marker::only_text(visible.clone().next().is_some(), || {
        Ok::<_, std::convert::Infallible>(visible.clone().all(|block| block.kind == marker::VISIBLE))
    });
    if !matches!(all, Ok(true)) {
        return false;
    }
    let mut pieces = visible.filter_map(|block| block.fields.get("text").and_then(Value::as_str));
    let Some(first) = pieces.find(|part| !js_trim(part).is_empty()) else {
        return false;
    };
    if !js_trim(first).starts_with('<') {
        return false;
    }
    let text = std::iter::once(first).chain(pieces).collect::<String>();
    // At this stage a complete marker must occupy the entire visible answer.
    // History restoration can also recognize it in an already assembled message.
    let Ok(replacement) = marker::replace_history(
        true,
        cut,
        || Ok::<_, std::convert::Infallible>(js_trim(&text)),
        |text, kind| {
            Ok(match kind {
                marker::HistoryMatch::Full => *text == MARKER,
                marker::HistoryMatch::Partial => !text.is_empty() && MARKER.starts_with(*text),
            })
        },
    );
    replacement.is_some()
}

fn js_whitespace(ch: char) -> bool {
    u16::try_from(u32::from(ch)).is_ok_and(crate::js_text::is_js_whitespace)
}

fn text_blocks(blocks: &mut [ContentBlock]) -> impl DoubleEndedIterator<Item = &mut String> {
    blocks
        .iter_mut()
        .filter(|block| block.kind == "text")
        .filter_map(|block| match block.fields.get_mut("text") {
            Some(Value::String(text)) => Some(text),
            _ => None,
        })
}

/// Where a reply had the marker that was taken out of it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::run_engine) enum Stripped {
    #[default]
    Nothing,
    /// The reply says only the text behind the marker.
    Leading,
    Inside,
}

pub(in crate::run_engine) fn strip(blocks: &mut [ContentBlock]) -> Stripped {
    let texts = blocks
        .iter()
        .filter(|block| block.kind == "text")
        .filter_map(|block| block.fields.get("text").and_then(Value::as_str));
    if !texts.clone().any(|text| text.contains('<')) {
        return Stripped::Nothing;
    }
    let text = texts.collect::<String>();
    let leading = js_trim(&text).starts_with(MARKER)
        && blocks
            .iter()
            .all(|block| matches!(block.kind.as_str(), "text" | "reasoning"));
    let mut matches = text
        .match_indices(MARKER)
        .map(|(start, _)| start..start + MARKER.len())
        .peekable();
    if matches.peek().is_none() {
        return Stripped::Nothing;
    }
    let mut start = 0;
    for text in text_blocks(blocks) {
        let end = start + text.len();
        let mut removed = 0;
        while let Some(marker) = matches.peek().filter(|marker| marker.start < end) {
            let left = marker.start.saturating_sub(start) - removed;
            let right = marker.end.min(end) - start - removed;
            let _ = text.drain(left..right);
            removed += right - left;
            if marker.end > end {
                break;
            }
            matches.next();
        }
        start = end;
    }
    if !leading {
        return Stripped::Inside;
    }
    trim(blocks);
    Stripped::Leading
}

fn trim(blocks: &mut [ContentBlock]) {
    for text in text_blocks(blocks) {
        let start = text.len() - text.trim_start_matches(js_whitespace).len();
        let _ = text.drain(..start);
        if !text.is_empty() {
            break;
        }
    }
    for text in text_blocks(blocks).rev() {
        text.truncate(text.trim_end_matches(js_whitespace).len());
        if !text.is_empty() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MARKER, StreamMarker};

    #[test]
    fn all_chunk_and_block_splits_strip_only_the_marker() -> Result<(), &'static str> {
        for split in 0..=MARKER.len() {
            let mut filter = StreamMarker::default();
            let (prefix, suffix) = MARKER.split_at_checked(split).ok_or("marker split")?;
            let first = filter.push(format!("first 🧪{prefix}"));
            let second = filter.push(format!("{suffix}second"));
            assert_eq!(
                [first, second, filter.finish()].concat(),
                "first 🧪second",
                "split {split}"
            );
        }
        Ok(())
    }
}
