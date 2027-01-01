//! Select and fit detached task memory rows without interpreting host strings.

use std::fmt;

pub const MEMORY_RENDER_PREAMBLE: &str = concat!(
    "<task-memory>\n",
    "Retained context is background from earlier work. ",
    "Newer user messages supersede conflicting objectives or constraints below. ",
    "Follow the latest request and its output format.",
);
pub const MEMORY_RENDER_CLOSING: &str = "</task-memory>";

#[derive(Debug, PartialEq, Eq)]
pub struct InvalidMemoryRender;

impl fmt::Display for InvalidMemoryRender {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid memory render metadata")
    }
}

impl std::error::Error for InvalidMemoryRender {}

struct Row {
    index: u32,
    prefix: f64,
}

/// Layout of detached pinned-memory rows, keeping host locale order within a priority.
pub struct MemoryRenderRows {
    groups: [Vec<Row>; 6],
    remaining: f64,
}

impl MemoryRenderRows {
    /// One render input. The prefix includes "- ", " [", "]: " and the two labels.
    pub(crate) fn row(kind: Option<&str>, kind_width: f64, id_width: f64) -> [f64; 2] {
        let index = match kind {
            Some("objective") => 0.0,
            Some("constraint") => 1.0,
            Some("decision") => 2.0,
            Some("fact") => 3.0,
            Some("progress") => 4.0,
            Some("next-step") => 5.0,
            _ => f64::NAN,
        };
        [index, 7.0 + kind_width + id_width]
    }

    /// Input pairs carry a row's kind and its prefix length in JavaScript UTF-16 units.
    pub fn from_layout(remaining: f64, rows: &[f64]) -> Result<Self, InvalidMemoryRender> {
        let (rows, remainder) = rows.as_chunks::<2>();
        if !remaining.is_finite() || remaining.fract() != 0.0 || !remainder.is_empty() {
            return Err(InvalidMemoryRender);
        }
        let mut groups: [Vec<Row>; 6] = std::array::from_fn(|_| Vec::new());
        for (index, &[kind, prefix]) in rows.iter().enumerate() {
            let priority = priority(kind).ok_or(InvalidMemoryRender)?;
            if !is_length(prefix) {
                return Err(InvalidMemoryRender);
            }
            let index = u32::try_from(index).map_err(|_| InvalidMemoryRender)?;
            groups
                .get_mut(priority)
                .ok_or(InvalidMemoryRender)?
                .push(Row { index, prefix });
        }
        Ok(Self { groups, remaining })
    }

    /// Ask the host to escape only admitted content. The output frames are
    /// [input index, head units, tail units, window kind].
    pub fn fit<E>(self, mut escaped_length: impl FnMut(u32) -> Result<u32, E>) -> Result<Vec<f64>, E> {
        let mut remaining = self.remaining;
        let mut output = Vec::new();
        for row in self.groups.into_iter().flatten() {
            if remaining <= 0.0 {
                break;
            }
            let budget = (remaining - row.prefix - 1.0).max(0.0);
            let length = f64::from(escaped_length(row.index)?);
            let (head, tail, kind) = content_window(length, budget);
            output.extend([f64::from(row.index), head, tail, kind]);
            remaining -= row.prefix + length.min(budget) + 1.0;
        }
        Ok(output)
    }
}

fn priority(kind: f64) -> Option<usize> {
    // Input kinds: objective, constraint, decision, fact, progress, next-step.
    match kind {
        0.0 => Some(0),
        1.0 => Some(1),
        2.0 => Some(2),
        3.0 => Some(5),
        4.0 => Some(4),
        5.0 => Some(3),
        _ => None,
    }
}

fn is_length(value: f64) -> bool {
    (0.0..=9_007_199_254_740_991.0).contains(&value) && value.fract() == 0.0
}

fn content_window(length: f64, budget: f64) -> (f64, f64, f64) {
    if length <= budget {
        (length, 0.0, 0.0)
    } else if budget <= 1.0 {
        (budget, 0.0, 1.0)
    } else {
        let half = (budget - 1.0) / 2.0;
        (half.ceil(), half.floor(), 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{InvalidMemoryRender, MemoryRenderRows};
    use std::convert::Infallible;

    #[test]
    fn keeps_stable_order_and_requests_only_the_content_it_will_render() -> Result<(), InvalidMemoryRender> {
        let layout = [3.0, 2.0, 0.0, 3.0, 0.0, 2.0, 5.0, 2.0];
        let mut requested = Vec::new();
        let plan = MemoryRenderRows::from_layout(15.0, &layout)?.fit(|index| {
            requested.push(index);
            Ok::<_, Infallible>(if index == 1 { 2 } else { 8 })
        });
        assert_eq!(plan, Ok(vec![1.0, 2.0, 0.0, 0.0, 2.0, 3.0, 2.0, 2.0]));
        assert_eq!(requested, [1, 2]);
        assert_eq!(
            MemoryRenderRows::from_layout(0.0, &layout)?.fit(|_| Err("unused")),
            Ok(Vec::new())
        );
        assert_eq!(
            MemoryRenderRows::from_layout(15.0, &layout)?.fit(|_| Err("original")),
            Err("original")
        );
        assert!(MemoryRenderRows::from_layout(3.5, &layout).is_err());
        Ok(())
    }
}
