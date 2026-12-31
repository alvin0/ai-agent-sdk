use crate::js_text::is_js_whitespace;
use std::borrow::Cow;

pub(crate) const HIDDEN: &str = "reasoning";
pub(crate) const VISIBLE: &str = "text";
pub(crate) const ASSISTANT: &str = "assistant";

/// Provenance and block projection for a retained draft or an invalid marker.
pub(crate) struct AnswerMessage {
    pub(crate) retained: &'static str,
    pub(crate) block: &'static str,
    pub(crate) phase: &'static str,
    pub(crate) role: &'static str,
    pub(crate) source: &'static str,
    pub(crate) producer: &'static str,
}

pub(crate) fn answer(empty: bool) -> AnswerMessage {
    AnswerMessage {
        retained: HIDDEN,
        block: VISIBLE,
        phase: "final-answer",
        role: ASSISTANT,
        source: "app",
        producer: if empty {
            "deep-mode-invalid-marker"
        } else {
            "deep-mode-kept-answer"
        },
    }
}

pub(crate) fn objective<T, E>(
    user: bool,
    contains: impl FnOnce([&'static str; 3]) -> Result<T, E>,
) -> Result<Option<T>, E> {
    user.then(|| contains(["user", "agent-message", "a2a-message"]))
        .transpose()
}

pub(crate) fn only_text<E>(visible: bool, every_text: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
    Ok(visible && every_text()?)
}

pub(crate) fn replace_history<T, E>(
    assistant: bool,
    cut: bool,
    text: impl FnOnce() -> Result<T, E>,
    mut matches: impl FnMut(&T, HistoryMatch) -> Result<bool, E>,
) -> Result<Option<&'static str>, E> {
    if !assistant {
        return Ok(None);
    }
    let value = text()?;
    let restore = matches(&value, HistoryMatch::Full)? || cut && matches(&value, HistoryMatch::Partial)?;
    Ok(restore.then_some("replace"))
}

pub(crate) enum HistoryMatch {
    Full,
    Partial,
}

const MARKER: &[u8] = super::super::control_names::UNCHANGED_ANSWER_MARKER.as_bytes();

fn marker_prefix(units: &[u16]) -> bool {
    units.len() <= MARKER.len() && units.iter().zip(MARKER).all(|(&unit, &byte)| unit == u16::from(byte))
}

fn marker_start(units: &[u16]) -> Option<usize> {
    units.windows(MARKER.len()).position(marker_prefix)
}

fn trim_start(units: &[u16]) -> &[u16] {
    units
        .split_at(units.iter().take_while(|&&unit| is_js_whitespace(unit)).count())
        .1
}

fn trim(units: &[u16]) -> &[u16] {
    let units = trim_start(units);
    let end = units
        .iter()
        .rposition(|&unit| !is_js_whitespace(unit))
        .map_or(0, |last| last + 1);
    units.split_at(end).0
}

pub fn check(units: &[u16], test: u32) -> bool {
    match test {
        0 => marker_prefix(trim(units)),
        1 => {
            let trimmed = trim(units);
            trimmed.len() == MARKER.len() && marker_prefix(trimmed)
        }
        2 => marker_start(units).is_some(),
        3 => marker_prefix(trim(units)) || trim_start(units).get(..MARKER.len()).is_some_and(marker_prefix),
        4 => {
            let trimmed = trim(units);
            !trimmed.is_empty() && marker_prefix(trimmed)
        }
        5 => trim(units).is_empty(),
        _ => false,
    }
}

fn removed(units: &[u16]) -> Cow<'_, [u16]> {
    let Some(mut start) = marker_start(units) else {
        return Cow::Borrowed(units);
    };
    let mut input = units;
    let mut output = Vec::with_capacity(units.len() - MARKER.len());
    loop {
        let (keep, matching) = input.split_at(start);
        output.extend_from_slice(keep);
        input = matching.split_at(MARKER.len()).1;
        let Some(next) = marker_start(input) else { break };
        start = next;
    }
    output.extend_from_slice(input);
    Cow::Owned(output)
}

fn tail_size(units: &[u16]) -> usize {
    (1..=units.len().min(MARKER.len() - 1))
        .rev()
        .find(|&size| marker_prefix(units.split_at(units.len() - size).1))
        .unwrap_or(0)
}

/// The first word of an edited result counts the units held for the next delta.
/// An empty result means the host can reuse the input as-is.
pub fn project(units: &[u16], mode: u32) -> Vec<u16> {
    let removed = removed(units);
    let output = if mode == 1 { trim(&removed) } else { &removed };
    let tail = if mode == 2 { tail_size(output) } else { 0 };
    if tail == 0 && output.len() == units.len() {
        return Vec::new();
    }
    let mut result = Vec::with_capacity(output.len() + 1);
    result.push(u16::try_from(tail).unwrap_or_default());
    result.extend_from_slice(output);
    result
}

#[cfg(test)]
mod tests {
    use super::{MARKER, check, project};

    #[test]
    fn marker_checks_use_ecmascript_whitespace_and_preserve_surrogates() {
        let marker: Vec<_> = MARKER.iter().copied().map(u16::from).collect();
        let mut text = vec![0xfeff];
        text.extend_from_slice(&marker);
        text.push(0x00a0);
        assert!(check(&text, 1));
        assert_eq!(project(&text, 1), [0]);
        text.push(0x0085);
        assert!(!check(&text, 1));
        assert!(check(&text, 3));
        assert_eq!(project(&text, 1), [0, 0x0085]);

        let mut delta = vec![0xd800, u16::from(b'<')];
        delta.extend_from_slice(&marker);
        delta.push(u16::from(b'<'));
        assert_eq!(project(&delta, 2), [2, 0xd800, 60, 60]);
    }
}
