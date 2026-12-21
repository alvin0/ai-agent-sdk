//! Projections over block kinds. Hosts supply the kinds in first-seen order.

use super::block_codes::{ALL_COMMENTARY, INCLUDE_BOUNDARY, INTERRUPTED, TRUNCATED};
use std::fmt;

const TEXT: u8 = 1;
const REASONING: u8 = 2;
const TOOL_CALL: u8 = 3;
const NATIVE_TOOL_CALL: u8 = 4;

/// A view over the same stream, used for full, visible, or interrupted output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BlockProjection {
    Truncated,
    CanonicalText,
    Interrupted,
    RoundTextPhases,
    PreferredText,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnknownBlockProjection(f64);

impl fmt::Display for UnknownBlockProjection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "unknown stream block projection {}", self.0)
    }
}

impl std::error::Error for UnknownBlockProjection {}

impl TryFrom<f64> for BlockProjection {
    type Error = UnknownBlockProjection;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        match value {
            n if n == f64::from(TRUNCATED) => Ok(Self::Truncated),
            1.0 => Ok(Self::CanonicalText),
            n if n == f64::from(INTERRUPTED) => Ok(Self::Interrupted),
            3.0 => Ok(Self::RoundTextPhases),
            4.0 => Ok(Self::PreferredText),
            value => Err(UnknownBlockProjection(value)),
        }
    }
}

#[cfg(feature = "js-glue")]
pub(crate) fn kind_code(kind: &str) -> u8 {
    match kind {
        "text" => TEXT,
        "reasoning" => REASONING,
        "tool-call" => TOOL_CALL,
        "native-tool-call" => NATIVE_TOOL_CALL,
        _ => 0,
    }
}

/// Plan the output using one flag per original block.
/// Kind codes 1 through 4 represent text, reasoning, tool calls and native
/// tool calls. Other values represent blocks with no special projection rule.
/// A zero flag omits the block. A one keeps it. A three keeps it and marks
/// canonical text as preceding the last native call.
///
/// Round phase inputs begin with policy bits (all commentary; inclusive
/// boundary), followed by positions with an optional native-call marker.
/// Preferred-text inputs are the observed explicit-answer flags for text
/// blocks only. An empty output asks the host to reread for implicit text.
#[must_use]
pub fn project_stream_blocks(kinds: &[u8], projection: BlockProjection) -> Vec<u8> {
    match projection {
        BlockProjection::Truncated => kinds.iter().map(|kind| u8::from(*kind != TOOL_CALL)).collect(),
        BlockProjection::CanonicalText => canonical_text(kinds),
        BlockProjection::Interrupted => kinds
            .iter()
            .map(|kind| u8::from(matches!(*kind, TEXT | REASONING)))
            .collect(),
        BlockProjection::RoundTextPhases => round_text_phases(kinds),
        BlockProjection::PreferredText => preferred_text(kinds),
    }
}

fn round_text_phases(words: &[u8]) -> Vec<u8> {
    let Some((&policy, candidates)) = words.split_first() else {
        return Vec::new();
    };
    if policy & ALL_COMMENTARY != 0 {
        return vec![3; candidates.len()];
    }
    let boundary = candidates.iter().rposition(|kind| *kind == NATIVE_TOOL_CALL);
    let end = commentary_end(candidates.len(), boundary.map_or(0, |position| position + 1), policy);
    let mut phases = vec![1; candidates.len()];
    if let Some(prefix) = phases.get_mut(..end) {
        prefix.fill(3);
    }
    phases
}

/// Return the exclusive end of commentary given a one-based boundary, or
/// zero when there is no boundary. Every position before the end is marked.
#[must_use]
pub fn commentary_end(length: usize, boundary: usize, policy: u8) -> usize {
    if policy & ALL_COMMENTARY != 0 {
        return length;
    }
    let excluded = usize::from(policy & INCLUDE_BOUNDARY == 0);
    boundary.saturating_sub(excluded).min(length)
}

fn preferred_text(text: &[u8]) -> Vec<u8> {
    if text.contains(&TEXT) {
        return text.iter().map(|label| u8::from(*label == TEXT)).collect();
    }
    // No explicit answer. The host rereads phases before choosing implicit text.
    Vec::new()
}

fn canonical_text(kinds: &[u8]) -> Vec<u8> {
    let last_native = kinds.iter().rposition(|kind| *kind == NATIVE_TOOL_CALL);
    kinds
        .iter()
        .enumerate()
        .map(|(position, kind)| match *kind {
            TEXT if last_native.is_some_and(|last| position < last) => 3,
            TEXT => 1,
            _ => 0,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{BlockProjection, project_stream_blocks};

    #[test]
    fn projections_keep_original_positions() {
        let kinds = [1, 4, 2, 1, 3, 4, 1, 0];
        assert_eq!(
            project_stream_blocks(&kinds, BlockProjection::CanonicalText),
            [3, 0, 0, 3, 0, 0, 1, 0]
        );
        assert_eq!(
            project_stream_blocks(&kinds, BlockProjection::Truncated),
            [1, 1, 1, 1, 0, 1, 1, 1]
        );
        assert_eq!(
            project_stream_blocks(&kinds, BlockProjection::Interrupted),
            [1, 0, 1, 1, 0, 0, 1, 0]
        );
    }

    #[test]
    fn round_phase_masks_include_or_exclude_the_boundary_as_requested() {
        assert_eq!(
            project_stream_blocks(&[0, 0, 4, 0], BlockProjection::RoundTextPhases),
            [3, 1, 1]
        );
        assert_eq!(
            project_stream_blocks(&[2, 0, 4, 0], BlockProjection::RoundTextPhases),
            [3, 3, 1]
        );
        assert_eq!(
            project_stream_blocks(&[1, 0, 0], BlockProjection::RoundTextPhases),
            [3, 3]
        );
    }

    #[test]
    fn preferred_text_does_not_select_implicit_text_before_host_rereads() {
        assert_eq!(
            project_stream_blocks(&[0, 1, 0, 1], BlockProjection::PreferredText),
            [0, 1, 0, 1]
        );
        assert!(project_stream_blocks(&[0, 0], BlockProjection::PreferredText).is_empty());
    }

    #[test]
    fn canonical_text_with_no_native_call_is_unmarked() {
        assert_eq!(project_stream_blocks(&[1, 3], BlockProjection::CanonicalText), [1, 0]);
        assert!(project_stream_blocks(&[], BlockProjection::Interrupted).is_empty());
    }
}
