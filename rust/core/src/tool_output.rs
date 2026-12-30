//! UTF-16 boundaries for a token-budgeted tool output preview.

pub mod evidence;
pub mod json_write;
pub mod reduction;
pub mod schema;
pub mod schema_tree;
pub mod spill;
pub mod write_guard;

/// Offsets into the original UTF-16 input. A host retains ownership of the
/// string and adds its own omission marker between the head and tail slices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ToolTextWindow {
    pub head_end: u32,
    pub tail_start: u32,
}

/// Return a truncation window for a text beyond the SDK token budget.
///
/// The estimate counts UTF-16 code units. Truncation uses code points, including
/// individual unpaired surrogates, to match the JavaScript string iterator.
/// The offsets support inputs up to `u32::MAX` code units.
#[must_use]
pub fn tool_text_window(units: &[u16], max_tokens: f64) -> Option<ToolTextWindow> {
    let length = u32::try_from(units.len()).ok()?;
    if fits(f64::from(crate::tool::result::estimate_tokens(length)), max_tokens) {
        return None;
    }
    if max_tokens.is_nan() {
        // JavaScript coerces NaN to zero at each slice endpoint.
        return Some(ToolTextWindow {
            head_end: 0,
            tail_start: 0,
        });
    }

    let budget = (max_tokens * 4.0).max(1.0);
    let head = (budget * 0.66).floor().max(1.0);
    let tail = (budget - head).max(0.0);
    Some(ToolTextWindow {
        head_end: u32::try_from(walk(units.iter().copied(), head, is_forward_pair).0).ok()?,
        tail_start: u32::try_from(tail_start(units, tail)).ok()?,
    })
}

fn is_high_surrogate(unit: u16) -> bool {
    (0xd800..=0xdbff).contains(&unit)
}

fn is_low_surrogate(unit: u16) -> bool {
    (0xdc00..=0xdfff).contains(&unit)
}

fn is_forward_pair(first: u16, next: u16) -> bool {
    is_high_surrogate(first) && is_low_surrogate(next)
}

fn is_reverse_pair(first: u16, next: u16) -> bool {
    is_forward_pair(next, first)
}

fn walk(sequence: impl Iterator<Item = u16>, limit: f64, paired: impl Fn(u16, u16) -> bool) -> (usize, f64) {
    let mut points = 0.0;
    let mut consumed = 0;
    let mut units = sequence.peekable();
    while points < limit {
        let Some(unit) = units.next() else { break };
        consumed += 1;
        points += 1.0;
        if units.peek().is_some_and(|next| paired(unit, *next)) {
            units.next();
            consumed += 1;
        }
    }
    (consumed, points)
}

fn tail_start(units: &[u16], tail: f64) -> usize {
    let reversed = units.iter().copied().rev();
    if tail.fract() == 0.0 {
        let (consumed, count) = walk(reversed, tail, is_reverse_pair);
        if count == tail {
            return units.len() - consumed;
        }
        // A short text with a fractional budget can ask for more tail points
        // than exist. JavaScript then interprets a negative slice start.
        return relative_tail_start(units, count, tail);
    }

    let (_, count) = walk(reversed, f64::INFINITY, is_reverse_pair);
    relative_tail_start(units, count, tail)
}

fn relative_tail_start(units: &[u16], count: f64, tail: f64) -> usize {
    let start = (count - tail).trunc();
    let offset = if start < 0.0 {
        (count + start).max(0.0)
    } else {
        start.min(count)
    };
    walk(units.iter().copied(), offset, is_forward_pair).0
}

/// Count code points, treating an isolated surrogate as its own point.
pub fn spill_characters(units: &[u16]) -> u32 {
    u32::try_from(char::decode_utf16(units.iter().copied()).count()).unwrap_or(u32::MAX)
}

// Preserve NaN through the two comparisons. JavaScript normalizes it at the slice endpoints.
fn spill_bounds<T: PartialOrd + From<u8>>(length: T, offset: T, limit: T) -> (T, T) {
    let offset = if offset < T::from(0) {
        T::from(0)
    } else if offset > length {
        length
    } else {
        offset
    };
    let limit = if limit < T::from(1) { T::from(1) } else { limit };
    (offset, limit)
}

/// Translate the JavaScript slice coercions into UTF-16 positions.
pub fn spill_window(units: &[u16], characters: u32, offset: f64, limit: f64) -> [f64; 3] {
    let (offset, limit) = spill_bounds(f64::from(characters), offset, limit);
    let start_points = offset.max(0.0).trunc();
    let end_points = (offset + limit).trunc();
    let (start, _) = walk(units.iter().copied(), start_points, is_forward_pair);
    let remaining = units.get(start..).unwrap_or_default();
    let (length, _) = walk(
        remaining.iter().copied(),
        (end_points - start_points).max(0.0),
        is_forward_pair,
    );
    [
        f64::from(u32::try_from(start).unwrap_or(u32::MAX)),
        f64::from(u32::try_from(start + length).unwrap_or(u32::MAX)),
        offset,
    ]
}

pub(crate) fn fits(tokens: f64, max_tokens: f64) -> bool {
    tokens <= max_tokens
}

#[cfg(test)]
mod tests {
    use super::{ToolTextWindow, tool_text_window};

    #[test]
    fn preserves_paired_and_unpaired_utf16_code_units() {
        let units = [0xd800, 0xd83e, 0xddea, 0xdc00];
        assert_eq!(
            tool_text_window(&units, 0.5),
            Some(ToolTextWindow {
                head_end: 1,
                tail_start: 3
            })
        );
        let units = [0xd83e, 0xddea, 0x61, 0xd83e, 0xddea];
        assert_eq!(
            tool_text_window(&units, 0.5),
            Some(ToolTextWindow {
                head_end: 2,
                tail_start: 3
            })
        );
    }

    #[test]
    fn preserves_relative_start_and_fractional_rounding() {
        assert_eq!(
            tool_text_window(&[0x61, 0x62], 0.75),
            Some(ToolTextWindow {
                head_end: 1,
                tail_start: 0
            })
        );
        assert_eq!(
            tool_text_window(&[0x61, 0x62], 0.250_000_000_000_000_06),
            Some(ToolTextWindow {
                head_end: 1,
                tail_start: 1
            })
        );
        assert_eq!(
            tool_text_window(&[0x61, 0x62, 0x63], 0.250_000_000_000_000_06),
            Some(ToolTextWindow {
                head_end: 1,
                tail_start: 3
            })
        );
    }

    #[test]
    fn accepts_unlimited_budget_and_preserves_non_finite_coercion() {
        let units = [0x61, 0x62, 0x63, 0x64];
        assert_eq!(tool_text_window(&units, f64::INFINITY), None);
        assert_eq!(
            tool_text_window(&units, f64::NEG_INFINITY),
            Some(ToolTextWindow {
                head_end: 1,
                tail_start: 4
            })
        );
        assert_eq!(
            tool_text_window(&units, f64::NAN),
            Some(ToolTextWindow {
                head_end: 0,
                tail_start: 0
            })
        );
    }
}
