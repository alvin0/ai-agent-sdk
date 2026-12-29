use std::fmt;

pub mod activation;
pub mod cache;
pub mod defaults;
pub mod engine;
pub mod errors;
pub mod iterator;
pub mod limiter;
pub mod manager;
pub mod preflight;
pub mod profile;
pub mod request;
pub mod result;
mod text_packet;
pub mod usage;
pub mod validation;

pub(crate) fn default_token_estimate(bytes: f64) -> f64 {
    (bytes / 4.0).ceil()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidEmbeddingBatchLimits;

impl fmt::Display for InvalidEmbeddingBatchLimits {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("embedding batch limits must be finite positive integers")
    }
}

impl std::error::Error for InvalidEmbeddingBatchLimits {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidEmbeddingBatchCredit;

impl fmt::Display for InvalidEmbeddingBatchCredit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid embedding batch credit")
    }
}

impl std::error::Error for InvalidEmbeddingBatchCredit {}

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

    /// Store a host's exact integral measurements, then handle one lookahead.
    /// The result contains the close flag, closed token/byte totals, and the next credit.
    pub fn offer_with_credit(
        &mut self,
        credit: [f64; 3],
        next_tokens: f64,
        next_bytes: f64,
    ) -> Result<[f64; 6], InvalidEmbeddingBatchCredit> {
        self.settle_credit(credit)?;
        let closes = self.offer(next_tokens, next_bytes);
        let [items, tokens, bytes] = self.credit();
        Ok([
            f64::from(u8::from(closes)),
            self.closed.tokens,
            self.closed.bytes,
            items,
            tokens,
            bytes,
        ])
    }

    pub fn finish_credit(&mut self, credit: [f64; 3]) -> Result<[f64; 2], InvalidEmbeddingBatchCredit> {
        self.settle_credit(credit)?;
        Ok(self.totals(false))
    }

    fn credit(&self) -> [f64; 3] {
        let eligible = [
            (self.limits.items, self.current.items),
            (self.limits.tokens, self.current.tokens),
            (self.limits.bytes, self.current.bytes),
        ];
        if eligible
            .into_iter()
            .any(|(limit, consumed)| !safe_unsigned(limit) || !safe_unsigned(consumed) || consumed > limit)
        {
            return [0.0, 0.0, 0.0];
        }
        eligible.map(|(limit, consumed)| limit - consumed)
    }

    fn settle_credit(&mut self, [items, tokens, bytes]: [f64; 3]) -> Result<(), InvalidEmbeddingBatchCredit> {
        if items == 0.0 && tokens == 0.0 && bytes == 0.0 {
            return Ok(());
        }
        let [item_credit, token_credit, byte_credit] = self.credit();
        if items < 1.0
            || ![(items, item_credit), (tokens, token_credit), (bytes, byte_credit)]
                .into_iter()
                .all(|(value, capacity)| safe_unsigned(value) && value <= capacity)
        {
            return Err(InvalidEmbeddingBatchCredit);
        }
        self.current.items += items;
        self.current.tokens += tokens;
        self.current.bytes += bytes;
        Ok(())
    }

    /// Gives `[tokens, bytes]` for the open batch or most recently closed batch.
    pub fn totals(&self, closed: bool) -> [f64; 2] {
        let batch = if closed { &self.closed } else { &self.current };
        [batch.tokens, batch.bytes]
    }
}

fn safe_unsigned(value: f64) -> bool {
    value >= 0.0 && crate::accounting::is_safe_integer(value)
}

pub fn usable_limit(value: f64) -> bool {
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
    fn commits_exact_integer_credit_and_leaves_overflows_to_the_original_planner()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut planner = EmbeddingBatchPlanner::new(3.0, 12.0, 40.0)?;
        assert!(planner.offer_with_credit([4.0, 1.0, 1.0], 0.0, 0.0).is_err());
        assert_eq!(planner.totals(false), [0.0, 0.0]);
        let transition = planner.offer_with_credit([2.0, 11.0, 39.0], 4.0, 7.0)?;
        assert_eq!(transition, [1.0, 11.0, 39.0, 2.0, 8.0, 33.0]);
        assert_eq!(planner.finish_credit([2.0, 8.0, 33.0])?, [12.0, 40.0]);
        let transition = planner.offer_with_credit([0.0, 0.0, 0.0], f64::NAN, 5.0)?;
        assert_eq!(transition, [1.0, 12.0, 40.0, 0.0, 0.0, 0.0]);
        assert!(planner.totals(false).first().is_some_and(|cost| cost.is_nan()));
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
