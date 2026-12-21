//! JSON argument grammar and trim boundaries in UTF-16.

use crate::tool_output::json_write::{scan, scan_tokens};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Arguments {
    Empty,
    Json { start: usize, end: usize },
    Malformed { start: usize, end: usize },
}

pub(super) fn is_whitespace(character: char) -> bool {
    u16::try_from(u32::from(character)).is_ok_and(whitespace)
}

fn whitespace(unit: u16) -> bool {
    matches!(
        unit,
        0x09..=0x0d | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f
            | 0x3000 | 0xfeff
    )
}

/// Inspect JSON before the host materializes objects and JavaScript numbers.
pub fn inspect(input: &[u16]) -> Arguments {
    let Some((start, end)) = bounds(input) else {
        return Arguments::Empty;
    };
    match input.get(start..end).and_then(|units| scan(units).ok()) {
        Some(_) => Arguments::Json { start, end },
        None => Arguments::Malformed { start, end },
    }
}

fn bounds(input: &[u16]) -> Option<(usize, usize)> {
    let start = input.iter().position(|&unit| !whitespace(unit))?;
    let end = input.iter().rposition(|&unit| !whitespace(unit))? + 1;
    Some((start, end))
}

/// Prefix the token records with the disposition and trimmed bounds.
pub fn plan(input: &[u16]) -> Vec<u32> {
    let Some((start, end)) = bounds(input) else {
        return vec![0, 0, 0];
    };
    let mut plan = vec![1, offset(start), offset(end)];
    let Some(units) = input.get(start..end) else {
        return plan;
    };
    if scan_tokens(units, |token, from, to| {
        plan.extend([token as u32, offset(start + from), offset(start + to)]);
    })
    .is_err()
    {
        return vec![2, offset(start), offset(end)];
    }
    plan
}

pub fn offset(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}
