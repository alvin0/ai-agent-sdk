use std::fmt;

pub mod limiter;
pub mod request;
pub mod result;
pub mod usage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidEmbeddingBatchLimits;

impl fmt::Display for InvalidEmbeddingBatchLimits {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("embedding batch limits must be finite positive integers")
    }
}

impl std::error::Error for InvalidEmbeddingBatchLimits {}

#[derive(Debug, Default)]
struct Batch {
    items: f64,
    tokens: f64,
    bytes: f64,
}

impl Batch {
    fn push(&mut self, tokens: f64, bytes: f64) {
        self.items += 1.0;
        self.tokens += tokens;
        self.bytes += bytes;
    }
}

/// Partitions measured embedding items without owning inputs or inspecting their text.
#[derive(Debug)]
pub struct EmbeddingBatchPlanner {
    limits: Batch,
    current: Batch,
    closed: Batch,
}

impl EmbeddingBatchPlanner {
    pub fn new(max_items: f64, max_tokens: f64, max_bytes: f64) -> Result<Self, InvalidEmbeddingBatchLimits> {
        if ![max_items, max_tokens, max_bytes].into_iter().all(usable_limit) {
            return Err(InvalidEmbeddingBatchLimits);
        }
        Ok(Self {
            limits: Batch {
                items: max_items,
                tokens: max_tokens,
                bytes: max_bytes,
            },
            current: Batch::default(),
            closed: Batch::default(),
        })
    }

    /// Offers exactly one measured item. A boundary closes the prior batch and
    /// stores the offered item as the first member of the next batch.
    pub fn offer(&mut self, tokens: f64, bytes: f64) -> bool {
        let closes = self.current.items > 0.0
            && (self.current.items + 1.0 > self.limits.items
                || self.current.tokens + tokens > self.limits.tokens
                || self.current.bytes + bytes > self.limits.bytes);
        if closes {
            self.closed = std::mem::take(&mut self.current);
        }
        self.current.push(tokens, bytes);
        closes
    }

    /// Gives `[tokens, bytes]` for the open batch or most recently closed batch.
    pub fn totals(&self, closed: bool) -> [f64; 2] {
        let batch = if closed { &self.closed } else { &self.current };
        [batch.tokens, batch.bytes]
    }
}

fn usable_limit(value: f64) -> bool {
    value.is_finite() && value > 0.0 && value.fract() == 0.0
}

#[cfg(test)]
mod tests {
    use super::{EmbeddingBatchPlanner, InvalidEmbeddingBatchLimits};

    #[test]
    fn emits_an_oversize_singleton_and_keeps_the_lookahead() -> Result<(), InvalidEmbeddingBatchLimits> {
        let mut planner = EmbeddingBatchPlanner::new(2.0, 15.0, 40.0)?;
        assert!(!planner.offer(16.0, 41.0));
        assert!(planner.offer(4.0, 5.0));
        assert_eq!(planner.totals(true), [16.0, 41.0]);
        assert!(!planner.offer(1.0, 7.0));
        assert!(planner.offer(3.0, 8.0));
        assert_eq!(planner.totals(true), [5.0, 12.0]);
        assert_eq!(planner.totals(false), [3.0, 8.0]);
        Ok(())
    }

    #[test]
    fn preserves_nonfinite_estimator_comparison_and_accumulation() -> Result<(), InvalidEmbeddingBatchLimits> {
        let mut planner = EmbeddingBatchPlanner::new(2.0, 10.0, 40.0)?;
        assert!(!planner.offer(f64::NAN, 20.0));
        assert!(!planner.offer(f64::INFINITY, 20.0));
        assert!(planner.offer(-2.5, 4.0));
        let [tokens, bytes] = planner.totals(true);
        assert!(tokens.is_nan());
        assert_eq!(bytes, 40.0);
        assert_eq!(planner.totals(false), [-2.5, 4.0]);
        Ok(())
    }
}
